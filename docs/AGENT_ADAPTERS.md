# Mirai Agent 适配路线图

**状态：部分接入。** 进程发现、会话状态、审批和宿主切回分别验收。只识别出进程时，Mirai 不推测工具是否正在运行或需要审批。

## 目标

在不把不同工具的信号误当成同一种能力的前提下，逐步接入用户实际使用的 Agent。适配器只负责从本地、可验证的数据源采集并转换事件；共同的 StateEngine 负责会话状态、审批去重、通知和安全降级。

## 支持等级

| 等级 | 可对外说明 | 最低证据 |
|---|---|---|
| **P0 · 进程发现** | 检测到相关进程；会话状态可能未知 | 进程识别在目标平台和版本上有测试；不声称知道运行/审批状态 |
| **P1 · 会话状态** | 能显示稳定 session 的运行、空闲、完成或错误 | 稳定会话身份；真实生命周期事件；重复和乱序回放通过 |
| **P2 · 审批监控** | 能提醒待审批并在明确结束后清除 | 有可配对的 request identity 或经过验证的唯一匹配；允许、拒绝、取消、失败样本通过 |
| **P3 · 上下文与恢复** | 显示项目/分支，并在断线或重启后恢复可查询状态 | 元数据来源核实；快照与实时事件合并；旧连接响应不会覆盖新状态 |
| **P4 · Focus** | 可返回会话宿主应用/窗口 | session 到宿主关联证据充分；歧义时 Unbound；真实目标窗口测试通过 |

每个 Agent 单独记录等级。支持 P1 不代表支持 P2；缺少结束信号时显示 `Uncertain`，不按超时假定审批已解决。

## 候选清单与当前证据

