# I20-A UI 新增依赖审查

日期：2026-12-04。范围为 `ui/package-lock.json`、`ui/src-tauri/Cargo.lock`、本机 Windows x64 构建及 Tauri 权限。此记录是新增依赖的补审；构建与安装早于本次完整审查，不能追述为满足“执行前先审查”的历史过程要求。最终 P1-A 判定由统一验收归并。

## 固定版本、来源与完整性

| 生态 | 固定范围 | 来源与核对结果 |
|---|---|---|
| Rust | 405 个外部包，另有 1 个本项目包；Windows metadata 活跃外部包 246 个 | 全部为 crates.io registry；405 个本地 `.crate` 归档 SHA-256 与 Cargo.lock 一致，无缺失或不一致 |
| npm | 85 个锁内包；当前 Windows 安装 30 个，其余 55 个为可选平台包 | 全部来自 registry.npmjs.org；85 个具有 SHA-512 SRI，已安装 manifest 版本均与锁一致；本次未逐一重新下载 npm 归档 |

Rust 6 项直接声明均为精确版本：`tauri 2.13.0`、`tauri-build 2.8.0`、`serde 1.0.229`、`serde_json 1.0.151`、`uuid 1.26.0`、`windows-sys 0.61.2`。npm 9 项直接声明及全部版本见 [npm 清点](UI-NPM-SUPPLY-CHAIN.md)。全部依赖的来源、版本、校验和、许可证、仓库和脚本摘要保存在随附机器清单，不以直接依赖列表代替传递依赖审查。

UI 使用独立 Cargo workspace/lock；此检查不更改根工作区依赖。构建使用 `cargo --locked`，npm 复现使用 `npm ci --ignore-scripts`；最终复现结果与二进制摘要由统一门禁记录。

## 已知漏洞与维护告警

| 查询 | 实际结果 | 解释 |
|---|---|---|
| `npm audit --json --registry=https://registry.npmjs.org` | 0 个已知漏洞，85 个依赖 | 仅发送公共包版本/依赖元数据；没有上传源码、账户、会话或审计内容 |
| `cargo audit 0.22.2`，锁全量，本地 RustSec 数据库 | 0 个已知漏洞；1 个 unmaintained 告警 | 查询无忽略项、未过滤 OS/架构；维护告警单独保留，不能表述为零告警 |

RustSec 数据库通过系统 Git 从官方 `https://github.com/RustSec/advisory-db` 抓取，固定于 `7a3b44c6877a878e00632e8177af5636e07403ee`，提交时间 `2026-12-03T18:26:27+01:00`，审查时包含 1,597 条公告。cargo-audit 内置抓取首次失败后，使用该提交的独立 Git worktree 执行 `--no-fetch`；未沿用原先 9 月缓存。工具 JSON 的 worktree `last-commit/last-updated` 为 null，实际 Git 提交和时间另存于审查元数据，不用 null 推断库新旧。

告警 **RUSTSEC-2026-0543**：`chrono 0.4.45` 全版本维护停止，无 patched 版本。该包在锁内，完整 metadata 的入边来自 `serde_with 3.25.0` 可选 `chrono_0_4`；当前 Windows 过滤 metadata 不含它，`cargo tree --target x86_64-pc-windows-msvc -i chrono` 和 `--target all -i chrono` 均报告没有当前依赖链。故本次 Windows 候选不把它作为已编译运行依赖，但告警继续随锁保留；若启用相应 feature/其他目标，须重新审查并优先采用上游替代方案。没有为取得“零告警”忽略或删除公告。

## 许可证、构建脚本与 FFI

405 个 Rust 外部包均有许可证或许可证文件声明；完整清单保留原始 SPDX/历史写法及可得 LICENSE/NOTICE 文件摘要。声明包括 MIT/Apache 系列、Unicode、BSD/ISC/Zlib、MPL-2.0，以及带 LGPL 可选授权分支的两项包。npm 有 12 项 MPL-2.0 声明，主要为 lightningcss 及其平台包。这里核验的是来源元数据与文件，最终分发的 NOTICE、可选授权选择和相应源码义务仍需发布环节复核。

