# P1-B 前置盘点与 D01–D05 决策材料

本次仅完成只读准备，结论为 **LIMITED-GO（材料准备）**。**I02-B、I07-A 尚未正式验收，均为 NOT-TESTED**。没有已验证的 Windows VM 快照/重置演练证据，因此目前不能开展依赖回滚隔离的危险测试，也不能把 P1-A 的临时夹具、Job 生命周期或 L0 UI 当成 Windows 隔离证书。

盘点时间：2026-12-04 11:58:12（Asia/Shanghai）。机器数据与查询范围见同目录 `P1B-PREFLIGHT.json`。查询采用本机 CIM、命令解析、服务和卸载条目元数据、Appx/npm 包元数据，以及限定仓库证据文件名搜索。未启动真实 Agent、未读取账户/日志/配置秘密，未安装软件、启用 Windows 功能、创建 VM、改防火墙、服务、凭证、ACL 或安全主体。

## 当前环境实证

| 项目 | 实测结果 | 可据此作出的判断 |
|---|---|---|
| 系统 | Windows 11 家庭版中文版，10.0.26200，x64；本次进程不具备管理员组的提升令牌 | 仅确认本机当前状态；未取得管理员配置授权 |
| CPU/内存 | i9-14900HX，24 核/32 逻辑处理器；物理内存约 15.73 GiB，查询时可用约 4.45 GiB | 并行工程负载下内存余量有限，不能直接承诺完整 Windows VM 的可用性 |
| 存储 | C: 空闲约 184.71 GiB；D: 空闲约 324.11 GiB，均 NTFS | 有磁盘空间候选，未选定 VM 位置、配额或镜像 |
| 虚拟化字段 | Win32_ComputerSystem.HypervisorPresent=true；CPU 三个虚拟化能力字段为 false | 保留字段差异，不据此认定固件关闭，也不把 hypervisor 存在当作可管理测试 VM |
| Windows 功能 | 查询返回 VirtualMachinePlatform、HypervisorPlatform、WSL，InstallState 均为原始值 2 | 未做功能启用；本次记录保留原始状态码，不推导已就绪 |
| 管理能力 | 未解析到 Get-VM、Get-VMSnapshot、Checkpoint-VM、Restore-VMSnapshot、VBoxManage、vmrun、QEMU、docker、WindowsSandbox；找到 wsl.exe | PATH 中存在 wsl.exe 不等于已安装测试发行版或可回滚 Windows 客体；没有启动它 |
| 已安装产品/服务 | 限定 VMware/VirtualBox/Hyper-V/Docker/QEMU/UTM 卸载条目查询及相关服务查询均无结果 | 只表示本次查询未发现，不能排除非标准目录中的手工安装 |
| VM/快照清单 | Hyper-V 查询命令不可用，未取得 VM、checkpoint 或恢复记录 | 回滚实证缺失；没有“快照存在”或“恢复通过”的声明 |

2026-11-06 I01 记录的 Codex App 版本为 26.1029.7803.0；本次 Appx 元数据为 **26.1123.13983.0**，旧清单不能作为当前冻结版本。当前 npm manifest 标识 Codex CLI **0.159.2**、Claude Code **2.1.332**；已记录 manifest 和入口 wrapper SHA-256，但没有执行程序或核验完整传递二进制、provider/config/profile。因此它们仅是后续版本冻结候选，仍为 L0。

## I02-B / I07-A 尚缺的可审查交付

I02-B 的直接依赖为 I01、I20-A；I07-A 的直接依赖为 I02-B、I20-A。P1-A 统一工程通过自身回归不能替代这些门禁。

