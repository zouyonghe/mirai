export type LanguageSetting = "auto" | "zh" | "en";
export type Locale = "zh" | "en";

export function resolveLocale(setting: LanguageSetting): Locale {
  if (setting === "zh") return "zh";
  if (setting === "en") return "en";
  if (typeof navigator !== "undefined" && navigator.language.toLowerCase().startsWith("zh")) {
    return "zh";
  }
  return "en";
}

export interface Messages {
  healthLive: string;
  healthSyncing: string;
  healthPartial: string;
  healthOffline: string;
  sessionsLocalOnly: (count: number) => string;
  activeAgents: string;
  totalSuffix: (count: number) => string;
  runCount: (count: number) => string;
  idleCount: (count: number) => string;
  attentionQueue: string;
  pending: string;
  clear: string;
  requests: string;
  uncertainCount: (count: number) => string;
  focus: string;
  checkTerminal: string;
  noPendingApprovals: string;
  liveSessions: string;
  trackedCount: (count: number) => string;
  adaptersOffline: string;
  noActiveSessions: string;
  emptyHint: string;
  autoWatch: string;
  nextWait: string;
  muted: string;
  alertsOn: string;
  syncHooks: string;
  settings: string;
  quit: string;
  // SessionRow
  approvalPrefix: (count: number, detail: string) => string;
  approvalUncertain: string;
  waitingResync: string;
  working: string;
  completed: string;
  processOnly: string;
  exited: string;
  localAgents: string;
  localAgentsDesc: string;
  idle: string;
  unbound: string;
  bindHost: string;
  boundToHost: (app: string) => string;
  now: string;
  // HookDrawer
  backupAtomicWrite: string;
  zeroConfigSse: string;
  opencodeReadOnlyDesc: string;
  claudeCodeHooks: string;
  activeEvents: (count: number) => string;
  notInstalled: string;
  configFile: (path: string) => string;
  preservedHooks: (count: number) => string;
  loadingPreview: string;
  previewFailed: string;
  retryPreview: string;
  alreadySynced: string;
  backupAndInstall: string;
  uninstall: string;
  hooksInstalledOk: string;
  hooksUninstalledOk: string;
  pingMissingError: string;
  // SettingsDrawer
  language: string;
  langAuto: string;
  langZh: string;
  langEn: string;
  shortcutHint: string;
  settingAutoWatch: string;
  settingAutoWatchDesc: string;
  settingPrivacy: string;
  settingPrivacyDesc: string;
  settingShowActive: string;
  settingShowActiveDesc: string;
  settingShowAttention: string;
  settingShowAttentionDesc: string;
  adapterHealth: string;
}

const en: Messages = {
  healthLive: "LIVE",
  healthSyncing: "SYNCING",
  healthPartial: "PARTIAL",
  healthOffline: "OFFLINE",
  sessionsLocalOnly: (n) => `${n} Sessions · Local Only`,
  activeAgents: "Active Agents",
  totalSuffix: (n) => `/${n} total`,
  runCount: (n) => `Run ${n}`,
  idleCount: (n) => `Idle ${n}`,
  attentionQueue: "Attention Queue",
  pending: "Pending",
  clear: "Clear",
  requests: "Requests",
  uncertainCount: (n) => `${n} uncertain`,
  focus: "Focus",
  checkTerminal: "Check terminal",
  noPendingApprovals: "No pending approvals",
  liveSessions: "Live Sessions",
  trackedCount: (n) => `${n} tracked`,
  adaptersOffline: "Adapters offline · reconnecting",
  noActiveSessions: "No active AI sessions detected",
  emptyHint: "Start a supported agent in a terminal. Enable Auto Watch for process discovery.",
  autoWatch: "Auto Watch",
  nextWait: "Next Wait",
  muted: "Muted",
  alertsOn: "Alerts On",
  syncHooks: "Sync Hooks",
  settings: "Settings",
  quit: "Quit",
  approvalPrefix: (c, d) => `${c > 1 ? `(${c}) ` : ""}Approval: ${d}`,
  approvalUncertain: "Approval state uncertain · verify in terminal",
  waitingResync: "Waiting to resync…",
  working: "Working…",
  completed: "Completed",
  processOnly: "Process only",
  exited: "Session ended",
  localAgents: "Other local agents",
  localAgentsDesc: "Auto Watch detects Pi, Codex CLI, Gemini CLI, GitHub Copilot CLI, Kiro CLI and Cursor Agent. Use the optional Pi extension for session status. Herdr is a host, not a separate agent.",
  idle: "Idle",
  unbound: "Unbound",
  bindHost: "Bind host…",
  boundToHost: (app) => `Bound to ${app} (L1)`,
  now: "now",
  backupAtomicWrite: "Backup + Atomic Write",
  zeroConfigSse: "Zero-Config SSE",
  opencodeReadOnlyDesc:
    "Mirai reads OpenCode's local service state in read-only mode. No config changes needed.",
  claudeCodeHooks: "Claude Code Hooks",
  activeEvents: (n) => `Active (${n})`,
  notInstalled: "Not Installed",
  configFile: (p) => `File: ${p}`,
  preservedHooks: (n) => `Existing non-Mirai hooks preserved: ${n}`,
  loadingPreview: "Loading config preview…",
  previewFailed: "Failed to load preview. Auto-install is disabled.",
  retryPreview: "Retry Preview",
  alreadySynced: "Already Synced",
  backupAndInstall: "Backup & Install",
  uninstall: "Uninstall",
  hooksInstalledOk: "Hooks installed safely (backup saved in ~/.mirai/backups/)",
  hooksUninstalledOk: "Mirai hooks removed cleanly; all user hooks preserved.",
  pingMissingError: "Bundled mirai-ping binary not found. Auto-install disabled.",
  language: "Language",
  langAuto: "Auto",
  langZh: "中文",
  langEn: "EN",
  shortcutHint: "Shortcut: ⌃⌘M",
  settingAutoWatch: "Auto-Watch Processes",
  settingAutoWatchDesc: "Scan local Agent processes & Git branches every 2s",
  settingPrivacy: "Lock-Screen Privacy",
  settingPrivacyDesc: "Hide project names and tool details in OS notifications",
  settingShowActive: "Show Active Agents Card",
  settingShowActiveDesc: "Display live activity sparkline tile",
  settingShowAttention: "Show Attention Queue Card",
  settingShowAttentionDesc: "Display pending approval count & quick jump tile",
  adapterHealth: "Adapter Health",
};

