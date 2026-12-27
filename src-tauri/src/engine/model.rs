use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentType {
    ClaudeCode,
    OpenCode,
    CodexCli,
    GeminiCli,
    Pi,
    CopilotCli,
    KiroCli,
    CursorAgent,
    Herdr,
    Custom,
}

impl AgentType {
    pub fn as_str(&self) -> &'static str {
        match self {
            AgentType::ClaudeCode => "claude_code",
            AgentType::OpenCode => "opencode",
            AgentType::CodexCli => "codex_cli",
            AgentType::GeminiCli => "gemini_cli",
            AgentType::Pi => "pi",
            AgentType::CopilotCli => "copilot_cli",
            AgentType::KiroCli => "kiro_cli",
            AgentType::CursorAgent => "cursor_agent",
            AgentType::Herdr => "herdr",
            AgentType::Custom => "custom",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            AgentType::ClaudeCode => "Claude Code",
            AgentType::OpenCode => "OpenCode",
            AgentType::CodexCli => "Codex CLI",
            AgentType::GeminiCli => "Gemini CLI",
            AgentType::Pi => "Pi",
            AgentType::CopilotCli => "GitHub Copilot CLI",
            AgentType::KiroCli => "Kiro CLI",
            AgentType::CursorAgent => "Cursor Agent",
            AgentType::Herdr => "Herdr",
            AgentType::Custom => "Agent",
        }
    }
}

/// P1-1: Process role classification to eliminate duplicate placeholder rows
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProcessRole {
    StandaloneAgent,
    ServerDaemon,
    TuiClient,
    Helper,
    McpChild,
    HostApp,
}

/// Separate execution status from approvals (P1-3)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum ExecutionStatus {
    Unknown,
    Idle,
    Running,
    Completed,
    Error,
    Exited,
}

/// Unified derived display status shared by Menu Bar, Dashboard, and Notifications
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum DisplayStatus {
    WaitingApproval,
    Error,
    ApprovalUncertain,
    Running,
    Completed,
    Idle,
    Unknown,
    Exited,
}

