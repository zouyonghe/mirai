# Mirai 0.1.0 实现评审

## macOS 首次 Hook 冷启动预热（2026-12-27）

Mirai 启动时会在后台启动并回收一次随包 `mirai-ping --warmup`。Warmup 只加载 helper 后立即退出，不读 stdin、不扫描进程、不连接接收端、不发送事件；后台预热不阻塞 Agent。

使用实际 Debug App helper、临时 HOME 和 port 1，20 次未预热热盘样本 P95 8.57 ms、最大 741.67 ms；同一 helper 先运行 Warmup 后，审批 Hook P95 4.48 ms、最大 4.95 ms。带 Warmup 的 packaged-helper 全链路回环（含启动 shell、Hook 接收和状态引擎）41/41 个事件通过，首个事件由原先实测 776.5 ms 降至 26.6 ms，后续 P95 9.7 ms、最大 10.3 ms。专用 ignored 延迟检查中 Warmup 后 P95 4.17 ms、最大 4.23 ms。测试无法清空 macOS 文件缓存，不能保证真正冷磁盘的绝对上限；真实 Agent 冷启动与长时行为仍需手工验收。

Mirai 进程启动时会后台 Warmup，无需改动当前已安装的 8 个 Claude Hook。

## macOS Hook 延迟与会话绑定（基于 9ed170c）

在 MacBookPro18,1 / macOS 27.2.1 上，原上报程序每次启动 `/bin/ps` 读取约 980 行进程信息，单测该命令 30 次耗时中位数 31.4 ms。现在用 `proc_pidinfo` 按父 PID 最多追溯 12 层，读取失败则保留已确认部分。接收端按 PID 查询共享进程快照，不再逐次复制全部进程的命令行。首个 Hook 早于首次扫描时，引擎按 Agent、PID 与启动时间补齐关联，避免重复占位和退出后审批残留。

- **上报程序 → 简化回环接收端**：优化前后均对 Debug App 随包程序使用同一测试方法，各场景各 20 次，计时从创建进程到退出。优化前后正常上报 P95 为 **41.5 → 5.3 ms**，两轮均 20/20 次收到鉴权正确的事件，且父进程与祖父进程匹配。最终包的五种场景共 100/100 次静默退出；拒绝连接 P95 6.1 ms。服务端不响应及输入管道不关闭时 P95 分别为 128.3、124.9 ms；打包后首次启动（无 runtime.json）846.9 ms。**故障与冷启动耗时仍有超过 100 ms 的样本**。
- **模拟 Claude → shell → 随包上报程序 → Mirai Hook 服务 → 状态引擎**：[独立集成测试](../src-tauri/tests/hook_roundtrip.rs) 使用临时 HOME，先发送 Hook、再扫描进程。20 轮审批请求和工具完成加 SessionEnd 共 41/41 个事件均匹配模拟进程，始终只有一个会话。计时从启动 shell 到子进程退出且接收端事件出队，不含引擎处理和系统通知。首个事件 24.1 ms，其后 40 个 P95 为 10.7 ms，最大 11.7 ms。**不代表真实 Claude Code 审批或窗口 Focus 已验收**。
- **合并前复审**：如果 Claude 在首个 Hook 后、首次进程扫描前退出，旧逻辑既不报告退出，也不清理无心跳的审批。进程探测器现在记录 Hook 命中的进程实例，引擎按 PID 与启动时间清理会话。新增短生命周期进程和事件回放两项回归测试。
- **验证**：Rust 默认测试 52 项通过，下列单独执行的集成测试通过；rustfmt、前端构建及 Debug App 打包（48.00 MiB）通过，Clippy 仍有既有警告。

在仓库根目录复测：

~~~sh
pnpm tauri build --debug --bundles app
MIRAI_PING_BIN="$PWD/src-tauri/target/debug/bundle/macos/Mirai.app/Contents/MacOS/mirai-ping" \
  cargo test --locked --manifest-path src-tauri/Cargo.toml --test hook_roundtrip -- --ignored --nocapture
~~~

## Hook 配置保全与 OpenCode 重连复审（基于 222ff89）