锁内 78 个 Rust 外部包含 build script，Windows 活跃图含 34 个；另有 33 个 proc-macro 包。脚本逐项路径和 SHA-256 可复核。对 Windows 脚本入口及关键 FFI 构建路径进行了静态审查：多数为编译器能力探测、cfg 或 OUT_DIR 代码/资源生成；`vswhom-sys` 编译随包 C++ 并链接 Ole32/OleAut32，`webview2-com-sys` 复制随包三架构 WebView2 loader 并链接 advapi32；Tauri 生成权限和资源，wry 按平台选择 WebView 后端。入口扫描未见通过 curl/wget/PowerShell 下载执行的步骤；这不是对所有传递源码、proc-macro 或所有平台 build script 的完整安全证明。

Windows 运行期原生边界为 Tauri → tao/wry → WebView2 COM / Windows API。本机 WebView2 Runtime 目录版本为 `158.0.4370.45`，属于系统安装组件，不由 Cargo.lock 固定。UI 自有 FFI 仅用于 PID 存活的 `OpenProcess(PROCESS_SYNCHRONIZE)`、`WaitForSingleObject(0)` 和 `CloseHandle`，只能提前拒绝，不能替代 Core 的身份验证和发放许可。

npm 已装包没有 preinstall/install/postinstall；锁内唯一 `hasInstallScript` 是未装 macOS `fsevents 2.3.3`，其归档正文未在本轮审查。已装 `lightningcss` 的 prepare 为 patch-package。当前找到 6 个原生文件并记录 SHA-256，包括 Tauri CLI、Rolldown、TypeScript、Lightning CSS 和 Windows process-start-time 绑定。构建工具属于本地执行代码，不因“仅开发依赖”而免于版本固定。清单不是上游二进制可复现编译或签名认证。

## 本项目权限与信息流

三个窗口只授予 `core:event:allow-listen` 和 `core:event:allow-unlisten`；已移除包含图像路径读取等额外功能的 `core:default`。六个自有命令为 `connection`、`start_core`、`core_request`、`open_window`、`hide_monitor`、`export_history`：分别读取连接信息、启动固定 Core、转发允许列表请求、显示已建窗口、收起浮窗和导出只读审计页。导出限制在本会话固定 exports 目录，持有禁止替换的目录句柄，最多4 MiB，使用事件和解释字段白名单，不接受用户指定路径；没有 shell/fs/network 插件。实际原生负测检查图像路径读取命令和前端事件 emit 被权限层拒绝；最终结果见统一 UI 门禁的 `native-capability-denials.json`。

CSP 限本地资源及 Tauri IPC，禁止外部脚本、对象、frame；样式保留当前配置的 unsafe-inline，故不声称 CSP 已消除所有注入风险。自有请求限制 8 KiB、响应限制 4 MiB、子进程期限 35 秒，不重复发送变更请求。mutation 完成（包括结果未知）广播失效通知，遮挡/隐藏窗口立即禁许可并重新取状态；过期的在途状态响应不能重新启用许可。

此供链检查仅访问官方公共包元数据/公告，读取本项目固定依赖文件，没有读取真实 Agent 账户或已有聊天。依赖审查不会提升七款 Agent 的 L0 状态。

## 证据与结论边界

正式保存位置为 `evidence/ui-supply-chain/`：`cargo-inventory.json`、`npm-inventory.json`、`cargo-audit.json`、`npm-audit.json`、`review-metadata.json`、`official-sources.json`、两个再生成脚本、chrono 公告与依赖核对记录。锁的 SHA-256 包含在清单和审查元数据；若锁改变，旧查询不自动适用。

当前增量核查结果为：**来源、固定版本和所核完整性通过；已知漏洞 0；保留 1 项非当前 Windows 活跃依赖的维护告警；先执行后补审的过程偏差如实记录。** 未完成上游全源码审计、最终分发 SBOM/NOTICE、签名、更新撤销与降级链、全平台 FFI、性能和正式发布安全认证；这些不能从本次结果推导为完成。

官方参考（2026-12-04 实际 HTTP 200，读取状态记录于 official-sources.json）：

- Tauri capabilities：<https://v2.tauri.app/security/capabilities/>
- Tauri CSP：<https://v2.tauri.app/security/csp/>
- Cargo build scripts：<https://doc.rust-lang.org/cargo/reference/build-scripts.html>
- RustSec 公告与工具：<https://rustsec.org/>
- npm audit：<https://docs.npmjs.com/cli/v11/commands/npm-audit>
