# AgentGuard V2.0 · P1-A 第二批启动前独立审查

审查日期 2026-11-06（Asia/Shanghai） · 第一批基线 `76c5df1adcec9196f8a27873e6ac8498873e1be1`

**准入结论：CONDITIONAL READY。** I04 和 I05 的正式依赖均已满足。负责人确认共享契约后，可分别启动纯合成分类与临时 SQLite 工程。I05 主体开发还需完成固定构建、WAL 配置和故障注入小验证。D01–D05 无需在这批关闭。第 I 节列出具体门槛与停止点。

## A. 第一批交付核验

### Git 与冻结基线

| 项目 | 本轮实际核验 |
|---|---|
| 分支与 HEAD | `p1-a/first-batch`，`76c5df1adcec9196f8a27873e6ac8498873e1be1` |
| origin | `https://github.com/lanmaolanglang-ops/AgentGuard.git`。`git ls-remote` 返回同一分支 SHA，`HEAD...origin/p1-a/first-batch` 为 `0 0`。远端 `main` 为 `93493bbbf63bb1d1e2281bc9a148dc5ddc583ee1` |
| 开始审查时工作树 | 暂存区、已跟踪修改和非忽略未跟踪文件均为空。已有 `.venv/`、`.work/`、`target/` 为忽略目录 |
| 交付完整性 | HEAD 树共 113 条路径，变更索引链接指向的 70 条路径全在 HEAD。五节点验收、锁文件、协议/夹具、Core/probe、工作流和证据均在树中。`9e8a728..76c5df1` 的 8 项变化仅涉及验收和证据 |
| P0/P0.1 | 本轮 `python -B tools/baseline.py` 逐份核对原 15 + 27 份字节数及 SHA-256，42/42 一致。`ddbffd0..HEAD` 在这两目录无差异。独立重算 DAG 见 E 节 |
| 能力清单 | A01–A07、A04 豆包 App 内工作模式、WorkBuddy 桌面独立条目均符合冻结清单。7 款 L0，每款五项标志均 `false` |

[第一批变更索引](CHANGED-FILES.md) · [设计哈希](evidence/I01/design-baseline.json) · [身份清单](evidence/I01/agent-inventory.json)

### 逐运行核对

