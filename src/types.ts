export type AgentType =
  | "claude_code"
  | "opencode"
  | "codex_cli"
  | "gemini_cli"
  | "pi"
  | "copilot_cli"
  | "kiro_cli"
  | "cursor_agent"
  | "herdr"
  | "custom";

export type DisplayStatus =
  | "WaitingApproval"
  | "Error"
  | "ApprovalUncertain"
  | "Running"
  | "Completed"
  | "Idle"
  | "Unknown"
  | "Exited";

export type FocusLevel = "NONE" | "L1" | "L2" | "L3" | "L4";

export type OverallHealth = "Live" | "Syncing" | "Partial" | "Offline";

export interface ApprovalRequest {
  request_id: string;
  state: "Pending" | "Resolved" | "Cancelled" | "Uncertain";
  action: string;
  summary?: string | null;
  asked_at: number;
  updated_at: number;
  notified: boolean;
  has_stable_id: boolean;
}

export interface WindowRef {
  level: FocusLevel;
  app_name?: string | null;
  bundle_or_exe?: string | null;
  window_id?: string | null;
  tab_hint?: string | null;
  ambiguous: boolean;
}

export interface SessionFlags {
  loop_suspected: boolean;
  stalled_suspected: boolean;
  needs_resync: boolean;
  hook_connected: boolean;
}

export interface HerdrTerminal {
  address: string;
  state?: "idle" | "working" | "blocked" | "done" | "error" | null;
}

export interface SessionView {
  key: string;
  agent_type: AgentType;
  agent_label: string;
  session_id?: string | null;
  title?: string | null;
  project_name: string;
  cwd?: string | null;
  git_branch?: string | null;
  execution_status: string;
  display_status: DisplayStatus;
  pending_approvals: ApprovalRequest[];
  uncertain_approvals: ApprovalRequest[];
  source: string;
  confidence: "high" | "medium" | "low";
  flags: SessionFlags;
  window_ref: WindowRef;
  last_state_at: number;
  is_placeholder: boolean;
  herdr?: HerdrTerminal | null;
}

export interface AdapterStatus {
  agent_type: AgentType;
  health: "Discovering" | "Connecting" | "Syncing" | "Live" | "Reconnecting" | "Offline";
  version?: string | null;
  server_id?: string | null;
  detail?: string | null;
  updated_at: number;
}

export interface ActivityPoint {
  ts: number;
  running: number;
  waiting: number;
}

export interface EngineSnapshot {
  generated_at: number;
  overall_health: OverallHealth;
  adapters: AdapterStatus[];
  sessions: SessionView[];
  total_sessions: number;
  running_count: number;
  pending_approval_requests: number;
  uncertain_approval_requests: number;
  completed_count: number;
  error_count: number;
  idle_count: number;
  activity_history: ActivityPoint[];
  tui_host_candidates: WindowRef[];
}

export interface UserSettings {
  auto_watch: boolean;
  mute_alerts: boolean;
  privacy_hide_project_in_notifications: boolean;
  show_active_card: boolean;
  show_attention_card: boolean;
  language: "auto" | "zh" | "en";
}

export interface FocusResult {
  ok: boolean;
  level_used: FocusLevel;
  message: string;
}

export interface HookInstallStatus {
  config_path: string;
  exists: boolean;
  installed: boolean;
  installed_events: string[];
  stale_events: string[];
  existing_other_hooks: number;
  mirai_ping_path?: string | null;
  mirai_ping_ready: boolean;
}

export interface HookDiffPreview {
  config_path: string;
  file_hash: string;
  already_installed: boolean;
  mirai_ping_ready: boolean;
  mirai_ping_error?: string | null;
  events_to_add: string[];
  events_to_update: string[];
  preview_snippet: string;
}
