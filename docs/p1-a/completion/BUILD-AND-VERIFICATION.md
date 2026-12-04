# 统一构建与验证

Windows x64/MSVC，固定 Rust/Cargo 1.97.1、Python 3.14.6、Node 24.19.0。完整产品验收还需要可用的 Windows 桌面与 Microsoft Edge/WebView2；浏览器契约测试单独通过不替代原生窗口和 Core 联调。

根 Cargo workspace 包含 `crates/*`，包括 protocol、core、policy、ledger、typed-authorization 和 audit。根 Cargo.lock 是有效构建锁；历史 crate 锁继续保存，用于核对既有依赖版本及来源。当前根锁的 registry 包必须精确等于原 S1 三份有效锁的并集，不得静默升级依赖。

根 `.cargo/config.toml` 强制 SQLite `OMIT_LOAD_EXTENSION`，从根目录或 crate 目录构建使用相同编译策略；运行时仍独立核验编译选项。C2 和 Tauri 保留独立 workspace/锁，统一门禁分别覆盖。

```powershell
python -m pip install --require-hashes --only-binary=:all: -r requirements-ci.lock
cargo fetch --locked
cargo fetch --locked --manifest-path probes/i05-c2/Cargo.toml
cargo build --workspace --locked --offline
cargo test --workspace --locked --offline
python -B tools/verify_completion.py --historical --clean-room
```

Tauri 存在时先执行 `cargo fetch --locked --manifest-path ui/src-tauri/Cargo.toml`。npm 在线准备、离线门禁和 clean-room 必须继承同一个明确的 `NPM_CONFIG_CACHE`；使用同一个 `npm.cmd`，并在 `ui` 工作目录在线安装后立即验证离线重装：

```powershell
$env:NPM_CONFIG_CACHE = Join-Path ([System.IO.Path]::GetTempPath()) 'agentguard-npm-cache'
Push-Location ui
try {
    npm.cmd ci --ignore-scripts
    if ($LASTEXITCODE -ne 0) { throw 'npm online preparation failed' }
    npm.cmd ci --ignore-scripts --offline
    if ($LASTEXITCODE -ne 0) { throw 'npm offline preparation check failed' }
} finally {
    Pop-Location
}
```

CI 在依赖准备步骤用 `$env:RUNNER_TEMP` 建立对应缓存，并写入 `GITHUB_ENV` 供后续步骤继承。`cafbee8` 曾将 `runner.temp` 用在不支持该 context 的 job.env，平台在任何 job 启动前拒绝；此配置错误已修正，不能将该次运行计作执行过测试。这是 `2244e325` 完整 CI 在 `ui-install` 出现 ENOTCACHED 后加入的准备修复，尚无包含该修复的同提交完整验收结果；不得去掉 `--offline` 或忽略安装失败。验证程序不读取真实 Agent 会话。

本机已核验的 Python 解释器为 `D:\AgentGuard\.venv\Scripts\python.exe`，版本 3.14.6，已包含 `requirements-ci.lock` 的依赖。默认 `D:\python\python.exe` 缺少 jsonschema，不应直接代替。提交候选并确认工作区干净后，在候选工作区执行：

```powershell
& 'D:\AgentGuard\.venv\Scripts\python.exe' -B tools/verify_completion.py --historical --clean-room
```

开发诊断可用同一解释器加 `--allow-dirty`，但不要同时加 `--clean-room`。`2244e325` 远端完整进程套件 26 组实测约 208 秒，其中含真实 60 秒到期用例；原生 UI、原历史包装及干净 checkout 还会分别运行，不能由此推算完整命令耗时或结果。

截至本次记录，`2244e32587b7529d9ff433f0b70deeb48f18faa7` 的远端诊断 CI `47288986338` 为 9/9 PASS；完整 CI `47288986362` 在前 19 项门禁通过后因 `ui-install` ENOTCACHED 失败，后续产品 UI、原历史包装和 clean-room 未运行。缓存修复与正在调试的隐私 canary 尚未获得同提交完整验收，P1-A 仍无最终 PASS。原始证据、哈希和测量边界见 [LEASE-PERFORMANCE-FIX.md](LEASE-PERFORMANCE-FIX.md)。