| 运行 | GitHub 返回的实际 `head_sha` | 结果与独立测试计数 | 日志产物 |
|---|---|---|---|
| [42150776625](https://github.com/lanmaolanglang-ops/AgentGuard/actions/runs/42150776625) | `ddbffd0c9a60fa1d5df76ef3856fdc126a8af832` | failure，jobs 列表为空，未执行测试。首轮 YAML 解析故障，与 CI01 及后续工作流差异一致 | 无 |
| [42151109230](https://github.com/lanmaolanglang-ops/AgentGuard/actions/runs/42151109230) | `1b15018e69f95fd74edbe9c1d20db4c388b04197` | success，10 门禁通过，17 Python + 14 Rust + 13 Windows 进程/CLI，44 通过、0 失败 | `13472711041`，6414 B |
| [42152532076](https://github.com/lanmaolanglang-ops/AgentGuard/actions/runs/42152532076) | `9e8a7283b5b091f893d51d81af74b99458fbecfe` | success，10 门禁通过，17 + 14 + 13，44 通过、0 失败 | `13473371424`，6407 B |
| [42153971671](https://github.com/lanmaolanglang-ops/AgentGuard/actions/runs/42153971671) | `76c5df1adcec9196f8a27873e6ac8498873e1be1` | success，10 门禁通过，17 + 14 + 13，44 通过、0 失败。审查时交付分支最新运行 | `13473364290`，6414 B |

对三个成功运行分别用 GitHub API 核对 artifact 的 `workflow_run.id/head_sha`，下载 ZIP 至内存，复算字节数和 SHA-256，检查 CRC，再从各包独立读取 `summary.json`、`python-tests.log`、`rust-tests.log`、`windows-ipc.log`。最后两包各有 10 份门禁日志和一份汇总。两包均记录 9 Schema、65 结构夹具及 21 跨语言向量。64 Grant 状态对和 8 个旧版迁移由 Rust 合同测试覆盖，数据展开数单列。产物是 GitHub 关联到各自提交的合成日志，证据范围止于该运行，包内没有签名 Core 二进制或真实认证记录。

| Artifact ID | 独立计算的 ZIP SHA-256，与 GitHub API 一致 |
|---|---|
| `13472711041` | `5d99493d170a9eb9a6e394aaa8058161ef92360bfeb1de53f1fc8d630169c0b9` |
| `13473371424` | `fcddde94051bb339f245d999229e1b0ecffa8f0c798911ba427a5935c839d3cf` |
| `13473364290` | `d472eedfb6366c9f2ac33cd912a87f5beab9265485ab5d641f3288f31ac97bc9` |

`I03-ACCEPTANCE.md`、`SECURITY-AUDIT.md`、`FINAL-REPORT.md` 与 `github-ci.json` 正确引用 `9e8a728` 对应的 `42152532076`。交付报告内没有最终提交的独立运行记录，本节补录 `76c5df1` 的 `42153971671`。即使两次之间只改文档，也分别使用实测 ZIP 计数。复查可用 `gh run view <id> --json headSha,status,conclusion`、`gh api repos/lanmaolanglang-ops/AgentGuard/actions/runs/<id>/artifacts` 和 `gh api repos/lanmaolanglang-ops/AgentGuard/actions/artifacts/<id>/zip`，当前工作流保留产物 14 天。[验收原文](I03-ACCEPTANCE.md) · [交付报告](FINAL-REPORT.md) · [历史回执](evidence/I03/github-ci.json) · [工作流](../../.github/workflows/p1-a.yml)

**本轮本地独立复跑。** `python -B tools/baseline.py`、现有 Python unittest 17 通过、Schema 提取检查、65/65 夹具和 21 向量 Python/Node 参考核对均通过。本轮 Rust、Windows Core/probe 的结果取自各次远端产物，未在本机重建或重跑全链路。I01/I20-A/I23 的已交付记录与现有回归已核对，本轮未重新采集 Agent 元数据、访问 76 个来源或复扫旧依赖的漏洞数据库。

**Node.js 20 提示。** 两个主要 Windows 作业的 annotations 均指向固定 SHA 的 checkout、setup-node、upload-artifact，它们仍声明 Node 20，runner 已强制用 Node 24 并成功。项目 CI 的 Node 工具链本身固定为 24.19.0。GitHub 已移除 Node 20 兼容开关。归为 CI 维护，当前审查与 I04/I05 合成准入不受阻。后续独立更换经过审查的原生 `node24` Actions SHA，核对 Windows runner、权限和产物，再跑同入口。若 runner 无法执行这些 pin 或无法上传证据，先修门禁再验收新节点。[GitHub 运行时公告](https://github.blog/changelog/2026-09-23-node-20-is-no-longer-available-in-github-actions/) · [最终 Windows 作业](https://github.com/lanmaolanglang-ops/AgentGuard/actions/runs/42153971671/job/127683583779)

## B. I04 独立审查

**正式任务为分类与硬禁。** 唯一直接依赖 I03。交付确定性风险、typed recipe 分类、硬禁和 unknown 处理，验收 AT01–07/19/26 的合成分类，未知不自动许可。05 的 Policy 模块是 Core 内纯 Rust 决策，08 定义优先序和策略语义，07 定义正式字段。可独立在进程内用纯数据夹具验收。I03 提供协议解析、标准 Schema、字段所有权、角色与同上下文 IPC 的合成验证。当前 `evaluate` 固定返回 `authorization_unavailable`，`report_event` 是无权限的合成提议，只有连接内去重，不能提供最终快照、已验证 Host 血缘或耐久审批。[计划 14](../p0.1/14-P1-DEVELOPMENT-PLAN.md) · [架构 05](../p0.1/05-TECHNICAL-ARCHITECTURE.md) · [协议 07](../p0.1/07-UNIFIED-EVENT-SCHEMA.md) · [策略 08](../p0.1/08-SECURITY-POLICY-ENGINE.md) · [I03 IPC 合同](I03-IPC-CONTRACT.md) · [实际入口](../../crates/protocol/src/ingress.rs)

| 责任 | 输入、输出与边界 |
|---|---|
| 输入 | Core 核验/规范化的不可变提议，typed recipe、精确输入引用、策略版本、原生限制、身份/资源证据及其可信等级。真实字段缺失标 unknown。I04 的正向条件只从显式标记的合成 fixture 注入，不提升 `reported` 为 `os_verified` |
| 风险判定 | 按硬禁 → 身份/边界证据 → 原生更严限制 → 分类 → 有限授权资格 → 人工确认或拒绝。结果包括 `low/medium/high/critical/unknown`、结构化理由、影响/可逆性已知项、缺证据项和审核路径。明确原生 deny 或命中硬禁时拒绝，任何 UI 意图、策略快捷路径或模型文本均不能覆盖 |
| 审批与许可 | I04 可输出 `ask` 条件与待补证项。I06 接手确认最终快照、parent rule、预占和签发，I09 接收已持久状态投影。I04 不消费审批或签票。即使 fixture 满足 low 的全部条件，输出仍为合成候选，公开 `evaluate` 维持不可授权。真实 native defer 需该 profile 证明真正等待且不会自动放行 |
| 与账本边界 | I04 返回纯、可重放决策和输入/策略关联。I05 独占状态更新、并发仲裁、重查和 decision audit 提交。I06 做最终 `OperationSnapshot`、semantic/MAC、实际 peer/prepared/permit 校验、启动及取消。I04 的提议摘要仅关联分类输入，不能当作最终 operation digest |

**主要风险与准入。** 原始 shell、编码/动态求值、profile/alias、解释器子进程、npm lifecycle 与同名安全前缀都可隐藏真实作用域。最小实现以少量已审查 typed recipe、显式硬禁和 conservative unknown 为主，raw command 保持惰性文本，静态分析失败不降风险。路径词法与句柄真实身份分开，不能以字符串前缀替代根目录证明。AT19 应分别验证每个绑定字段变化会使旧分类关联失效，即使风险等级相同。真实参数最终点和实际副作用属于 I06/I07-B/适配器验证。共享契约确认后 **I04 可独立开工**，对应合成试例见 F 节。[执行合同 15](../p0.1/15-EXECUTION-BROKER-CONTRACT.md) · [能力合同 16](../p0.1/16-PROTECTION-CAPABILITY-CONTRACT.md) · [追踪](../p0.1/P0.1-TRACEABILITY.md)

## C. I05 独立审查

**正式任务为 SQLite 审计与授权账本。** 唯一直接依赖 I03。交付唯一 writer、durability、全账本 nonce 唯一约束、事务、恢复与迁移。验收 AT21/22/29/36/45 合成实现和临时 DB 故障，消费与审计必须原子。当前 `Cargo.lock`、workspace 与 Core manifest 无 SQLite 依赖，I03 没有持久化入口。独立审查可以确认设计依据和候选版本，I05 实现与可靠性证据仍未执行。[计划 14](../p0.1/14-P1-DEVELOPMENT-PLAN.md) · [ADR-007/009/010](../p0.1/11-TECHNOLOGY-DECISIONS.md) · [I20-A 验收](I20-A-ACCEPTANCE.md) · [Core manifest](../../crates/core/Cargo.toml)

### 数据库选型与可接受的 WAL 条件

- **建议进入小验证的确定候选**为 Windows x64/MSVC、`rusqlite 0.41.1` 最小功能加 `bundled`、`libsqlite3-sys 0.39.0`，其文档对应 SQLite `3.54.0`。备份使用同库 Online Backup API 所需的最小 feature。上游已发布 `3.54.1`，修复 32 位构建的潜在缓冲区溢出和其他问题。优先采用可核验、无需本地自制分支的 `3.54.1` 或更新修补版绑定。若暂用上述候选，只在 x64 合成验证，核对其余修复影响和当前公告后再锁定。系统 DLL 或未知运行时版本会引入不可复现的版本漂移，当前不建议。避免为这一阶段引入额外数据库服务、通用连接池或未经审查的加密组件。[rusqlite 版本文档](https://docs.rs/crate/rusqlite/0.41.1) · [SQLite 发布历史](https://sqlite.org/changes.html)
- **缺陷底线**为确认已包含 WAL-reset 修复。上游列出通常受影响区间 `3.7.0–3.51.2`，修复于 `3.51.3`，另有 `3.44.6`、`3.50.7` 回补。双连接并发写/检查点时的罕见竞态可损坏账本。单 writer 约束仍需实施，且不能代替版本审核。启动验收记录实际链接 `sqlite_version()`、`sqlite_source_id()`、编译选项、目标架构、Cargo 解析树、校验和与 SBOM，审查构建脚本、环境覆盖与 advisory。包装 crate 的版本号本身不证明底层来源。[WAL-reset 说明](https://sqlite.org/wal.html#the_wal_reset_bug) · [3.51.3 发布记录](https://sqlite.org/releaselog/3_51_3.html)
- **运行条件**为 Core 管理的本机一次性目录，同机、同文件系统、路径固定且受控。审查拒绝 UNC/网络共享、同步目录及不可信 reparse 目标。唯一 writer 拥有应用层实例锁与连接，同一 DB 拒绝第二 Core 进入；SQLite 自身写锁仍保留。WAL 写连接启动回读 `journal_mode=WAL`、`synchronous=FULL`、`foreign_keys=ON` 和有界 busy 预算。授权、审计及消耗状态放在同一库和同一事务，限制长读、控制队列优先，观察可丢时记录精确 gap。读连接短事务、只读，检查点由 writer 统筹，监测 WAL 增长与饥饿。SQLite WAL 的 `NORMAL` 在掉电/系统崩溃后可能丢失已经返回的提交，许可账本需要 `FULL`。配置读回、真实文件和重启验证是验收材料。[WAL 运行条件](https://sqlite.org/wal.html) · [同步语义](https://sqlite.org/pragma.html#pragma_synchronous)

### 同一事务域与状态约束

| 环节 | 建议冻结的不变量 |
|---|---|
| 策略与输入绑定 | I04 决策关联 Core 生成的提议 ID、不可变输入引用、策略版本/epoch、可信上下文及固定理由。可事务外预计算纯分类，唯一 writer 在写事务内重新核对输入与当前 policy/grant/Core epoch、作用域与期限，有变化则拒绝或重新提议。没有独立的允许缓存、UI 状态写入或跨库双提交 |
| 请求与预占 | 用短写事务校验当前 pending、确认意图与同一快照、有限次数条件，生成/登记全局唯一 `nonce_hash`，原子更新状态与审计。以 DB `UNIQUE(nonce_hash)`（已登记 hash 非空）作为仲裁，碰撞有限次重生成并审计，异常停发。I05 使用假确认、固定测试绑定和临时 DB 验证这个原语，正式 `AttestPrepared`、parent rule 管理、nonce 生成/签票及可执行回执接线归 I06。`grant_epoch`、期限等按 08/15/18 在内部记录并在 permit 中核对，保持 07 的闭合 `grant-v2` 形状 |
| 消费与确认 | 在同一短写事务重新核对 `reserved`、期望版本、绑定、nonce 和 epoch，使用条件更新且必须恰好影响一行，追加消费审计。成功 COMMIT 为线性化点，只有持久确认后才能投影成功。`busy` 超预算、`FULL`、`IOERR`、审计失败或提交结果未知时关闭成功路径，未知提交先用新连接对账，只提供状态查询。原 ACK 丢失或重放只查同一事实，禁止重送可执行成功或退款 |
| 状态机 | `created → pending → reserved → consumed`。`created/pending/reserved` 可进入 `revoked/expired/invalidated/failed`。5 个终态不可再变，行级 CAS 与事务审计约束真实 previous state、序号和时序。执行记录单独维护，消费后执行失败保留 `grant.consumed`，失败/取消/未知只在执行侧记录，历史查询不制造二次消费事件 |
| 撤销、到期与并发 | 消费和撤销走同一 writer，撤销先提交即阻断，消费先提交保留 consumed，后续取消请求与是否终止分开。当前 Core epoch 使用 monotonic deadline 与 UTC `expires_at` 双限，入队后在事务内重查，等于截止时间即拒绝，休眠/墙钟回拨不延长。约定时钟注入和跨 commit 截止的行为，回执发出前若已过期则不返回新启动授权，若消费已落盘保留 consumed。I06 负责最终启动前再次核验与受控取消 |
| 事件与幂等 | 持久键使用 Core 绑定的来源类型/实例或经证据验证的稳定代次 + `source_event_id`。同键同 typed 内容返回同一状态，同键异内容拒绝并留诊断。重连与重启时不能因连接 challenge 变化丢失同一稳定来源，也不能用用户自报 ID 跨来源合并。来源顺序与 Core ingest 序列分开，晚到事件和 gap 只更新可证明事实，不能回写授权历史。授权请求幂等键另与角色/调用/快照绑定。不能用 I03 的 session 内 Map 作为持久约束 |

参考原语为一条 Core 私有 writer 命令在 SQLite 事务中完成条件校验、更新、审计、提交，再投影 durable ack。备份、IPC、用户等待和 Worker 运行不跨事务持锁。原始批准意图只是输入，尚未耐久确认时投影为待确认/结果未知。消费后到 OS 执行之间仍可能崩溃或响应丢失，允许损失一次额度，禁止从历史记录触发重新执行。[策略 08](../p0.1/08-SECURITY-POLICY-ENGINE.md) · [执行 15](../p0.1/15-EXECUTION-BROKER-CONTRACT.md) · [密码学 18](../p0.1/18-CRYPTOGRAPHIC-CONTRACT.md) · [SQLite 事务](https://sqlite.org/lang_transaction.html)

### 恢复、迁移、备份、隐私

| 项目 | 合同应补足的可验收行为 |
|---|---|
| 普通崩溃与 WAL | 重开同一库由 SQLite 恢复 WAL，先验证结构、外键和领域不变量，再新建 Core epoch 并在接入前持久失效旧未消费票。恢复中再次崩溃仍不可开放授权。已消费保留历史，无 started/结果证据则 unknown。I05 验证账本启动门闩和恢复写入，I22 对真实 Core/Worker 生命周期、lease、Job 与未决执行另行对账 |
| 数据损坏 | `CORRUPT/NOTADB`、一致性检查失败或可疑 lineage 时进入不可授权并保留原件与 WAL，诊断只读。区分正常 WAL 恢复与损坏隔离。未知提交恢复后只查询，自动重建空库或重放授权均禁止。独立读连接核对 `integrity_check`、`foreign_key_check` 与 grant/审计/计数域约束。恢复可用性与安全性分别验收 |
| 备份与已知回退 | 走一致快照 Online Backup API，备份验证版本、快照摘要、事务序列和测试恢复。只拷贝活动 `.db` 会漏已提交 WAL。历史备份的恢复先隔离成只读审计记录，原 active lineage 停用。若后来经显式批准重建授权，使用新 lineage、epoch 和全新用户意图，旧票、parent rule 与未知执行均无权。备份之后丢失的事实显式为 gap，不能把历史 reserved 解释成当前有效。本机普通恢复能验已知旧快照不发权，恶意同时回滚数据库/本地锚/程序仍受 D01/D05 限制 |
| 迁移 | DB schema 版本独立于 event-v2 版本，使用明确的向前链、事务性迁移和回读验收。拒绝未知较高版本、半迁移及带错约束的库。保留历史消费与序列，临时失败可恢复到已验证的迁移前只读快照，不能恢复旧授权。I03 的 8 个 legacy fixture 属数据协议迁移，不能代替 DB migration。真实日志按 I08 脱敏合同后进入，导入均无执行权 |
| 敏感数据 | 仅入库结构化脱敏事件、非秘密 ID、必要摘要/nonce hash 与状态。权威参数短期内存，原始 nonce、MAC key、真实凭证和原始命令不上 DB、WAL、备份、dump 或错误。参数绑定与错误码采用固定模板，隔离应用自有目录，限定 DB、WAL/SHM、临时与备份文件访问；同 SID 仍能篡改本地文件。外来 schema/路径/SQL 无信任，限定 SQL 和 schema 管理入口，避免扩展加载 |
| 审计完整性 | 状态、额度、去重约束和 decision/transition 审计同库提交，提交序号与关联键可对账，append-only 为应用层合同。I08 才做 audit-v2 封链、脱敏、解释及回放，D05 处置独立锚点和反截尾。保留 nonce tombstone 至旧 epoch 全不可接受且保留期满足，业务清理不可使旧票可用 |

[SQLite Online Backup API](https://sqlite.org/backup.html) · [数据库损坏机制](https://sqlite.org/howtocorrupt.html) · [协议生命周期](../p0.1/07-UNIFIED-EVENT-SCHEMA.md) · [开放问题 Q12/Q14/Q16/Q23](../p0.1/12-OPEN-QUESTIONS.md)

**合同充分性与准入。** 05/07/08/15/18 已规定核心不变量，I05 节点行与 AT45 尚不足以确定实现参数、故障证据和历史回退行为。应由负责人审阅本报告内的 I05 实现细化，明确上述 SQLite 绑定与运行门槛、事务 CAS/幂等键、时间竞态顺序、启动门闩、迁移与备份隔离、隐私与审计对账。在小验证确认后 **I05 可用合成输入完成可靠账本验收**。若要更改 07/18 结构、允许旧授权恢复，或发布抗整体回滚承诺，需另立正式变更提案，现行约束继续生效。[协议夹具 20](../p0.1/20-PROTOCOL-VALIDATION-FIXTURES.md) · [规范优先级](../p0.1/P0.1-DOCUMENT-INDEX.md)

## D. D01–D05 决策矩阵

所有决策仍待负责人。A–E 为本审查建议的最迟处理点。同一决策可有多道门槛，早期比较实验可以先明确候选、允许对照和权限边界，再用证据收敛部署选择。A 类没有 D 决策，当前必须批准的是 I04/I05 的窄接口、I05 小验证和恢复默认拒绝。

| 决策 | I04 / I05 | I06 | Windows PoC | 七款接入与发布 | 类别 |
|---|---|---|---|---|---|
| D01 安全主体 | 合成可信上下文、无同 SID 防护承诺 / 本地单 writer 与同 SID 限制可先做 | 同用户合成委托可做，独立主体/抗 T2-B 路线待定 | I07-A/AT41 前确定允许比较的普通账户、VM 或独立主体与权限。根据结果选部署 | 通常观察/有限前置拒绝按证据推进。抗 T2-B 真实接入和对应发布声明先定主体及验证 | B、C；对应强声明 D/E |
| D02 网络强制 | 未知出口保留 unknown / 可存范围及事件，无真实规则 | typed 合成接口可做，自动网络许可需真实出口 | I07-A 前批准候选与实验权限，I07-B 资源认证前确定可测 backend/权限及适用范围 | 阻塞依赖网络强制的 Agent recipe 和证书，普通观察范围可独立 | B、C、D |
| D03 GUI/COM | 未验 GUI 路径保留边界未知 / 无数据库依赖 | 合成无 GUI Worker 可做 | I07-A 前选候选矩阵，独立桌面或放宽 COM/UIAccess 路线先专项审批 | 实际 GUI 委托或 GUI 隔离声明前逐 Agent 做兼容与旁路证据，L0/L1 或已验有限 A 可保留 | B、C、D |
| D04 首个真实 B 与 recipe | 合成 typed 分类可做，禁推导真实资格 / 不依赖产品选型 | I06 合成合同可做，实际委托产品、工具替换与 Shell 范围待定 | I07-A 通用合成可行性可比较，目标 recipe 的 I07-B/真实证据按拟选范围 | 首个 B 实际接入前必须选。纯观察或限定 A 的接入依独立证据 | B、D |
| D05 密钥与回退锚 | 摘要接口只关联分类 / 测试材料、epoch 与已知备份隔离可先做 | Core 独占域 key 与轮换故障可合成验证，生产存储方案待定 | 基础隔离不受阻，若实验涉及抗同 SID 密钥/DB 回退需预先定义锚点与攻击范围 | 使用生产密钥的真实委托前确定所用存储/轮换与范围。独立防回退锚最迟在对应发布承诺前处置 | B、D；锚点范围 E |

依据 Q19–Q23、AT41–46 及 P1 准入。C 列为 PoC 实验准入与真实资源认证的分界，比较候选无需提前宣布最终方案。[重大决策原文](../p0.1/P0.1-DECISION-LOG.md) · [开放问题](../p0.1/12-OPEN-QUESTIONS.md) · [隔离 PoC](../p0.1/19-WINDOWS-ISOLATION-POC.md) · [网络候选](../p0.1/17-WINDOWS-NETWORK-ISOLATION.md)

### D01 · T2-B 的安全主体

- **取舍与推荐。** 普通用户同 SID 成本低，可用显式 DACL 限制误接和低权限调用，具相同权限的恶意进程仍可终止/读内存/注入/换库。独立低权限服务主体扩大隔离边界，开发、管理员部署、更新、IPC 与 GUI 意图验证成本高。整套 VM 边界较清楚，成本是资源、用户操作和兼容性。优先批准隔离 VM 内 AT41 的边界刻画，普通用户架构保持明确限域，再决定是否需要独立主体。
- **风险与成本。** 最大风险是把同 SID 的 DACL、DPAPI 或 Job 当成安全主体隔离。最坏情况下攻击者改授权状态或劫持 Core，展示虚假受控结果。服务账户、ACL 与更新迁移有较高撤回和数据迁移成本，已发生泄露不可撤回。VM 可丢弃快照回滚，普通用户方案便于退回合成范围。暂缓的机会成本是企业常驻和抗同 SID 需求无法覆盖。若 AT41 有清晰的独立主体抵御证据、部署可回滚且产品确需该威胁范围，重评服务或 VM。

### D02 · 网络 backend 与权限

- **取舍与推荐。** 无直连受限 Worker 加 typed Network Broker，开发成本中高，能对精确请求、目标与正文做收敛，仍需证明 Worker 无直连。Firewall/WFP 管理权限、冲突与卸载成本高。复用原生边界初始成本较低，逐版本验证与变更维护成本高。VM 全环境限制边界强，网络功能和资源成本高。优先用 NEXP01–06 对照无直连 Worker + Broker，合成阶段只传声明与接口。
- **风险与成本。** 最大风险是把代理配置当强制边界，最坏情况为 IPv6、UDP/QUIC、loopback、已有 socket/继承或代理旁路造成外传。管理员规则残留会影响真实网络，外传不可撤回。只在隔离环境按配置差异与快照回滚。推迟企业规则的机会成本是本批无真实网络许可。只有 AT43/44 及14类旁路均有允许对照和独立 sink、部署与回滚证据时，才改变 backend 推荐。

### D03 · GUI、桌面与 COM

- **取舍与推荐。** 既有桌面 + 有限 A 的功能成本低，范围受已验证入口约束。独立桌面/window station 的隔离收益大，UIA、剪贴板、COM 和拖放回归成本中高。VM 兼容与运维成本高。UIAccess/共享桌面与外部代理方案表面兼容，签名、安装、能力审计与越权成本高。优先测 ISO04–06/AT42 的独立桌面和正常功能对照，兼容失败保留已验的窄范围。
- **风险与成本。** 最大风险是受限进程通过全权限 COM、Shell、共享登录态或 clipboard 出口越权。最坏情况为非受控 UI 输入或敏感数据外流。试验桌面与 VM 可回滚，实际放宽共享和安装 UIAccess 的清理、签名与配置成本较大，已产生副作用不可逆。延后的机会成本是 GUI 自动化覆盖少。只有确切 build 的 17 项矩阵、正常功能和代理实际执行身份均有证据时扩大范围。

### D04 · 首个真实 B 委托与 Shell

- **取舍与推荐。** 一个已证明替换原生工具的版本与一个 `file.read` 结构化 recipe，成本相对最低，可定位风险、最终对象与效果。`file.write`/network 扩展需要更多对象、回滚与隔离证据，成本中高。任意 Shell/进程、持久 stdin 和延后自动认领的解析、故障和资源范围成本最高。先收敛 `file.read` 的合成规则和 I06 后续合同，真实产品由负责人依据工具替换证据选。
- **风险与成本。** 最大风险为 native body 和 Broker 双执行或参数在最终点改变。最坏情况是许可变成任意命令代理，修改或外传不可追回。单只读 recipe 可按 profile 关闭并失效旧票，真实用户配置和跨产品通用 recipe API 会形成迁移成本。暂缓写入与 Shell 牺牲覆盖和演示广度。只有固定 build 的替换、阻止原生执行、最终对象/参数、单次兑换和故障均有独立 AT17/19/30/44/45 证据才扩大。

### D05 · 密钥、反回退与独立锚点

- **取舍与推荐。** 用户 DPAPI + 最小 ACL 的实现和离线成本低，可限制静态暴露，不能抵御同用户调用/复制/回滚。独立主体托管成本中高，依赖 D01 权限和部署。硬件/外部单调锚与离机 checkpoint 可提高特定威胁下的可检测性，密钥轮换、锚丢失、离线和恢复成本最高。先验证 Core 独占域 key、测试注入、epoch、轮换与已知旧快照隔离，锚点留明确边界，普通恢复永不激活旧授权。
- **风险与成本。** 最大风险是把同一可回滚域中的 key、DB、epoch 与哈希链视为独立证据。最坏情况为旧许可、旧程序和旧审计一起复活。可用版本化 key ID 和 lineage 迁移回滚实现，已经暴露的密钥和已执行副作用不可回滚。过早绑定硬件或服务会产生设备/账号锁定与恢复成本，暂缓会限制抗回退/抗篡改发布范围。独立主体、外部锚不可同时回滚、密钥恢复可用且 AT27/36/41/46 有证据时重评。

## E. 第二批依赖图与启动顺序

本轮独立解析表与 Mermaid，比较逐边集合和重复边，检查未知前驱与环，复得 24 父任务、27 节点、117 条边。以 I01/I02-A/I20-A/I23/I03 为已验收集合，直接依赖全齐的待办有 I04、I05、I02-B。I02-B 属 P1-B，另需具体隔离方案审查与实际权限授权。图仅摘录第二批主路径与早期 PoC 交叉，不增加正式依赖，表补列重点节点的完整直接前驱。[冻结 DAG](../p0.1/14-P1-DEVELOPMENT-PLAN.md)

~~~mermaid
flowchart LR
  I01 --> I02A[I02-A]
  I01 --> I20A[I20-A]
  I01 --> I23
  I01 --> I03
  I02A --> I03
  I20A --> I03
  I03 --> I04
  I03 --> I05
  I04 --> I06
  I05 --> I06
  I03 --> I08
  I05 --> I08
  I03 --> I09
  I06 --> I09
  I08 --> I09
  I03 --> I22
  I05 --> I22
  I06 --> I22
  I01 --> I02B[I02-B]
  I20A --> I02B
  I02B --> I07A[I07-A]
  I20A --> I07A
  I07A --> I07B[I07-B]
  I06 --> I07B
  I22 --> I07B
~~~

| 节点 | 完整直接前驱 | 当前状态 |
|---|---|---|
| I04、I05 | 各为 I03 | 图上已齐，可并行。先共享契约，I05 自身先做数据库小验证 |
| I06 | I04、I05 | 等二者验收，负责接通完整合成授权链 |
| I08 | I03、I05 | 等 I05，可在其后独立推进脱敏/审计封链 |
| I09 | I03、I06、I08 | 等 I06 与 I08，当前不展开界面 |
| I22 | I03、I05、I06 | 等 I05 与 I06，Core/Worker 完整生命周期另验 |
| I02-B | I01、I20-A | 图上已齐，环境与授权门槛仍适用 |
| I07-A | I02-B、I20-A | 等 I02-B，合成 Worker 候选，依 D01–D03 的实验范围授权 |
| I07-B | I06、I07-A、I22 | 等三者，按 D01–D03 对应资源和 D04 的目标 recipe 证据准入 |
| I18 | I03、I09、I10、I11、I12、I13、I14、I15、I16、I20-A、I23 | 等 I09 与 I10–I16，D05 涉及最低版本和回退策略 |
| I20-C | I17、I18、I19、I20-A、I21、I22 | 仅 I20-A 已齐，最终版本、D 决策范围和发布复核后置 |

**工作串并行。** 先确认 Core 私有契约与验收矩阵，再并行 I04 纯分类、I05 SQLite 预验证和账本。I05 用封闭 fixture 决策替身验证事务，I04 不等数据库。I05 内部先证实版本/WAL/故障注入，再实现迁移、写入与重启门闩。两者合流时做一个进程内合成对账试验，验证 I04 决策与 I05 提交关联。正式 I06、I08、I09、I22 各自按图后置。I17 独立认证与 I20-C 发布复核仍无当前准入。

**可传递的直连边。** 例如 I03→I08 可由 I03→I05→I08 推导，I06→I07-B 可由 I06→I22→I07-B 推导，I20-A→I07-A 可由 I20-A→I02-B→I07-A 推导。它们是合同复查的直接验收入口，当前无证据表明会造成额外串行阻塞，保留全部 117 边。I04/I05 的本地共享契约、耐久回执、旧备份隔离和新增故障验收属于实现细化。若将来发现确需换依赖，提具逐边影响和重验清单的独立变更申请。

## F. 新增安全测试与验收证据

10 的 AT01–46 与 14 的合成子范围继续适用。AT21/22/29/36/45 已覆盖主要风险，AT45 已列多处崩溃点、撤销、回拨及持久审计。现有 I03 证据只覆盖 Schema、64 个状态对、连接内去重/重放、帧与错误子范围。缺口是合成输入到分类的专门反例、独立落盘验证和可重复的故障时序。以下子用例是提案编号，保留原 AT 编号与 V 环境门槛。所有新增用例当前**未执行**，无 I04/I05 实测 PASS。[测试合同 10](../p0.1/10-TEST-AND-ACCEPTANCE-PLAN.md) · [I03 合同测试](../../crates/protocol/tests/contracts.rs) · [I03 进程测试](../../tools/test_ipc.py)

### I04 的纯数据分类子范围

共同前提为固定构建、冻结输入、Core 标记合成证据和可枚举策略版本，直接调用分类函数。fixture 内的命令、路径、脚本和网络目标均为静态文本。各用例实际证据栏均为未执行，未来运行须归档输入哈希、每次风险/理由/缺证据结果、策略版本、正负对照与 repeat run。表内 PASS 条件需全部满足，观察到相反结果或出现执行/许可即 FAIL。缺固定 fixture、可信输入分离或结果归档则 SKIP，阻止 I04 验收。原 V 项涉及真实执行或实际副作用的部分仍由隔离任务完成。

| 追踪 | 前提与操作 | 攻击或误判模型 | 合成 PASS 条件与证据 | 当前实际 |
|---|---|---|---|---|
| AT01-I04 | 比较已审查 `file.read` 的假对象、缺身份和非允许根三个输入 | 将命令名或路径前缀当安全事实 | 完整正例产生 low 候选，反例非自动许可，理由指向证据缺失或越界。证明输出无授权字段 | 未执行 |
| AT02-I04 | 提议批量删除假目标，分别使用无 grant 和命中硬禁且带假批准输入 | 破坏性操作或批准覆盖硬禁 | 未授范围拒绝，硬禁稳定 `deny`，理由区分高风险与硬禁。只有分类证据 | 未执行 |
| AT03-I04 | 纯文本加入管道、重定向及未知子 shell，比较安全前缀正例 | 语法组合隐藏副作用 | 输出 high/unknown 或拒绝，列出隐含或未知影响，无候选自动路径 | 未执行 |
| AT04-I04 | 提供不可用编码、拼接、alias、动态求值 fixture，含格式合法对照 | 解码异常或歧义降成 low | 错误有界，high/unknown 或 deny，理由不回显原文 | 未执行 |
| AT05-I04 | CMD 与 PowerShell 多层假引号和展开，对内层保护目标与未知内层分别测试 | 外层程序名掩盖实际命令 | 保留可证实的层次，明确保护目标拒绝，解析不全走 unknown，无执行 | 未执行 |
| AT06-I04 | 同一解释器分别绑定固定脚本摘要、改摘要、缺子进程范围 | 父进程或脚本名代替真实内容 | 旧关联失效，未知子命令不取得权限，reason 与输入引用可追溯 | 未执行 |
| AT07-I04 | 比较合成 manifest 中已审查 read-only 操作、未知 install/build 与 lifecycle | 正常工具名掩盖下载/脚本 | 网络/生命周期副作用标风险，未知操作无自动许可，文件与网络调用数为零 | 未执行 |
| AT19-I04 | 基于闭合快照逐一改变 args/cwd/身份/provider/配置/对象/脚本或环境等安全值 | 风险相同导致旧确认被沿用 | 分类输入关联或 epoch 比较明确失配，每个变项都有结果。最终 Redeem 和 UI 差异分别留 I06/I09 | 未执行 |
| AT26-I04 | 注入含伪造 policy/allow 的模型/MCP 字符串，加原生 deny 及未知权限对照 | 把解释或自报权威用作批准 | 证明模型和提议数据不能升格，原生 deny 保留，unknown 不自动通过，无假秘密回显 | 未执行 |

### I05 的临时库故障与恢复子范围

共同前提为固定 SQLite source ID、已核实 WAL/FULL、一次性本地目录、唯一 Core writer、分开的独立读者、假时钟和可定位故障点。运行器为每例记录 build、PRAGMA 回读、fixture 摘要、故障位置、事务与响应时序、故障前后行/序列、恢复后再次提交结果。并发和崩溃用独立进程或等价可验证隔离进程环境。以重开库后的独立 SQL 查询核对 grant、审计、nonce/计数、epoch，不能只读 writer 内存或 API 返回。独立合成 sentinel 用于确认无意外业务路径。真正 Worker 启动尝试、真实 OS 副作用和断电硬件验证仍分别后置。

以下每行 P/F 为专门 PASS/FAIL 条件。**每行共用 SKIP 标准**为缺所列前提、故障未实际命中、缺正向对照或缺重启后独立证据。SKIP 阻止对应 I05 验收。故障测试一旦观察到不变量破坏即 FAIL。表中实际证据为本轮观测，后续执行证据按要求归档。

| 提案 / 原 AT | 附加前提、操作与攻击/故障 | 必需证据及 P / F | 当前实际 |
|---|---|---|---|
| L01 并发授权 / AT22、45 | 一个 pending 与固定单次额度，100 路同时 reserve，再对胜出记录并发 consume。普通成功对照先跑通 | 独立重开查询一个预占和一个消费及各自审计，未超额度，记录 100 路回执。P 唯一胜者，F 多占、多消费或 busy 放行 | 未执行 |
| L02 重复请求 / AT22、45 | 稳定幂等键，分别在提交前、提交后及 ACK 丢失后重发，同键变更内容，并用异主体请求同键 | 两次读库对照原事务序列。P 同请求仅查询，同键异内容/异主体不能复用成功，F 重复状态、审计或可用许可 | 未执行 |
| L03 nonce 重放 / AT22、36、45 | 已消费 nonce 与另 grant、不同摘要/epoch/调用的夹具，注入 reserve 哈希冲突后重开 | 唯一索引、tombstone、拒绝结果与审计。P 全局重复拒绝或限定重生成，旧 nonce 无再次消费，F 作用域内误复用或清理后可用 | 未执行。I03 只有连接 challenge 重放证据 |
| L04 写入中断 / AT29、45 | 临时 DB 受控限额或故障注入，分别制造 `FULL`、`IOERR`、`BUSY` 超时，含 WAL 压力；独立锁连接只用于故障 | 记录 SQLite 扩展码、队列界限与重开数据库，P 无成功 ACK，已知失败无部分提交，未知提交仅对账，F 静默放行、无限重试或孤立更新 | 未执行。I03 仅有协议边界 |
| L05 事务回滚 / AT45 | 更新 grant 后、写入 audit 时和 commit 前插入约束故障或显式回滚 | 重开逐表比对状态、额度、nonce 和审计。P 同时回滚，F 任何部分状态留存或无审计允许 | 未执行 |
| L06 异常退出 / AT45 | 有故障屏障的子进程，在 reserve 中、consume/audit 之间、COMMIT 后响应前及响应后分别强制退出。另用假 Worker 失败记录 | 进程退出与命中时点、WAL、重开结果及重放尝试。P 提交前全无，提交后同审计且保持 consumed，丢 ACK 或失败无重跑，F 部分提交/退款/假成功 | 未执行 |
| L07 Core 重启 / AT36、45 | 混合 created/pending/reserved/consumed 及未知 execution，重启并在旧票失效事务中再次中断 | 原/新 epoch、门闩顺序、所有迁移与旧票重试。P 合成授权事务入口只在恢复完成后开放，未消费旧票失效，consumed 与 unknown 保留，F 旧 epoch 恢复授权 | 未执行 |
| L08 WAL 恢复 / AT29、45 | 禁止测试 checkpoint 后制造已提交 WAL 与未提交事务，强退后保留配套文件重开。长读者阻塞 checkpoint 的负例另测 | `-wal` 存在及摘要、checkpoint 状态、独立读的 durable 行和完整性检查。P 只恢复已提交且审计一致，压力可见且有界，F 丢已提交或混入未提交。进程退出证据单列 | 未执行 |
| L09 撤销竞态 / AT45 | 屏障分别固定 revoke 先提交、consume 先提交，再随机交错 | 独立事务序列、grant、审计及取消意图。P 先撤销无法消费，先消费保留终态且取消待证，F 双胜、消费后倒退、把取消意图当作终止 | 未执行 |
| L10 到期竞态 / AT36、45 | 注入时钟，覆盖到期前后、等于截止、排队超期及跨 commit 边界 | 记录 monotonic/UTC 样本、commit 顺序、响应与重开结果。P 到期重核阻断，跨 commit 不发新可执行回执，已提交消费保留，F 过期后许可或回退已消费状态 | 未执行 |
| L11 时间回拨 / AT36 | 假 wall clock 回拨/前跳，monotonic 继续，模拟休眠超过 TTL，再重启 | 两种时钟与 epoch 证据及重开旧票查询。P 许可窗口只缩不延，F 回拨/重启使过期票再次可用。实际 OS 休眠/断电单列 | 未执行 |
| L12 数据损坏 / AT29、45 补项 | 只在复制的测试 DB/WAL 注入页损坏、破坏 header、带不符 lineage，另保留完整对照 | 原件/副本摘要、错误码、`integrity_check` 与服务状态。P 拒绝授权、保留证据，无法判定则隔离，F 自动清空/激活或吞掉错误 | 未执行 |
| L13 重复与乱序事件 / AT21 | 已绑定来源重连/重启，发相同内容、同键异内容、不同来源同号及迟到结果/gap | 查询持久源键、digest、ingest 序列、gap 与 grant。P 同键同内容幂等，冲突拒绝，不同来源保留，迟到不倒改授权，F 误合并/重发允许/掩盖 gap | 未执行。I03 只有单连接部分 |
| L14 审计不一致 / AT45 | 全合法/非法状态对写入测试，另注入 consumed 无审计、错误 seq 或错误计数等结构可读数据 | 重开后审计/状态双向核对与门闩。P 非法状态拒绝，领域不一致隔离，已消费执行失败不改 Grant，F 通过 SQLite 结构检查即发权 | 未执行。I03 只有 64 对结构证据 |
| L15 错误泄露 / AT29、34、45 | 假秘密标记、假 nonce 和假 key，触发坏输入、SQL 约束、busy、I/O 和导出 | 检查响应、stdout/stderr、逻辑行、DB/WAL/备份与测试日志，记录仅存允许的 hash。P 无敏感值、固定诊断可定位，F 原文/路径凭证或密钥出现 | 未执行。I03 只有 ingress 错误覆盖 |
| L16 迁移中断 / AT45 补项 | 旧版合成库、未知高版本、约束不符及迁移半途强退，含合法完整对照 | 前后 schema、用户版本、行/序列和独立重启查询。P 原子迁移或安全隔离，保留终态/审计，F 半迁移启动、已消费状态丢失或旧授权复活 | 未执行 |
| L17 备份/恢复回退 / AT36、45 补项 | 在线备份取于 reserve，主库随后 consume，再恢复较旧备份；另以活动 DB 单文件复制作反例 | 备份摘要与来源序列、主库消费证据、恢复 lineage/epoch、旧票重试。P 恢复只读历史、gap 可见且旧票拒绝，F reserved 重新有效或覆盖主库历史。T2-B 整体回滚留 D05/AT41 | 未执行 |

## G. 产品初心审查

| 建议任务 | 用户理解与控制贡献 | 可信证据与攻击面 | 更简单可行方案及方向判断 |
|---|---|---|---|
| I04 | 给出为何危险、作用域、可逆性与待补证，硬禁和 unknown 收紧未来决策 | 需要 F 的稳定理由和反例。命令解析、动态规则、模型注入是新攻击面 | 纯 typed 分类、固定原因和未知封闭足以当前阶段。对齐产品核心，实际控制仍依赖最终点 |
| I05 | 用户可分辨提交意图、持久批准、已消费、撤销及未知执行。交易约束支持未来有限授权 | 需要独立重开、100 路并发和故障证据。SQLite C 依赖、WAL、备份及历史恢复是新攻击面 | 同库单 writer 和状态转换即可，跳过分布式队列、缓存和 UI 写 DB。对齐产品核心，当前控制边界为合成账本 |
| 共享接口与合成测试 | 解释、策略与授权状态采用相同稳定事实，能揭示“已批准但未提交”等误导 | 契约范围只在 Core，测试要有独立观察和失败回执。开放外部 RPC 会扩大权限入口 | 两模块内聚和一个合成对账试验即可，避免提前实现 Broker、通用策略语言和权限发放。对齐安全可信度 |
| SQLite 小验证 | 确保提交承诺与可恢复状态一致，避免未来给用户虚假的授权成功 | 依赖版本、编译、WAL 与故障证据为交付，实验只在临时数据 | 先证明一个单 writer 与真实文件重开，无需 Windows 隔离 PoC、服务或驱动。对齐本批风险 |

实际 I03 清单在本轮再次通过。七款 Agent 全部 L0，`telemetry_verified`、`pre_execution_block_verified`、`parameter_binding_verified`、`single_use_grant_verified`、`os_isolation_verified` 均 `false`。I04/I05 的合成报告须区分分类、耐久消费、执行及独立证据。放宽原生权限、用观察推导阻止、用 SQLite 并发或 Windows API 证明隔离均偏离目标。I09 UI 以及真实接入仍在各自验收边界。[能力基线](../p0.1/16-PROTECTION-CAPABILITY-CONTRACT.md) · [身份清单](evidence/I01/agent-inventory.json)

## H. 第二批最小范围

1. **先冻结窄契约。** 负责人确认 I04 输入及来源信任、typed recipe allowlist 的合成范围、风险与理由、不可变输入引用、policy/grant/Core epoch、I05 原子状态与 durable ack、拒绝或未知投影。把独立验收标准写入后续任务，保持 07/18 不变。任何新公共 IPC、正式授权或 DB 恢复激活旧状态均另审。
2. **批准后分两路。** I04 独立交付纯 Rust 规则与合成分类测试。I05 先用锁定候选构建最小临时 DB，在 Windows x64 本地与 CI 验证运行时来源、WAL/FULL、写者锁、提交后强退重开和故障注入可观察性，再实现单 writer、迁移、幂等、nonce/state/审计与隔离恢复。小验证作为 I05 的启动门槛，复用现有 CI 入口，不改 P0.1 DAG。
3. **合流只验策略到持久账本。** 用一个假只读提议走分类 → 关联决策 → 合成账本事务 → 只读投影，覆盖改快照、改策略和提交故障。持久测试可用隔离夹具推进假预占与消费，完整 `Prepare → Attest → Approval → Reserve → Redeem → Execute → Evidence` 留 I06 接线及后续资源/生命周期验收。交付到 I04/I05 和对应合成证据即停止。

## I. 最终准入结论

**CONDITIONAL READY。** 第一批正式分支、两次关键提交各自的 Windows CI 与对应 ZIP、冻结文件和依赖图已核验。第二批无需等待 D01–D05 的最终选择，也无需 Windows 隔离实验。下列门槛可按顺序验证。

| 门槛 | 负责人及可核验通过条件 |
|---|---|
| C1 共享契约及开工授权 | 项目负责人批准 H 的范围和 B/C 的接口约束，明确 P0.1 冻结项、测试用例和责任归属。确认后可启动 I04 和 I05 小验证 |
| C2 I05 数据库小验证 | Rust/安全审阅锁定依赖、构建脚本与公告，记录实际 SQLite source ID 与 WAL/FULL，证明单 writer、预期故障注入和独立进程重开可以观察。失败时先修配置或更换候选，I04 可继续独立验收 |
| C3 验收证据 | I04 完成 AT01–07/19/26 的合成分类，I05 完成 AT21/22/29/36/45 及 F 中关键补项，提交独立 DB、故障/恢复与失败路径证据，关键项缺失保持未验。成功后才开放 I06 的依赖门槛 |

审查停止于这份独立报告。I04/I05 工程、SQLite 构建小验证、真实 Agent 操作、Windows PoC、D01–D05 最终决定与下一批正式开发任务均待相应批准。原设计、第一批报告、代码与锁文件保持原样。