| 软件 | 当前代码状态 | 下一步要查证的本地信号 | 计划等级 |
|---|---|---|---|
| **[Herdr](https://github.com/herdrdev/herdr) / [Herdr Core](https://github.com/herdrdev/herdr-core)** | 识别 Herdr.app 宿主；Pi/其他 Agent 通过本地 Core `terminal.get` 读取已验证 foreground PID 对应的 terminal address/status；不把宿主计为 Agent | 只连接 `~/.local/state/herdr-core/default/default.sock`，拒绝远程/非本地 terminal ID、PID 不匹配、finished 和超时；不读取 screen/argv/cwd；精确 pane Focus 仍待验收 | 宿主 + Agent 终端事实（实验） |
| **[Pi coding agent](https://github.com/earendil-works/pi)** | 进程发现 + [可选状态扩展](../integrations/pi/mirai.js)，仅发送 session ID、目录、PID、时间和事件名 | 已测离线启动/退出、合成运行/空闲；未验证真实模型回合，无审批推断 | P0 / P1 实验 |
| **Kiro** | 识别 kiro-cli、kiro-cli-chat；Kiro.app 仅作为宿主 | 未验证 IDE 内 Agent 或 CLI 实际审批 | P0 实验 |
| **GitHub Copilot CLI / Cursor Agent** | 识别 copilot、cursor-agent 及已知启动入口，不把 IDE 本身计为会话 | 目前仅进程样本测试，无真实对话验收 | P0 实验 |
| **Codex CLI** | 已排除已知 app-server、mcp-server 及 ChatGPT 内置进程 | 暂无完整会话或审批接入 | P0 |
| **Gemini CLI** | 支持原生进程名及 Node 包入口 | 暂无完整会话或审批接入 | P0 |
| **OpenCode** | SSE、快照、审批和元数据 adapter 已实现；真实审批与恢复验收仍未完成 | 完成真实并发、审批、睡眠唤醒、服务重启和 Focus 验收 | 先完成现有 P1–P4 验收 |
| **Claude Code** | Hook adapter/receiver 与配置安装逻辑已实现；本机已安装 8 个事件 Hook，已做合成接收端 smoke test | 真实工具允许/拒绝/失败/取消、SessionEnd、去重、Focus 和 20 次样本验收 | 先完成现有 P1–P4 验收 |

## 本地接入与验证

启用自动监测后，支持的 CLI 会显示为“仅进程发现”。macOS 本机核对了 Herdr CLI 0.7.4、Herdr Core 0.1.23 和 Herdr.app 0.1.21（dev.herdr.app）。实际进程链上两条 Pi 会话都经过独立 Core，Mirai 识别出 2 个 Pi 进程和 1 个 Herdr 应用候选，没有额外的 Herdr 会话。多客户端可以共享 Core，不能据此确定窗口。需要时在“绑定宿主”中选择 Herdr，只激活应用，不操作终端。

Pi 1.12.0 可通过 `pi -e /绝对路径/mirai/integrations/pi/mirai.js` 启用扩展。它每次从用户目录读取 Mirai 运行时配置，仅向 127.0.0.1 的 Hook 接收端上报。可用时按进程 PID 与启动时间去重，以 `pi:<session-id>` 标识逻辑会话。扩展不发送对话、工具参数或模型响应。上报失败不阻止 Pi；Mirai 重启后从下一个事件恢复，不回放历史。

| Pi 事件 | Mirai 状态 |
|---|---|
| session_start | 空闲 |
| agent_start | 运行中 |
| agent_settled | 空闲（包括中止，不能推断成功） |
| session_shutdown | 已退出 |

忽略仍可能重试的 agent_end，不将普通工具调用或 UI 提示当成审批。移除 -e 参数重启即可停用，不改写 Pi 或 Claude 配置。

在仓库根目录执行（最后一项需要可执行的 Pi CLI，使用临时 HOME、离线 RPC 和禁用工具的会话）：

~~~sh
node --test integrations/tests/pi.test.mjs
bash scripts/build-ping.sh debug
cargo test --locked --manifest-path src-tauri/Cargo.toml --workspace
cargo test --locked --manifest-path src-tauri/Cargo.toml --test pi_roundtrip -- --ignored --nocapture
~~~

## 推荐执行顺序

### 0. 核心版本收尾

当前实现已完成 Herdr Core 的最小只读接入：每个 Pi Hook 仅携带可选的本地 Herdr terminal ID；后台按已注册 PID/启动时间查询 `terminal.get`，只合并 `live` 且 foreground PID 一致的结果。Herdr Core 的 `blocked` 仅展示为终端事实，不转换为 Mirai 审批。

先完成 `docs/IMPLEMENTATION_REVIEW.md` 里现有 Claude Code / OpenCode 的真实闭环、Focus、审批样本和稳定性验收。新 Agent 不应掩盖原有能力未验证的事实。

### 1. 信号源调查（每个候选单独一页）

每个候选先记录：产品与版本、官方受支持的集成点、本地权限与配置影响、session identity、状态事件、审批 ask/resolve/cancel、元数据、恢复快照、宿主关联、脱敏要求和已验证样本。无可靠来源时停在 P0，不编造支持能力。

### 2. 建立适配器能力声明

在开始第二个新增 adapter 前，评估从当前静态 `AgentType` / `AdapterHealth` 扩展为显式 adapter descriptor：

- 稳定 adapter ID 和显示名；
- 每项能力的 `supported / unsupported / unknown` 状态；
- 数据来源、版本、连接健康与最后同步结果；
- 将来源事件转换到既有 `NormalizedEvent`，不把 UI 规则放进 adapter。

避免一次性引入动态插件系统。先用最小注册表表达实际需要，再由第二、第三个 adapter 验证抽象是否合适。

### 3. 每个 Agent 走薄垂直切片

按顺序只完成一个可验证能力，再进入下一层：

1. 进程发现与进程角色分类；
2. 稳定会话身份与运行/空闲事件；
3. 审批请求及明确终结事件；
4. 元数据与快照恢复；
5. 可靠宿主关联和 Focus。

每个切片都需有脱敏 fixture、重复/乱序/重连测试和目标软件实测；用户配置修改必须预览、hash 校验、备份、可撤销。不得将完整 prompt、源码或敏感命令参数写入状态、日志或回归 fixture。

## 所有新适配器的验收门槛

- 至少一个目标软件版本和目标平台的真实 session 生命周期样本；
- 同仓库多开、多个 session、旧事件迟到和断线恢复的回放；
- 审批 ask/reply/cancel 的明确来源；无证据时状态为 Unknown/Uncertain；
- 无 prompt 或源码正文外传；不影响 Agent 正常运行；
- Focus 匹配不唯一时不猜；
- README、设置页和适配器状态只声明已经实测通过的能力。

## 本期不做

- 同时接入所有 CLI/IDE；
- 用进程存活、窗口标题或目录相同来推断审批状态；
- 读取完整对话、prompt 或源码来补齐缺失事件；
- 在没有明确需求和平台验证前实现通用第三方插件市场；
- 把 Token/费用、配额、Loop Guard、Windows Focus 混入本轮核心收尾。