impl DisplayStatus {
    /// Strict urgency priority: Pending Approval > Error > Uncertain Approval > Running > Completed > Idle > Unknown > Exited
    pub fn sort_rank(&self) -> u8 {
        match self {
            DisplayStatus::WaitingApproval => 0,
            DisplayStatus::Error => 1,
            DisplayStatus::ApprovalUncertain => 2,
            DisplayStatus::Running => 3,
            DisplayStatus::Completed => 4,
            DisplayStatus::Idle => 5,
            DisplayStatus::Unknown => 6,
            DisplayStatus::Exited => 7,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum ApprovalState {
    Pending,
    Resolved,
    Cancelled,
    Uncertain,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApprovalRequest {
    pub request_id: String,
    pub state: ApprovalState,
    pub action: String,
    pub summary: Option<String>,
    pub asked_at: u64,
    pub updated_at: u64,
    pub notified: bool,
    pub has_stable_id: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignalSource {
    Hook,
    Plugin,
    ServerSse,
    ServerSnapshot,
    Log,
    Process,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    High,
    Medium,
    Low,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum FocusLevel {
    None,
    L1,
    L2,
    L3,
    L4,
}

impl Default for FocusLevel {
    fn default() -> Self {
        FocusLevel::None
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct WindowRef {
    pub level: FocusLevel,
    pub app_name: Option<String>,
    pub bundle_or_exe: Option<String>,
    pub window_id: Option<String>,
    pub tab_hint: Option<String>,
    pub ambiguous: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowBinding {
    pub session_key: String,
    pub process_key: Option<String>,
    pub window_ref: WindowRef,
    pub evidence_source: String,
    pub confidence: Confidence,
    pub verified_at: u64,
    pub manual: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessInstance {
    pub process_key: String,
    pub agent_type: AgentType,
    pub role: ProcessRole,
    pub pid: u32,
    pub started_at: u64,
    pub cwd: Option<String>,
    pub git_branch: Option<String>,
    pub alive: bool,
    pub exited_at: Option<u64>,
    pub last_seen_at: u64,
    pub window_ref: WindowRef,
    pub attached_session_keys: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct SessionFlags {
    pub loop_suspected: bool,
    pub stalled_suspected: bool,
    pub needs_resync: bool,
    pub hook_connected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogicalSession {
    pub session_key: String,
    pub agent_type: AgentType,
    pub session_id: String,
    pub title: Option<String>,
    pub process_key: Option<String>,
    pub server_id: Option<String>,
    pub cwd: Option<String>,
    pub git_branch: Option<String>,
    pub execution_status: ExecutionStatus,
    pub approvals: BTreeMap<String, ApprovalRequest>,
    #[serde(skip)]
    pub resolved_approvals: VecDeque<String>,
    pub flags: SessionFlags,
    pub source: SignalSource,
    pub confidence: Confidence,
    pub last_state_at: u64,
    pub received_at: u64,
    /// P0-1: Tracks (conn_gen, source_seq) per source key so reconnect resets never drop new events
    #[serde(skip)]
    pub source_cursors: HashMap<String, (u64, u64)>,
    #[serde(skip)]
    pub seen_event_ids: VecDeque<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum AdapterHealth {
    Discovering,
    Connecting,
    Syncing,
    Live,
    Reconnecting,
    Offline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum OverallHealth {
    Live,
    Syncing,
    Partial,
    Offline,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AdapterStatus {
    pub agent_type: AgentType,
    pub health: AdapterHealth,
    pub version: Option<String>,
    pub server_id: Option<String>,
    pub detail: Option<String>,
    pub updated_at: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HerdrState {
    Idle,
    Working,
    Blocked,
    Done,
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HerdrTerminal {
    pub address: String,
    pub state: Option<HerdrState>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionView {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub herdr: Option<HerdrTerminal>,
    pub key: String,
    pub agent_type: AgentType,
    pub agent_label: String,
    pub session_id: Option<String>,
    pub title: Option<String>,
    pub project_name: String,
    pub cwd: Option<String>,
    pub git_branch: Option<String>,
    pub execution_status: ExecutionStatus,
    pub display_status: DisplayStatus,
    pub pending_approvals: Vec<ApprovalRequest>,
    pub uncertain_approvals: Vec<ApprovalRequest>,
    pub source: SignalSource,
    pub confidence: Confidence,
    pub flags: SessionFlags,
    pub window_ref: WindowRef,
    pub last_state_at: u64,
    pub is_placeholder: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActivityPoint {
    pub ts: u64,
    pub running: usize,
    pub waiting: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineSnapshot {
    pub generated_at: u64,
    pub overall_health: OverallHealth,
    pub adapters: Vec<AdapterStatus>,
    pub sessions: Vec<SessionView>,
    pub total_sessions: usize,
    pub running_count: usize,
    pub pending_approval_requests: usize,
    pub uncertain_approval_requests: usize,
    pub completed_count: usize,
    pub error_count: usize,
    pub idle_count: usize,
    pub activity_history: Vec<ActivityPoint>,
    pub tui_host_candidates: Vec<WindowRef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotificationTrigger {
    pub session_key: String,
    pub request_id: Option<String>,
    pub kind: NotificationKind,
    pub agent_label: String,
    pub project_name: String,
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationKind {
    ApprovalPending,
    Completed,
    Error,
}

#[derive(Debug, Clone)]
pub struct SnapshotSessionItem {
    pub session_id: String,
    pub title: Option<String>,
    pub cwd: Option<String>,
    pub git_branch: Option<String>,
    pub execution_status: ExecutionStatus,
    pub updated_at: u64,
}

#[derive(Debug, Clone)]
pub struct SnapshotApprovalItem {
    pub session_id: String,
    pub request_id: String,
    pub action: String,
    pub summary: Option<String>,
    pub asked_at: u64,
}

#[derive(Debug, Clone)]
pub enum NormalizedEvent {
    HerdrSnapshot(Vec<(u32, u64, HerdrTerminal)>),
    ProcessHeartbeat {
        agent_type: AgentType,
        role: ProcessRole,
        pid: u32,
        started_at: u64,
        cwd: Option<String>,
        git_branch: Option<String>,
        window_ref: WindowRef,
        seen_at: u64,
    },
    ProcessExited {
        pid: u32,
        started_at: u64,
        exited_at: u64,
    },
    SessionStateChanged {
        agent_type: AgentType,
        session_id: String,
        status: ExecutionStatus,
        source: SignalSource,
        confidence: Confidence,
        event_id: Option<String>,
        conn_gen: Option<u64>,
        source_seq: Option<u64>,
        event_at: u64,
        received_at: u64,
        title: Option<String>,
        /// Optional tool name for P1-3 (prevents unrelated tool from wiping unmatched ID-less approval)
        tool_name: Option<String>,
        cwd: Option<String>,
        git_branch: Option<String>,
        pid: Option<u32>,
        started_at: Option<u64>,
        server_id: Option<String>,
        window_ref: Option<WindowRef>,
        hook_connected: bool,
    },
    SessionMetadataUpdated {
        agent_type: AgentType,
        session_id: String,
        title: Option<String>,
        cwd: Option<String>,
        git_branch: Option<String>,
        conn_gen: Option<u64>,
        server_id: Option<String>,
    },
    ApprovalAsked {
        agent_type: AgentType,
        session_id: String,
        request_id: Option<String>,
        action: String,
        summary: Option<String>,
        /// P1-3: true for supplemental reminders (e.g. Claude Notification permission_prompt)
        is_supplemental: bool,
        source: SignalSource,
        event_id: Option<String>,
        conn_gen: Option<u64>,
        source_seq: Option<u64>,
        event_at: u64,
        received_at: u64,
        cwd: Option<String>,
        git_branch: Option<String>,
        pid: Option<u32>,
        started_at: Option<u64>,
        server_id: Option<String>,
    },
    ApprovalResolved {
        agent_type: AgentType,
        session_id: String,
        request_id: Option<String>,
        cancelled: bool,
        uncertain: bool,
        source: SignalSource,
        event_id: Option<String>,
        conn_gen: Option<u64>,
        source_seq: Option<u64>,
        event_at: u64,
        received_at: u64,
        server_id: Option<String>,
    },
    AdapterHealthChanged {
        agent_type: AgentType,
        health: AdapterHealth,
        version: Option<String>,
        server_id: Option<String>,
        detail: Option<String>,
        updated_at: u64,
    },
    /// P0-2 & P1-1: Authoritative snapshot atomically merged with buffered live events before notifying!
    AuthoritativeSnapshot {
        agent_type: AgentType,
        server_id: String,
        conn_gen: u64,
        synced_at: u64,
        approvals_authoritative: bool,
        sessions: Vec<SnapshotSessionItem>,
        approvals: Vec<SnapshotApprovalItem>,
        buffered_events: Vec<NormalizedEvent>,
    },
}
