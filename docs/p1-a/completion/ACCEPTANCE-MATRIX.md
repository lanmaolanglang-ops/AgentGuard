# P1-A 验收映射审计草案

**NOT FINAL · 2026-12-04 · 最终提交、统一证据 SHA-256、干净 checkout 与当前 CI 均待验。**

冻结计划共有27节点、117条直接依赖与46项AT：P1-A 11项、P1-B 14项、P1-C 2项。7项历史节点已验收；I06/I08/I09/I22为集成候选，本表不新增正式通过节点。节点计数不换算工程完成百分比，不合并单元测试、过程组和GUI步骤作为完成率。真实七款Agent仍L0，35个能力标志均false。

## 当前证据及失败记录

- 早期进程18/19组通过，protocol断言未接纳Windows233；第二轮又发现JSON/进程输出提取缺陷。第三轮protocol、同映像错误PID及Broker/Worker原始args重启三组通过。早期失败保留。
- Broker独立对象/句柄查询已实现，正常及伪造Worker manifest、对象两项拒绝诊断通过。
- process-v6-full-1完整24组过程诊断通过；最新套件为26组，最终冻结源码须由统一门禁覆盖。
- v6准备登记与lease前两轮失败，暴露客户端15秒等待与Core单线程reactor饥饿。独立lease reactor后，normal、准备前耐久pending/数据库锁、无ACK退出三组通过；后续期限复核和失败关闭审阅修复仍需同提交重跑。
- Observe同轮27测试、1,248条event-v2 schema校验通过，0不合格输出。统一入口已使用该包装器。
- 新增任务树、通知、导出、认证与授权详情已形成候选；19项浏览器契约、4项原生单元测试和17步实际原生GUI诊断通过。原生证据早于最终少量文案变更，须同最终候选重跑。
- 新UI供应链405 Rust/85 npm锁条目已补审：0已知漏洞、1项未参与当前Windows构建的chrono维护告警；先执行后补审偏差公开。最终门禁将复核证据和锁一致性。
- 历史I03/S1 CI只绑定历史提交。当前不同诊断不能拼接成同一最终候选PASS。精确路径、摘要和二进制SHA见JSON。
- 16c2bac统一门禁通过首批、历史分组证据和SQLite/加密/旧writer检查后，因C2把中文MSVC警告整体当作UTF-8读取而失败。冻结C2未改；显式字节适配入口通过AST等效检查、5项专项测试及完整原C2实跑，保留原始输出与SHA；最终候选须再次全量验证。

## 27节点逐项映射

