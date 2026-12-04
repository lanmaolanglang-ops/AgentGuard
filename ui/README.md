# AgentGuard Windows 桌面候选

Tauri 2 + React + TypeScript 的正式桌面入口包含主界面、实时浮窗、操作审批窗口。它连接实际 Core，Core 再驱动 Broker / Worker / Observer。界面只提出固定 `file.read.v1` 夹具请求，不接受命令、路径或可执行文件参数。七款真实 Agent 仍为 L0，五项 verified 标志均为 false。

## 构建与启动

前提：Windows、WebView2 Runtime、仓库 Rust 工具链与 Node.js。版本锁在 `package-lock.json` 和 `src-tauri/Cargo.lock`。

```powershell
cargo build --locked -p agentguard-core
Set-Location ui
npm ci --ignore-scripts
npm run build
cargo build --locked --manifest-path src-tauri/Cargo.toml
& .\src-tauri\target\debug\agentguard-desktop.exe
```

开发目录自动查找仓库 `target/debug/agentguard-core.exe`；交付目录将两个 EXE 放在同一目录。也可显式传入 `--core-exe`。正常启动在 `%LOCALAPPDATA%\AgentGuard\P1A\ui-session.json` 保存专用 TEMP UUID 会话的定位符；不保存许可或密钥。越界、损坏、过大或 reparse 定位文件会使启动失败。显式 `--session <TEMP\agentguard-session-UUID>` 用于专用测试或指定历史会话。

点击“启动 / 重连 Core”启动后台 Core。关闭主窗口只退出界面；Core 保持独立运行。重新打开同一版本界面可重连同一会话。“停止 Core”是明确的停止操作。辅助窗口关闭会隐藏，可从主界面再次打开。更新可执行文件后原 Core 的身份登记可能失效，需要先结束旧 Core 并按版本重新启动；不得把旧许可恢复到新启动期。

## 授权和状态

- 用户通过“提出固定测试读取”生成专用测试请求；审批页默认焦点为拒绝。单次批准绑定 operation ID、快照摘要与独立 intent ID。
- 快照改变、到期、Core 失联、Core 禁止授权或账本授权状态未确认时不能允许。请求超时或响应丢失后显示结果未知，不自动重发批准。
- 授权消费和执行结果分开展示。取消请求、取消确认和进程终止证据各自显示；取消确认不代表进程终止。
- 历史按入库顺序逐事件回放，分列已验证事实、Agent 说法、系统推断和未知信息；历史不恢复许可。历史启动期只通过结构核验时有明确提示。
- 历史支持已加载页筛选、手动回放和继续分页；“导出首个脱敏审计页”只导出第一页到专用会话 exports 目录，明确下一游标，不代表完整备份。
- 七款真实 Agent 每行展示五项未验证标志，详情列出版本/证书/fault 空态。任务树、授权范围、四类风险计数属于固定夹具会话；新高危和能力失效提示在窗口内去重，可在设置关闭。
- 仅 status 可在 Tauri 内复用不超过一秒的近期响应；任何变更请求先清除该缓存。变更操作必须重新到达 Core。隐藏窗口暂停周期轮询，显示时刷新；原生桥在变更完成或结果未知时广播失效，隐藏窗口也立即禁许可并重新取状态。
- 设置修改 I08 留存天数与容量；关键授权/执行记录不会因观察记录过期而被静默清除。Observe 的独立留存规则见 `observe/README.md`。

本候选没有托盘、通知中心、签名安装包、真实 Agent 接入或 OS 隔离认证。浮窗显示聚合状态，不把 UUID 字典顺序误作事件时间。

## 验收

```powershell
python -B tools/test_ui.py --output .work/completion/ui
```

从仓库根运行。包含前端构建、19项 Playwright 契约测试、4项 Rust 定位符/导出边界测试、原生构建和17项真实 GUI / Core 联调。`--contract-only` 仅运行浏览器契约测试，不能代替原生验收。`--skip-build` 使用已有构建。可设置 `AG_UI_EVIDENCE_DIR` 指定 Playwright 独立证据目录。打包目录的日常启动、退出与重连步骤见 [中文运行说明](../docs/p1-a/completion/START-AND-STOP-ZH.md)。

原生脚本复制两个 EXE 到本次证据 `bin`，记录 SHA-256，并只启动专用 UUID 会话；使用 Windows UI Automation 识别/点击控件，WebView2 CDP 读取实际 DOM、截图和验证状态。调试端口环境变量只注入测试子进程，产品配置不启用端口。测试不访问真实 Agent 账户或已有聊天。

输出包含 `tests.json`、`playwright.json`、`native.json`、`native-uia.json`、截图、执行证据、EXE 摘要及每项命令日志。debug 原生桥计时仅含操作名与耗时，不记录操作参数或响应内容。
