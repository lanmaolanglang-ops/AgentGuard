# 原生命令行拒绝负例诊断

日期：2026-12-04。被测提交：`6ce55e8920d4c4b8521a81d80358936c4f30b1c2`。当前尚无完整远端 PASS，不宣布 P1-A 完成。

## 已验证结果

本地 `verify_completion.py --historical --clean-room` 完整通过，包括 26 组真实进程、Observe 27 项回归/1,248 条 Schema/6 项原生 GUI、20 项浏览器契约、4 项原生单元和 18 项产品原生 GUI。原始 S1/D/G0 包装与同 HEAD 干净 checkout 重跑通过。完整归档 `6ce55e8920d4-52f1645d.zip` SHA-256 为 `a0d3ea46f27479622f52e84c6eb08a7d38d7ec46dc4f6ea5619a308315c74b90`；独立递归校验外层 609 个清单成员、历史与 clean-room 嵌套归档通过。打包只读检查及本地候选搬迁 9 项检查通过。

本地实际 Core SHA-256：`8f81e670324d7ef18d83edd663c9ae540aefffc4e03f2b6d057cc86a586ea007`；UI：`e5ea2f4f85193d4fadcea461d6177f72449a49088b997255710c02bd8df0871c`。干净目录构建有自己的二进制摘要，不混用为上述产物。

同提交远端完整运行 `47302110394` 失败。前 27 项门禁通过；`product-gui` 中前三项原生检查（UIA 窗口身份、最小权限、实际启动 Core）通过后，在 `native-test.mjs:135` 对未信任 CLI 的 stdout 执行 JSON.parse 时出现 `Unexpected end of JSON input`。远端历史包装和 clean-room 均未执行。

远端平台 artifact `15825404842` 的完整 ZIP digest 为 `03c69cfc67128a0d92f051bacb8a09e6c2dac4a434daaba0b4fbb7b18ed231de`；内层 `6ce55e8920d4-8a93db9f.zip` SHA-256 为 `f8c89ada4dc8ecbddd96ecb86e9bceeb84927c6134cff2ec83b1556df8008664`，605 个清单成员全部核验。实际远端 Core 为 `c2f6efc6754a6ef7dc065de7c0ee27ea69c1aa938328e08ec981511b74435560`，UI 为 `00b32869b95777d41fa619deed42cc024192ec42e85f581ecb72066050007abb`。

## 诊断缺口与本次变更

失败运行没有保存该子进程的退出码、signal、spawn error 或 stdout/stderr。只能确定 stdout 未能构成完整 JSON，不能据此判定启动失败、超时、连接或 ACK 故障。后续 UI 状态仍能读取 Core，且无 pending/execution；这不是该负例已经通过的证据。窗口尺寸线索没有解释本次失败位置。

`completion-client` 在连接、请求或 ACK 返回错误时向 stderr 输出结构化错误并以 1 退出；只有全程成功后才向 stdout 打印响应。测试现改为在解析前保存 `native-untrusted-parent-attempt.json`，包含固定 status 请求、elapsed_ms、status、signal、error 和 stdout/stderr，并先执行合成秘密扫描。断言仍要求子进程正常结束、非空且可解析的响应、`ok=false` 和精确 `ui_image_mismatch`。空输出、传输失败或单纯进程退出不计作正确拒绝。

这项变更补足诊断证据，没有修复尚未定位的根因，也不改变产品身份检查、管道期限或验收范围。新提交必须继续完成完整适用验收。原始失败及本地成功证据分别保留在 `.work/completion/ci-47302110394/` 和 `.work/completion/6ce55e8920d4-52f1645d/`。

同一新建本地 UI 会话使用上述已验证二进制连续执行 20 次未信任 CLI 负例，20/20 返回明确 `ui_image_mismatch`，无重试、退出码均为 0，实际耗时 289–2300 ms，结束后该会话残留进程为 0。证据位于 `.work/completion/6ce55e8-untrusted-diagnostic-20/diagnostic-summary.json`。它没有复现远端故障，因此不以本地成功替代远端根因诊断。