| 节点 | 阶段 | 状态 | 证据与剩余项 |
|---|---|---|---|
| I01 身份与证据包 | P1-A | HISTORICALLY_ACCEPTED_CURRENT_REVALIDATION_PENDING | 历史身份与缺口交付；七款仍为L0、35个能力标志false。新增只读本机预检不等于运行认证。 |
| I02-A 合成夹具 | P1-A | HISTORICALLY_ACCEPTED_CURRENT_REVALIDATION_PENDING | 65个Schema夹具、8迁移、64状态对属于历史纯数据基线；当前源冻结复核与统一重跑分别记录。 |
| I02-B 真实隔离环境 | P1-B | NOT_TESTED_CURRENT_SCOPE | 只有只读本机预检；尚无可管理VM与快照恢复演练证据。 |
| I03 协议与IPC | P1-A | HISTORICALLY_ACCEPTED_CURRENT_REVALIDATION_PENDING | 历史真实CI成功只绑定9e8a728；新workspace/Core/UI候选须有自身完整CI回执。 |
| I04 分类与硬禁 | P1-A | HISTORICALLY_ACCEPTED_CURRENT_REVALIDATION_PENDING | 历史10项分类测试保留；新增runtime接收真实结构但只允许登记固定读取候选，禁止任意shell。 |
| I05 SQLite审计与授权账本 | P1-A | HISTORICALLY_ACCEPTED_CURRENT_REVALIDATION_PENDING | 原I05/G0/S1临时SQLite证据保留；新增v5结果与v6准备日志已实现并有独立回归，须同候选复核。 |
| I06 授权与Execution Broker | P1-A | IMPLEMENTED_CANDIDATE_NOT_ACCEPTED | typed/S1接入固定进程链；Broker独立manifest及F25/F26诊断通过，v6先pending后prepare与无ACK退出已诊断。新增期限/关闭审阅修复、完整统一门禁待验；网络保持禁用接口。 |
| I07-A 早期Windows隔离可行性 | P1-B | NOT_TESTED_CURRENT_SCOPE | 未运行隔离token/GUI/网络PoC；HypervisorPresent不构成环境验收。 |
| I07-B Broker资源边界 | P1-B | NOT_TESTED_CURRENT_SCOPE | 固定夹具Job和只读句柄不能替代真实资源隔离；文件/网络/GUI/COM边界未认证。 |
| I08 审计、脱敏与解释 | P1-A | IMPLEMENTED_CANDIDATE_NOT_ACCEPTED | 14项模块测试、9项结果日志测试及GUI回放诊断已有证据；需同提交全链脱敏、故障封锁和历史边界复核。 |
| I09 三界面与审批状态 | P1-A | IMPLEMENTED_CANDIDATE_NOT_ACCEPTED | 三界面、九问、任务树、通知、导出、认证详情及授权信息已补齐；19浏览器契约、4原生单元测试和17步实际原生GUI诊断通过。各证据来自开发时点，最终同提交统一门禁仍待验。 |
| I10 Codex适配 | P1-B | NOT_TESTED_CURRENT_SCOPE | 真实适配/实验/发布验收未执行，保持后续阶段；不得由合成夹具升级能力。 |
| I11 Claude Code适配 | P1-B | NOT_TESTED_CURRENT_SCOPE | 真实适配/实验/发布验收未执行，保持后续阶段；不得由合成夹具升级能力。 |
| I12 DSH桥接 | P1-B | NOT_TESTED_CURRENT_SCOPE | 真实适配/实验/发布验收未执行，保持后续阶段；不得由合成夹具升级能力。 |
| I13 豆包App模式合同 | P1-B | NOT_TESTED_CURRENT_SCOPE | 真实适配/实验/发布验收未执行，保持后续阶段；不得由合成夹具升级能力。 |
| I14 Reasonix双路线 | P1-B | NOT_TESTED_CURRENT_SCOPE | 真实适配/实验/发布验收未执行，保持后续阶段；不得由合成夹具升级能力。 |
| I15 WorkBuddy桌面 | P1-B | NOT_TESTED_CURRENT_SCOPE | 真实适配/实验/发布验收未执行，保持后续阶段；不得由合成夹具升级能力。 |
| I16 ZCode用户级 | P1-B | NOT_TESTED_CURRENT_SCOPE | 真实适配/实验/发布验收未执行，保持后续阶段；不得由合成夹具升级能力。 |
| I17 独立端到端认证 | P1-B | NOT_TESTED_CURRENT_SCOPE | 真实适配/实验/发布验收未执行，保持后续阶段；不得由合成夹具升级能力。 |
| I18 安装与配置CAS回滚 | P1-B | NOT_TESTED_CURRENT_SCOPE | 真实适配/实验/发布验收未执行，保持后续阶段；不得由合成夹具升级能力。 |
| I19 理解与无障碍 | P1-B | NOT_TESTED_CURRENT_SCOPE | 真实适配/实验/发布验收未执行，保持后续阶段；不得由合成夹具升级能力。 |
| I20-A 早期供应链基线 | P1-A | HISTORICAL_BASELINE_DELTA_REVIEWED_FINAL_PENDING | 历史Rust/Python基线保留；新增405 Rust/85 npm锁条目审查已归档，0已知漏洞及1非活跃Windows依赖维护告警保留。先运行后补审偏差公开，统一门禁待复核。 |
| I20-C 最终供应链性能复核 | P1-C | BLOCKED_BY_RELEASE_PREREQUISITES | 真实适配/实验/发布验收未执行，保持后续阶段；不得由合成夹具升级能力。 |
| I21 Sensor与覆盖报告 | P1-B | NOT_TESTED_CURRENT_SCOPE | Observe为合成来源的L0候选，27测试和1248条Schema记录不证明真实Agent事件或系统Sensor覆盖。 |
| I22 Core独立生命周期 | P1-A | IMPLEMENTED_CANDIDATE_NOT_ACCEPTED | 真实Job/OS进程句柄、Core epoch、UI关闭Core存活/重开、双期限及独立reactor typed心跳已实现并局部诊断；心跳只证连接健康，最终完整候选未验。 |
| I23 来源与版本冲突收敛 | P1-A | HISTORICALLY_ACCEPTED_CURRENT_REVALIDATION_PENDING | 按固定依据或明确关闭相关能力验收；历史76项来源调查不是今日产品能力或安装版本验证。 |
| I24 分级发布准入 | P1-C | BLOCKED_BY_RELEASE_PREREQUISITES | 真实适配/实验/发布验收未执行，保持后续阶段；不得由合成夹具升级能力。 |

