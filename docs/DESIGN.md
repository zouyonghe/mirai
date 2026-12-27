# Mirai — AI Agent 桌面生命体征监控器设计方案（v2.1）

> **品牌定位**：`Your AI agents' vital signs, live on your desktop.`（实时掌握本机所有 AI Agent 的运行状态、审批阻塞与工作窗口）
> **产品名称**：**Mirai**（未来）
> **核心问题**：当开发者同时运行多个 AI Coding Agent 时，Mirai 首版只专注把三件事做到极致可靠：
> 1. **谁正在工作？**（多会话实时状态总览）
> 2. **谁在等我审批？**（高召回、低误报、可清除的阻塞提醒）
> 3. **点一下能否快速回到对应窗口？**（诚实分级的窗口聚焦切换）
>
> **视觉基准**：致敬并延展 `Hevarh1/PulseBar` 的 **macOS Control Center / Liquid Glass Bento** 极简深色玻璃美学。
> **文档状态**：已吸纳 [DESIGN_REVIEW.md](./DESIGN_REVIEW.md) 首轮及第二轮全部 P0/P1 评审意见；本文区分 **“首周 macOS 自用版（v0.1-dogfood）”** 与 **“对外 Beta 发布”** 两套验收口径，各 Agent 实测样本与性能指标随 Day 1–2 验证持续填入。

---

## 一、 视觉设计语言（Mirai Design System）

完整继承 PulseBar 克制、通透、高信息密度的控制中心风格，同时严守**“所见即所采”原则**：界面只展示当前版本真实采集且可验证的数据，不用模拟指标充数。

### 1. 材质与层级（Layered Dark Glass）
- **外层主容器**：宽 `364px`–`380px`，圆角 `24px`，深炭灰半透明磨砂底（macOS 原生 `NSVisualEffectView` / macOS 26 Liquid Glass；Windows 11 `Acrylic/Mica` 降级兜底 `rgba(20, 22, 27, 0.88)`），配极细高光边框 `1px solid rgba(255, 255, 255, 0.11)`。
- **Bento 模块卡片**：圆角 `16px`，背景 `rgba(255, 255, 255, 0.055)`，顶部微弱受光描边 `1px solid rgba(255, 255, 255, 0.085)`，模块间距统一 `10px`。
- **内嵌图表凹槽（Sparkline Well）**：背景 `rgba(0, 0, 0, 0.28)`，圆角 `10px`，用于放置实时活跃折线或进度条。

### 2. 语义色板（Circular Icon Badge + Status Accent）

| 语义状态 / 角色 | Hex 色值 | 适用场景 |
| :--- | :--- | :--- |
| **Pulse Blue（运行蓝）** | `#0A84FF` | `● LIVE` 徽标、`Running` 状态、底部快捷开关激活态图标 |
| **Signal Amber（审批琥珀）** | `#FF9F0A` | `WaitingApproval`（`Pending`）审批阻塞高亮；`Uncertain` 状态加虚线/弱提示 |
| **Vital Green（完成绿）** | `#30D158` | `Completed` 本轮完成、健康状态 |
| **Alert Red（异常红）** | `#FF453A` | `Error` 执行失败、`loop_suspected` 独立异常标记 |
| **Muted Gray（未知/空闲灰）** | `#8E8E93` | `Idle` 空闲、`Unknown` / `等待重新同步` 降级态 |
| **Token Purple / Quota Cyan** | `#BF5AF2` / `#32D7EE` | v0.2+ 用量统计与 v0.3+ 配额模块专用色 |

### 3. 排版与交互规范
- **字体**：macOS 使用 `SF Pro Display / Text`，Windows 使用 `Segoe UI Variable` / `Inter`；所有计数、时长、Token 数字强制启用 `font-variant-numeric: tabular-nums`。
- **Control Center 快捷按钮**：4 列圆角方块（`border-radius: 14px`）；未激活态为 `rgba(255, 255, 255, 0.09)` 圆底 + 浅灰图标，**激活态为 `#FFFFFF` 纯白实心圆底 + `#0A84FF` 亮蓝图标**。

