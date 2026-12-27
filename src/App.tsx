import { useEffect, useMemo, useRef, useState } from "react";
import {
  Activity,
  BellOff,
  BellRing,
  Crosshair,
  Link2,
  Power,
  Radar,
  Settings,
  ShieldAlert,
  Zap,
} from "lucide-react";
import { BentoCard } from "./components/BentoCard";
import { HookDrawer } from "./components/HookDrawer";
import { QuickToggleTile } from "./components/QuickToggleTile";
import { SessionRow } from "./components/SessionRow";
import { SettingsDrawer } from "./components/SettingsDrawer";
import { Sparkline } from "./components/Sparkline";
import { getMessages, Messages, resolveLocale } from "./i18n";
import {
  EngineSnapshot,
  FocusResult,
  HookDiffPreview,
  HookInstallStatus,
  OverallHealth,
  UserSettings,
  WindowRef,
} from "./types";

const isTauriEnv = () =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

const DEMO_SNAPSHOT: EngineSnapshot = {
  generated_at: Date.now(),
  overall_health: "Live",
  adapters: [
    {
      agent_type: "opencode",
      health: "Live",
      version: "2.6.7",
      server_id: "demo",
      detail: "Connected · v2.6.7",
      updated_at: Date.now(),
    },
    {
      agent_type: "claude_code",
      health: "Live",
      version: "2.1.330",
      server_id: null,
      detail: "Listening for local hooks & processes",
      updated_at: Date.now(),
    },
  ],
  total_sessions: 3,
  running_count: 1,
  pending_approval_requests: 1,
  uncertain_approval_requests: 0,
  completed_count: 1,
  error_count: 0,
  idle_count: 0,
  activity_history: [
    { ts: 1, running: 1, waiting: 0 },
    { ts: 2, running: 2, waiting: 0 },
    { ts: 3, running: 2, waiting: 1 },
    { ts: 4, running: 1, waiting: 1 },
    { ts: 5, running: 1, waiting: 1 },
  ],
  tui_host_candidates: [
    { level: "L1", app_name: "Warp", bundle_or_exe: "dev.warp.Warp-Stable", ambiguous: true },
  ],
  sessions: [
    {
      key: "opencode:ses_demo_1",
      agent_type: "opencode",
      agent_label: "OpenCode",
      session_id: "ses_demo_1",
      title: "Refactor auth middleware",
      project_name: "mirai",
      cwd: "/Users/buding/mirai",
      git_branch: "main",
      execution_status: "Running",
      display_status: "WaitingApproval",
      pending_approvals: [
        {
          request_id: "req_1",
          state: "Pending",
          action: "bash",
          summary: "Run cargo test",
          asked_at: Date.now() - 14000,
          updated_at: Date.now() - 14000,
          notified: true,
          has_stable_id: true,
        },
      ],
      uncertain_approvals: [],
      source: "server_sse",
      confidence: "high",
      flags: { loop_suspected: false, stalled_suspected: false, needs_resync: false, hook_connected: true },
      window_ref: { level: "L1", app_name: "Warp", ambiguous: true },
      last_state_at: Date.now() - 14000,
      is_placeholder: false,
    },
    {
      key: "opencode:ses_demo_2",
      agent_type: "opencode",
      agent_label: "OpenCode",
      session_id: "ses_demo_2",
      title: "Build SSE reconnect test",
      project_name: "api-server",
      cwd: "/Users/buding/api-server",
      git_branch: "feat/sse",
      execution_status: "Running",
      display_status: "Running",
      pending_approvals: [],
      uncertain_approvals: [],
      source: "server_sse",
      confidence: "high",
      flags: { loop_suspected: false, stalled_suspected: false, needs_resync: false, hook_connected: true },
      window_ref: { level: "L1", app_name: "Warp", ambiguous: true },
      last_state_at: Date.now() - 45000,
      is_placeholder: false,
    },
    {
      key: "claude_code:cc_demo_3",
      agent_type: "claude_code",
      agent_label: "Claude Code",
      session_id: "cc_demo_3",
      title: "Update design spec",
      project_name: "docs",
      cwd: "/Users/buding/docs",
      git_branch: "main",
      execution_status: "Completed",
      display_status: "Completed",
      pending_approvals: [],
      uncertain_approvals: [],
      source: "hook",
      confidence: "high",
      flags: { loop_suspected: false, stalled_suspected: false, needs_resync: false, hook_connected: true },
      window_ref: { level: "L2", app_name: "iTerm2", ambiguous: false },
      last_state_at: Date.now() - 120000,
      is_placeholder: false,
    },
  ],
};