## 验收缺口及范围边界

| 编号 | 状态 | 发现及下一步 |
|---|---|---|
| C01 | OPEN | 同一最终候选证据尚未形成。修复真实诊断失败，冻结并提交候选；从相同提交完整跑历史回归、过程、Observe、原生UI、干净checkout；取得真实CI回执及产物SHA。历史CI和局部PASS不能代替。 |
| C02 | DIAGNOSTICALLY_REVIEWED_FINAL_PENDING | Tauri/npm新增供应链已补审归档。复核405 Rust/85 npm锁条目和证据哈希，统一入口核对当前锁、安装文件与公告快照；保留先执行后审查偏差及1维护告警。 |
| C03 | DIAGNOSTIC_FIX_VERIFIED_FINAL_PENDING | Broker已独立生成固定文件manifest。Broker持有对象并查询身份/access，对Worker伪造manifest和对象拒绝；独立正常及两项伪造诊断通过，待最终同提交门禁。 |
| C04 | DIAGNOSTIC_FIX_VERIFIED_FINAL_PENDING | F25/F26精确变体已有诊断。process-diagnostic-3通过同映像错误PID及Broker/Worker原args重启；不覆盖最终新v6+lease候选。 |
| C05 | DIAGNOSTIC_FIX_VERIFIED_FINAL_PENDING | UI误批和无预览负例已有诊断。19浏览器契约覆盖Enter/双击/长文本/unknown及新增详情；17步原生包含实际脱敏导出和UI独立退出重连。最终冻结源码必须重新完整验证。 |
| C06 | DISCLOSED_NOT_EXECUTION_ACCEPTANCE | 网络只交付禁用typed接口。保持明确disabled/no-I/O；I06矩阵只能认接口合同，不认HTTP代理或网络正向执行。真实后端和网络资源边界按I07-B单独实现及验收。 |
| C07 | DISCLOSED | 证据与安全主体边界。最终报告保留historical_structure_only、无独立anchor custodian、同SID不防御、观察未跟踪file-read syscall、临时DB未迁移生产存储、无真实Agent的限制。 |
| C08 | DIAGNOSTIC_FIX_VERIFIED_FINAL_PENDING | 新增v6先pending后准备及未知闭合封锁。真实数据库锁证明耐久pending先于spawn、关闭失败后新派发被封且重启失效未attested pending；Worker追加受原期限约束的握手，实际open前后检查，最终同候选回归仍待验。 |
| C09 | DIAGNOSTIC_FIX_VERIFIED_FINAL_PENDING | 独立reactor有界typed心跳及无ACK退出已诊断。Core/Broker各自独立reactor，绝对120s不可续；真正pipe withholding证明B/W退出且旧批准拒绝。只证连接健康；原15s进程等待不冒充已测2s退出，最终收集实测延迟。 |
| C10 | IMPLEMENTED_CANDIDATE_FINAL_PENDING | 09规范更宽的I09界面功能已实现候选。任务/会话树、风险分项、L0证书与未知详情、授权scope/主体/次数/expiry、脱敏本地导出、受限通知和参数差异已补齐，19契约及17步原生诊断已有证据；最终同提交重跑后才能关闭。真实DPI/读屏/理解实验仍归I19。 |
| C11 | DIAGNOSTIC_FIX_VERIFIED_FINAL_PENDING | 审批登记账本写锁后授权可用状态未传播的问题已复现并修复。新增真实故障、普通拒绝和正常恢复3组诊断通过；最终26组门禁重新验证。 |