---

## 二、 界面布局与版本演进（模块化 Bento 骨架）

主面板宽度固定 `372px`，**模块严格按当前版本已验证的真实能力装配**，所有卡片支持在设置中显隐，面板高度自适应。

### v0.1（macOS 首周自用 / 外部 Beta 基础骨架）

```text
╭────────────────────────────────────────────────────╮
│ [M] Mirai  (● LIVE)        ●2 Run  ⚠1 Wait  ✓1 Done│  ← 1. 顶部总览胶囊 Header
│     4 Sessions · Local Only                        │
╰────────────────────────────────────────────────────╯

╭─────────────────────────╮ ╭─────────────────────────╮
│ (🔵) Active Sessions    │ │ (🟠) Attention Queue    │  ← 2. v0.1 双核心 Bento 卡
│  3 Live      1 Idle     │ │  1 Pending       12s    │
│  ┌───────────────────┐  │ │  ┌───────────────────┐  │
│  │   ╱╲  ╱───╲       │  │ │  │ claude · mirai    │  │
│  └───────────────────┘  │ │  └───────────────────┘  │
│  ● Run 2      ⚠ Wait 1  │ │  Press ⌃⌘J   (⚡ Focus) │
╰─────────────────────────╯ ╰─────────────────────────╯

╭────────────────────────────────────────────────────╮  ← 3. 实时会话主列表（核心交互区）
│  LIVE SESSIONS  (紧急度置顶)               [All ▾]  │
│  ┌──────────────────────────────────────────────┐  │
│  │ ⚠  Claude Code · mirai (feat/hud)  [Focus L2]│  │  ← Pending：琥珀微光描边
│  │    Approval Pending · Hook · 12s             │  │     若证据不足则标 Uncertain
│  ├──────────────────────────────────────────────┤  │
│  │ ●  OpenCode · api-server (main)    [Focus L2]│  │
│  │    Running tool · Server/Plugin · 1m 20s     │  │
│  ├──────────────────────────────────────────────┤  │
│  │ ✓  Claude Code · docs (main)       [Focus L1]│  │
│  │    Completed 2m ago · Hook                   │  │
│  ├──────────────────────────────────────────────┤  │
│  │ ○  OpenCode · scratch              [Unbound] │  │
│  │    Unknown (Process only · 等待重新同步)       │  │
│  └──────────────────────────────────────────────┘  │
╰────────────────────────────────────────────────────╯

┌──────────┐ ┌──────────┐ ┌──────────┐ ┌──────────┐   ← 4. 4列 Control Center 快捷控制
│  (🔵/⚪) │ │  (⚪)    │ │  (⚪)    │ │  (⚪)    │
│Auto Watch│ │Next Wait │ │Mute Alert│ │Sync Hooks│
└──────────┘ └──────────┘ └──────────┘ └──────────┘

 (⚙ Settings)                          (⏻ Quit)      ← 5. 极简底部栏
```

- **排序规则**：`Error > WaitingApproval(Pending) > WaitingApproval(Uncertain) > Running > Completed > Idle > Unknown`。
- **扩展卡槽**：v0.2 新增可选 `Token & Est. Cost` 卡；v0.3 新增 Windows 悬浮胶囊、`Rate Limit`、`Loop Guard`、`Away Push`；**Worktree 自动清理持续暂缓**。

---

## 三、 技术选型与五层架构

### 1. 技术栈选型
保留 **Tauri v2（Rust + TypeScript/React + Tailwind CSS v4）**：
- **Engine 独立于 UI 生命周期**：Rust 监控引擎常驻后台，Menu Bar、Dashboard、Pill 共用只读状态快照；关闭面板窗口后监控与通知持续运行。
- **延后持久化**：v0.1 纯内存运行态 + 轻量 JSON 设置文件，暂不引入 SQLite。

### 2. 五层数据流架构