const zh: Messages = {
  healthLive: "在线",
  healthSyncing: "同步中",
  healthPartial: "部分在线",
  healthOffline: "离线",
  sessionsLocalOnly: (n) => `${n} 个会话 · 纯本地运行`,
  activeAgents: "活跃会话",
  totalSuffix: (n) => `/共 ${n}`,
  runCount: (n) => `运行 ${n}`,
  idleCount: (n) => `空闲 ${n}`,
  attentionQueue: "待审批队列",
  pending: "待处理",
  clear: "无阻塞",
  requests: "请求数",
  uncertainCount: (n) => `${n} 待确认`,
  focus: "切回",
  checkTerminal: "请回到终端确认",
  noPendingApprovals: "暂无待审批请求",
  liveSessions: "实时会话",
  trackedCount: (n) => `已跟踪 ${n}`,
  adaptersOffline: "采集器离线 · 正在重连",
  noActiveSessions: "未检测到活跃的 AI 会话",
  emptyHint: "在终端启动支持的 Agent，开启自动监测即可发现进程。",
  autoWatch: "自动监测",
  nextWait: "跳至待审",
  muted: "已静音",
  alertsOn: "提醒开启",
  syncHooks: "接入 Hook",
  settings: "设置",
  quit: "退出",
  approvalPrefix: (c, d) => `${c > 1 ? `(${c}) ` : ""}等待审批：${d}`,
  approvalUncertain: "审批状态待确认 · 请在终端核实",
  waitingResync: "等待重新同步…",
  working: "执行中…",
  completed: "已完成",
  processOnly: "仅进程发现",
  exited: "会话已结束",
  localAgents: "其他本地 Agent",
  localAgentsDesc: "自动监测可发现 Pi、Codex CLI、Gemini CLI、GitHub Copilot CLI、Kiro CLI 和 Cursor Agent。Pi 扩展可上报会话状态。Herdr 作为宿主，不单独计入会话。",
  idle: "空闲",
  unbound: "未绑定",
  bindHost: "绑定宿主…",
  boundToHost: (app) => `已绑定至 ${app} (L1)`,
  now: "刚刚",
  backupAtomicWrite: "自动备份 + 原子写入",
  zeroConfigSse: "零配置只读 SSE",
  opencodeReadOnlyDesc:
    "Mirai 以只读方式连接 OpenCode 本地服务，无需修改任何配置文件。",
  claudeCodeHooks: "Claude Code Hooks",
  activeEvents: (n) => `已启用 (${n})`,
  notInstalled: "未接入",
  configFile: (p) => `配置文件：${p}`,
  preservedHooks: (n) => `保留既有非 Mirai Hook：${n} 条`,
  loadingPreview: "正在加载配置差异预览…",
  previewFailed: "预览加载失败，已禁用自动安装以防破坏配置。",
  retryPreview: "重新预览",
  alreadySynced: "已接入同步",
  backupAndInstall: "备份并安装",
  uninstall: "安全卸载",
  hooksInstalledOk: "Hook 已安全写入（原文件已备份至 ~/.mirai/backups/）",
  hooksUninstalledOk: "已精准移除 Mirai Hook，所有用户自定义 Hook 已保留。",
  pingMissingError: "未检测到随包 mirai-ping 上报程序，已禁用自动安装。",
  language: "界面语言",
  langAuto: "自动",
  langZh: "中文",
  langEn: "EN",
  shortcutHint: "快捷键：⌃⌘M",
  settingAutoWatch: "自动进程扫描",
  settingAutoWatchDesc: "每 2 秒自动扫描本机 Agent 进程与 Git 分支",
  settingPrivacy: "锁屏隐私脱敏",
  settingPrivacyDesc: "系统通知隐藏项目名与工具细节",
  settingShowActive: "显示「活跃会话」卡片",
  settingShowActiveDesc: "展示实时并发活跃微折线图",
  settingShowAttention: "显示「待审批队列」卡片",
  settingShowAttentionDesc: "展示待审批请求数与快捷跳转按钮",
  adapterHealth: "适配器状态",
};

export function getMessages(locale: Locale): Messages {
  return locale === "zh" ? zh : en;
}
