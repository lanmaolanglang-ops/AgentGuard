# AgentGuard

Windows 优先的多 Agent 行为解释、监控和风险权限管理。当前分支为 P1-A 统一集成候选，包含 Core、策略、授权账本、固定配方 Broker/Worker/Observer、三窗口桌面和独立 Observe。七款真实 Agent 均为 L0，五项能力标志全部 false。

当前进度以 [completion-state.json](completion-state.json) 和 [27 节点验收矩阵](docs/p1-a/completion/ACCEPTANCE-MATRIX.md) 为准。历史正式验收为 7/27；新增 I06、I08、I09、I22 必须在同一提交完成完整门禁后才能计入。开发诊断通过不代表 P1-A 全阶段通过。

## 设计基线

[规范索引](docs/p0.1/P0.1-DOCUMENT-INDEX.md)与[历史首批范围](docs/p1-a/SCOPE-AND-ACCEPTANCE.md)。docs/p0 与 docs/p0.1 固定只读。本次真实进程测试仅使用 [已批准的 S2–S4 新建临时夹具范围](docs/p1-a/completion/S2-S4-OWNER-APPROVAL.md)。

## 构建、测试与运行

Windows PowerShell，在项目根目录运行。

~~~powershell
uv venv --python 3.14.6 .venv
uv pip install --python .venv/Scripts/python.exe --require-hashes --only-binary=:all: --index-url https://pypi.org/simple -r requirements-ci.lock
.venv\Scripts\python.exe -B tools/ci.py
cargo build --workspace --locked --offline
cargo test --workspace --locked --offline
npm --prefix ui ci --ignore-scripts
cargo fetch --locked --manifest-path ui/src-tauri/Cargo.toml
.venv\Scripts\python.exe -B tools/verify_completion.py --historical --clean-room
~~~

需要 Rust 1.97.1、MSVC BuildTools、Python 3.14.6 和 Node 24.19.0，产品 GUI 验收还需要 Windows 桌面及 WebView2。离线构建前需按锁填充依赖缓存；完整准备与历史回归对应关系见 [构建与验证](docs/p1-a/completion/BUILD-AND-VERIFICATION.md)。CI 配置运行同一入口，实际结果以指定提交的运行回执为准。

独立Core的validate命令可检查合成JSON，调用形式为target\debug\agentguard-core.exe validate event-v2 <JSON路径>。合成命名管道由tools/test_ipc.py启动Core与独立probe验证，结果始终authorization_available=false。

桌面构建与运行见 [UI 说明](ui/README.md)，候选包使用见 [启动与退出](docs/p1-a/completion/START-AND-STOP-ZH.md)，独立观察产品见 [Observe 说明](observe/README.md)。固定文件执行、进程退出和独立夹具观察不构成真实 Agent 接入或 OS 隔离认证。

[历史进度与证据](docs/p1-a/PROGRESS.md) · [当前验收矩阵](docs/p1-a/completion/ACCEPTANCE-MATRIX.md)