```mermaid
flowchart LR
    subgraph Sources["原始信号源 (本机运行中的 Agent)"]
        S1["OS 进程树<br/>(Process Probe)"]
        S2["原生 Hook / Plugin / Server SSE<br/>(Local IPC / HTTP)"]
        S3["本地会话日志<br/>(v0.2+ Read-only Tail)"]
    end

    subgraph Adapters["1. Agent Adapter 层 (隔离版本与格式差异)"]
        A1["Claude Code Adapter"]
        A2["OpenCode Adapter"]
        A3["Codex / Gemini Adapter (v0.2)"]
    end

    subgraph Resolver["2. Session Resolver 层"]
        SR["ProcessInstance / LogicalSession / WindowBinding<br/>三表分离映射 · 严格防误合并"]
    end

    subgraph Engine["3. State Engine 层 (独立于 UI)"]
        SE["状态机 + 独立审批状态机<br/>分时钟乱序防护 · 退出GC"]
    end

    subgraph Outputs["4. 订阅与输出层"]
        U1["macOS Menu Bar & Dashboard"]
        U2["Windows Pill & Tray (v0.3)"]
        U3["原生通知 & Focus 调度器"]
    end

    S1 --> Adapters
    S2 --> Adapters
    S3 --> Adapters
    Adapters --"NormalizedEvent"--> SR
    SR --"ResolvedEvent"--> SE
    SE --"EngineSnapshot"--> U1
    SE --"EngineSnapshot"--> U2
    SE --"NotificationEvent"--> U3
```

---

## 四、 数据采集能力矩阵与专项验证重点

### 1. Agent 能力矩阵（Day 1–2 本机实测填入）

在实测样本未验证前，不作任何“100% 精准”承诺；未验证或缺失信号一律诚实降级为 `Unknown` / `Uncertain`。

| 能力维度 | Claude Code（v0.1 · `2.1.330`） | OpenCode（v0.1 · `v2.6.7` 已首轮实测） | Codex CLI（v0.2） | Gemini CLI（v0.2） | 缺失时的降级行为 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **进程发现** | Day 1 实测（`~/.local/bin/claude`） | **已实测**：后台常驻 `opencode.exe serve --service`（1 进程承载多会话）+ 多个 TUI 进程 `opencode`（需过滤 `opencode-pty` 与 MCP 子进程） | v0.2 实测 | v0.2 实测 | 允许用户自定义规则 |
| **Session ID** | Day 1 实测（Hook `session_id`） | **已实测**：`~/.local/state/opencode/service.json` 自动发现本地服务 URL，`GET /api/session/active` 与 SSE 事件均带稳定 `sessionID` | v0.2 实测 | v0.2 实测 | 进程占位（仅无逻辑会话时展示） |
| **运行 / 空闲** | Day 1 实测（Hook `PreToolUse`/`Stop`） | **已实测（零改配置只读）**：`GET /api/event` SSE 推送 `session.status`（`running`/`idle`/`retry`），带稳定 `Event.ID` 与 `created` | v0.2 实测 | v0.2 实测 | 显示 **`Unknown`** |
| **审批开始与结束** | Day 1 实测（重点覆盖拒绝/取消 → `Uncertain`） | **已实测（支持 R3 快照恢复）**：`GET /api/permission/request` 拉取待处理快照；SSE `permission.asked`（`id`）与 `permission.replied`（`requestID` + `reply`）精确配对 | v0.2 实测 | v0.2 实测 | 标明 `未开启审批监控` 或 `Uncertain` |
| **Token 用量** | v0.2（本地日志） | v0.2（已确认存在 `GET /api/experimental/session/{sessionID}/context/usage`） | v0.2 实测 | v0.2 实测 | 隐藏并标明 `N/A` |
| **订阅剩余额度** | v0.3 待验证 | v0.3 待验证 | v0.3 待验证 | v0.3 待验证 | 与费用估算严格分离 |
| **窗口关联** | Day 1 实测（Terminal / iTerm2 L1/L2） | **已实测**：TUI 进程可沿父进程树定位宿主（如实测命中 `Warp.app` 3 个并发标签页，多标签同应用按 L1 激活，不误猜） | v0.2 实测 | v0.2 实测 | 降级为 L1 或 `Unbound` |

