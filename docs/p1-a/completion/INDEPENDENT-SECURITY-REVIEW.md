# 集成安全复核记录

日期：2026-12-04。对象：`D:\AgentGuard-P1A` 的开发候选；本记录不是已提交版本的最终验收结论。复核覆盖 Core completion、运行时策略、IPC、固定文件句柄、授权消费、取消和审计失败路径。完整进程、产品 GUI、冻结回归和干净 checkout 验证须由统一证据另行确认。

## 提交实施者的发现

| 编号 | 发现与影响 | 已实施的方向 / 尚需验证 |
|---|---|---|
| R01 | control endpoint 原来只检查同主体、同二进制，然后把所有连接认作 UI。任意同用户测试 client 均可进入该路由，不能据此证明实际产品 UI 角色。 | 正式 UI 模式配置允许的 UI 镜像；Toolhelp 观测 bridge 的父进程，保留身份句柄，核对创建时间、镜像及同主体；测试模式显式标注。实际 GUI / 错误父实例负例待统一验证。 |
| R02 | launch 原来只发送 UTC 截止，Worker 启动前遗漏消费后单调期限。待批/看门狗/强停期限也使用墙钟，回拨可延长窗口。 | 改为同 OS boot 的 GetTickCount64 截止与 UTC 截止并验；Broker/Worker 最终进入配方前再次检查。Pending 加入单调 60 秒期限，看门狗与强停改用单调时间。最终边界、过期和进程测试待统一验证。 |
| R03 | 原来用 Broker 自身退出判断 termination_confirmed，不能独立确认所有子进程终止。 | 改查 JobObjectBasicAccountingInformation.ActiveProcesses，等待为 0 后再确认；单纯 CancelAck 保持停止未确认。实际取消/终止负例待统一验证。 |
| R04 | UiApproval 的 actor/challenge 原来在 approve 内临时随机生成，与实际认证连接和 UI 父/bridge 实例不关联。 | 已改从受信连接与身份派生 actor/challenge 并传入账本批准登记；最终重放/错误上下文负例待统一验证。 |
| R05 | 共同复核发现 manifest 的 granted_access 原为 GenericRead 的固定映射值，不能称为真实 OS 查询结果。 | 已新增官方公开 NtQueryObject/ObjectBasicInformation 动态查询，实际只读/只写句柄位验证通过；fixture 已记录真实返回值、限制为只读掩码并在最终启动前重验。最终进程/对象替换负例待统一验证。 |
| R06 | 最初由Worker报告manifest再交Core，未满足冻结15的Broker对象查询归属。 | Broker独立持有和查询固定对象及访问位，生成快照并比较Worker报告。正常、伪造manifest、伪造对象诊断通过；不代表通用DuplicateHandle或VM混淆矩阵验收。 |
| R07 | 原进程链先创建和打开准备资源，UI批准时才写Grant；缺少耐久pending及有界准备授权。 | opt-in v6在单一权威grants上原子写created→pending、初始提议摘要与准备审计；Fresh回执后才创建专用fixture和进程。30秒准备授权与Attest后的最终快照/期限分开；真实数据库锁及进程检查诊断确认先pending后spawn。 |
| R08 | 新心跳server与Core准备主链共享current_thread reactor，同步身份/映像复核阻塞后误判失联；简单把已建pipe移线程仍依赖原reactor。 | Core/Broker分别用独立线程及runtime，pipe在所属runtime内创建。心跳1秒间隔、2秒回复期限、绝对最大120秒不可续；拒绝binding变更、重放、额外字段和时钟回退。完整exchange耗时额外检查，迟到ACK不得恢复健康。第三轮正常与真实不回复诊断通过。 |
| R09 | 初次检查30秒准备许可后，Broker等待lease握手，再仅检查120秒outer lease便打开资源；Worker原来仅因Broker启动便立即打开资源，连接等待可能跨过准备期限。 | 当前补丁在Core fixture/spawn/发送许可及Broker实际open/spawn/提交prepared前重查原30秒双期限；Worker通过当前认证连接完成prepare_ready握手，收到绑定Worker实例的原期限信号后才开资源，并在open前后检查。lease与许可的epoch/boot/grant/prepared/holder精确交叉核对。启动首次WMI boot查询先于读取当前时间，避免查询延迟穿过期限后仍使用旧时间。最终同提交期限负例待统一验证。 |
| R10 | 准备失败时忽略Cancel持久化失败；Begin写入确认丢失或准备成功后的审计写入失败可能留下不可见pending且未封锁下一次派发。 | Begin结果不确定、闭合不能由Inspection确认为终态时返回专用错误，control设置last_error封新授权；准备审计失败关闭进程并尝试deny。真实DB锁造成关闭失败的专项已通过，确认未spawn、下一次派发被封、重启将旧pending转invalidated；最终同提交门禁待验。 |
| R11 | 非后端实现者交叉审查发现：审批 RegisterPrepared 遇真实 SQLite 写锁后，writer 已封锁，但 Core pending/available 仍可显示允许审批。没有 Reserve/Launch 绕过，属于状态真实性缺陷。 | before-2 已复现；Core 将 writer/ledger/permit/launch 通道失败传播为授权不可用，关闭本次自有进程。新增 approval-ledger-failure 实际过程用例验证禁批、禁止新提议、零 Reserve/Launch 和重启失效旧 pending；最终同提交门禁待验。 |

## 已确认的代码约束

