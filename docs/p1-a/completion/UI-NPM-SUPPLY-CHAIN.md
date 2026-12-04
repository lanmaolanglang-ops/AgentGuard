# UI npm 依赖只读清点

日期：2026-12-04。范围：当前 `ui/package.json`、`ui/package-lock.json` 和本机已安装包的元数据、许可证文件及原生二进制。此步骤不执行安装脚本、不导入包、不更新依赖。已知漏洞查询由独立供应链报告记录，不以清点代替漏洞或发布审查。

## 核验结果

锁文件共有 **85** 个依赖包，Windows 当前安装 **30** 个，其余 **55** 个为未安装的可选平台包。9 项直接依赖均为精确版本。85 项 `resolved` 均来自 `registry.npmjs.org`，全部具有 SHA-512 SRI；已安装包的 manifest 版本与锁一致，没有缺失完整性字段或版本失配。清点仅记录 SRI，不将它等同于本次独立下载归档比对。

| 直接依赖 | 固定版本 | 用途 |
|---|---|---|
| @tauri-apps/api | 2.13.0 | 前端与 Tauri 命令通信 |
| react / react-dom | 19.3.1 / 19.3.1 | 产品界面 |
| @tauri-apps/cli | 2.13.0 | 桌面构建工具 |
| @types/react / @types/react-dom | 19.3.3 / 19.3.0 | 构建期类型 |
| @playwright/test | 1.65.2 | 浏览器交互验证 |
| typescript | 7.0.2 | 类型检查 |
| vite | 8.4.1 | 前端构建和本地开发服务 |

锁内许可证声明计数：MIT 33、Apache-2.0 25、Apache-2.0 OR MIT 13、MPL-2.0 12、ISC 1、BSD-3-Clause 1。MPL-2.0 来自 lightningcss 及其可选平台绑定；其余声明和可得 LICENSE/NOTICE 文件摘要逐包保存在机器清单。本步骤不做法律合规判定，也不替代最终发布包的第三方声明与源码提供义务复核。

## 安装脚本与原生代码

锁文件只有可选 macOS 包 `fsevents@2.3.3` 标识 `hasInstallScript=true`，本机未安装，因此未检查其归档脚本正文。30 个已安装 manifest 没有 preinstall/install/postinstall；`lightningcss@1.33.0` 有 `prepare: patch-package`。统一复现采用 `npm ci --ignore-scripts`，不因 manifest 中有脚本就宣称该脚本已运行。

本机发现 **6** 个原生文件，均已记录大小和 SHA-256：

| 包 | 原生文件 | 边界 |
|---|---|---|
| @rolldown/binding-win32-x64-msvc 1.3.4 | rolldown-binding.win32-x64-msvc.node | 前端构建工具的 Node 绑定 |
| @tauri-apps/cli-win32-x64-msvc 2.13.0 | cli.win32-x64-msvc.node | 桌面构建工具的 Node 绑定 |
| @typescript/typescript-win32-x64 7.0.2 | lib/tsc.exe | 类型检查原生程序 |
| lightningcss-win32-x64-msvc 1.33.0 | lightningcss.win32-x64-msvc.node | CSS 构建期原生绑定 |
| napi-windows-process-start-time 0.1.0 | x64 与 arm64 两个 process-start-time.node | Windows 进程创建时间查询绑定；本机不因此声称运行过 arm64 文件 |

这些摘要用于固定当前文件，不提供上游可复现编译、签名或安全认证。项目根 scripts 为 `dev`、`build`、`test`、`tauri`，构建及测试调用仍由统一门禁明确执行；本清点没有执行它们。未安装平台包仅有锁元数据，其内部源码、原生文件及生命周期脚本不在本轮正文审查范围。

## 可复核证据

- `.work/completion/ui-supply-chain/npm-inventory.json`：85 项完整源、版本、SRI、许可证、安装状态、脚本与6个原生文件摘要。
- `.work/completion/ui-supply-chain/inventory_npm.py`：只读再生成脚本。
- `ui/package.json` 和 `ui/package-lock.json`：有效依赖入口；两个文件 SHA-256 写入机器清单。

清点结论：**PASS（固定版本、来源与本机元数据一致性）**。本步骤不单独关闭 I20-A 新增依赖审查，不授予真实 Agent、Windows 隔离或正式发布资格；这些判断还需合并已知漏洞查询、Cargo/FFI 审查和同一候选版本的构建证据。