### 2. 两大 Agent 的 P0 实测重点
- **P0-1 · Claude Code 审批结束边界**：
  - 已知文档显示 `PermissionRequest` 不含 `tool_use_id`，且 `PermissionDenied` 仅针对自动模式分类器拒绝而非用户手动拒绝弹窗。
  - Day 1–2 必须逐一实测并留存脱敏事件序列：**单次允许、永久允许、用户手动拒绝、Esc 取消、关闭终端、等待时重启 Mirai、连续两次审批请求**。
  - 无法确证结束时，审批状态切为 **`Uncertain`**（界面提示“状态待确认”，绝不重复弹窗，也不仅凭超时伪造完成）。
- **P0-2 · OpenCode 快照补齐与重连**：
  - 核对本机 `opencode v2.6.7` 的实际事件流（`permission.asked` / `permission.replied` / `sessionID` / `requestID`）及待处理审批快照查询能力。
  - 优先验证 **Server 事件订阅 + 启动/重连/冲突时快照查询**，覆盖：Mirai 启动前已有审批、离线期间已回复、重连重复投递；若目标版本不支持查询，则评估 Plugin + 进程探测并明确标注不可恢复的边界。

### 3. 数据口径严格隔离
Token 用量（自报/日志）、估算费用（`Est. Cost`，按本地单价表计算）、实际账单与订阅剩余额度严格分开展示，互不替代。

---

## 五、 实体分离模型、独立审批状态与分时钟乱序防护

### 1. 三类实体在内存映射中分离维护（解决共享进程误合并 · P0-3）

彻底分离 **进程实例**、**逻辑会话** 与 **窗口绑定**，支持“1 个 Server 进程承载 3 个独立 Session”、“1 个窗口包含多个终端”以及“恢复历史会话后 PID 变化”：

```ts
// 1. 进程实例：严格按 (pid, started_at) 识别，彻底防范 PID 复用
interface ProcessInstance {
  process_key: string;          // "${pid}:${started_at}"
  agent_type: AgentType;
  pid: number;
  started_at: number;
  cwd?: string;
  git_branch?: string;
  alive: boolean;
  last_seen_at: number;         // 仅由进程心跳推进，绝不污染业务状态时间
  window_ref?: WindowRef;
  attached_session_keys: string[]; // 该进程关联的 0..N 个逻辑会话
}

// 2. 独立审批状态机（解决 P0-1）
type ApprovalState = 'None' | 'Pending' | 'Resolved' | 'Cancelled' | 'Uncertain';

interface ApprovalInfo {
  request_id?: string;          // OpenCode 等提供稳定 requestID 时用于精确配对
  state: ApprovalState;
  tool_name?: string;           // 仅保留低敏工具名，不落盘敏感参数
  asked_at: number;
  updated_at: number;
  notified: boolean;            // 防止同一审批重复弹通知
}

// 3. 逻辑会话：严格按 (agent_type, session_id) 识别
interface LogicalSession {
  session_key: string;          // "${agent_type}:${session_id}"
  agent_type: AgentType;
  session_id: string;
  process_key?: string;         // 指向当前承载它的 ProcessInstance（重启/恢复可重绑）
  cwd?: string;
  git_branch?: string;
  status: SessionStatus;        // Unknown | Idle | Running | WaitingApproval | Completed | Error | Exited
  approval: ApprovalInfo;
  flags: {
    loop_suspected: boolean;    // 独立标记，不覆盖原始 status
    stalled_suspected: boolean;
    needs_resync: boolean;      // Mirai 重启后状态待重新同步
    hook_connected: boolean;
  };
  source: 'hook' | 'plugin' | 'server_sse' | 'log' | 'process';
  confidence: 'high' | 'medium' | 'low';
  // 4. 分离三类时钟与去重键（解决 P0-4）
  last_state_at: number;        // 仅由业务状态事件推进，心跳绝不修改
  received_at: number;          // 本地引擎接收单调时间
  source_seq: Record<string, number>; // 按来源维护递增序号
  seen_event_ids: string[];     // 有限环形集合，用于稳定 event_id 去重
  window_ref: WindowRef;
}
```