补充复核发现原 Cancel 通道仅携带 operation_id/launch_id 并回显 ACK，没有完整表达冻结 Broker 合同要求的 execution_id、generation、原因和截止时间。现新增严格类型：execution_id 绑定真实 Launch UUID，generation 绑定 Core epoch、OS boot、prepared/Broker/Worker 实例，原因限制为枚举，双时钟截止时间精确沿用原 Launch。Broker 从独立认证的 Launch 通道取得绑定，不从 Cancel 补值；缺失、未知字段、错误实例或期限、过期、非规范 UUID 和伪造停止 ACK 均拒绝。无效或超时消息不跳过 Core 原持有 Job 的独立终止与停止核验。

2026-12-04 新增 Cancel 六项单元测试、fmt、严格 workspace/all-targets Clippy 通过。新构建实际执行 normal、cancel、cancel-ack-only、expired-before-launch 四组均通过，证据 `.work/completion/cancel-contract-process-1/summary.json`，Core SHA-256 `8f81e670324d7ef18d83edd663c9ae540aefffc4e03f2b6d057cc86a586ea007`。这些是开发诊断，最终完整 26 组、原生 UI、历史与干净复现仍须绑定同一提交。Tokio 只为一次性异步通道启用现有固定版本的 sync feature，未新增依赖或改锁。

- `PreparedScope` 的允许入口仅为固定 `file.read.v1`，不接受命令、脚本或网络；完整操作快照采用 typed encoding 绑定决策摘要，目标、运行身份、manifest 和工作目录变化使旧快照不可继续批准。
- 文件和目录打开后保留真实句柄，Windows share mode 仅共享读取；拒绝 reparse 和多链接文件。固定输入内容与摘要在准备及执行时核对。该判断不替代实际对象替换负例。
- 普通 Broker/Worker/Observer 通道要求实际 OS peer PID 匹配已启动进程，并重验创建时间、令牌和镜像；每连接 challenge、role、sequence 检查和有界帧仍有效。
- 授权只通过唯一 ledger Writer；消费后的 `consumed` 不恢复成可重用状态。I08 审计写入失败发生在派发前时，后续新批准停止；消费已提交而审计随后失败时仍不发 launch，也不退款。
- v6初始proposal摘要和最终typed fingerprint分列，仍关联同一Grant；最终RegisterPrepared、Reserve、Consume检查已attested绑定，旧G0入口不能绕过准备所属Grant。恢复只失效旧未消费授权，不重新发放准备许可；StatusOnly和reconcile只返回状态。
- Worker 的成功自报与独立观察分开。当前观察只证明进程退出、sentinel 和固定输入摘要；未独立跟踪文件读取系统调用。

## 本复核单独执行的验证

`windows::tests::parent_identity` 两项测试通过：真实新建子进程识别父进程并重验；PID 0 与无效 PID 拒绝。`actual_handle_access_distinguishes_read_and_write_handles` 验证独立只读/只写句柄的 OS 实际访问位，已通过。此前 Windows token/boot 身份四项测试通过。冻结 67 文件及原测试源比较通过；三份历史归档和审计原始字节核对通过。以上均是局部证据，不代表完整开发候选已通过统一门禁。

本复核新增执行lease两个单元测试，覆盖不可续绝对期限、UTC/单调回退、重放、角色/绑定/额外字段拒绝，均通过。Observe包装器实际执行27测试、1,248条event-v2校验，0不合格输出；统一入口已调用该包装器，而非仅运行裸unittest。

独立读取 `.work/completion/preparation-lease-3/summary.json`、真实请求记录与Core stderr：normal、准备前耐久pending和无ACK三组通过；不回复故障后Core仍活，保留的OS进程句柄确认B/W退出，旧批准被approval_stale拒绝，日志记录heartbeat_withheld。该轮二进制SHA为`5872d14eeb1251167dbc1af567cabf07165eeddbf55f8834270c55877a8e38e2`。它不覆盖之后的R09/R10补丁，不能用于最终候选认证。

前两轮prepare/lease失败记录保留：15秒客户端等待不足，以及共享reactor造成健康回复饥饿。第三轮当时采用15秒进程退出等待上限，没有独立记录精确退出延迟，因此不宣称已实测2秒或5秒退出；后续门禁应归档实际延迟。

`.work/completion/preparation-closure-1/summary.json` 两项诊断通过，二进制SHA为`fc330986ee5c1fce7ea063511c2e794be301866d248a3d4085c1c612e8360104`：真实写锁阻止准备关闭时，Core封锁新派发、未创建资源进程、重启失效未attested pending；重新核验耐久pending先于spawn。该证据不覆盖此后Worker期限握手和完整最终候选。

## 明确保留的边界

Toolhelp 返回 Windows 记录的父进程；同主体具有扩展进程启动权限时可以指定父进程。该观测和 Job 生命周期管理都不构成 OS 隔离，也不证明能抵抗同主体任意进程/数据库操控。派生 OS boot UUID 来自公开 WMI 启动时间，未称作原生 BootIdentifier；当前令牌没有历史原始令牌基准，不声明已移除权限。七个真实 Agent 仍为 L0，全部能力认证标志保持 false。

独立lease线程的Heartbeat只证明认证连接健康，与冻结15的定义一致；它不证明Core业务主循环进展。业务主循环卡住而lease仍回复时，绝对不可续deadline继续限制存活时间。test_control专用withhold触发的是真实管道不回复，不能命名为已经实施了业务主循环死锁实验。当前只支持固定短读取，不作通用长任务租约、实时OS调度或外部副作用可撤回承诺。
