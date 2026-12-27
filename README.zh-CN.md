<p align="center">
  <img src="src-tauri/icons/128x128.png" width="80" alt="">
</p>
<h1 align="center">Mirai</h1>
<p align="center"><a href="README.md">English</a> · <strong>简体中文</strong></p>
<p align="center"><strong>在 macOS 菜单栏看一眼，就知道哪个 AI 编程会话在等你审批。</strong></p>
<p align="center">
  <a href="#快速开始">快速开始</a> ·
  <a href="#接入会话">接入会话</a> ·
  <a href="#常见问题">常见问题</a> ·
  <a href="#参与开发">参与开发</a>
</p>

同时跑着几个 OpenCode 和 Claude Code 任务时，按 <kbd>⌃</kbd> + <kbd>⌘</kbd> + <kbd>M</kbd> 打开 Mirai。面板按项目和 Git 分支列出会话，把需要你处理的请求放进「待审批队列」。

<p align="center">
  <img src="docs/mirai-demo.png" width="372" alt="Mirai 演示面板：mirai 等待批准运行 cargo test，api-server 正在工作，docs 已完成">
</p>

上图使用演示数据。`mirai` 正在等你确认能否运行 `cargo test`。点「切回」（Focus）尝试唤起对应的终端应用，在原会话里检查命令并决定是否允许。**Mirai 只做提醒，不会代你批准请求。**

## 快速开始

在 macOS 上准备好 Node.js、pnpm、Rust 和 Xcode 命令行工具。环境配置见 [Tauri 开发前置条件](https://v2.tauri.app/start/prerequisites/)。

```sh
git clone https://github.com/zouyonghe/mirai.git
cd mirai
pnpm install --frozen-lockfile
pnpm tauri dev
```

启动后，点击菜单栏中的 Mirai 图标或按 `⌃⌘M` 打开面板。启动一个本地 Agent 会话，再查看「实时会话」。

**只想看看界面？** 安装前端依赖后，运行 `pnpm dev`，打开 [localhost:1420](http://localhost:1420)。浏览器使用内置演示数据，无需 Rust 或正在运行的 Agent。切换到桌面版前，先按 `Ctrl+C` 停止预览，释放端口。

## 接入会话

| 来源 | 如何接入 | 能看到什么 |
| --- | --- | --- |
| OpenCode | 启动本地服务，Mirai 自动读取 `~/.local/state/opencode/service.json`，以只读方式连接 | 会话状态、待审批请求和连接状态 |
| Claude Code | 开启「自动监测」即可发现进程；要接收事件，按下方步骤安装 Hook | 未安装时仅显示进程；接入后可接收工具调用和审批事件 |
| Pi | 启用自动监测，可选加载下方扩展 | 进程发现；扩展提供运行、空闲和退出状态 |
| Codex CLI、Gemini CLI、GitHub Copilot CLI、Kiro CLI、Cursor Agent | 启用自动监测 | 仅进程发现，不推断审批 |
| [Herdr](https://github.com/herdrdev/herdr) / Herdr Core | 作为宿主识别，无须配置 | Herdr.app 可手动绑定，独立 Core 不猜测窗口，不额外计为会话 |

### Pi 状态扩展（可选）

先启动 Mirai，在仓库根目录执行以下命令。若从其他项目启动，请换成扩展文件的绝对路径。

~~~sh
pi -e "$PWD/integrations/pi/mirai.js"
~~~

不加 `-e` 重启 Pi 即可停用。扩展不发送提示词或工具参数，也不代替审批。见[平台支持和验证范围](docs/AGENT_ADAPTERS.md)。

### 安装 Claude Code Hook

1. 打开「接入 Hook」（Sync Hooks），查看对 `~/.claude/settings.json` 的修改预览。
2. 确认后点「备份并安装」。已有配置会备份到 `~/.mirai/backups/`，其他 Hook 会保留。
3. 启动新的 Claude Code 会话，触发一次工具调用，查看面板中的状态变化。需要撤销时，在同一面板卸载 Mirai Hook。

Mirai 将偏好设置保存在 `~/.mirai/settings.json`。共享屏幕或担心通知泄露项目名时，可在设置中开启「锁屏隐私脱敏」，隐藏系统通知里的项目名和工具细节。

## 常见问题

**看到了会话，为什么没有审批详情？** 进程扫描只能确认程序在运行。Claude Code 显示「仅进程发现」时，检查 Hook 是否已安装；OpenCode 离线时，检查本地服务是否运行、服务发现文件是否存在。请勿公开粘贴该文件内容，其中可能包含连接凭据。

**点「切回」后，为什么还要找标签页？** Mirai 可能只能唤起终端应用。请按项目名和分支核对目标会话，尤其是同一终端中开了多个标签页时。

> [!IMPORTANT]
> 如果面板显示「等待重新同步」或「审批状态待确认」，请直接检查原终端。OpenCode 在系统唤醒、服务重启后的恢复，以及 Claude Code 的会话去重和窗口切换仍待真机验收。详见[实现评审](docs/IMPLEMENTATION_REVIEW.md)。

## 参与开发

[`src-tauri/src/probes/`](src-tauri/src/probes/) 采集本地进程、OpenCode 事件流和 Claude Code Hook 事件。[Rust 状态引擎](src-tauri/src/engine/) 将它们合并为会话快照，由 [React 面板](src/App.tsx) 展示。设计取舍见[设计文档](docs/DESIGN.md)。

```sh
# 检查 TypeScript 并构建前端
pnpm build

# 首次单独运行 Rust 测试前，先构建 Hook 上报程序
bash scripts/build-ping.sh debug
cargo test --workspace --locked --manifest-path src-tauri/Cargo.toml

# 打包 macOS 调试应用
pnpm tauri build --debug --bundles app
```

长时自用测试可使用 `python3 scripts/stability_probe.py --help` 查看参数。参见[资源采样指南](docs/STABILITY.md)，了解 8 小时采样、WebView 进程归属和报告解读。

反馈问题时，请附上 macOS 和 Agent 版本、复现步骤、面板状态及终端实际状态。分享截图前请遮住私有项目名、路径和命令参数。