**两轮审查后的结果**：Rust workspace 默认测试 65 项通过、0 失败（主库 57、上报程序 6、fail-open 集成测试 2；packaged Claude roundtrip、Pi roundtrip 和专用延迟测试默认忽略）。三项均已分别运行：Claude packaged roundtrip 41/41、Pi CLI 1.12 offline roundtrip 通过、macOS Warmup 延迟样本通过。全 workspace rustfmt、前端生产构建、稳定性采样器 10 项单测和 Tauri Debug App 打包通过（48.37 MiB）。

### OpenCode 重启恢复

[本机回环测试](../src-tauri/src/probes/opencode/restart_tests.rs) 通过 HTTP 和 SSE 将 3 个同目录会话的 20 个请求各发送两次，共产生 20 次通知。断线时保留 20 项并标记待同步；切换服务 ID 和端口后，完整快照只剩 1 项，修复前面板仍显示 14 项，修复后显示 1 项且不重复通知。最后一项被拒绝后清零。

当前单 OpenCode 适配器跨服务重启递增连接代次，状态引擎据此拒收旧服务迟到的快照和元数据。完整快照也核对已不在最近列表的服务会话。复审另发现，最后编辑时间早于断线并不意味着任务仍在运行；现在用最新活跃列表纠正运行状态。

### Claude Code Hook

- 迁移和卸载只移除本次清空的默认分组，保留既有空分组、额外字段及同组用户命令。含 shell 展开符的路径不自动安装或认领。即使随包上报程序丢失，也能卸载精确匹配的旧配置；已在不含上报程序的临时目录验证。
- `mirai-ping` 对读取输入、进程查询和网络请求在当时共用 80 ms 等待预算。无效 JSON、非对象和超过 256 KiB 的输入不再转为空事件；脱敏字段不接收嵌套对象。macOS 当前上报预算为 40 ms，其他平台仍为 80 ms；超时或输入错误时放弃本次上报，不阻塞 Agent 等待。

MacBookPro18,1 / macOS 27.2.1，Debug App 内的上报程序，临时 HOME、本机回环测试端。每种场景 20 次，计时从创建进程到退出，P95 取排序后第 19 个值。100/100 次静默退出且返回 0，正常接收时 20/20 次鉴权正确且未转发测试 prompt。

| 场景 | P95（ms） | 最大值（ms） |
|---|---:|---:|
| 无 runtime.json（含打包后首次启动） | 11.5 | 785.7 |
| 正常接收 | 34.6 | 35.1 |
| 端口拒绝连接 | 33.3 | 36.3 |
| 连接建立但服务端不响应 | 92.3 | 92.4 |
| 输入管道保持打开 | 138.3 | 138.3 |

当时的 80 ms 等待预算不含进程启动和调度开销。以下历史测量中，正常上报未达到建议的 P95 20 ms，首次启动和输入阻塞有超过 100 ms 的样本；当前 macOS 40 ms 预算与 Warmup 结果见文首记录。

---

# 第二轮评审（历史记录）

## 第二轮结论（更新）：P0-1 至 P0-4 与 P1-1 至 P1-5 的代码修复/自动化回归已完成，仍有 2 项 P0 真机验收阻塞

**总体判断**：第二轮 P0-1 至 P0-4 与 P1-1 至 P1-5 均已有代码与自动化回归。核心 Rust / 前端构建门禁已通过；Hook 真实接收端的合成生命周期也完成 HTTP 验证。Claude Code 真实工具审批闭环、OpenCode 多会话审批和长时恢复仍未验收。

仍有 **2 项 P0 级真机验收阻塞**，暂无待修复的 P1 代码问题：
- **OpenCode dogfood**：本机真实 SSE / 快照链路可用；待验收 20 次审批、多会话 Focus、睡眠唤醒/服务重启与 8 小时稳定性；
- **Claude Code dogfood**：目前已安装 8 个 Mirai Hook 并保留既有用户 Hook；本轮无需更新 Hook 配置。已验证本机接收端响应合成 `SessionStart` / `SessionEnd`，真实 Claude Code 工具审批、拒绝、失败和宿主 Focus 仍待验收。

本轮也补上了旧的、精确 Mirai Hook 命令路径含 `$` 等 shell 字符时的迁移/卸载回归：识别时只解析配置字符串，不执行旧命令；新安装仍拒绝不安全的当前 helper 路径。

评审基线：`feature/core-dogfood`，以 `9ed170c` 的 Hook / OpenCode 重连修复为基础；本轮增加旧精确 Hook 路径迁移及手动 Focus 绑定回归，并完成本机 Hook 接收端合成事件验证。