- **展示层合并规则**：若某个 `ProcessInstance` 已经挂载了 ≥1 个 `LogicalSession`（如 1 个 OpenCode Server PID 下跑了 3 个 Session），列表**只展示这 3 条逻辑会话，不再额外渲染该进程的占位条目**；仅当某进程下 `attached_session_keys` 为空时，才渲染 1 条 `Unknown (Process only)` 占位项。
- **合并门槛**：只有当 Hook/Plugin 事件明确携带了对应的 `pid`（或 `ppid` 进程树直接命中且该进程尚未绑定冲突会话）时，才将进程占位升级并绑定；证据不足时不强行合并。

### 2. 分时钟乱序防护与状态流转规则（解决 P0-4）
1. **心跳与业务状态解耦**：进程扫描只更新 `ProcessInstance.last_seen_at`；绝不修改 `LogicalSession.last_state_at`。因此 10:00:02 的进程心跳绝不会导致 10:00:01 产生、10:00:03 到达的审批事件被丢弃。
2. **同源与跨源冲突处理**：
   - 有稳定 `event_id` 时先去重；同来源携带单调 `source_seq` 时拒绝旧序号。
   - 有 `request_id` 的审批事件严格按 `request_id` 配对：已 `Resolved/Cancelled` 的请求 ID 进入已终结集合，迟到的重复 `asked` 事件绝不重开审批。
   - 已确认 `Exited` 的进程实例（`pid + started_at` 终结）拒绝任何迟到旧事件使其“复活”。
3. **重启恢复分层（R1–R4）**：
   - **R1（必过）**：Mirai 重启后 3 秒内恢复所有存活 `ProcessInstance`。
   - **R2（有可靠身份时）**：若 Agent 暴露活跃会话列表或新事件到达，自动恢复 `LogicalSession`。
   - **R3（可查询时）**：如 OpenCode Server 支持查询待处理审批，启动即拉取快照恢复 `Pending` 审批。
   - **R4（后移）**：历史已结束会话记录留待后续持久化版本；无法确定当前状态的会话明确标记 `needs_resync`（显示“等待重新同步”），绝不拿旧缓存冒充当前状态。

---

## 六、 平台展示、Focus 分级与安全隐私边界

### 1. 双平台展示节奏（统一版本口径）

| 平台 | v0.1（macOS 首周自用 / 外部 Beta） | v0.2（macOS 增强） | v0.3（双平台扩展） |
| :--- | :--- | :--- | :--- |
| **macOS** | **顶部菜单栏动态状态（首选）** + `⌃⌘M` 呼出 Bento Dashboard + 原生通知 | 多屏与视觉细节打磨、L3 标签页定位 | 可选顶部悬浮胶囊 |
| **Windows** | 不阻塞 macOS 首周开发 | 不阻塞 macOS 迭代 | 先行验证后上线 **吸边悬浮胶囊（默认）+ 系统托盘 + 原生交互 Toast**；**任务栏贴片**作为独立原型验证的 P1 实验项（需通过拥挤图标、自动隐藏、混合 DPI、多屏、Explorer 重启、不抢焦点验证） |

### 2. Focus 窗口切回的 4 级精度与宿主支持表

| 等级 | 可验证行为 | 计划版本 | 目标宿主（按验证声明） |
| :---: | :--- | :---: | :--- |
| **L1** | 激活对应的宿主应用 | **v0.1** | macOS Terminal、iTerm2、Ghostty、Warp、VS Code、Cursor |
| **L2** | 有可靠关联时激活对应具体窗口 | **v0.1（仅已验证宿主）** | 优先验证 **macOS Terminal、iTerm2**；其他宿主未验证可靠前仅开放 L1 |
| **L3** | 精准选中对应终端标签页 | **v0.2** | 按终端逐一专项适配 |
| **L4** | 精确定位 IDE 内部集成终端/会话 | **后续专项** | 专项插件适配 |

