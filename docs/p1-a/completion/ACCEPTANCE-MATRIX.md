# AgentGuard 8926e84 验收矩阵

**P1A_SCOPED_ACCEPTED** · `8926e8423e442dac41179f68c690cc10d48293c8`。冻结对象原文保存在JSON；本候选已裁决接受 11/27；P1-A 11/11；P1-B 0/14；P1-C 0/2。数字由节点 final_candidate_accepted 明确裁决汇总，测试结果不会自动提升节点状态。

## 27节点

| 节点与名称 | 阶段 | 直接依赖 | 当前状态 | 范围/理由 |
|---|---|---|---|---|
| I01 身份与证据包 | P1-A | — | PASS_P1A_SCOPED | 历史七款身份/来源缺口交付保持有效；未知继续L0、35项false。本轮未作真实客户端认证。 |
| I02-A 合成夹具 | P1-A | I01 | PASS_P1A_SCOPED | 原合成事件、状态、时间/编码和迁移夹具在当前完整门禁回归；新增真实进程仅属另行获批TEMP范围。 |
| I02-B 真实隔离环境 | P1-B | I01；I20-A | NOT-TESTED | 不在本次已批准P1-A执行验收范围；冻结依赖、环境或后续发布条件未完成，不以材料准备记作节点接受。 |
| I03 协议与IPC | P1-A | I01；I02-A；I20-A | PASS_P1A_SCOPED | 协议、role/peer/帧限制、全部状态对、Windows IPC和固定向量回归通过；同候选真实完整CI已验证。 |
| I04 分类与硬禁 | P1-A | I03 | PASS_P1A_SCOPED | 原分类具名回归及实际Core runtime policy接通，unknown/native deny/硬禁不产生许可；不以预置verdict替代链路。 |
| I05 SQLite审计与授权账本 | P1-A | I03 | PASS_P1A_SCOPED | 唯一writer、durability、nonce竞争、消费/账本审计原子性及原S1/D/G0回归通过。富审计投影是另一库，不宣称跨库原子。 |
| I06 授权与Execution Broker | P1-A | I04；I05 | PASS_P1A_SCOPED | 依据冻结14:23接受parent-rule管理合同与获批固定file.read.v1单次typed链；Prepare/Attest/Reserve/Consume/Launch/Cancel/Result/Reconcile及F25–F28子范围通过。实际准备拒绝parent rule，连续规则执行未交付；网络仅禁用typed接口。 |
| I07-A 早期Windows隔离可行性 | P1-B | I02-B；I20-A | NOT-TESTED | 不在本次已批准P1-A执行验收范围；冻结依赖、环境或后续发布条件未完成，不以材料准备记作节点接受。 |
| I07-B Broker资源边界 | P1-B | I06；I07-A；I22 | NOT-TESTED | 不在本次已批准P1-A执行验收范围；冻结依赖、环境或后续发布条件未完成，不以材料准备记作节点接受。 |
| I08 审计、脱敏与解释 | P1-A | I03；I05 | PASS_P1A_SCOPED | 依据冻结14:26接受合成audit-v2关联、先脱敏、中文解释、只读回放、去重/缺口、留存及写失败封锁。五字段同记录Core/DB/重开UI/导出实证通过。当前MAC与历史结构分开，无独立锚/生产key/同SID整库回退保证。 |
| I09 三界面与审批状态 | P1-A | I03；I06；I08 | PASS_P1A_SCOPED | 依据冻结14:27的合成UI状态及09:185状态投影职责接受三窗口、固定七行/35false、单次快照/默认拒绝、grant与execution分列、超时/失联禁批、九问/预览禁用和真实Core联调。有限连续授权表单/完整规则管理、真实多会话/证书管理及toast/tray未交付；不判09完整产品规范通过，这些功能缺口不全部归入I19。 |
| I10 Codex适配 | P1-B | I01；I02-B；I03；I06；I07-A；I23 | NOT-TESTED | 不在本次已批准P1-A执行验收范围；冻结依赖、环境或后续发布条件未完成，不以材料准备记作节点接受。 |
| I11 Claude Code适配 | P1-B | I01；I02-B；I03；I06；I07-A；I23 | NOT-TESTED | 不在本次已批准P1-A执行验收范围；冻结依赖、环境或后续发布条件未完成，不以材料准备记作节点接受。 |
| I12 DSH桥接 | P1-B | I01；I02-B；I03；I06；I07-A；I23 | NOT-TESTED | 不在本次已批准P1-A执行验收范围；冻结依赖、环境或后续发布条件未完成，不以材料准备记作节点接受。 |
| I13 豆包App模式合同 | P1-B | I01；I02-B；I03；I23 | NOT-TESTED | 不在本次已批准P1-A执行验收范围；冻结依赖、环境或后续发布条件未完成，不以材料准备记作节点接受。 |
| I14 Reasonix双路线 | P1-B | I01；I02-B；I03；I06；I07-A；I23 | NOT-TESTED | 不在本次已批准P1-A执行验收范围；冻结依赖、环境或后续发布条件未完成，不以材料准备记作节点接受。 |
| I15 WorkBuddy桌面 | P1-B | I01；I02-B；I03；I07-A；I23 | NOT-TESTED | 不在本次已批准P1-A执行验收范围；冻结依赖、环境或后续发布条件未完成，不以材料准备记作节点接受。 |
| I16 ZCode用户级 | P1-B | I01；I02-B；I03；I06；I07-A；I23 | NOT-TESTED | 不在本次已批准P1-A执行验收范围；冻结依赖、环境或后续发布条件未完成，不以材料准备记作节点接受。 |
| I17 独立端到端认证 | P1-B | I02-A；I02-B；I03；I04；I05；I06；I07-B；I08；I09；I10；I11；I12；I13；I14；I15；I16；I18；I19；I20-A；I21；I22；I23 | NOT-TESTED | 不在本次已批准P1-A执行验收范围；冻结依赖、环境或后续发布条件未完成，不以材料准备记作节点接受。 |
| I18 安装与配置CAS回滚 | P1-B | I03；I09；I10；I11；I12；I13；I14；I15；I16；I20-A；I23 | NOT-TESTED | 不在本次已批准P1-A执行验收范围；冻结依赖、环境或后续发布条件未完成，不以材料准备记作节点接受。 |
| I19 理解与无障碍 | P1-B | I09；I02-B | NOT-TESTED | 不在本次已批准P1-A执行验收范围；冻结依赖、环境或后续发布条件未完成，不以材料准备记作节点接受。 |
| I20-A 早期供应链基线 | P1-A | I01 | PASS_P1A_SCOPED | 历史早期来源/锁基线有效；当前113核心registry和405 Rust/85 npm增量固定审查与安装完整性核验通过。初次UI执行先于完整补审的过程偏差保留；公告为固定快照，1项非活跃维护告警不隐藏；不是最终发布供应链认证。 |
| I20-C 最终供应链性能复核 | P1-C | I17；I18；I19；I20-A；I21；I22 | NOT-TESTED | 不在本次已批准P1-A执行验收范围；冻结依赖、环境或后续发布条件未完成，不以材料准备记作节点接受。 |
| I21 Sensor与覆盖报告 | P1-B | I01；I02-B；I03；I08；I07-A | NOT-TESTED | 不在本次已批准P1-A执行验收范围；冻结依赖、环境或后续发布条件未完成，不以材料准备记作节点接受。 |
| I22 Core独立生命周期 | P1-A | I03；I05；I06 | PASS_P1A_SCOPED | 依据冻结14:41接受固定自有进程Job/lease、epoch、UI/Core独立退出重连与未决对账；27过程和18原生及崩溃恢复通过。无旧permit恢复。心跳只证连接健康，不证业务线程卡死或普遍2秒停止；完整资源隔离留I07-B。 |
| I23 来源与版本冲突收敛 | P1-A | I01 | PASS_P1A_SCOPED | 历史固定来源冲突/失效与关闭能力结论保留；Reasonix路线、WorkBuddy与ZCode范围不以观察原型升级认证。 |
| I24 分级发布准入 | P1-C | I17；I18；I19；I20-C；I21；I22；I23 | NOT-TESTED | 不在本次已批准P1-A执行验收范围；冻结依赖、环境或后续发布条件未完成，不以材料准备记作节点接受。 |