`verify_completion.py` 要求候选提交及工作区干净；每次输出 `.work/completion/<提交>-<随机标识>.zip`、SHA-256 清单及逐门禁日志。`--allow-dirty` 仅用于开发，结果明确标记 DEVELOPMENT PASS，不能作为交付证据。`--clean-room` 从同一提交建立短路径干净 checkout，重新冷构建并完整运行统一门禁；记录实际位置，不删除或重置已有用户工作区。

原 `tools/ci.py` 保持正常捕获输出，完整保留各测试的独立通过行。新增 `workspace-evidence` 以 `cargo test --workspace --locked --offline -- --show-output` 再跑工作区，按测试分组保存诊断；历史测试名必须在两轮中都明确通过，G0/S1 证据另按原标准核对。这样避免 `--nocapture` 并发诊断插入其他测试结果行而造成归属误判，不放宽通过断言。

Core 进程、Observe 原生窗口和产品 GUI 的 JSON、日志及截图均通过 `--output` 保存到本次证据目录；Playwright 使用 `AG_UI_EVIDENCE_DIR`，避免混入上次运行留下的报告。CI 若缺少桌面能力必须真实失败并保留日志，不把 `--contract-only` 结果标成完整产品验收。

原 `verify_g0.py`、`verify_i06_d.py`、`verify_i06_s.py` 保持不变。它们包含历史阶段独立范围和嵌套锁断言，不能直接用来判定合并后的 workspace。统一入口在候选上执行严格等效检查：

| 历史检查 | 候选等效证据 |
|---|---|
| 冻结文件、祖先和依赖来源 | 冻结路径 Git 对比、42 份设计字节验证、I04/S1 祖先、113 个原 registry pins 并集、每个 crate 档案 SHA-256、固定 SQLite 源码及构建脚本摘要 |
| 原第一批完整 10 门禁 | 原 tools/ci.py；workspace 扩大后构建、fmt、Clippy 和测试覆盖全部核心 crate，仍要求原 17 Python、14 protocol、13 IPC 测试出现并通过 |
| I04、I05、G0、I06-D | 从相应历史 Git 提交提取原测试函数名，逐一要求通过；保留 36 个 G0 编号、7 个强退点、64 状态对及 SQLite 扩展关闭/静态链接证据 |
| S1 F01–F24 | 原 S1 测试与独立 Python SQLite 只读快照；直接调用原 report_schema 和 old_writer_probe 检查 schema、快照摘要、旧 writer 拒绝 v4 且原文件字节不变 |
| Python/Node/Rust 加密一致性 | 原 21 向量及 6 个组合域验证 |
| C2 | 原 run.py 保持原字节；候选使用 verify_c2_candidate.py 等效构建入口，静态链接标记按精确 ASCII 字节核验，保留原始编译输出与哈希。原全部来源、固定版本、锁、运行正反例、WAL/回退及候选 HEAD 检查不变；额外 5 项适配测试及 fmt/Clippy，差异与等效性依据见 [C2-OUTPUT-ADAPTER.md](C2-OUTPUT-ADAPTER.md) |
| Observe、新 Core、产品 UI | `tools/test_observe.py` 同轮运行至少 27 个回归测试及 1,248 条 event-v2 校验，要求零不合格输出；进程/GUI验收、前端 test/build、Tauri fmt/Clippy/build/test 分别记录结果 |
| UI 增量供应链 | 核对归档证据清单、405 个 Rust registry pins 与本地归档摘要、85 个 npm 锁条目与 30 个当前安装包、构建脚本/原生文件摘要、公告查询与维护告警处置；固定审查快照不冒充本次在线查询 |
| 历史包装流程 | --historical 在固定原 S1 和 I06-D 提交的短路径 checkout 原样执行完整 verify_i06_s（内部包括 I06-D、G0、C2、首批），保存完整原包装证据 |
| 历史归档可恢复 | 审计原始 zip 与工作树逐文件字节比较、S1 zip 内部 248 条哈希核验；.gitattributes 保留历史证据原始行尾 |

门禁通过表示所列工程检查通过。未实现的产品门禁显式标记 NOT IMPLEMENTED；本工具不自行宣布 P1-A 全阶段验收通过、真实 Agent 能力升级或生产发布资格。正式完成结论必须按 27 节点验收矩阵和批准范围单独判断。