> **防误跳红线**：覆盖辅助功能权限被拒、多窗口、最小化、跨桌面（Spaces）、全屏及窗口已关闭场景；多窗口存在歧义时**绝不猜测跳转**，明确提示用户或降级至 L1。

### 3. Hook / Plugin 安全保护与本地隐私红线
1. **并发冲突防护与原子回滚**：
   - 安装前生成 Diff 预览；点击确认写入前**重新校验文件哈希/mtime**，若期间被外部修改则中止写入并重新生成 Diff。
   - 自动备份至 `~/.mirai/backups/`（权限 `0700` / 文件 `0600`，按最近 N 份滚动清理）；保留原文件权限与 JSON/TOML 格式，区分用户级与项目级配置。
   - 幂等安装、失败自动回滚；卸载时精准移除 Mirai 标记项，**保留用户安装后自行新增/修改的任意配置**。
   - 覆盖应用移动（路径变化）、升级与卸载删除后的残留处理（若自动写入未通过安全测试，v0.1 禁用自动写入入口，降级为可撤销的手动配置指引）。
2. **故障隔离（Fail-Open）与鉴权**：
   - Mirai 未启动/崩溃时，`mirai-ping` 严格限时超时（记录实测额外等待上限）并静默 `exit 0`，绝不阻塞或中断 Agent。
   - 本地监听端仅绑定本机回环/用户级 Socket，校验 `0600` 权限文件中的随机启动 Token，防止本机其他进程伪造事件。
3. **本地隐私**：
   - 默认 **0 外部网络传输**；不落盘完整 Prompt、源码正文或敏感命令参数。
   - v0.3 离席推送由用户主动开启，默认脱敏（仅推送项目名 + Agent + 状态）。

---

## 七、 迭代路线：首周自用（7 天）与对外 Beta 分开验收

### 1. 版本范围与口径区分

| 阶段 / 版本 | 目标定位 | 交付范围与验收口径 |
| :--- | :--- | :--- |
| **v0.1-dogfood（首周 7 天）** | **macOS 本机每日自用可用** | 至少 1 种 Agent（优先 Claude Code / OpenCode 中最先验证可靠者，两种均可靠则全开，否则另一种标实验支持）跑通审批提醒、并发区分与 L1（及可靠 L2）切回 + 菜单栏与极简 PulseBar 面板。**只声明已通过的自用能力**。 |
| **v0.1 Beta（macOS 对外版）** | 外部用户可独立安装试用（约 3.5–5 周累计） | 双 Agent 完整验收、全量安全 Hook 安装/卸载、签名公证（Notarization）、24 小时稳定性与第八章全量指标通过。 |
| **v0.2（macOS 能力扩展）** | 扩展高频 Agent 与用量可视化 | Codex CLI + Gemini CLI 适配、本地日志 Token 与估算费用（`Est.`）、主流终端 L3 标签页定位、视觉细节打磨（各模块分开交付，互不阻塞）。 |
| **v0.3（双平台与进阶风控）** | 覆盖 Windows 开发者与高级提醒（约 5–7 周起） | Windows 吸边悬浮胶囊 + 托盘 + Toast + `HWND` Focus、Rate Limit 配额、Loop Guard 独立预警、Away Push 脱敏推送、Windows 任务栏贴片（P1 实验项）。 |

### 2. 首周（7 天）快速原型与验证排期

