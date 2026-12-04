# 8926e84 条件验收清单

**P1A_SCOPED_ACCEPTED** · 本候选已裁决接受 11/27；P1-A 11/11；P1-B 0/14；P1-C 0/2。数字由节点 final_candidate_accepted 明确裁决汇总，测试结果不会自动提升节点状态。各门槛与节点实际裁决见下表及验收矩阵。

冻结依据：14开发计划第7/23/26/27/41行；09UI合同第185行明确I09状态投影与I19实测分工。原S2–S4批准仅覆盖本次固定文件和受控进程链。

## 共同门槛

| 条件 | 必需内容 | 当前状态 |
|---|---|---|
| G01 锁定最终候选与冻结合同 | Exact SHA and clean tree; 27/117/46 immutable mapping, source review; no old evidence rebinding. | PASS |
| G02 七历史节点继续有效 | Original accepted scope and complete historical named regressions/wrappers retained. | PASS |
| G03 本地完整适用回归 | Every required and executed gate PASS; no allow-dirty/smoke/selected-case/contract-only substitute. | PASS |
| G04 同HEAD干净复现 | Clean checkout, nested summary/member hashes and independently bound binary identities. | PASS |
| G05 真实远端完整通过 | Same final SHA actual complete CI including native, original historical wrappers and clean-room; downloaded artifact verified. | PASS |
| G06 系统及新增竞争负例齐全 | 27process/20browser/4boundary/18native, Observe27/1248/0/6; connection contention passes while untrusted parent still precisely rejected. | PASS |
| G07 最终包及隐私核验 | Actual package, source/evidence/runtime identity, recursive inventory; no top-level-only privacy assertion. | PASS |
| G08 最终问题处置与接受裁决 | Applicable failures resolved without lowering tests; final independent cross-review and evidence adjudication complete. | PASS |

## I06

冻结来源：docs/p0.1/14-P1-DEVELOPMENT-PLAN.md:23；docs/p0.1/15-EXECUTION-BROKER-CONTRACT.md:65。范围：Approved synthetic file.read.v1 chain; no real Agent B delegation, general shell/stdin or network execution.

1. Parent-rule role/budget/scope/version/revocation/expiry contracts preserved; fixed actual recipe remains single use.
2. Actual policy -> durable pending -> Prepare/Attest -> manual intent -> Reserve/Consume -> bound Launch; Core owns keys.
3. Broker independently queries held object/access; stale/forged/wrong peer/replay/expired and full F25-F28 reject or remain unknown.
4. Cancel generation/execution/operation/reason/original double deadline strict; ACK is not stop; actual Job-empty evidence.
5. Result/Reconcile preserve consumed and unknown, never refund/relaunch; all27 process groups and historical S1 regressions.
6. Network interface remains typed disabled/no-I/O, not an HTTP proxy or OS isolation.

## I08

冻结来源：docs/p0.1/14-P1-DEVELOPMENT-PLAN.md:26；docs/p0.1/10-TEST-AND-ACCEPTANCE-PLAN.md:51。范围：Synthetic audit projection and actual Core/UI integration; production key/storage/anchor and real-agent capture remain unproven.

1. audit-v2 linkage and Chinese four-part explanation; claimed result never promoted to independent success.
2. Memory redaction before persistence; same-record five-field Core/DB/WAL/shutdown/reopen/native UI/actual export canary and zero authority.
3. Dedup/conflict/late/gap and nonempty UI gap/truncation/pruning; readonly replay cannot restore authority.
4. Retention/capacity/critical-record preservation/user control plus real write failures fence new authority; Observe raw privacy regression.
5. Current MAC vs historical_structure_only, no independent anchor/old keys/same-SID rollback guarantee; two DBs not atomic.

## I09

冻结来源：docs/p0.1/14-P1-DEVELOPMENT-PLAN.md:27；docs/p0.1/09-UI-UX-SPECIFICATION.md:185。范围：Synthetic UI states driving actual fixed Core flow; I19 real DPI/screen-reader/five-person tests and real multi-session/cert management remain open.

1. Actual three Tauri windows/UIA and least privilege; all18 native including both actual UI-session direct refusal and independent same-principal ui_bridge exit0/exact ui_image_mismatch. Token-attribute early refusal never substitutes for the parent-image predicate.
2. Seven fixed real rows L0/35 false; scope/version/certificate absence truthful; fixture state never upgrades them.
3. Frozen snapshot/default reject/single intent; changed/expired/disconnected/unknown cannot approve; grant and execution separate.
4. Nine questions, no-preview disabled, irreversible-read disclosure; actual allow/deny/cancel/timeout and partial export/retention work.
5. 20 browser contracts and4 native boundary tests with no skipped/flaky; UI close/reconnect and Core restart states actual.

## I22

冻结来源：docs/p0.1/14-P1-DEVELOPMENT-PLAN.md:41；docs/p0.1/15-EXECUTION-BROKER-CONTRACT.md:128。范围：Owned fixed process lifecycle; not business-thread progress, all external processes, full OS resource isolation or universal2s stop.

1. Suspended launch -> owned Job -> resume; initialize failure never launches, independent process/Job termination proof.
2. Authenticated nonrenewable lease binds epoch/boot/instances and UTC/monotonic deadlines; final measured withholding delay retained.
3. UI exits independently; new UI PID reconnects same Core epoch; lost/restarted Core never restores old tickets.
4. Pending/running crashes, Broker/Worker restarts, lost responses, preparation/ledger/audit failures keep unknown and fence new dispatch.
5. Control endpoint competition fixed without weakened peer/parent/PID/image/hello or request replay; final27 process and18 native evidence.

## 不可混入当前通过范围

I07-B/AT44完整对象与网络/GUI/COM资源实验、I17真实Agent、I19实际DPI/读屏/五人理解、生产密钥与独立锚、签名回滚/发布均另验。已有窗口内通知不等于系统toast/tray；有限连续规则、真实证书和多会话管理也未完整交付，不能称09整个产品规范全部完成。

同候选完整通过只是必要条件；最终审阅若发现新功能/安全缺陷仍需修复。历史包装使用其原已接受源码提交，由当前候选的实际重跑归档绑定；clean-room必须使用当前HEAD。不同构建的映像摘要分别记录，不要求也不冒称字节相同。

当前门槛以本JSON中的冻结条款、精确验收集合及最终源码为准；历史候选的运行事实不继承为当前结果。
