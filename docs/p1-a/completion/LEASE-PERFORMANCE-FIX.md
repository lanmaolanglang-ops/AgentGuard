# 固定心跳期限的构建性能修复

日期：2026-12-04。已核验远端提交为 `2244e32587b7529d9ff433f0b70deeb48f18faa7`。诊断通过，完整流程仍失败；P1-A 尚无最终 PASS。

提交 `330c899be02767064274d7eee49f7d01c141e098` 的诊断 CI `47285363581` 在四个原结果用例中均未完成准备。经原认证通道返回的诊断显示：首次心跳交换 `initial_exchange`、序号 `0`、`heartbeat_timeout`，耗时分别为 2049、2007、2149、2056 ms，超过原固定 2000 ms 期限。Core 观测时 Broker 仍存活，原句柄退出码未知；不推断实际退出码 1 或 126。原始证据保存在 `.work/completion/ci-47285363581`，派生分析为 `analysis.json`。同提交本地四组通过，不能替代云端结果。完整 CI `47285363531` 由主线程主动取消以继续修复。

代码每次身份复核都重新查询进程与 token，并流式 SHA-256 整个映像。一次心跳包含至少五次完整映像哈希。本机独立微基准使用同一 16,800,256 字节程序副本、64 KiB 分块、相同源码与锁：默认 dev 五次中位 258.075 ms；仅 `sha2:0.10.9` 的 `opt-level=3` 为 12.300 ms，十次摘要均等于 Python hashlib。输入 SHA-256 为 `c82403ce56b3262e6f246a5f4cb87b2ecd0ba34e017bf25b586c1f411819c2ef`；源码、两个独立 workspace、完整命令及结果保存在 `.work/completion/hash-profile-probe`。这是缓存预热的本机微基准，不能单独证明云端全部延迟来源。

最小修复是在根 workspace 为固定 `sha2:0.10.9` 设置 package-specific dev 优化。其余 debug 配置、身份比较、所有完整哈希、1 秒心跳间隔、2 秒交换期限、120 秒绝对租约及准备/审批/进程等待期限保持原值。未增加摘要缓存、未信任对端自报身份、未改变 SQLite 编译选项。独立 UI/C2 workspace 不继承此 profile。

提交 `2244e32587b7529d9ff433f0b70deeb48f18faa7` 的诊断 CI `47288986338` 已于 2026-12-04 07:27:30 UTC 完成，9/9 PASS：原四个结果用例及心跳失联、取消、Core 运行中崩溃、Broker 重启、Worker 重启。原四组首次心跳变化如下；回复期限仍为 2000 ms，优化后各组序号为 1，错误码为空。

| 用例 | `330c899` 首次交换 | `2244e325` 首次交换 | 结果证据 |
|---|---:|---:|---|
| normal | 2049 ms | 39 ms | Worker 报告成功、退出码 0、独立 Observer sentinel 与摘要匹配，结果 succeeded |
| observer-missing | 2007 ms | 45 ms | 收到 Worker 成功报告和退出码 0，Observer 缺失，结果 unknown |
| forged-worker-success | 2149 ms | 43 ms | 收到 Worker 成功报告和退出码 0，Observer 未见启动 sentinel，结果 unknown |
| duplicate-launch | 2056 ms | 45 ms | 一次启动登记、重复启动被拒、Worker 及 Observer 证据完整，结果 succeeded |

9 组中记录的首次交换范围为 39–53 ms。正常与重复启动用例证明当前候选的收尾及结果传递路径完成；两项负例是依据缺失或冲突的 Observer 证据降为 unknown，不能再以早期 `ipc_closed` 解释其通过。成功路径不输出 `finish_elapsed_ms` 或 `worker_wait_elapsed_ms`，本轮没有这两项独立耗时。更早 `16c2bac` 的收尾断连根因未因此被追溯证明。

心跳不回复用例保留原 Broker/Worker 进程句柄并观察其退出，Core 仍存活；耗时 3028 ms 包含控制 IPC，不能写成“精确 2 秒退出”。取消、Core 崩溃和子进程重启也使用原进程句柄或对应拒绝证据，旧授权没有自动重新派发。Heartbeat 仍只证明认证连接健康，不证明 Core 业务线程进展。

诊断原始证据及派生分析位于 `.work/completion/ci-47288986338`。实际 EXE SHA-256 已核对为 `468ad36ebef458af09d3f01157d0b1e63b4d8c82e43c48332d65829c9fb793ef`。GitHub artifact ID 为 `15819051636`，API 返回 digest 为 `sha256:9dcc2cec27747fa538c27760e9107c3fcfa08f81a009ba36aed47baf992fb6c2`；下载工具直接解压，未独立重算外层 artifact ZIP 摘要。

同提交完整 CI `47288986362` 于 2026-12-04 07:35:45 UTC 以 FAILURE 结束。前 19 项门禁通过，其中完整进程套件 26/26 PASS、Observe 回归 27 项及 1,248 条 event-v2 校验通过、原生 Observe GUI 6 项通过。第 20 项 `ui-install` 的 `npm ci --ignore-scripts --offline` 报 ENOTCACHED：锁定的 `vite-8.4.1.tgz` 在离线缓存中不可用，日志指向 `C:\npm\cache`。此前在线准备步骤已安装 30 个包，但没有记录其有效缓存位置，不能断言 npm.ps1/npm.cmd 差异就是已证实根因。产品 UI 测试/构建与原生窗口、完整历史包装器、clean-room 复现均未到达。

完整流程证据位于 `.work/completion/ci-47288986362`。内部证据 ZIP `2244e32587b7-f3854bd2.zip` 的 SHA-256 为 `83f59f1da2c25beaac2386d30bb398f5508692dceb2336497850bba32d383cb8`，与旁置摘要一致，557/557 成员哈希通过且无多余成员。此流程的实际 EXE SHA-256 为 `d7cd1c57ed7f0ef54bfb33ba7e6268984ed49c0fa23c6e92b775d84414b19dd8`；它与诊断流程二进制不同，各结果分别绑定各自产物。GitHub artifact ID 为 `15818538741`，API digest 为 `sha256:596046882f8b3d53ceebc1379f2a0e36ae4d595fcff8cc5fe4a9467f64e46f8b`，外层 ZIP 未独立重算。

后续缓存准备修复在 job 环境中指定共享 `NPM_CONFIG_CACHE`，在线及紧接的离线安装统一使用 `npm.cmd` 和 `ui` 工作目录，后续验证与 clean-room 子进程继承该缓存。此修改尚无同提交完整 CI 验收证据。隐私 canary 全链仍在调试，当前工作区变化也不在上述提交证据范围内。必须冻结并提交后重新完整验证；局部诊断通过不关闭 P1-A 最终验收。
