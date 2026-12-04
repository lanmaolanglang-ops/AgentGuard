# 本地候选包：启动、使用与退出

这是 Windows P1-A 合成工程候选。界面连接真实 Core/Broker/Worker/Observer 进程，但操作仅限本次专用 TEMP 目录内的固定读取夹具。七款真实 Agent 均为 L0，五项能力标志未验证；候选包没有接入真实账户、普通用户文件或真实 Agent 工具入口，不提供 OS 隔离证书。

## 文件与运行前提

桌面运行目录中必须同时存在 `agentguard-desktop.exe` 与 `agentguard-core.exe`，两个文件来自同一次已验证构建。运行已构建的 EXE 不需要 Node/Rust；Windows 必须有 WebView2 Runtime。候选不自装服务、浏览器证书、系统代理或 PATH，不提供签名安装/更新程序。

Observe 独立使用带 Tk 的 Python 3.11+ 与随包完整 `observe/` 源码。普通显式观察入口使用标准库；`tools/test_observe.py` 的 Schema 验收另需 `requirements-ci.lock` 中的固定测试依赖。Observe 不向桌面 Core 发放许可，不能把观察记录当成已阻止操作。

## 桌面启动与固定操作

1. 将候选包完整解压到普通本地目录，先核对包内 SHA-256 清单。不要混用其他版本的 Core/UI。
2. 双击 `agentguard-desktop.exe`，或在该目录执行 `& .\agentguard-desktop.exe`。
3. 点击“启动 / 重连 Core”。Core 在后台独立运行；界面显示仅受控夹具范围。
4. 点击“提出固定测试读取”。Core 先持久化准备状态，在有效准备期限内构造固定夹具，随后显示审批请求。此按钮不是任意文件选择器。
5. 在审批页核对九项说明。拒绝为默认焦点；“仅允许这一次”绑定当前操作及快照。到期、快照变化、失联或授权确认未知时按钮禁用。只读预览与连续授权在本候选中不可用。
6. 批准与执行结果分别显示。Worker 报告、Observer 证据和账本结果应结合历史核对；“收到请求”不等于“已执行”。

普通启动仅在 `%LOCALAPPDATA%\AgentGuard\P1A\ui-session.json` 保存专用 TEMP UUID 会话路径，不保存许可或密钥。真实状态位于该会话的本地文件中。不要手工编辑定位符或复制旧许可；越界、重解析点、损坏或过大的定位文件会阻止启动。

## 撤销、取消、退出与重开

- 尚未消费的请求可在审批页拒绝，或在“授权规则”撤销；以 Core 确认的撤销状态为准。
- 已派发操作使用“取消在途操作”。取消请求、取消确认和进程终止证据分别显示。取消不能撤回已经读取的数据；未确认结果不自动重试。
- 审批窗口关闭只隐藏，既不批准也不自动拒绝；可从待处理请求重新打开，原期限继续计时。浮窗可收起和重开。
- 关闭主窗口退出 UI，Core 继续运行。同版本 UI 重开会尝试重连原 Core。若要停止后台 Core，先在主界面点击“停止 Core”，确认显示未连接后再关闭 UI。
- Core 崩溃或停止后，许可不可继续使用。重新启动 Core 会更换启动期，旧审计只读回放，旧 permit 不恢复。结果未知时先核对历史，不重复批准来猜测是否执行。
- 更新 Core/UI 前先通过旧界面停止旧 Core，再同时替换两个 EXE。旧 Core 不接受身份不匹配的新版界面；不要绕过身份验证。

若定位符损坏或身份不符，先保留该文件及专用会话用于诊断。可从命令行显式创建新的专用测试会话，不动旧历史：

```powershell
$candidateSession = Join-Path ([IO.Path]::GetTempPath()) ('agentguard-session-' + [guid]::NewGuid())
& .\agentguard-desktop.exe --session $candidateSession
```

这个参数只接受 TEMP 的固定 UUID 子目录。停止测试只针对本次窗口/Core，不要按进程名批量结束其他会话。

## 历史与脱敏导出

“操作历史”保持暂停，按入库顺序逐事件前进，区分已验证事实、Agent 说法、推断与未知。历史 MAC 只验证结构时明确提示；没有当前启动密钥不宣称历史 MAC 已验证。来源缺口与被清理段不等于没有发生过事件。

“导出首个脱敏审计页”将一次只读页写入当前专用会话 `exports` 目录内的随机 JSON 文件，并显示实际路径、条数与下一页游标。导出经过白名单投影，不包含完整原始操作、会话 ID、许可票据、密钥或链 MAC；这是部分页导出，不是完整备份或可恢复许可。目录打不开或无法安全核验时拒绝导出，不回退到任意路径。

## Observe 的独立启动与退出

从解压后的项目源目录运行，只选择已经明确获准查看的会话。下面的占位路径必须替换成你明确选择的内容；不要将其理解为扫描所有账户历史的命令。

```powershell
# 打开已有 Observe 脱敏会话目录
python -B .\observe\launch.py --open 'C:\明确选择的Observe会话目录'

# 只观察明确选择的 Reasonix 日志；不自动搜索用户聊天目录
python -B .\observe\app.py --reasonix-log 'D:\明确选择\session.events.jsonl'
```

需要保存脱敏记录时，`launch.py --agent reasonix --source <明确文件> --follow` 持续解析所选文件；关闭浮窗不会停止采集，采集终端按 Ctrl+C 结束本次采集。新建 Codex/Claude 账户任务不属于本候选合成验收，用户自行启动的用法见 `observe/README.md`。

默认新记录在 `%LOCALAPPDATA%\AgentGuard\Observe\sessions`，保留 7 天、单会话 16 MiB、单段 256 KiB、总量 256 MiB，最多 64 段。保存前丢弃原始输出，只持久化脱敏事件；活动会话有锁。清理只处理自己格式的安全会话，不清理任意日志或旧原文目录。完整留存与显式清理命令见 `observe/README.md`。

## 验收命令与运行边界

维护者在完整源码目录、依赖已经按锁安装的环境中运行：

```powershell
python -B tools/test_ui.py --output .work/completion/ui-final
python -B tools/test_observe.py --output .work/completion/observe-final
python -B tools/test_observe_gui.py --output .work/completion/observe-final
```

正式 UI 验收必须包含原生窗口与实际 Core；`--contract-only` 只验证模拟前端合同，不能代替原生流程。测试子进程使用独立 TEMP 会话与复制的 EXE，记录二进制摘要；最终接受结果只适用于报告所列提交和摘要。本说明本身不是验收通过或发布许可。
