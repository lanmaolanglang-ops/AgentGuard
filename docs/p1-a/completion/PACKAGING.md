# P1-A 候选打包

`tools/package_completion.py` 只打包已提交且干净的本地候选，不构建、不安装依赖、不启动程序、不提交或发布。必须提供同一 HEAD 的 `tools/verify_completion.py --historical --clean-room` 最终 PASS 压缩证据，包含原历史入口、同提交干净复现和 packaging-tests 门禁；DEVELOPMENT PASS、缺门禁、dirty 标志、摘要不符或二进制不一致都会拒绝。此本地工程候选明确标记 `remote_ci: NOT VERIFIED`，不把本地 PASS 宣称为远端 CI 或正式阶段签署。

先执行只读检查：

```powershell
python -B tools\package_completion.py --check --evidence 'D:\明确的验收输出\完整验收证据.zip'
```

验收通过后生成新的本地交付目录，输出目录必须尚不存在，其父目录必须已存在：

```powershell
python -B tools\package_completion.py --evidence 'D:\明确的验收输出\完整验收证据.zip' --output 'D:\明确的交付目录\AgentGuard-P1A-候选'
```

默认二进制来自 `target/debug/agentguard-core.exe` 与 `ui/src-tauri/target/debug/agentguard-desktop.exe`；可用 `--core`、`--ui` 明确指定，但其 SHA-256 必须与完整验收证据里的实际进程测试和实际原生 GUI 测试一致。过程测试使用的 Core 必须同时就是 GUI 使用的 Core。工具不因默认路径而信任文件，也不将重新编译的不同二进制当作已经验收。

| 产物 | 内容与边界 |
|---|---|
| `source.zip` | 当前提交的 `git archive`，包含复现依赖的已冻结合成测试证据。无工作树临时文件、target 或 node_modules。Git archive 本身不含 Git 历史；完整验收入口的 ancestry/frozen-baseline 检查需同提交的干净 Git checkout。 |
| `runtime/agentguard-desktop.exe`、`runtime/agentguard-core.exe` | 同目录原生二进制，按实际验收哈希核对。 |
| `runtime/observe/`、`runtime/requirements-ci.lock` | 已提交 Observe Python 源码与说明、哈希锁定的验收依赖要求；无用户会话。普通 Observe 运行和开发验收依赖的区别见中文说明。 |
| `启动与退出说明.md` | 已提交的中文说明，同时复制到 runtime。 |
| `verification-evidence.zip` | 从原完整验收包筛选的 JSON/PNG/文本事实；排除临时会话、数据库、密钥文件、原始捕获、日志、二进制和嵌套归档。内部清单记录保留与排除项及其原 SHA-256。 |
| `VERSION.json` | candidate commit/tree、原完整证据 ZIP 哈希、筛选后证据 ZIP 哈希、源代码归档和二进制哈希，分别记录。 |
| `MANIFEST.json`、`SHA256SUMS` | 全部交付文件的大小和 SHA-256；SHA256SUMS 另覆盖 MANIFEST.json。 |

已冻结的历史合成测试诊断日志保留在源码归档中，以满足原验证入口的字节一致性要求。它们与真实 Agent 的原始 stdout/stderr、用户会话和凭据不同；后者不在打包输入范围内。筛选后的证据包不冒充原完整验收 ZIP，两个哈希始终分别记录。

工具先在新的 `.partial-*` 同级目录完成生成和校验，再改名到最终目录。失败不会覆盖已有包，也不会删除原验收证据；失败目录保留供排查。`python -B -m unittest tools.test_package_completion -v` 覆盖提交/验收条件、压缩包路径、完整哈希清单、敏感路径排除、Core/UI 精确二进制绑定和证据筛选边界，不创建真实交付包。