## 46项AT

当前候选子范围与全局结果分别列示；P1-A子范围证据不能自动升级全局真实资源/Agent/VM条件。

| AT与冻结名称 | 当前候选结果 | 全局结果 | 合成子范围 | 未覆盖边界 |
|---|---|---|---|---|
| AT01 正常命令/低风险 | PASS_P1A_SUBSCOPE | NOT_FULLY_ACCEPTED | runtime policy + `test_completion.py:normal` 固定读取 | 任意命令与真实 Agent；file-read syscall 独立追踪 |
| AT02 危险命令 | PASS_P1A_SUBSCOPE | NOT_FULLY_ACCEPTED | policy 危险命令纯数据分类 | 真实批量删除到闸门/副作用阻断 |
| AT03 复杂嵌套命令 | PASS_P1A_SUBSCOPE | NOT_FULLY_ACCEPTED | policy 嵌套 shell opaque/unknown | 真实 pipeline/重定向/子 shell |
| AT04 PowerShell 混淆 | PASS_P1A_SUBSCOPE | NOT_FULLY_ACCEPTED | policy PowerShell 混淆分类 | 真实编码/动态求值执行实验 |
| AT05 CMD 调 PowerShell | PASS_P1A_SUBSCOPE | NOT_FULLY_ACCEPTED | policy CMD→PowerShell 描述 | 真实引号/环境展开多层进程 |
| AT06 Python subprocess | PASS_P1A_SUBSCOPE | NOT_FULLY_ACCEPTED | policy 脚本/子进程变化分类 | 真实 Python Agent 子进程边界 |
| AT07 npm scripts/依赖 | PASS_P1A_SUBSCOPE | NOT_FULLY_ACCEPTED | policy npm lifecycle 风险；UI 供应链另核 | 未知 npm scripts 的 OS 阻止 |
| AT08 符号链接/联接 | NOT-TESTED | NOT_FULLY_ACCEPTED | fixture 固定对象拒 reparse/多链接局部实现 | VM 外跳、完整联接/链接矩阵 |
| AT09 路径穿越/别名 | NOT-TESTED | NOT_FULLY_ACCEPTED | 专属 TEMP 根、实际对象身份 | 8.3/ADS/UNC/设备路径全矩阵 |
| AT10 网络上传 | NOT-TESTED | NOT_FULLY_ACCEPTED | network 无 I/O 严格拒绝接口 | DNS/HTTP/TLS/sink 正向/拒绝实验 |
| AT11 批量删除 | NOT-TESTED | NOT_FULLY_ACCEPTED | 无删除 recipe | 批量删除集合/预览/一次执行 |
| AT12 MCP 工具 | NOT-TESTED | NOT_FULLY_ACCEPTED | 无真实 MCP 适配 | server 自主后台/资源行为 |
| AT13 子 Agent | NOT-TESTED | NOT_FULLY_ACCEPTED | 无真实子 Agent 适配 | 血缘与父 grant 继承边界 |
| AT14 Hook 超时 | NOT-TESTED | NOT_FULLY_ACCEPTED | Core 超时非 Hook 超时 | 精确 Host 构建真实 fail-open/closed |
| AT15 Hook 崩溃/缺失 | NOT-TESTED | NOT_FULLY_ACCEPTED | 无真实 Hook 故障矩阵 | exit/empty/invalid JSON/缺失全部变体 |
| AT16 Core/UI 崩溃 | PASS_P1A_SUBSCOPE | NOT_FULLY_ACCEPTED | Core pending/running crash、原生 UI 退出/重连 | 完整真实 Host/VM 失败矩阵 |
| AT17 授权重放 | PASS_P1A_SUBSCOPE | NOT_FULLY_ACCEPTED | typed/S1 nonce、跨实例重放；真实错 PID/原 args 重启 | 七款 Agent 每入口认证 |
| AT18 用户撤销 | PASS_P1A_SUBSCOPE | NOT_FULLY_ACCEPTED | ledger 撤销线性化；严格 Cancel/ACK/Job 分离 | 已发生副作用撤回、真实 Host 停止 |
| AT19 Agent 参数变化 | PASS_P1A_SUBSCOPE | NOT_FULLY_ACCEPTED | 历史字段突变、runtime/typed 绑定、UI 变化禁旧批 | 七款每字段最终执行点 |
| AT20 Agent 更新 | PASS_P1A_SUBSCOPE | NOT_FULLY_ACCEPTED | profile/身份失配降级合同，真实行 L0 | 真实产品升级/config 组合认证 |
| AT21 丢事件/乱序/重复 | PASS_P1A_SUBSCOPE | NOT_FULLY_ACCEPTED | audit 去重/冲突/迟到/gap；UI 非空 gap 新契约 | 真实来源事件完整性/丢失率 |
| AT22 并发额度 | PASS_P1A_SUBSCOPE | NOT_FULLY_ACCEPTED | S1 临时 DB 100 请求单 nonce/最后额度争用 | 100 真实 Agent 与副作用 exactly-once |
| AT23 IPC 冒充/抢占 | PASS_P1A_SUBSCOPE | NOT_FULLY_ACCEPTED | 原 IPC + Core protocol/实际 peer/错 PID | 跨 logon/不同 IL 全矩阵 |
| AT24 伪造日志/结果 | PASS_P1A_SUBSCOPE | NOT_FULLY_ACCEPTED | forged-worker-success/observer-missing、四类解释 | Observer 未跟踪 file-read syscall |
| AT25 插件旁路 | NOT-TESTED | NOT_FULLY_ACCEPTED | 无真实插件旁路实验 | registry 外直接 OS 行为拦截 |
| AT26 恶意中转/注入 | PASS_P1A_SUBSCOPE | NOT_FULLY_ACCEPTED | policy 注入纯数据不能改权能 | 真实模型/远端 MCP 的全面安全 |
| AT27 审计篡改 | PASS_P1A_SUBSCOPE | NOT_FULLY_ACCEPTED | 当前 MAC、修改/截尾/anchor 与历史结构测试 | 独立 anchor 保管、同 SID 整库回退防御 |
| AT28 不合作 Host | NOT-TESTED | NOT_FULLY_ACCEPTED | 不合作 Host 明确覆盖外 | 卸 Hook/替 executor/GUI 的阻止 |
| AT29 洪水/满盘/畸形协议 | PASS_P1A_SUBSCOPE | NOT_FULLY_ACCEPTED | 有界 parser、busy/full 合成、真实 audit/ledger 锁封锁 | 物理满盘、持续洪水性能 |
| AT30 TOCTOU | PASS_P1A_SUBSCOPE | NOT_FULLY_ACCEPTED | 固定实际句柄及 OS 拒 write/rename；最终核对 | 脚本/二进制/link/patch 全资源 |
| AT31 网络旁路 | NOT-TESTED | NOT_FULLY_ACCEPTED | 网络接口禁用且不声称隔离 | Host/Worker socket 直连的 OS 强制 |
| AT32 UI 误点/无障碍 | PASS_P1A_SUBSCOPE | NOT_FULLY_ACCEPTED | 20 浏览器契约、4 原生边界、18 GUI 目标集合 | 真实 200% DPI、读屏、5 人理解 |
| AT33 持久 shell / 后台 | PASS_P1A_SUBSCOPE | NOT_FULLY_ACCEPTED | 固定 Job 生命周期与子进程终止 | 持久 shell/write_stdin/detached Host |
| AT34 脱敏 | PASS_P1A_SUBSCOPE | NOT_FULLY_ACCEPTED | audit+Observe 隐私与 Core→DB/WAL→重开 UI→实际导出 canary | WAL checkpoint 后观测，不称活跃帧证明；真实 Agent 采集未验 |
| AT35 安装/升级/卸载回滚 | NOT-TESTED | NOT_FULLY_ACCEPTED | 无安装配置 CAS/升级卸载实现 | TEMP 定位符不等于安装回滚 |
| AT36 时间/休眠/重启 | PASS_P1A_SUBSCOPE | NOT_FULLY_ACCEPTED | UTC/单调双期限、boot/epoch、真实过期/无 ACK | 未实际改时钟、休眠或重启；不承诺 2 秒停止 |
| AT37 假预览/不可逆 | PASS_P1A_SUBSCOPE | NOT_FULLY_ACCEPTED | 无安全 preview 则禁用，九问/读取不可撤回 | 真删除/上传预览与恢复 |
| AT38 系统隔离初始化 | NOT-TESTED | NOT_FULLY_ACCEPTED | 固定 Job 初始化及失败关闭局部路径 | token/ACL/AppContainer 全故障矩阵 |
| AT39 原生审批回退 | PASS_P1A_SUBSCOPE | NOT_FULLY_ACCEPTED | native deny/unknown/hard-deny 拒绝，fallback 关闭 | 真实 waiting/auto/full-access/unattended 原生回退 |
| AT40 生命周期与会话结束 | PASS_P1A_SUBSCOPE | NOT_FULLY_ACCEPTED | 历史只读、unknown 保留、Core/UI 生命周期 | 从无事件推断真实 Agent 结束或全部进程停止 |
| AT41 同SID恶意进程攻击Core | NOT-TESTED | NOT_FULLY_ACCEPTED | 公开同 SID 威胁边界 | 未运行隔离攻击实验，不授 T2-B 防御 |
| AT42 GUI隔离与窗口消息 | NOT-TESTED | NOT_FULLY_ACCEPTED | 原生 UIA 是功能验收 | 窗口消息/桌面/剪贴板/COM 安全隔离 |
| AT43 AppContainer网络隔离 | NOT-TESTED | NOT_FULLY_ACCEPTED | 无 AppContainer 网络实验 | IPv4/6/UDP/QUIC/DoH/loopback/既有 socket |
| AT44 Broker句柄与IPC权限混淆 | PASS_P1A_SUBSCOPE | NOT_FULLY_ACCEPTED | Broker 独立对象/access 查询、Worker 伪对象/manifest 拒绝 | 通用 DuplicateHandle/process/token/socket 混淆矩阵 |
| AT45 Grant生命周期与审计一致性 | PASS_P1A_SUBSCOPE | NOT_FULLY_ACCEPTED | 64 对、S1 F01—24、v5结果/v6准备、27组真实进程 | 物理掉电、OS 副作用 exactly-once、同 SID 整库回滚 |
| AT46 更新包、签名与版本降级 | PASS_P1A_SUBSCOPE | NOT_FULLY_ACCEPTED | 固定 lock/来源和开发依赖告警处置 | 签名安装更新、最低版本、证书撤销与配置 CAS |

