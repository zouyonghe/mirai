# macOS 长时资源采样

[采样器](../scripts/stability_probe.py) 在 Mirai 进程外运行，使用 Python 3.9+ 标准库和 macOS 自带的 `ps`、`lsof`。不需要 sudo，不访问 Agent 接口，不读取命令行参数、文件名、会话数据或令牌。报告只记录时间、场景和聚合指标；以 0600 权限新建，逐行写入，不覆盖已有文件。

## 运行

先启动要测试的 Mirai，在仓库根目录执行：

~~~sh
pgrep -ix mirai
# 从上一步选取正确的主进程 PID；如有多个实例，在活动监视器中确认。
PID=12345
python3 scripts/stability_probe.py --pid "$PID" --scenario hidden \
  --duration 60 --interval 5 --output "$HOME/mirai-smoke.jsonl"
~~~

确认短测正常后，保持终端打开，按实际使用方式运行 8 小时：

~~~sh
python3 scripts/stability_probe.py --pid "$PID" --scenario mixed \
  --duration 28800 --interval 30 --output "$HOME/mirai-8h.jsonl"
~~~

- 时间单位为秒，默认 8 小时，每 30 秒采样一次。24 小时使用 `--duration 86400`。时长按墙钟计算，含睡眠。采样器不阻止电脑休眠。
- 每种场景单独记录：`hidden`（隐藏面板）、`visible`（展开）、`concurrent`（10 会话）、`mixed`（日常使用）。参数是标签，不会自动切换界面或制造负载。另记机型、系统、构建类型、Agent 版本、是否启用自动监测及睡眠唤醒时间。
- 默认只统计主进程和可追踪的后代。macOS 可能将 WebKit 服务托管在其他进程下；可重复添加 `--webview-pid 12346` 纳入已确认属于此实例的进程。进程树重叠不重复计算。不要将所有同名 WebKit 进程一并纳入。无法确认归属时，明确标注不含完整 WebView 占用。

## 读报告

用 `tail -n 1 "$HOME/mirai-8h.jsonl"` 查看最后一条 JSON。第一行为 `start`，中间每行一个 `sample`，结束时写 `summary`。时间戳为 Unix 秒。

- `mean_cpu_percent`：累计 CPU 秒数增量除以有效采样秒数乘 100，单核跑满为 100%。超过 1.5 倍间隔的空档、时间倒退或进程集合变化时不算该段 CPU，不能当作零。结合 `cpu_coverage_s`、`elapsed_s`、`gap_count` 和 `process_changes` 判断覆盖范围；空档本身不能证明发生了睡眠或恢复成功。
- `rss_kib` 是 RSS 之和，可能重复计算共享内存，不等于 macOS 的内存压力或物理足迹。`fds` 仅统计数字文件描述符；读取失败或只返回部分进程时为 null，不推断为 0。摘要包含进程数、RSS、描述符峰值和资源首尾差。应比较稳定负载下的趋势，不能仅凭首尾差判定泄漏。
- `reason=finished` 仅表示跑到计划时长。指定 PID 消失、成为僵尸进程或启动时间变化时停止（`target_changed`），不跟随新实例；`Ctrl+C` 记作 `interrupted`；采样失败为 `sampling_error`；没有任何可计入 CPU 的区间时为 `no_cpu_coverage`。这些情况均返回非零。没有摘要则视为不完整。PID 启动时间精度为秒，轮询无法捕获采样间短暂出现的进程。

## 验证记录

MacBookPro18,1，macOS 27.2.1，基于 `0723238` 的 Debug App。使用临时 HOME、静音、面板隐藏、无真实 Agent 服务连接，分别启动两次；每次 12 秒、每 2 秒采样，均得到 7 个样本。只识别到主进程，未计入独立 WebKit 服务。

| 自动监测 | CPU 均值 | 峰值 RSS (KiB) | 描述符峰值 / 首尾差 |
|---|---:|---:|---:|
| 开 | 2.65% | 117328 | 16 / 0 |
| 关 | 1.91% | 113328 | 16 / 0 |

两组短测都高于空闲 CPU < 1% 的目标。数据包含启动阶段，不能代替 Release 空闲基线、8 小时稳定性或真实 Agent 恢复验收。单元测试：

~~~sh
python3 -B -m unittest discover -s scripts -p 'test_stability_probe.py' -v
~~~