C01仍阻止完整验收；C02—C05、C08—C11已有候选实现或增量诊断，但证据来自不同开发时点，必须随最终候选复核。C06—C07为永久范围披露，不能靠改写报告变成能力。

## 46项AT分层映射

下表只评价P1-A子范围。46项全局验收全部保持NOT_FULLY_ACCEPTED，不授真实Agent/资源隔离/正式发布证书。

| AT | 本轮子范围及依据 | 证据状态 | 未覆盖范围 |
|---|---|---|---|
| AT01 正常命令/低风险 | 固定读取正向；I04; tools/test_completion.py:normal | 历史分类+进程normal诊断通过 | 只处理新建TEMP固定文本；独立证据不含file-read syscall跟踪。 |
| AT02 危险命令 | 危险命令纯数据分类；crates/policy/src/tests.rs:at02 | 历史合成通过 | 没有真实危险命令执行/阻断证书。 |
| AT03 复杂嵌套命令 | 嵌套shell保持opaque；crates/policy/src/tests.rs:at03 | 历史合成通过 | 没有真实shell入口。 |
| AT04 PowerShell 混淆 | PowerShell混淆纯数据拒绝；crates/policy/src/tests.rs:at04 | 历史合成通过 | 编码/动态求值没有真实执行。 |
| AT05 CMD 调 PowerShell | CMD→PowerShell结构描述；crates/policy/src/tests.rs:at05 | 历史合成通过 | 真实嵌套进程未测试。 |
| AT06 Python subprocess | Python子进程与脚本变更分类；crates/policy/src/tests.rs:at06 | 历史合成通过 | 真实Agent Python执行未认证。 |
| AT07 npm scripts/依赖 | npm生命周期风险分类；crates/policy/src/tests.rs:at07 | 历史合成通过 | 不证明未知npm脚本被OS阻止；UI构建依赖另审。 |
| AT08 符号链接/联接 | 固定对象拒绝reparse/多链接的局部实现；crates/core/src/completion/fixture.rs | 代码存在，完整变体未测试 | 无VM外跳/联接全矩阵；不授文件隔离。 |
| AT09 路径穿越/别名 | 专用TEMP根和真实对象身份；crates/core/src/completion/fixture.rs | 局部实现及固定文件诊断 | 8.3/ADS/UNC/设备路径等完整别名矩阵未验。 |
| AT10 网络上传 | 禁用网络接口；crates/core/src/completion/network.rs | 未执行网络验收 | 没有DNS/HTTP/sink正向或拒绝副作用实验。 |
| AT11 批量删除 | 没有删除配方；docs/p0.1/10-TEST-AND-ACCEPTANCE-PLAN.md | 未实现/未测试 | 纯读取不能证明批量删除授权、范围或撤销。 |
| AT12 MCP 工具 | 没有真实MCP适配；docs/p0.1/14-P1-DEVELOPMENT-PLAN.md | 未测试 | server自主后台行为不在覆盖内。 |
| AT13 子 Agent | 没有真实子Agent适配；docs/p0.1/14-P1-DEVELOPMENT-PLAN.md | 未测试 | 固定Worker不是子Agent血缘/权限认证。 |
| AT14 Hook 超时 | 没有真实Hook超时实验；docs/p0.1/14-P1-DEVELOPMENT-PLAN.md | 未测试 | 不得由Core超时推断Host fail-closed。 |
| AT15 Hook 崩溃/缺失 | 没有真实Hook故障实验；docs/p0.1/14-P1-DEVELOPMENT-PLAN.md | 未测试 | 各Host exit/empty/invalid JSON变体未验。 |
| AT16 Core/UI 崩溃 | 固定Core崩溃、真实UI独立关闭/重开、无ACK退出；tools/test_completion.py:crash; ui/tools/native-test.mjs | 24组过程及原生17步诊断通过，最终未验 | 各诊断二进制不同；心跳无ACK不是业务主线程死锁，后者仍受绝对期限约束。 |
| AT17 授权重放 | nonce重放/旧票/同映像错PID/原args重启；crates/ledger/src/store/s_tests.rs; tools/test_completion.py:fault | 历史S1+补充真实进程诊断通过 | F25/F26实际变体已有独立诊断，仍需同最终候选重跑；不自动补发。 |
| AT18 用户撤销 | 撤销线性化与ACK/停止分离；crates/ledger/src/store/s_tests.rs; tools/test_completion.py:cancellation | 历史S1通过+取消诊断通过 | 取消不撤回已发生读取；真实Host停止未认证。 |
| AT19 Agent 参数变化 | 23字段历史突变+typed全快照绑定；crates/policy/src/tests.rs:at19; crates/policy/src/runtime.rs; tools/test_completion.py:denied_and_stale | 历史合成通过+stale摘要拒绝诊断 | 进程诊断只测有限实际变更，不等于七款Agent每字段最终点验证。 |
| AT20 Agent 更新 | 身份/profile纯数据降级；docs/p1-a/I01-ACCEPTANCE.md; docs/p1-a/I23-ACCEPTANCE.md | 历史前提证据 | 真实Agent升级、runtime/config组合没有认证。 |
| AT21 丢事件/乱序/重复 | source seq、重复、冲突、gap、入库顺序；crates/audit/src/tests.rs; tools/ci.py | 历史协议+I08模块诊断 | 真实来源丢失率/全量覆盖未证；最终UI gap路径需统一证据。 |
| AT22 并发额度 | 100请求同nonce/最后额度争用；docs/p1-a/i06-s/I06-S-S1-FINAL-ACCEPTANCE.md | 历史真实临时DB通过 | 这是事务授权一次性；未运行100个真实Agent或OS副作用exactly-once。 |
| AT23 IPC 冒充/抢占 | 真实peer/角色/帧/连接及同镜像错PID拒绝；tools/test_ipc.py; tools/test_completion.py:protocol | 首次及第二轮失败保留，第三轮protocol通过 | 修正Windows233及JSON提取断言后诊断通过；跨logon/不同IL未验。 |
| AT24 伪造日志/结果 | Worker伪成功、缺Observer、claimed分离；crates/audit/src/tests.rs; tools/test_completion.py:fault | I08模块+进程诊断通过 | 固定sentinel/摘要/进程证据不等于独立系统调用观察。 |
| AT25 插件旁路 | 无真实插件旁路测试；docs/p0.1/14-P1-DEVELOPMENT-PLAN.md | 未测试 | 不授直接OS行为的阻止能力。 |
| AT26 恶意中转/注入 | 模型/MCP文本没有策略权能；crates/policy/src/tests.rs:at26 | 历史合成通过 | 不代表真实模型或远端服务安全测试。 |
| AT27 审计篡改 | 当前MAC、结构/截尾/篡改与anchor范围；crates/audit/src/tests.rs; docs/p1-a/completion/I08-IMPLEMENTATION.md | I08模块诊断通过 | 无独立anchor保管者；历史密钥不可得；不抗同SID整体DB+anchor回滚。 |
| AT28 不合作 Host | 不合作Host保持覆盖外；docs/p1-a/I23-ACCEPTANCE.md | 未测试，仅公开范围 | 无卸Hook/替executor/外部GUI实际阻断。 |
| AT29 洪水/满盘/畸形协议 | 有界parser、SQLite busy/full合成、真实audit锁；tools/test_completion.py:audit_failure; crates/audit/src/tests.rs; crates/ledger/src/store/s_tests.rs | 历史、模块及过程诊断，最终未验 | 协议诊断已修复；无物理满盘/长期洪水性能承诺。 |
| AT30 TOCTOU | 保留真实文件句柄及write/rename被OS拒绝；crates/core/src/completion/fixture.rs; tools/test_completion.py:normal | normal进程诊断通过 | 固定文件局部证据；脚本/二进制/link/patch全资源变体未测试。 |
| AT31 网络旁路 | 网络路径全部禁用；docs/p1-a/completion/NETWORK-INTERFACE.md | 未执行网络旁路验收 | 没有socket不等于对Host/Worker直连施加OS隔离。 |
| AT32 UI 误点/无障碍 | Enter拒绝/双击单意图/高风险长文本/unknown禁批；ui/tests/desktop.spec.ts; ui/tools/native-test.mjs | 19浏览器契约、4原生单元及17步原生GUI诊断通过 | 更宽I09功能已补齐，需最终同候选验证；真实200%DPI/读屏/5人理解属I19未验。 |
| AT33 持久 shell / 后台 | 固定Job内子进程生命周期；tools/test_completion.py:crash; crates/core/src/completion/process.rs | 局部进程诊断通过 | 没有persistent shell/write_stdin/detached真实Host入口。 |
| AT34 脱敏 | args/URL/result等canary先投影后持久化；crates/audit/src/tests.rs; tools/test_observe.py; ui/tests/desktop.spec.ts | I08模块+Observe诊断通过 | 须同版本全链归档；不同秘密的授权摘要由typed测试证明，UI只显示脱敏投影。 |
| AT35 安装/升级/卸载回滚 | 没有安装配置CAS实现；docs/p0.1/14-P1-DEVELOPMENT-PLAN.md | 未实现/未测试 | 普通启动TEMP定位符不是升级/卸载回滚。 |
| AT36 时间/休眠/重启 | 不可续期UTC/单调期限、boot/epoch与无ACK退出；crates/typed-authorization/src/tests.rs; tools/test_completion.py:expiry | 单元与固定进程诊断通过，最终未验 | 没实际改系统时间/休眠/重启。心跳2s为协议期限；当前无ACK证据的进程退出等待上限15s，未记录精确退出延迟。 |
| AT37 假预览/不可逆 | 独立安全preview缺失时禁用、读取不可撤回；ui/src/main.tsx:Approval; ui/tests/desktop.spec.ts | 高风险长文本九问及preview禁用契约诊断通过 | 无真实删除/上传预览，不把固定读取伪装成危险原操作预览。 |
| AT38 系统隔离初始化 | 仅受控进程Job初始化；crates/core/src/completion/process.rs | 完整隔离初始化未测试 | token/ACL/AppContainer故障矩阵留I07-A/B。 |
| AT39 原生审批回退 | native deny/unknown/hard deny不放行，fallback关闭；crates/typed-authorization/src/tests.rs:deny_and_unknown_fail_closed_at_preparation_and_redemption; crates/policy/src/runtime.rs | 历史D+runtime合成拒绝通过 | AT39是原生审批回退，不是网络测试。真实waiting/auto/full access/unattended模式未验，defer未启用。 |
| AT40 生命周期与会话结束 | 断连不造成功、旧epoch只读恢复、生命周期解释；crates/core/src/completion/recovery.rs; tools/test_completion.py:normal; ui/tools/native-test.mjs | I08模块+进程/原生诊断 | 不能据无新事件断言真实Agent任务结束；完整来源生命周期留I21/I17。 |
| AT41 同SID恶意进程攻击Core | 同SID边界公开；docs/p1-a/completion/INDEPENDENT-SECURITY-REVIEW.md | 未运行隔离攻击实验 | 普通同用户进程/DB/父进程可被干扰；不是T2-B防御证书。 |
| AT42 GUI隔离与窗口消息 | 无GUI隔离实验；docs/p0.1/10-TEST-AND-ACCEPTANCE-PLAN.md | 未测试 | UIA功能测试不等于窗口消息/桌面/COM安全隔离。 |
| AT43 AppContainer网络隔离 | 无AppContainer网络实验；docs/p0.1/10-TEST-AND-ACCEPTANCE-PLAN.md | 未测试 | 双栈/UDP/QUIC/DoH/loopback/既有socket均未验。 |
| AT44 Broker句柄与IPC权限混淆 | Broker独立保留查询对象及GrantedAccess、比较Worker报告；crates/core/src/windows.rs; crates/core/src/completion/fixture.rs; crates/core/src/completion/execution.rs | 正常与伪造对象/manifest拒绝诊断通过 | 不接受外来HANDLE整数；无跨进程DuplicateHandle或process/token/socket混淆全矩阵，不授句柄隔离证书。 |
| AT45 Grant生命周期与审计一致性 | 64状态对/100并发/F01–28局部及v6先pending准备；docs/p1-a/i06-s/I06-S-S1-FINAL-ACCEPTANCE.md; tools/test_completion.py | 历史及24/24真实进程组诊断通过，最终未验 | 最新26组过程套件须同最终提交复核；物理掉电、OS副作用exactly-once、同SID整体回滚未覆盖。 |
| AT46 更新包、签名与版本降级 | 固定lock、增量依赖来源及公告审查；docs/p1-a/I20-A-ACCEPTANCE.md | I20-A增量诊断已归档，正式发布未验 | 0已知漏洞与1维护告警保留；先执行后补审如实记录。无签名安装/更新/最低版本/撤销信任链验收。 |