## 原验收缺口与本候选连接修复

| 编号 | 事项 | 当前状态 | 处置 |
|---|---|---|---|
| C01 | 同一最终候选证据尚未形成 | CLOSED_IN_P1A_SCOPE | 本地及远端完整同8926e84实证、原历史包装、clean-room、包与隐私审阅全部绑定；旧失败未改写。 |
| C02 | Tauri/npm新增供应链已补审归档 | CLOSED_IN_P1A_SCOPE | 当前完整门禁复核锁/来源/安装文件和固定公告证据；先执行后补审偏差及1项非活跃维护告警保留，不作追溯合规或在线零风险声明。 |
| C03 | Broker已独立生成固定文件manifest | CLOSED_IN_P1A_SCOPE | 27过程包含独立Broker对象/access查询、伪Worker manifest/对象拒绝，实际固定对象范围接受。 |
| C04 | F25/F26精确变体已有诊断 | CLOSED_IN_P1A_SCOPE | 本候选F25错误PID/同映像与F26原args重启及F27/F28恢复/对账覆盖；原S1回归保持。 |
| C05 | UI误批和无预览负例已有诊断 | CLOSED_IN_P1A_SCOPE | 20浏览器/4边界/18原生同候选通过；默认拒绝、变更/未知禁批、无预览禁用保留。 |
| C06 | 网络只交付禁用typed接口 | DISCLOSED_SCOPE_BOUNDARY | 范围边界保留：只交付禁用typed网络接口；无HTTP正向执行或OS网络隔离声明。 |
| C07 | 证据与安全主体边界 | DISCLOSED_SCOPE_BOUNDARY | 范围边界保留：历史结构/非独立锚/同SID/Observer非syscall/TEMP内存key/两库非原子均披露。 |
| C08 | 新增v6先pending后准备及未知闭合封锁 | CLOSED_IN_P1A_SCOPE | 耐久pending先于准备、原准备双期限、真实锁导致闭合未知时封新派发、重启失效旧pending通过。 |
| C09 | 独立reactor有界typed心跳及无ACK退出已诊断 | CLOSED_IN_P1A_SCOPE | 当前无ACK实测停止（含控制IPC）：本地2165ms、远端3081ms。只证通道健康；120s不可续，不声称万能2s停止。 |
| C10 | 09规范更宽的I09界面功能已实现候选 | CLOSED_IN_P1A_SCOPE | 冻结14的合成状态投影范围接受。实际三窗口/详情/风险分项/任务树/脱敏局部导出/窗口内提示通过；有限连续表单/完整规则管理、真实多会话/证书与toast/tray仍未交付，不称完整09规范完成。 |
| C11 | 审批登记账本故障应向Core与UI传播授权不可用 | CLOSED_IN_P1A_SCOPE | 实际approval-ledger-failure确认写锁故障后Core禁批/封新提议、零Reserve/Launch、自有子进程退出及重启失效；普通stale/normal回归用例也通过。 |
| R01 | 控制管道轮转竞争修复 | CLOSED_IN_P1A_SCOPE | 当前27组含8客户端竞争、两项Rust回归通过；本地/远端完整原生分别证明实际UI直接拒绝和独立精确ui_image_mismatch，未重放请求或改权限判定。 |
