# P1-A 准备登记与单一 Grant 状态

2026-12-04。实现范围仅负责人批准的、带标记的 TEMP 固定文件读取 fixture；本记录不扩展到真实 Agent 或 OS 隔离。

冻结 `15-EXECUTION-BROKER-CONTRACT.md` 要求 Core 先建立 created→pending，并给予有界准备许可，Broker 才能打开候选资源。原 completion 路径先打开资源，再提议最终快照，且仅在 UI 批准时创建账本 Grant，顺序不满足这一要求。新增可选迁移 006 修正持久化顺序；迁移 001–004 和原 `s_tests.rs` 字节保持不变。

## 唯一权威状态与摘要

`BeginPreparation` 在同一个 Writer 事务创建不可变 `decisions`、真实 `grants.created→pending`、对应 G0 审计和准备日志。`grants.state` 仍是唯一授权状态；`p1a_preparations.phase` 的 pending/attested/closed 仅描述资源准备阶段。

初始 `decisions.input_digest` 是固定 `file.read.v1`、target_index=0、max_bytes=4096、Core 生成的 Grant/Decision/invocation/session、准备期限和固定 TEMP scope 的提议摘要。此时不存在最终对象身份、最终语义摘要、预占、nonce、Permit 或 LaunchAuthorization。

Broker 完成独立对象捕获后，`AttestPreparation` 验证同一 Grant、Decision、invocation、session、当前 epoch、固定 recipe 和双期限，并一次性写入最终 `s_policy_inputs`、`s_prepared`、`s_grants`。最终 fingerprint/semantic 与初始 proposal 摘要分列；原 G0 reservation/execution 继续引用初始不可变摘要，S 验签、批准、Reserve、Consume 使用最终完整快照绑定。迁移 006 为这条显式路径扩展绑定视图，旧迁移本身不变。

## API 与界限

1. Completion 显式调用 `Ledger::enable_preparations()`。原 `create_s` 仍为 v4，`enable_results` 仍为 v5，旧入口不自动升级为 v6。
2. `PreparationProposal::fixed_fixture(grant, decision, invocation, session, deadline)` 只构造意图数据。`BeginPreparation { proposal }` 的原始 Fresh durable 回执才允许 Core 发出当前连接的短期准备信号；重放 StatusOnly 和只读 reconcile 只返回状态，不能重新打开资源。
3. 准备提议每 Grant 一次；每 activation 最多 256 个，最多 8 个尚未 attested 的准备。UTC 与单调截止点都必须在 Writer 当前样本之后且不超过 30 秒；Begin 和 Attest 在提交前再次核验。准备 deadline 仅控制准备→attest；最终 Prepared/UI 有自己的后续截止点。
4. `AttestPreparation { candidate }` 已登记 Policy 输入。`RegisterPrepared { candidate, approval }` 必须精确匹配已 attested 的最终绑定，才登记批准。v6 普通 `Register` 拒绝；v4/v5 既有行为保留。
5. `Cancel { grant }` 覆盖未 attested 的 pending Grant，并持久转为 revoked。`ExpirePreparation { grant }` 仅在对应 UTC 或单调截止点已到时将尚未消费的 Grant 转 expired；未 attested 使用提议期限，已 attested 使用最终 Prepared 期限。Consumed 不可变为 expired 或 revoked。
6. 原 G0 入口对准备所属 Grant 同样被 `owns_grant` 护栏阻断，包含尚无最终 `s_grants` 行的阶段。
7. 重启采用原 activation/key-generation/fence 恢复规则：早期或最终 pending/reserved Grant 失效，同一准备记录关闭；consumed 和 v5 Result 事实保留，无自动重新准备、消费、启动或返还额度。

v4 的 `s_audit`/`s_requests` 外键引用最终 `s_grants`，因此准备前阶段采用独立 `p1a_preparation_events`。该日志与同一权威 Grant/G0 审计原子提交，使用带独立事件 domain 的 typed audit MAC，并纳入当前 key 验证、schema/domain 完整性和只读 `reconcile_s`。最终 Attest 及其后的请求继续使用原 S 日志。只读检查没有历史运行密钥，不能把结构检查宣称为历史 MAC 验证或同 SID 防回滚。

## 验证记录

新增 8 个专测覆盖：准备前真实 pending 且无执行权能、最终完整授权链、早期 Cancel/Expire、无准备和普通 Register/G0 绕过、session/invocation 错配、重复请求、双期限与提交时过期、8 个并发准备额度、各提交故障与丢回执只读对账、v6 重启以及 v5 Result 保留、attested 后采用最终期限、合法 G0 终态写入遗漏同事务准备日志时的拒绝。

2026-12-04 首轮 `cargo test -p agentguard-synthetic-ledger`：69 PASS，0 FAIL，1 ignored（由父测试调用的子进程 driver），耗时 78.17 秒；包含原历史回归和当时的 7 个准备专测。补入缺少伴随日志的结构检查后，主集成线程运行 `cargo test -p agentguard-synthetic-ledger p1a_preparation_tests --locked --offline`，8 项全部通过。独立历史观察输出位于 `.work/completion/preparation-ledger-regression`。后续同候选统一验收是最终依据。该结果证明 Ledger 层；实际 Broker 打开资源前的 IPC 顺序、进程终止和 UI 呈现由 completion 进程与 GUI 测试另行验证，不由此单测结果替代。
