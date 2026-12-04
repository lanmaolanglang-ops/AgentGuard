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

## 97e83f8 新证据及连接竞争修复

`97e83f880d575bd254349f459de475bfea7d9700` 本地完整 32 门禁及干净目录复跑通过；归档 SHA-256 为 `086c74e5e69fd90823f97aa58e5cd210e2ac106018a65841c58e67a2d7d39608`，主包 610、clean-room 603、历史包 247 个清单成员独立核验通过。同提交远端 `47307641864` 仍在原生负例失败：新记录显示 10,189 ms、exit 1、stdout 为空、stderr 为 `control_connect`。它尚未发送请求正文，也未到父映像拒绝判断。平台 digest 为 `f192d35c12ed3401a561eb6f56b965448277198aab7bc40d9a94a034960766d0`，内 ZIP SHA-256 为 `da6f92d27591a7ff73660da1a67eaae5e594efa89c6a8805e737637499dc4092`，606 个成员核验通过。历史包装和 clean-room 在该远端运行中未执行。

已在本地旧二进制复现连接竞争缺陷：8 个同时开始的真实只读 status 客户端中，5 个分别约 184/2164/4181/6187/8198 ms 成功，3 个约 10,120 ms 后返回 `control_connect`。控制服务器每接收一个客户端就发布新管道地址，但旧客户端会在已经退役的地址上等待到单次 2 秒超时才重读清单；竞争时不断错过新地址。该机制可解释已复现的本地失败；旧远端错误合并了底层原因，不能声称它已单独证明每次远端失败的具体时序。

修复仅改变控制连接建立：单次打开失败后每 15 ms 重读清单，继续使用原身份/主体/PID/映像/hello 检查、10 秒建立预算和每次不超过 2 秒的握手预算；Broker/Worker 的原连接等待保留。请求正文仍只发送一次，结果未知时不重放。失败时只追加固定错误代码、次数和耗时诊断，不记录请求内容或路径。同步 OS 查询及散列不能被 Tokio 硬抢占，但循环及成功出口会检查期限，过期后不发送请求。

清单读取使用稳定读句柄并允许原子替换，继续禁止原位写入，以免并发读取阻止 Core 发布下一个地址。两项回归分别验证：真实 request 读到退役地址后转向新地址且只发送一次正文/ACK；持有旧快照时可发布新快照、旧句柄内容不变且原位写入失败。第一项在旧实现中因 1.5 秒超时失败，修复后通过。

修复工作区的专项结果：两项新 Rust 回归、严格 workspace Clippy、27 项打包覆盖合同及 13 项打包单测通过；新增真实连接竞争组与原协议负例组通过，8 个客户端均成功且实际耗时 167–808 ms，账本无变化/无 Launch、Core 正常退出。原生 18 项在连接重试初版修复上通过；增加清单共享修复后的最终源码仍须重新冻结提交并完整本地/远端验收。原本 26 个进程组全部保留，当前完整验收要求新增为 27 组，旧证据不回填新覆盖。
