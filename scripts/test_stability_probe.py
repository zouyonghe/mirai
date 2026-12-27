import json
import sys
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import stability_probe as probe


TABLE = """   45  42   0:00.02   1024 S Mon Dec 28 00:39:10 2026
   42  41   0:00.30   2048 S Mon Dec 28 00:39:09 2026
   41   1 706:10.79   4096 S Mon Dec 28 00:39:08 2026
   46   1   0:00.07   1024 S Mon Dec 28 00:39:12 2026
   47   1   0:00.00 999999 S Mon Dec 28 00:39:12 2026
"""


class StabilityTests(unittest.TestCase):
    def setUp(self):
        self.table = probe.parse_ps(TABLE)

    def test_nested_children_and_verified_webviews_count_only_once(self):
        tree = probe.select_tree(self.table, {41, 42, 46})
        self.assertEqual(set(tree), {41, 42, 45, 46})
        self.assertEqual(sum(p.rss_kib for p in tree.values()), 8192)
        self.assertAlmostEqual(tree[41].cpu, 706 * 60 + 10.79)

    def test_zombie_is_not_a_live_target(self):
        table = probe.parse_ps(TABLE.replace("4096 S", "4096 Z+"))
        self.assertNotIn(41, table)
        self.assertIn(42, table)

    def test_only_numeric_descriptors_and_no_partial_totals(self):
        output = "p41\nfcwd\nftxt\nf0\nf5\np42\nf1\n"
        self.assertEqual(probe.count_fds(output, {41, 42}), 3)
        self.assertIsNone(probe.count_fds(output, {41, 42, 45}))

    def test_cpu_uses_deltas_and_time_weighted_mean(self):
        stats = probe.Stats(10)
        table = self.table
        self.assertIsNone(stats.sample(100, table, 4)["cpu_percent"])
        table = probe.parse_ps(TABLE.replace("0:00.30", "0:00.40"))
        self.assertAlmostEqual(stats.sample(110, table, 5)["cpu_percent"], 1.0)
        stats.sample(115, table, 6)
        self.assertAlmostEqual(stats.summary()["mean_cpu_percent"], 0.6667, places=4)
        self.assertEqual(stats.summary()["peak_fds"], 6)
        self.assertEqual(stats.summary()["fd_delta"], 2)
        self.assertEqual(stats.summary()["rss_delta_kib"], 0)
        self.assertEqual(stats.summary()["peak_processes"], 5)

    def test_gaps_and_reused_child_pids_are_not_idle_cpu(self):
        stats = probe.Stats(10)
        stats.sample(10, self.table, None)
        self.assertEqual(stats.sample(120, self.table, None)["cpu_skip"], "gap")
        changed = probe.parse_ps(TABLE.replace("00:39:10", "00:40:00"))
        self.assertEqual(stats.sample(130, changed, None)["cpu_skip"], "process_change")
        self.assertIsNone(stats.summary()["mean_cpu_percent"])
        self.assertIsNone(stats.summary()["peak_fds"])
        self.assertEqual(stats.summary()["gap_count"], 1)
        self.assertEqual(stats.sample(140, changed, None)["cpu_percent"], 0)
        self.assertEqual(stats.summary()["cpu_coverage_s"], 10)

    @patch.object(sys, "platform", "darwin")
    def test_reused_root_stops_without_following_another_process(self):
        changed = probe.parse_ps(TABLE.replace("00:39:08", "00:40:00"))
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "metrics.jsonl"
            with patch.object(probe, "read_ps", side_effect=[self.table, changed]), \
                 patch.object(probe, "read_fds", return_value=8), \
                 patch.object(probe.time, "sleep"), \
                 patch("sys.stdout"):
                status = probe.main(["--pid", "41", "--output", str(path)])
            self.assertNotEqual(status, 0)
            rows = [json.loads(line) for line in path.read_text().splitlines()]
            self.assertEqual(rows[-1]["reason"], "target_changed")
            self.assertEqual(rows[-1]["samples"], 1)
            self.assertEqual(path.stat().st_mode & 0o777, 0o600)
            self.assertNotIn("00:39:08", path.read_text())

    @patch.object(sys, "platform", "darwin")
    def test_interrupt_preserves_samples_and_marks_run_incomplete(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "metrics.jsonl"
            with patch.object(probe, "read_ps", return_value=self.table), \
                 patch.object(probe, "read_fds", return_value=None), \
                 patch.object(probe.time, "sleep", side_effect=KeyboardInterrupt), \
                 patch("sys.stdout"):
                status = probe.main(["--pid", "41", "--output", str(path)])
            self.assertNotEqual(status, 0)
            rows = [json.loads(line) for line in path.read_text().splitlines()]
            self.assertEqual([r["type"] for r in rows], ["start", "sample", "summary"])
            self.assertEqual(rows[-1]["reason"], "interrupted")
            self.assertIsNone(rows[-1]["fd_delta"])

    @patch.object(sys, "platform", "darwin")
    def test_no_valid_cpu_interval_is_not_a_successful_run(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "metrics.jsonl"
            with patch.object(probe, "read_ps", return_value=self.table), \
                 patch.object(probe, "read_fds", return_value=4), \
                 patch.object(probe.time, "sleep"), \
                 patch.object(probe.time, "time", side_effect=[100, 100, 100, 200, 200]), \
                 patch("sys.stdout"):
                status = probe.main(["--pid", "41", "--duration", "30", "--output", str(path)])
            last = json.loads(path.read_text().splitlines()[-1])
            self.assertEqual(last["reason"], "no_cpu_coverage")
            self.assertIsNone(last["mean_cpu_percent"])
            self.assertNotEqual(status, 0)

    @patch.object(sys, "platform", "darwin")
    def test_clock_rollback_does_not_suspend_sampling_until_old_time(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "metrics.jsonl"
            with patch.object(probe, "read_ps", return_value=self.table), \
                 patch.object(probe, "read_fds", return_value=4), \
                 patch.object(probe.time, "sleep", side_effect=[None, KeyboardInterrupt]) as sleep, \
                 patch.object(probe.time, "time", side_effect=[100, 100, 100, 40, 40, 40]), \
                 patch("sys.stdout"):
                probe.main(["--pid", "41", "--output", str(path)])
            self.assertLessEqual(sleep.call_args.args[0], 30)
            summary = json.loads(path.read_text().splitlines()[-1])
            self.assertEqual(summary["gap_count"], 1)
            self.assertGreaterEqual(summary["elapsed_s"], 0)

    def test_never_overwrites_an_existing_report(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "metrics.jsonl"
            path.write_text("keep")
            with self.assertRaises(FileExistsError):
                with probe.open_report(path):
                    self.fail("overwrote existing report")
            self.assertEqual(path.read_text(), "keep")