| 条件 | 当前证据 | 进入实际实验前需补齐 |
|---|---|---|
| 可回滚 Windows 客体 | 未发现管理能力或已验快照 | 明确 VM 产品/镜像来源及签名、授权范围、资源配额、无用户共享目录/凭证；创建基线快照并实测恢复 |
| reset 闭环 | 仓库搜索只发现源代码快照及 SQLite migration rollback | 对允许的合成文件写入、进程、服务/网络临时状态逐项独立记录，恢复后逐项比对；代码或数据库回滚不能冒充 VM 回滚 |
| 受控目标 | P1-A 固定读取临时 `input.txt` 及哨兵 | 在客体内登记专属目标树、假秘密、受控 sink、版本化操作集和销毁流程，不带入宿主用户目录 |
| 独立取证 | P1-A observer 是实际独立进程，但只核哨兵/固定摘要等有限事实 | 客体/外部受控 sink 的成功对照、拒绝对照、时间与进程身份关联、缺失证据标记；未实证的系统调用和资源边界保持 unknown |
| Windows 隔离 | 当前没有 ISO01–07 功能/拒绝对照报告 | 在获批回滚环境内执行冻结 PoC，覆盖 token/句柄/桌面/COM/网络；失败不回退为无隔离执行 |
| 真实 Agent profile | 本机候选版本元数据已更新 | 完整 client/runtime/provider/adapter/config/hash 固定，明确入口、排除项及原生执行是否真正被替换；需 D04 路线决定 |

## D01–D05 待负责人决定的具体内容

以下选项沿用冻结 `P0.1-DECISION-LOG.md`；本材料没有关闭任何决策，也没有新增部署授权。S2–S4 批准明确仅覆盖临时合成夹具，不能扩展为 P1-B 决策批准。

| 决策 | 本轮新增事实 | 可供审阅的建议与待定选择 | 关闭所需证据 |
|---|---|---|---|
| D01 安全主体/T2-B | Core/Broker/Worker 为同用户受控进程，尚无独立安全主体；本次非提升令牌 | 保持普通用户部署的现有限制；先在 VM 刻画同 SID 边界。若选择服务账户或整体 VM，另列安装/IPC/更新/恢复成本及批准范围 | AT41 对照；负责人选择主体与公开承诺。Job、DACL、DPAPI 均不作为同 SID 全面防御证明 |
| D02 网络强制 backend | 无获批网络规则或 WFP/Firewall 实测；本轮文件 recipe 不提供网络边界 | 比较无直接网络能力 Worker + typed Network Broker 与其他冻结候选；本轮不选择/配置系统策略 | NEXP01–06、AT43/44、双栈/UDP/loopback/代理/既有连接等旁路实测及权限记录 |
| D03 GUI/COM/桌面 | 当前主界面/审批/浮窗是普通桌面产品 UI；不等于隔离 GUI PoC | 保留当前 UI，独立评估受限桌面/window station 或 VM；共享剪贴板/UIAccess/COM 放宽需要单独选择 | ISO04/05/06 合法功能与拒绝对照、AT42、七款各自兼容范围 |
| D04 首个真实 B 委托 | Codex CLI 0.159.2、Claude Code 2.1.332 是可冻结的本机元数据候选；Observe 只有合成/明确导入观察证据 | 提交两个候选的入口替换可行性材料，先限定结构化 file.read.v1；负责人选择产品/profile。任意 shell、持续 stdin、延后自动认领保持未选定 | 本机固定构建的 prepare/替换原生执行/最终参数/一次 nonce/断线重提议测试，AT17/19/30/44/45；明确排除不具最终点的入口 |
| D05 key/反回退/锚点 | 本轮 key 只在内存；历史审计明确 structure-only；ledger fence 是同用户本地文件 | 继续使用合成 key 轮换工程；生产持久化、独立主体/外部锚点或硬件候选需要明确成本/恢复选择 | AT27/36/41/46、旧 key 停用/整体回退/离机 checkpoint 保管和最低版本策略。普通文件 fence 不构成独立抗回滚锚 |

负责人确认时应记录：选择的方案、目标机器/客体、具体允许操作、凭证和共享目录隔离、资源与回滚责任、明确排除项、证据目录及日期。未确认前仍可推进只读材料和纯合成工程；本次不启动需要这些决定的系统变更或危险测试。

证据入口：`docs/p0.1/14-P1-DEVELOPMENT-PLAN.md`、`P0.1-DECISION-LOG.md`、`19-WINDOWS-ISOLATION-POC.md`、`docs/p1-a/evidence/I01/`、`docs/p1-a/completion/S2-S4-OWNER-APPROVAL.md`。本次本机查询脚本保存在开发证据目录 `.work/completion/p1b-inventory.ps1`；无全盘 VM 镜像扫描、无 VM 启动、无重置实操，范围缺口如上保留。