---

## 首轮问题闭环核验

| 首轮条目 | 状态 | 当前实现依据 |
|---|---|---|
| 首轮 P0-1：重连旧序号挡住新事件 | ✅ 已修复 | [state.rs](../src-tauri/src/engine/state.rs#L1044-L1079) 按 `(conn_gen, source_seq)` 校验且先校验后登记 `event_id`；单测 `review_p0_1_*` 通过 |
| 首轮 P0-2：快照失败被当作空审批 | ✅ 已修复 | [opencode.rs](../src-tauri/src/probes/opencode.rs#L298-L355) 严格透传 HTTP/解析错误；`approvals_authoritative` 控制清除；单测 `review_p0_2_*` 通过 |
| 首轮 P0-3：卸载误删同组用户 Hook | ✅ 已修复 | [claude_hooks.rs](../src-tauri/src/adapters/claude_hooks.rs#L295-L323) 精准匹配单条子命令、新增路径迁移与原子备份/创建，6 项单测通过 |
| 首轮 P1-1：同步期间提前弹过期通知 | ✅ 已修复 | `buffered_events` 随 `AuthoritativeSnapshot` 原子合并后统一通知；单测 `review_p1_1_*` 通过 |
| 首轮 P1-2：Debug `.app` 缺 `mirai-ping` | ✅ 已修复（有残余） | `externalBin` 已随包产出 `Contents/MacOS/mirai-ping`；残余见本轮 P1-4（Release 仍打 debug 版 sidecar） |
| 首轮 P1-3：无 ID Claude 审批重复计数 | ✅ 已修复（自动化闭环） | 已去重 `PermissionRequest` + `Notification`、无关工具转 `Uncertain`；本轮补齐 `PostToolUse`/`PostToolUseFailure` 清理对应工具审批。真实 Claude Code 验收仍待测 |
| 首轮 P1-4：预览未完成可安装 | ✅ 已修复 | [HookDrawer.tsx](../src/components/HookDrawer.tsx#L49-L55) 严格校验预览状态、非空哈希与 `mirai_ping_ready` |
| 首轮 P1-5：未知宿主 TUI 未入歧义检查 | ✅ 已修复 | [state.rs](../src-tauri/src/engine/state.rs#L996-L1026) 纳入全部存活 TUI；单测 `review_p1_5_*` 通过 |

---

## 第二轮 P0：四项复审问题（代码与自动化回归均已完成；P0-3、P0-4 真机验收仍阻塞日常自用）

### P0-1 · Claude Code 漏装 `PostToolUse` / `PostToolUseFailure` / `SessionEnd`，用户点“允许”后审批提醒长期残留

- **修复前代码依据（历史）**：原 `EVENTS` 未安装 `PostToolUse`、`PostToolUseFailure`、`SessionEnd`，原 Hook 映射也未处理后两者。当前实现见 [claude_hooks.rs](../src-tauri/src/adapters/claude_hooks.rs#L7-L16) 与 [hook_server.rs](../src-tauri/src/probes/hook_server.rs#L184-L248)。
- **根因**：Claude Code 真实生命周期为 **`PreToolUse` →（若需确认）`PermissionRequest` → 用户点击允许 → 工具执行 → `PostToolUse` / `PostToolUseFailure`**。`PreToolUse` 发生在弹窗**之前**，而不是之后。因此用户点“允许”后，整个工具执行期间（甚至结束后直到 `Stop` 或下一个工具触发），Mirai 完全收不到“工具已执行/审批已结束”的信号，面板会持续显示过期的 `⚠ WaitingApproval`！
- **修复与验收**：
  1. `EVENTS` 补齐 `PostToolUse`、`PostToolUseFailure`、`UserPromptSubmit`、`SessionEnd`（并核实 `async: true` 兼容性）；
  2. `hook_server.rs` 将 `PostToolUse` / `PostToolUseFailure` 映射为匹配 `tool_name` 的已执行事件（解决该工具的审批），`SessionEnd` 映射为 `ExecutionStatus::Exited`；
  3. 自动化回放验证审批出现后由工具完成状态清除，并验证 `SessionEnd` 收敛会话；真实 Claude Code 端到端序列另行手工验收。

- **实现状态：✅ 代码与自动化回归已完成。** `EVENTS` 现包含 `PostToolUse`、`PostToolUseFailure`、`UserPromptSubmit`、`SessionEnd`；PostToolUse 系列带工具名映射为 Running，SessionEnd 映射为 Exited。StateEngine 回放测试确认工具结束信号清理对应无稳定 ID 的审批、SessionEnd 清理剩余审批。同步 command hooks 保持同步执行；已核对 Claude Code 官方文档支持 `async: true`，但异步 Hook 在后台运行且不能承担即时状态上报，本功能未启用异步。真实 Claude Code 端到端流程仍待手工验收。

### P0-2 · OpenCode 新建会话在 SSE 中无 `cwd` / `title` / `git_branch`，永远显示 `Unknown workspace`

- **修复前代码依据（历史）**：原 [opencode.rs](../src-tauri/src/probes/opencode.rs#L416-L505) 中 `parse_opencode_sse` 对 `session.status` 和 `permission.asked` 一律写入 `title: None, cwd: None, git_branch: None`。
- **影响**：Mirai 启动完成首次快照后，用户在终端新建的 OpenCode 会话（不在启动时的 top-12 快照中）一旦开始运行或触发审批，仪表盘与系统通知均永久显示 `Unknown workspace` 且无分支名，直到断线重连。
- **实测依据**：已实测本机 `opencode v2.6.7` 的 `GET /api/session/{id}` 直接返回 `{ data: { id, title, location: { directory }, time } }`。
- **修复与验收**：在 `opencode.rs` 维护已获取元数据的 `session_id` 集合；SSE 首次见到未知 `sessionID` 时，异步拉取 `GET /api/session/{sessionID}` 并补发会话元数据（`cwd`、`git_branch`、`title`），验证新建会话 ≤ 1 秒显示真实项目名与分支，且不覆盖审批状态。

- **实现状态：✅ 代码与自动化回归已完成。** SSE 原事件先入队；快照同步后，对未取得完整元数据的会话异步请求详情，单次请求有 1 秒上限并按连接去重。动态 session ID 作为单一路径段编码。新增 metadata-only 归一化事件，受连接代次校验，仅补 title/cwd/branch，不改运行状态或审批。自动化覆盖公开 API 响应解析、路径编码、异步 HTTP 回传、状态/审批保持及旧连接元数据拒收。真实 OpenCode 新会话界面是否在 1 秒内显示尚未手工验收。

### P0-3 · OpenCode 同步未等 `server.connected`、SSE 无睡眠唤醒/半开断连探活，且状态映射存在误报（✅ 已修复）

- **修复前代码依据（历史）**：
  - [opencode.rs](../src-tauri/src/probes/opencode.rs#L135-L185)：拿到 HTTP 200 头即并发拉快照，未等首帧 `server.connected`，且 `stream.next()` 无超时/心跳校验——macOS 睡眠唤醒或 OpenCode 服务重启换端口（`service.json` 变更）后，可能长期卡死在半开 TCP 连接上却一直显示 `LIVE`；
  - [opencode.rs](../src-tauri/src/probes/opencode.rs#L345)：`list_res` 失败被 `.unwrap_or_default()` 静默吞掉，丢失所有会话路径与标题；
  - [opencode.rs](../src-tauri/src/probes/opencode.rs#L431-L437)：`session.status` 中 `"idle"` 一律映射为 `Completed`（短时状态抖动易误弹“任务完成”）、`"retry"` 直接映射为 `Error`（瞬时限流重试会连续弹错误通知）。
- **修复与验收**：
  1. 收到 `server.connected` 后再触发快照拉取；
  2. 在 SSE `tokio::select!` 中增加周期性探活（如每 15–20 秒核对 `service.json` 的 `id/url` 是否变化 + 轻量健康检查），发现服务变更或超时立刻切 `Reconnecting` 并重连；
  3. 仅在会话此前确认为 `Running` 时由 `idle` 转 `Completed`（或者区分 `retry` 为 `Running` + 警告摘要，而非直接触发 `Error` 弹窗）。

- **实现状态：✅ 代码与自动化回归已完成。** 仅收到 `server.connected` 后启动首次 authoritative snapshot；HTTP 头部等待和未收到 `server.connected` 的 SSE 握手均有 5 秒上限，避免半开连接长期卡住；连接期间每 5 秒检查 service.json 的 server id/url，并在 SSE 连续 35 秒无任何字节（OpenCode 文档当前心跳约 15 秒）时触发重连。会话列表接口失败现在使整个快照失败，不再静默变成空会话列表。`idle` 只在 StateEngine 观察到此前为 Running 时收敛成 Completed；首次/重复 Idle 保持 Idle/Completed。`retry` 映射 Running，避免瞬时重试触发错误通知；重试原因目前不展示为单独警告。测试覆盖连接事件识别、身份变化/心跳超时、列表请求失败与 Idle/Retry 状态行为。未做 macOS 睡眠唤醒或真实 OpenCode 重启的端到端验收。

### P0-4 · Claude Code Hook 需越过瞬时 `/bin/sh` 父进程并从完整进程表解析宿主窗口

- **代码依据**：
  1. 修复前 helper 只上报直接父进程 `getppid()`；Claude Code 经 `/bin/sh -c` 启动 command hook，直接父进程可能是短命 shell。
  2. 修复前 HookServer 独立持有空 `ProcessProbe`，只刷新单个 PID，父进程链常不完整。
  3. 修复前 helper 未检查 stdin 是否为 TTY，交互式直接调用可能阻塞。
- **后果**：一个真实 Claude Code 会话会在面板中拆成**两条记录**（1 条 `Hook` 逻辑会话显示 `Unbound` + 1 条 `Process only` 占位行绑定终端），同时破坏去重与 Focus。
- **修复与验收**：
  1. `mirai-ping` 仅在 `stdin` 非 TTY 时读取，且在退出前通过自身父进程链采集祖先 PID 列表（或在 `hook_server` 复用已定期全量刷新的进程快照）向上命中真正的 `claude` 进程 `(pid, started_at)` 与宿主 `WindowRef`；
  2. 验证真实启动 1 个 Claude Code 会话触发 Hook 后：面板仅显示 **1 条** 会话（无重复占位）且正确显示宿主 `Focus L1/L2`。

- **实现状态：✅ 代码与自动化回归已完成。** helper 用一次 `/bin/ps` 读取父子 PID 表，最多上溯 12 层并将祖先 PID 随 Hook envelope 上报；stdin 为 TTY 时跳过读取。HookServer 与周期进程扫描共享 `ProcessProbe`；Claude Hook 按祖先链命中 Claude 进程，再从完整进程表解析宿主窗口；缓存未命中时刷新一次完整进程表。非 Claude Hook 保留原直接 PPID 查找。自动化覆盖瞬时 shell → Claude → iTerm2 的祖先匹配和 TTY 跳读。真实 Claude Code 面板去重及 Focus L1/L2 仍待端到端验收。

---

## 第二轮 P1：五项复审问题（均已修复）

| 编号与依据 | 影响与修复建议 |
|---|---|
| **P1-1 · 移动/升级 App 路径后无法卸载旧路径 Hook，且前端未展示路径迁移**。<br>依据：[claude_hooks.rs](../src-tauri/src/adapters/claude_hooks.rs)、[HookDrawer.tsx](../src/components/HookDrawer.tsx) | ✅ 已修复：状态返回 `stale_events`，旧路径精确 Hook 纳入 installed 状态；卸载按精确命令识别任意 helper 路径，保留额外参数/字段及用户 Hook；安装预览展示路径更新，混有当前与旧路径时仍会触发迁移。自动化测试覆盖卸载、迁移及相似/扩展用户命令保留。 |
| **P1-2 · `HookServer` 启动失败被静默吞掉，`ClaudeCode` 适配器硬编码永远 `Live`**。<br>依据：[lib.rs](../src-tauri/src/lib.rs#L468-L484)、[state.rs](../src-tauri/src/engine/state.rs#L34-L43) | ✅ 已修复：启动初始设为 `Discovering`；`start_hook_server` 成功后发送 `Live` 与监听端口，失败发送 `Offline` 与错误原因；回归覆盖启动初始状态。 |
| **P1-3 · 后台每 2 秒无条件全量广播与刷新托盘，威胁 `< 1%` 空闲 CPU 目标**。<br>依据：[lib.rs](../src-tauri/src/lib.rs) | ✅ 已修复：快照内容未变化时跳过托盘和 WebView 广播；托盘文案仅在变化时更新；业务状态和活动曲线变化仍会正常发布。 |
| **P1-4 · Release 打包仍打 `debug` 版 `mirai-ping` + macOS GUI 启动语言自动检测失效 + 右键菜单未随语言切换刷新**。<br>依据：[tauri.conf.json](../src-tauri/tauri.conf.json)、[lib.rs](../src-tauri/src/lib.rs) | ✅ 已修复：sidecar 根据 `TAURI_ENV_DEBUG` 选择 profile；macOS `auto` 语言回退读取 `AppleLocale`；设置语言时重建托盘菜单。 |
| **P1-5 · Tauri 启动瞬间闪现 3 条假 `DEMO_SNAPSHOT` 会话，且设计稿快捷键 `⌃⌘J` 未实现**。<br>依据：[App.tsx](../src/App.tsx)、[DESIGN.md](./DESIGN.md#L56) | ✅ 已修复：Tauri 初始状态使用空 `Syncing` 快照，纯浏览器预览仍保留 `DEMO_SNAPSHOT`；当前设计稿主快捷键为 `⌃⌘M`，实现与设计稿一致。 |

---

## 本轮验证记录

| 检查项 | 结果 | 说明 |
|---|---|---|
| `cargo test --offline --workspace --locked --manifest-path src-tauri/Cargo.toml` | ✅ 默认 65 通过、0 失败 | 主库 57、`mirai-ping` 6、fail-open 集成测试 2；另 3 项 integration/perf tests 默认忽略，均已单独运行并通过 |
| `pnpm build` | ✅ 通过 | TypeScript 严格模式与 Vite 生产构建通过 |
| `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check` | ✅ 通过 | 覆盖本轮 Rust 文件 |
| `pnpm tauri build --debug --bundles app` | ✅ 通过 | 产出 `Mirai.app`，48.37 MiB；bundled `mirai-ping` 存在，Mirai 启动时后台 warmup |
| Stability probe | ✅ 10 项通过 | `python3 -B -m unittest discover -s scripts -p 'test_stability_probe.py' -v` |
| Packaged Claude Hook roundtrip | ✅ 41/41 通过 | actual packaged helper; warmup 后首次事件约 29.9 ms, subsequent P95 9.8 ms; synthetic only, not real Claude approval |
| OpenCode 本机只读 smoke test | ✅ 部分通过 | v2.6.7 SSE 首事件 `server.connected`；只读 snapshot 采到 4 个 OpenCode sessions、0 pending approvals。Herdr-owned TUI host 未识别，Focus fail-closed |
| Pi CLI real roundtrip | ✅ 通过 | Pi 1.12.0，offline RPC、隔离 HOME、无模型/网络；验证 session start、进程绑定和 graceful exit，不涵盖 model-backed turn 或 approvals |
| OpenCode / Claude Code / Pi dogfood 完整验收 | ⏳ 待测 | 20 次真实审批、多会话 Focus、真实允许/拒绝/失败事件、服务重启/睡眠唤醒、8 小时 CPU/内存采样；自动化和 offline Pi roundtrip 不代表完整 Agent 支持 |

---

## 附录：首轮实现评审（历史记录）

> 以下保留首轮评审内容供追溯，问题闭环状态见文首核验表。

**结论：需要修改，暂缓通过自用版验收。** OpenCode 重连可能漏掉新请求或保留已处理的审批，快照失败还可能让真实审批持续消失。Claude Code 自动卸载可误删用户配置。修复前建议暂停自动安装与卸载，仅在隔离环境试用，保留原终端作为审批依据。

### 首轮 P0
1. **重连后，旧连接的序号会挡住新事件**（已修复）。
2. **快照失败被当作「没有审批」，恢复后仍不显示**（已修复）。
3. **卸载会删除同组用户 Hook**（已修复）。

### 首轮 P1
1. **同步期间提前发通知**（已修复）。
2. **Debug 应用缺少上报程序**（已修复，剩余 release profile 见第二轮 P1-4）。
3. **无 ID 的 Claude 审批重复计数或被整批清除**（部分修复，剩余审批结束信号见第二轮 P0-1）。
4. **预览未完成也能安装**（已修复）。
5. **宿主未知的 TUI 被排除在歧义判断之外**（已修复）。
