# 禁用的 typed 网络入口

冻结任务 `14-P1-DEVELOPMENT-PLAN.md` 的 I06 包含“网络代理接口”；`15-EXECUTION-BROKER-CONTRACT.md` 和 `17-WINDOWS-NETWORK-ISOLATION.md` 另要求真实请求代理验证 DNS/IP、每跳重定向、方法、正文摘要、字节/请求配额、连接池和原生权限，并将 Worker/Host 直连控制归入独立 OS 边界验证。

本轮在 `crates/core/src/completion/network.rs` 提供显式禁用的数据入口 `request(&[u8]) -> Result<Infallible, NetworkRefusal>`。输入采用冻结 `operation-v2` 和 `network.http.v1`，严格解析预算、重复键和主版本，核验两个原生许可与完整网络授权结构。即使完全合法且声称 `broker_egress`，结果仍为 `backend_unavailable`；该声明不能启用后端。非法 `os_verified` 值按冻结授权 Schema 拒绝。

返回类型不存在成功值。模块没有 DNS 解析器、socket、HTTP 客户端、进程、ledger、回调或 LaunchAuthorization 入口，不创建 Grant，不解析 DNS，不发起网络请求，不继承代理配置。固定拒绝投影不保留/回显原始 host、URL、正文或凭证，并明确 `enforcement_state=none`、请求代理不可用及 OS 隔离未验证。

2026-12-04 三项独立单元测试通过：合法网络快照始终拒绝且不提升能力；native deny/unknown 与缺失绑定字段拒绝；超预算/重复键/未知recipe/错误major与隐私canary不泄漏。首次测试曾将冻结授权不接受的 `os_verified` 误当合法值，已修正测试预期为 InvalidSnapshot，未放宽 Schema。

这是可调用的禁用接口及拒绝合同，不是 HTTP(S) 请求代理实现，不是 DNS、TLS、sink、撤销或网络隔离实验。没有成功请求路径，因此不能把上述测试记为网络配方成功执行、AT10/31/43 完整验收或 I07-B 认证。AT39 指原生审批回退，本模块的 native 拒绝只提供局部数据级负例。任何启用真实网络后端的工作仍需独立实现、授权与验证。