| 天数 | 首周核心交付 | 决策与验证重点 |
| :--- | :--- | :--- |
| **Day 1–2** | **双 Agent 真实样本采集 + 打通首条事件链路** | 分别实测本机 `claude 2.1.330`、`opencode v2.6.7` 的审批请求/允许/拒绝/取消/重连事件，填写能力矩阵并留存脱敏样本；搭好 Tauri v2 最小工程与 `mirai-ping` 本地鉴权接收端。 |
| **Day 3** | **三表分离 Resolver + 状态机 + 脱敏回放测试** | 实现 `ProcessInstance` / `LogicalSession` / `ApprovalInfo` 分离、分时钟乱序防护；跑通同仓库并发、共享进程、PID 复用、重复与迟到事件、强杀和重启回放测试。 |
| **Day 4–5** | **PulseBar 质感 UI + 菜单栏 + 通知 + L1 Focus** | 落地深色玻璃 Bento 面板、动态菜单栏、`⌃⌘M` 呼出、系统审批/完成通知、L1 切回（L2 仅对已验证宿主开放）；**Day 5 起直接挂机开始长时自用测试**。 |
| **Day 6** | **Hook 安全安装/卸载与故障隔离验证** | 实现并验证 Diff 预览、写入前冲突校验、自动备份、幂等安装、精准卸载、回滚与 Fail-Open；若自动写入仍有瑕疵，首周自用版先关闭自动写入口，保留一键复制/撤销的手动接入方式。 |
| **Day 7** | **本地打包 + 实测报告与决策点** | 打出本地 `.app`，记录实测延迟、漏报/误报、支持范围与未通过项。**决策点**：两种 Agent 均可靠则并进；仅一种可靠则先深打磨一种；若均无法可靠识别审批，立即暂停 UI 扩展，重新评估采集方案。 |

---

## 八、 验收标准（速度 + 准确性 + 稳定性）

以下为 **对外 Beta 发布** 必须通过的量化门槛（首周自用版用于记录基线数据与暴露问题）。所有测试报告须注明机型、系统版本、Agent 版本、分子/分母样本量与失败样本：

### 1. 速度与准确性指标

| 验收项 | 初始目标 | 测量口径 |
| :--- | :--- | :--- |
| **会话发现延迟** | **≤ 3 秒** | Agent 启动到面板可见 |
| **审批提醒延迟** | **P95 ≤ 1 秒** | 分开测量 `事件→引擎` 与 `引擎→系统通知` 两段延迟 |
| **明确结束信号到清除提醒** | **P95 ≤ 2 秒**，测试结束无残留 | 审批回复/取消/进程退出后清除 `Pending` 提醒 |
| **审批召回率** | **≥ 98%** | 成功提醒的真实审批请求 / 全部真实审批请求 |
| **审批提醒准确率** | **≥ 99%** | 匹配真实请求的提醒 / 全部提醒 |
| **重复通知率** | **≤ 1%** | 多余重复通知 / 全部通知 |
| **Focus 错误窗口跳转** | **0 次** | 测试集中不猜测误跳；歧义时提示用户 |

### 2. 并发、安全与长时稳定性指标

| 验收项 | 初始目标 | 验证方式 |
| :--- | :--- | :--- |
| **并发与去重** | 至少 **10 个并发会话**（含同仓库多开、共享进程、PID 复用）无重复/误合并 | 真实并发 + 脱敏回放测试 |
| **Hook 生命周期安全** | 重复安装无重复；冲突中止并重算 Diff；卸载保留原配置与后续用户修改 | 配置自动化单测 + 真实文件回归 |
| **故障隔离与重启恢复** | 强杀 Mirai 对 Agent **零影响**；重启满足 R1（必过）及对应 R2/R3 | 断联与强杀回归，记录 `mirai-ping` 故障额外等待上限 |
| **资源占用与稳定性** | 空闲平均 **CPU < 1%**；自用通过 **8 小时**、对外发布前通过 **24 小时** 睡眠唤醒连续运行无内存/句柄泄漏 | 分别记录后台、面板隐藏、展开及 10 并发下总内存（含 WebView 子进程） |
| **本地隐私合规** | 默认 **0 外部网络传输**；不落盘完整 Prompt 与敏感命令参数 | 本地抓包 + 磁盘审计 |

> **待实测目标（非承诺）**：常驻总内存（含 WebView）、安装包体积、`mirai-ping` 冷/热启动及故障耗时均留待按平台实测后填入测试报告。