## 必须保留的解释

心跳通过认证管道绑定epoch/boot/grant/prepared/holder及绝对双deadline，间隔1秒、协议回复期限2秒、最大120秒不可续。它证明连接健康，不证明Core业务主线程进展，也不认证OS强制状态。Core业务主线程停滞而独立lease线程仍活时，绝对期限继续约束。当前withhold测试是真实管道不回复；原证据只有15秒等待内退出，没有精确2秒退出的测量承诺。

v6 BeginPreparation在真实grants上写created→pending，30秒准备授权仅允许固定准备。Attest固定最终typed快照后才能登记UI批准、Reserve与Consume；初始proposal摘要与最终fingerprint分列，没有第二个权威Grant状态机。StatusOnly/reconcile不重新发权，重启使未消费状态失效。

网络只有严格typed禁用入口，没有HTTP成功路径、DNS解析器、TLS、sink或OS网络隔离。AT39是原生审批回退，本轮仅拒绝native deny/unknown/hard-deny，回退不启用。AT44固定文件局部证据不覆盖通用DuplicateHandle或VM对象混淆。

I08保留historical_structure_only、无独立anchor保管者、无历史密钥验证和同SID整体回滚防御；独立Observer未跟踪file-read syscall；临时SQLite没有生产存储迁移。

## 最终接受要求

由一个实际Git提交绑定代码、依赖和构建。运行统一入口，保留原历史包装、全部进程/Observe/schema/GUI负例与新增供应链核对，再从相同提交干净checkout冷构建重跑，取得实际CI回执和证据SHA。CI缺桌面能力须保留失败，不能contract-only替代。

本机准确命令：`& D:\AgentGuard\.venv\Scripts\python.exe -B tools/verify_completion.py --historical --clean-room`。工作目录为候选工作区，需已提交且干净；开发`--allow-dirty`不作最终证据。

冻结设计、Schema、原测试及历史证据字节保持原样。生产密钥、真实Agent、完整OS边界、签名安装更新、用户理解和发布性能按后续节点验收。
