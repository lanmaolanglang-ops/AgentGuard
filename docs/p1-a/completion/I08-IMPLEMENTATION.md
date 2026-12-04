# I08 审计、脱敏、历史回放实现记录

日期：2026-12-04。工作树：`D:\AgentGuard-P1A`。本文记录模块级完成情况，不将模块测试冒充 Core、UI 或真实 Agent 的最终验收。

## 已实现的接口与边界

新增 `crates/audit`（`agentguard-audit`）提供 `AuditLog::open`、`append`、`replay`、`replay_page`、`verify`、`checkpoint`、`prune`、`retention_policy` 和 `update_retention`。这是富事件的脱敏审计投影；授权状态及其同事务审计仍以 ledger 为准。两个数据库之间没有分布式原子提交。Core 必须在投影写入失败后停止新许可，不能把一侧提交解释为另一侧已经提交。

事件按冻结的 event-v2 验证，先在内存生成安全投影，再持久化。当前候选只接受 L0、五项能力标志全 false、certificate=null 的事件，不生成任何接入认证。完整 command、arguments、working_directory、provider/版本、subagent、扩展诊断均不落盘；工具名只保留白名单，路径、principal、授权原因、网络目标和证据描述均投影成受限字段。secret-v2 的独立密钥用于输入一致性及来源引用 MAC；这两个内部索引不是 operation/semantic digest，不可用于授权。

每条链节点严格使用冻结的 `audit-v2` typed frame，字段为 segment_id、sequence、previous_mac、event_digest、key_id。event_digest 对脱敏事件使用冻结 typed encoding 的 SHA-256。测试将链 MAC 与 I06-D 的 `WriterVerifier::audit_mac(AuditLink)` 逐字节比较。每次打开使用新的 key_id 与独立、非零的 audit/redaction key；原始密钥仅驻留内存。

存储采用 SQLite WAL、FULL synchronous、secure_delete、150 ms busy timeout、独占 writer 文件锁及受限文件路径；禁用加载 SQLite 扩展。未知 schema、外键故障、链结构损坏均拒绝打开。当前激活期使用 MAC 检验；历史期没有旧密钥，只做结构、摘要及链连接检验，并返回 `historical_structure_only`。历史行还必须重新投影为完全相同的安全事件，防止只重算摘要就塞回原始 command。

回放只读；校验与读取位于同一 SQLite 读事务。默认最多 256 条，分页最多 1024 条且事件负载预算 4 MiB。返回 `read_only=true`、`authorization_available=false` 及 `next_after_ingest`；不调用 Worker，不恢复许可、不联网、不调用模型。四栏中文解释固定版本 `zh-audit-1`，字段为 verified_facts、agent_reason、inference、unknown。来源成功声明不会升级为独立事实，断连不会解释为全部进程停止。

## 保留策略

默认选择需求建议值：观察记录 30 天、事件计费容量 1 GiB、每段最多 128 条。只有已封存且全部属于 file/network/process observation 或 task.updated 的过期段可自动删除。含授权、决策、执行结果等关键事件的段保留；清理后留下段和 checkpoint 元数据。容量不足、提交故障或完整性错误使写入器关闭并返回错误，不产生成功回执。

`max_bytes` 是事件计费预算，不等于目录物理大小。SQLite 额外有约 `2 * max_bytes + 1 MiB` 的页面预算，成功变更后截断 WAL；保留关键记录可能先触发容量封锁。`authorization_available()` 仅报告审计写入器健康状态，不能当作 Permit 或 Grant。

## 实测证据

2026-12-04 在本工作树执行：`cargo test -p agentguard-audit --offline`，14 passed、0 failed、0 ignored；`cargo clippy -p agentguard-synthetic-ledger -p agentguard-audit --offline --all-targets -- -D warnings` 通过。测试源为 `crates/audit/src/tests.rs`。最终统一门禁的机器日志由 `tools/verify_completion.py` 汇总，本文不替代该结果。

| 验收项 | 模块级实测 | 仍需集成检查 |
|---|---|---|
| AT21 乱序、重复、gap | 同来源/序号或来源引用冲突拒绝，完全相同输入返回重复回执；晚到填补来源 gap，ingest 顺序保持 | Core 来源序号及 UI 分页/gap 展示 |
| AT24 伪造结果 | claimed 成功保持声明；固定解释不把认证来源当作成功证据 | Core 的实际 worker/broker/observer 关联及受限结果事务 |
| AT27 篡改 | 修改、MAC 重算、当前尾截断、坏 anchor、移除历史段测试；历史 key 边界明确 | 独立 anchor 的实际保管者及跨进程故障演练 |
| AT34 脱敏 | 假 canary 覆盖 args/URL/path/diagnostic/error/replay/explanation，扫描 DB/WAL 未找到原值；秘密不同仍发生输入冲突 | 正式 Core UI 和 Observe 导入全链 canary |
| AT40 生命周期 | 断连/声明成功不补造结果；重启区分当前 MAC 与历史结构；回放无写入 | 旧 pending/reserved 持久失效、consumed 不退款、活动进程停止证明 |

