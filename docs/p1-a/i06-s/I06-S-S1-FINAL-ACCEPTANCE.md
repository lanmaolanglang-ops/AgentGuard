# AgentGuard I06-S S1 正式验收与代码锁定

验收日期为 2026-11-07（Asia/Shanghai）。负责人通过本次《AgentGuard — I06-S S1 最终验收与归档任务》确认按指定的远程验证提交建立正式验收记录并锁定代码 SHA。S0-D01 至 S0-D05 的实施批准保存在原审批记录中。 [S0 负责人审批记录](I06-S-S0-OWNER-APPROVAL.md)

| 阶段 | 状态 |
|---|---|
| S0 设计审批 | APPROVED |
| S1 实施 | COMPLETED |
| S1 远程 Windows CI | PASS |
| S1 最终验收 | ACCEPTED |
| S1 最终代码 SHA | LOCKED |
| S2 | BLOCKED，等待负责人独立批准 |

## 验收对象

| 对象 | 记录 |
|---|---|
| 仓库 | `lanmaolanglang-ops/AgentGuard` |
| 原始 S1 候选 | `c1fccb743e9b26f5787338d6d61ab87ef8822885` |
| 最终验收代码 SHA | `39f4da80aeb6dcd99df309855ab7a9ebd562f002` |
| CI 分支 | `ci/i06-s-s1-c1fccb743e9b` |
| GitHub Actions | Run `42350924634`，attempt `1`，`push`，`head_sha` 等于最终验收代码 SHA。 [运行详情](https://github.com/lanmaolanglang-ops/AgentGuard/actions/runs/42350924634) |
| 实际 Runner | Job `128338676507`，Windows Server 2022 x64，`windows-2022`，镜像版本 `20261101.353.1`。Rust 1.97.1、Python 3.14.6、Node 24.19.0。 [Job 详情](https://github.com/lanmaolanglang-ops/AgentGuard/actions/runs/42350924634/job/128338676507) |
| Artifact | `13565438889`，`i06-s-s1-windows-evidence`。 [下载页](https://github.com/lanmaolanglang-ops/AgentGuard/actions/runs/42350924634/artifacts/13565438889) |
| GitHub Artifact SHA-256 | `1dd9b327da1cb6f343d65e8c225f9f811deab120e57d6a523c53a9ccb51d5176` |
| 内层证据 ZIP SHA-256 | `bc69a85c0f931cfe1aeb2e2e8ef99b41ada5181dd9909b9e75fae18fc49110f2`，文件为 `s1-39f4da80aeb6-f6c25bfa.zip`。 |

最终代码提交以原始候选为唯一父提交，差异仅为负责人批准的 `.github/workflows/p1-a-i06-s.yml` 修复。原始候选的远程运行在 YAML 解析阶段失败。正式验收采用后续成功运行的 SHA。本文件所在的 `docs/i06-s-s1-acceptance` 提交是从最终代码 SHA 派生的文档归档。代码锁定由本记录确立，归档提交与代码 SHA 分别记录。 [原候选失败记录](https://github.com/lanmaolanglang-ops/AgentGuard/actions/runs/42347783592) · [最终代码提交](https://github.com/lanmaolanglang-ops/AgentGuard/commit/39f4da80aeb6dcd99df309855ab7a9ebd562f002)

## 验收结果与证据索引

本轮重新对账 GitHub run、Job、Artifact 元数据和本地保存的远程证据。外层 ZIP 的摘要与 GitHub 元数据相符，内层 ZIP 的外部 SHA-256 和 `SHA256SUMS` 均通过，248 个列入清单的文件逐项匹配。下表路径位于内层 ZIP。

| 验收项目 | 结果 | 证据 |
|---|---|---|
| I06-D 原有测试 | 24 项 PASS | `candidate-typed-tests.log` 中的通过用例及 `accepted-i06-d/summary.json` 中的基线结果。 |
| G0 账本测试 | 27 项 PASS | `candidate-ledger.log` 中原有 `tests::` 用例逐项通过。 |
| 第一批回归 | 44 项 PASS | `first-batch/` 中 Python 17 项、Rust 14 项、Windows IPC 13 项。 |
| C2 验证 | PASS | `candidate-c2.log` 的结构化结果。 |
| F01–F24 | 24 项 PASS | `summary.json`、`matrix.md` 和 `candidate-ledger.log` 逐项对照实际用例及证据文件。 |
| 冻结设计 | 42 份一致 | `candidate-baseline.log` 与归档前本地 `python -B tools/baseline.py` 的核验结果一致。 |
| 独立只读快照 | 95 份，PASS | `observations/` 内逐份 SQLite 快照及对应 JSON。快照数量与 `summary.json` 一致。 |
| v3 回退 | PASS | `old-writer-v3-v4.log` 记录 G0 时代代码重新打开独立 v3 副本。 |
| v4 旧程序拒绝写入 | PASS | `old-writer-v3-v4.log` 记录同一旧程序拒绝写入 v4。 |
| 远程 Windows CI | PASS | Job 实际完成锁定依赖安装、`python -B tools/verify_i06_s.py` 和 Artifact 上传。 |

GitHub Artifact 配置保留 14 天。复核使用本地保存的副本，位于 `D:\AgentGuard-I06-S\.work\i06-s\S1-WINDOWS-CI-39f4da80aeb6`。该目录保留 `run.json`、`jobs-attempt-1.json`、`windows-s1-job.log`、`artifacts.json`、外层 Artifact ZIP、内层证据 ZIP、`.zip.sha256`、`SHA256SUMS` 和 `artifact-verification.json`。七款 Agent 均为 L0，每款五项能力标志均为 `false`。 [冻结文件清单](../evidence/I01/design-baseline.json) · [Agent 状态清单](../evidence/I01/agent-inventory.json)

## 验收边界

验收范围限于 S1 合成授权账本、原子 Reserve / Consume、一次性响应、只读 Reconcile、Fence 与受控恢复、v3 回退、F01–F24、既有回归和 Windows CI。本次验收不构成生产环境安全认证。 [实现与核验入口](I06-S-S1-IMPLEMENTATION.md)

以下范围未获本次验收。

- F25–F28 和真实 Broker / Worker 进程链。
- 真实 Agent 接入、真实文件读取保护及 Windows 系统级隔离。
- 生产密钥、生产恢复和外部副作用 exactly-once。
- 同一安全主体同时回滚数据库和 Marker 的防护。