const INITIAL_TAURI_SNAPSHOT: EngineSnapshot = {
  generated_at: 0,
  overall_health: "Syncing",
  adapters: [],
  total_sessions: 0,
  running_count: 0,
  pending_approval_requests: 0,
  uncertain_approval_requests: 0,
  completed_count: 0,
  error_count: 0,
  idle_count: 0,
  activity_history: [],
  tui_host_candidates: [],
  sessions: [],
};

function healthBadgeStyle(health: OverallHealth, t: Messages) {
  switch (health) {
    case "Live":
      return { dot: "#0A84FF", bg: "rgba(10,132,255,0.18)", text: "#5AC8FA", label: t.healthLive };
    case "Syncing":
      return { dot: "#FF9F0A", bg: "rgba(255,159,10,0.18)", text: "#FFD60A", label: t.healthSyncing };
    case "Partial":
      return { dot: "#FF9F0A", bg: "rgba(255,159,10,0.18)", text: "#FF9F0A", label: t.healthPartial };
    case "Offline":
      return { dot: "#FF453A", bg: "rgba(255,69,58,0.18)", text: "#FF6961", label: t.healthOffline };
  }
}

export function App() {
  const [snapshot, setSnapshot] = useState<EngineSnapshot>(() =>
    isTauriEnv() ? INITIAL_TAURI_SNAPSHOT : DEMO_SNAPSHOT,
  );
  const [settings, setSettings] = useState<UserSettings>({
    auto_watch: true,
    mute_alerts: false,
    privacy_hide_project_in_notifications: false,
    show_active_card: true,
    show_attention_card: true,
    language: "auto",
  });
  const [view, setView] = useState<"dashboard" | "hooks" | "settings">("dashboard");
  const [toast, setToast] = useState<string | null>(null);
  const [nowMs, setNowMs] = useState<number>(Date.now());
  const shellRef = useRef<HTMLDivElement | null>(null);

  const locale = useMemo(() => resolveLocale(settings.language), [settings.language]);
  const t = useMemo(() => getMessages(locale), [locale]);

  const showToast = (msg: string) => {
    setToast(msg);
    window.setTimeout(() => setToast((cur) => (cur === msg ? null : cur)), 2800);
  };

  useEffect(() => {
    if (!isTauriEnv() || !shellRef.current) return;
    const el = shellRef.current;
    let rafId = 0;

    const syncHeight = () => {
      cancelAnimationFrame(rafId);
      rafId = requestAnimationFrame(async () => {
        const h = Math.ceil(el.getBoundingClientRect().height);
        if (h < 120) return;
        const clampedH = Math.min(Math.max(h, 240), 760);
        try {
          const { getCurrentWindow, LogicalSize } = await import("@tauri-apps/api/window");
          await getCurrentWindow().setSize(new LogicalSize(372, clampedH));
        } catch {
          // ignore resize errors in non-tauri contexts
        }
      });
    };

    const observer = new ResizeObserver(syncHeight);
    observer.observe(el);
    syncHeight();

    return () => {
      cancelAnimationFrame(rafId);
      observer.disconnect();
    };
  }, [view, snapshot.sessions.length, settings.show_active_card, settings.show_attention_card, toast]);

  useEffect(() => {
    const timer = window.setInterval(() => setNowMs(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, []);

  useEffect(() => {
    if (!isTauriEnv()) return;

    let unlisten: (() => void) | undefined;

    (async () => {
      const { invoke } = await import("@tauri-apps/api/core");
      const { listen } = await import("@tauri-apps/api/event");

      const [initialSnap, initialSettings] = await Promise.all([
        invoke<EngineSnapshot>("get_snapshot"),
        invoke<UserSettings>("get_settings"),
      ]);
      setSnapshot(initialSnap);
      setSettings(initialSettings);

      unlisten = await listen<EngineSnapshot>("mirai://snapshot", (ev) => {
        setSnapshot(ev.payload);
      });
    })();

    return () => {
      if (unlisten) unlisten();
    };
  }, []);

  const persistSettings = async (next: UserSettings) => {
    setSettings(next);
    if (isTauriEnv()) {
      const { invoke } = await import("@tauri-apps/api/core");
      await invoke("update_settings", { settings: next });
    }
  };

  const handleFocus = async (sessionKey: string) => {
    if (!isTauriEnv()) {
      showToast(`Preview: ${sessionKey}`);
      return;
    }
    const { invoke } = await import("@tauri-apps/api/core");
    const res = await invoke<FocusResult>("focus_session", { sessionKey });
    if (!res.ok || res.message.includes("multiple")) {
      showToast(res.message);
    }
  };

  const handleFocusNextWaiting = async () => {
    if (!isTauriEnv()) {
      showToast("Preview: jump to waiting session");
      return;
    }
    const { invoke } = await import("@tauri-apps/api/core");
    const res = await invoke<FocusResult>("focus_next_waiting");
    showToast(res.message);
  };

  const handleManualBind = async (sessionKey: string, host: WindowRef) => {
    if (!isTauriEnv()) return;
    const { invoke } = await import("@tauri-apps/api/core");
    const nextSnap = await invoke<EngineSnapshot>("set_manual_host", {
      sessionKey,
      windowRef: host,
    });
    setSnapshot(nextSnap);
    showToast(t.boundToHost(host.app_name || "Host"));
  };

  const handleQuit = async () => {
    if (!isTauriEnv()) return;
    const { invoke } = await import("@tauri-apps/api/core");
    await invoke("quit_app");
  };

  const badge = healthBadgeStyle(snapshot.overall_health, t);
  const topWaiting = snapshot.sessions.find(
    (s) => s.display_status === "WaitingApproval" || s.display_status === "ApprovalUncertain"
  );

  return (
    <div className="w-[372px] bg-transparent">
      <div
        ref={shellRef}
        className="mirai-shell w-[372px] rounded-[22px] p-3.5 flex flex-col gap-2.5 text-white"
      >
        {/* 1. Top Header Capsule */}
        <div className="mirai-tile rounded-[18px] px-3 py-2.5 flex items-center justify-between gap-2">
          <div className="flex items-center gap-2.5 min-w-0">
            <div className="w-8 h-8 rounded-[10px] bg-gradient-to-b from-[#2a2f3a] to-[#1a1d24] border border-white/15 flex items-center justify-center shrink-0">
              <Activity className="w-4 h-4 text-[#32D7EE]" />
            </div>
            <div className="min-w-0">
              <div className="flex items-center gap-1.5">
                <span className="text-[14px] font-semibold tracking-tight leading-tight">
                  Mirai
                </span>
                <span
                  className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded-full text-[9.5px] font-semibold tracking-wide"
                  style={{ backgroundColor: badge.bg, color: badge.text }}
                >
                  <span
                    className="w-1.5 h-1.5 rounded-full"
                    style={{ backgroundColor: badge.dot }}
                  />
                  {badge.label}
                </span>
              </div>
              <div className="text-[10.5px] text-white/45 truncate">
                {t.sessionsLocalOnly(snapshot.total_sessions)}
              </div>
            </div>
          </div>

          <div className="flex items-center gap-2 text-[11px] font-medium tabular shrink-0">
            <span className="inline-flex items-center gap-1 text-white/80">
              <span className="w-1.5 h-1.5 rounded-full bg-[#0A84FF]" />
              {snapshot.running_count}
            </span>
            <span
              className={`inline-flex items-center gap-1 ${
                snapshot.pending_approval_requests > 0 ? "text-[#FF9F0A]" : "text-white/45"
              }`}
            >
              <span className="w-1.5 h-1.5 rounded-full bg-[#FF9F0A]" />
              {snapshot.pending_approval_requests}
            </span>
            <span className="inline-flex items-center gap-1 text-white/60">
              <span className="w-1.5 h-1.5 rounded-full bg-[#30D158]" />
              {snapshot.completed_count}
            </span>
          </div>
        </div>

        {toast && (
          <div className="text-[11px] text-white/90 bg-[#0A84FF]/20 border border-[#0A84FF]/35 rounded-[12px] px-3 py-1.5">
            {toast}
          </div>
        )}

        {view === "hooks" ? (
          <HookDrawer
            t={t}
            onBack={() => setView("dashboard")}
            getStatus={async () => {
              if (!isTauriEnv()) {
                return {
                  config_path: "~/.claude/settings.json",
                  exists: true,
                  installed: false,
                  installed_events: [],
                  stale_events: [],
                  existing_other_hooks: 2,
                  mirai_ping_path: "/Applications/Mirai.app/Contents/MacOS/mirai-ping",
                  mirai_ping_ready: true,
                };
              }
              const { invoke } = await import("@tauri-apps/api/core");
              return invoke<HookInstallStatus>("get_claude_hooks_status");
            }}
            getPreview={async () => {
              if (!isTauriEnv()) {
                return {
                  config_path: "~/.claude/settings.json",
                  file_hash: "demo_hash",
                  already_installed: false,
                  mirai_ping_ready: true,
                  mirai_ping_error: null,
                  events_to_add: ["PermissionRequest", "PreToolUse", "Stop", "Notification"],
                  events_to_update: [],
                  preview_snippet: "+ hooks.PermissionRequest: mirai-ping --agent claude_code",
                };
              }
              const { invoke } = await import("@tauri-apps/api/core");
              return invoke<HookDiffPreview>("preview_claude_hooks");
            }}
            onInstall={async (expectedHash) => {
              const { invoke } = await import("@tauri-apps/api/core");
              return invoke<HookInstallStatus>("install_claude_hooks", { expectedHash });
            }}
            onUninstall={async () => {
              const { invoke } = await import("@tauri-apps/api/core");
              return invoke<HookInstallStatus>("uninstall_claude_hooks");
            }}
          />
        ) : view === "settings" ? (
          <SettingsDrawer
            t={t}
            settings={settings}
            adapters={snapshot.adapters}
            onChange={persistSettings}
            onBack={() => setView("dashboard")}
          />
        ) : (
          <>
            {/* 2. Two-Column Bento Telemetry Grid */}
            {(settings.show_active_card || settings.show_attention_card) && (
              <div className="grid grid-cols-2 gap-2.5">
                {settings.show_active_card && (
                  <BentoCard
                    icon={<Activity className="w-3 h-3" />}
                    iconBg="#0A84FF"
                    title={t.activeAgents}
                    metric={`${snapshot.running_count}`}
                    badge={
                      <span className="text-white/50 tabular">
                        {t.totalSuffix(snapshot.total_sessions)}
                      </span>
                    }
                    footerLeft={
                      <span className="inline-flex items-center gap-1">
                        <span className="w-1.5 h-1.5 rounded-sm bg-[#0A84FF]" />
                        {t.runCount(snapshot.running_count)}
                      </span>
                    }
                    footerRight={
                      <span className="inline-flex items-center gap-1">
                        <span className="w-1.5 h-1.5 rounded-sm bg-white/35" />
                        {t.idleCount(snapshot.idle_count)}
                      </span>
                    }
                  >
                    <Sparkline points={snapshot.activity_history} />
                  </BentoCard>
                )}

                {settings.show_attention_card && (
                  <BentoCard
                    icon={<ShieldAlert className="w-3 h-3" />}
                    iconBg={snapshot.pending_approval_requests > 0 ? "#FF9F0A" : "#30D158"}
                    title={t.attentionQueue}
                    metric={`${snapshot.pending_approval_requests}`}
                    badge={
                      <span
                        className={
                          snapshot.pending_approval_requests > 0
                            ? "text-[#FF9F0A]"
                            : "text-[#30D158]"
                        }
                      >
                        {snapshot.pending_approval_requests > 0 ? t.pending : t.clear}
                      </span>
                    }
                    footerLeft={
                      snapshot.uncertain_approval_requests > 0
                        ? t.uncertainCount(snapshot.uncertain_approval_requests)
                        : t.requests
                    }
                    footerRight={
                      <button
                        type="button"
                        onClick={handleFocusNextWaiting}
                        className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full bg-white/[0.10] hover:bg-white/[0.18] text-white/90 text-[10px] font-medium cursor-pointer"
                      >
                        <Zap className="w-2.5 h-2.5 text-[#FF9F0A]" />
                        {t.focus}
                      </button>
                    }
                  >
                    <div className="mirai-well rounded-[10px] px-2 py-1.5 h-[44px] flex flex-col justify-center">
                      {topWaiting ? (
                        <>
                          <div className="text-[11px] font-medium text-white/90 truncate">
                            {topWaiting.project_name}
                          </div>
                          <div className="text-[10px] text-[#FF9F0A] truncate">
                            {topWaiting.pending_approvals[0]?.summary ||
                              topWaiting.pending_approvals[0]?.action ||
                              t.checkTerminal}
                          </div>
                        </>
                      ) : (
                        <div className="text-[11px] text-white/40 text-center">
                          {t.noPendingApprovals}
                        </div>
                      )}
                    </div>
                  </BentoCard>
                )}
              </div>
            )}

            {/* 3. Live Sessions List */}
            <div className="mirai-tile rounded-[16px] p-2.5 flex flex-col gap-2">
              <div className="flex items-center justify-between px-1">
                <span className="text-[10.5px] font-semibold uppercase tracking-wider text-white/50">
                  {t.liveSessions}
                </span>
                <span className="text-[10.5px] text-white/40 tabular">
                  {t.trackedCount(snapshot.sessions.length)}
                </span>
              </div>

              <div className="mirai-scroll max-h-[252px] overflow-y-auto flex flex-col gap-1.5 pr-0.5">
                {snapshot.sessions.length === 0 ? (
                  <div className="mirai-well rounded-[12px] py-6 px-3 text-center">
                    <div className="text-[12px] text-white/70 font-medium">
                      {snapshot.overall_health === "Offline"
                        ? t.adaptersOffline
                        : t.noActiveSessions}
                    </div>
                    <div className="text-[10.5px] text-white/40 mt-1">{t.emptyHint}</div>
                  </div>
                ) : (
                  snapshot.sessions.map((s) => (
                    <SessionRow
                      key={s.key}
                      session={s}
                      nowMs={nowMs}
                      hostCandidates={snapshot.tui_host_candidates}
                      t={t}
                      onFocus={handleFocus}
                      onManualBind={handleManualBind}
                    />
                  ))
                )}
              </div>
            </div>

            {/* 4. Control Center 4-Column Quick Action Grid */}
            <div className="grid grid-cols-4 gap-2">
              <QuickToggleTile
                icon={<Radar className="w-4 h-4" />}
                label={t.autoWatch}
                active={settings.auto_watch}
                onClick={() =>
                  persistSettings({ ...settings, auto_watch: !settings.auto_watch })
                }
              />
              <QuickToggleTile
                icon={<Crosshair className="w-4 h-4" />}
                label={t.nextWait}
                active={snapshot.pending_approval_requests > 0}
                onClick={handleFocusNextWaiting}
              />
              <QuickToggleTile
                icon={
                  settings.mute_alerts ? (
                    <BellOff className="w-4 h-4" />
                  ) : (
                    <BellRing className="w-4 h-4" />
                  )
                }
                label={settings.mute_alerts ? t.muted : t.alertsOn}
                active={!settings.mute_alerts}
                onClick={() =>
                  persistSettings({ ...settings, mute_alerts: !settings.mute_alerts })
                }
              />
              <QuickToggleTile
                icon={<Link2 className="w-4 h-4" />}
                label={t.syncHooks}
                active={false}
                onClick={() => setView("hooks")}
              />
            </div>
          </>
        )}

        {/* 5. Footer Pills */}
        <div className="flex items-center justify-between pt-0.5">
          <button
            type="button"
            onClick={() => setView(view === "settings" ? "dashboard" : "settings")}
            className="mirai-tile rounded-full px-3 py-1.5 inline-flex items-center gap-1.5 text-[11.5px] font-medium text-white/80 hover:bg-white/[0.09] transition-colors cursor-pointer"
          >
            <Settings className="w-3.5 h-3.5" />
            <span>{t.settings}</span>
          </button>

          <button
            type="button"
            onClick={handleQuit}
            className="mirai-tile rounded-full px-3 py-1.5 inline-flex items-center gap-1.5 text-[11.5px] font-medium text-white/80 hover:bg-white/[0.09] transition-colors cursor-pointer"
          >
            <Power className="w-3.5 h-3.5" />
            <span>{t.quit}</span>
          </button>
        </div>
      </div>
    </div>
  );
}
export default App;