其余实测包括 writer 并发锁、真实 SQLite 提交锁失败、容量封锁、观察清理不删除关键段、分页游标、grant/request/execution 引用保留、网络脱敏后 schema 仍有效，以及 schema 漂移和历史原始 command 注入拒绝。

## 尚未宣称的能力

没有对真实 Agent 做认证，没有 OS 隔离证书，没有物理断电测试或跨设备锚点部署。导出的 Anchor 只是一份可比较值，调用方提供它并不能证明其来源独立；返回值不会宣称已获得独立抗回滚保证。同 SID 攻击者若同时替换整个数据库及锚点，或删除没有独立锚点覆盖的历史尾部，本模块不承诺发现。粗粒度投影优先不保存自由文本，可能损失排障细节。

I08 的最终状态应依据 Core 审计失败封锁、正式 UI 回放/设置、Observe 隐私回归和统一验收结果判定，不能只凭上述 14 个模块测试标记整项验收完成。

## 补充：受限 Result 与恢复 API

经本轮集成要求新增可选 `005-p1a-results.sql`；冻结的 001–004 迁移保持原字节，旧 `create_s` 仍创建 v4，只有 `Ledger::enable_results()` 显式升级为 v5。`SCommand::RecordResult` 通过同一 Writer 在独立事务中写入结果、request、launch/grant 绑定及 audit-v2 MAC；原 G0 的 consumed 见证和未知执行行不重写。v5 结果表是补充的执行事实日志，不是授权入口。

`ExecutionResult::fixed_fixture` 接收受限 worker_reported 枚举以及固定测试证据（broker/observer 认证、进程退出码、哨兵和输入摘要匹配）；构造器派生状态，无调用方可填的成功 verdict。只有 worker 报成功、认证 broker 报 exit 0、独立 observer 已认证且 sentinel/摘要匹配，派生 succeeded；范围仍为固定夹具，未独立跟踪 file-read 系统调用。认证 broker 报非零退出且 worker 报失败可派生 failed；其余 unknown。`with_cancel(requested, ack_received, termination_confirmed)` 分开保留取消请求、ACK、Job 空集合证据，写入前检查 ledger 已有 durable cancel_requested。ACK 单独派生 unknown；只有 Core 确认绑定 Job 的 ActiveProcesses 为 0 才可传 termination_confirmed，派生 cancelled。该停止事实不表示之前的副作用可撤回。

`Inspection::reconcile_result(request, grant, launch)` 在同一只读快照中按精确三元组返回 Committed/NotObserved/Unavailable/Unknown，绝不返还 Permit/LaunchAuthorization。其 `verification_scope=structure_only_no_runtime_key` 明示只读连接没有当前或历史 MAC 密钥。当前 Writer 每次事务验证当前结果链 MAC；历史链仅结构验证。

专项执行 `cargo test -p agentguard-synthetic-ledger --offline p1a_result`：9 passed、0 failed，覆盖证据缺失、幂等/冲突、跨请求命名空间、错误 launch/未消费/旧激活拒绝、6 个事务故障点与提交后丢回复、结果及 consumed 跨重启保留、pending/reserved durable invalidation、不可变触发器及当前 MAC 篡改封锁，以及取消 ACK 与 Job 空集合分离、取消事实先落 ledger 后落结果。结果处理还会关闭该 grant 尚未领取的 Launch 响应槽；结果提交失败也不重新开放该槽，专项测试覆盖此情况。原 54 项 ledger 回归仍由统一门禁实测，不以本专项代替。新增测试通过业务模块包含原测试源以复用夹具；原 `s_tests.rs` 内容保持不变。

`crates/core/src/completion/recovery.rs` 提供只读 `inspect` 和 `reopen` helper。它从现存 ledger epoch 和有界 fence marker 计算递增 grant/key generation，再调用既有 `Ledger::reopen_s`；新密钥仅内存，历史库和 fence 缺失或不匹配直接失败，不自动新建空库掩盖历史。现存 ledger API 将存储限制在 TEMP 的受控夹具目录，session manifest 只能保存其路径，不能据此宣称已完成生产 AppData 存储迁移。
