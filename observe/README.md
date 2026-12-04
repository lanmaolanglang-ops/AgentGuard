# AgentGuard Observe 0.6 候选

Windows 上的 Codex、Claude Code、Reasonix Studio 只读观察。L0 和五项保护标志保持 false。客户端报告成功、原生拒绝和实际 OS 副作用分别解释，Observe 不签发许可、不控制保护等级。

## 安装与启动

需要带 Tk 的 Python 3.11+。从完整项目目录直接运行，无需安装后台服务或修改系统配置。若创建新 Codex/Claude 会话，相应 CLI 必须已安装并登录；本项目的合成验收不调用账户 CLI。

```powershell
python -B .\observe\launch.py --agent codex --cwd 'D:\你的工作目录'
python -B .\observe\launch.py --agent claude --cwd 'D:\你的工作目录'
```

输入任务后采集同次 CLI 的 stdout/stderr，在有界内存中解析并丢弃原文。Codex 使用原有 read-only 沙箱参数；Claude 使用 print-mode stream-json 和仅 Read 工具范围。这些是客户端限制，不代表 AgentGuard 已提供系统隔离。可用 --codex-exe / --claude-exe 指定原生 exe。--no-window 只采集，不打开浮窗。

默认保存位置为 %LOCALAPPDATA%\AgentGuard\Observe\sessions。新目录只包含 session.json、原子 manifest.json、events-00000001.jsonl 等脱敏段、锁和退出状态。默认不保存原始命令、工具输出、Agent 正文、工作目录或目标路径，source 引用变为 SHA-256。CLI 自己的数据保留由原产品管理。

```powershell
python -B .\observe\launch.py --open 'C:\明确选择的会话目录'
```

可重复 --open 合并观察。旧版 raw capture 仍可用显式 --open 读取；旧文件不会自动改写或清理。关闭浮窗不会结束采集，采集终端 Ctrl+C 终止由启动器创建的直接 CLI 子进程。客户端自己启动的后台任务不在独立验证范围内。

## 显式选择原生日志

Reasonix 不自动扫描用户会话目录。浮窗可用 --pick-reasonix 打开文件选择器，选定后只跟踪该文件；直接指定路径时可用：

```powershell
python -B .\observe\app.py --reasonix-log 'D:\明确选择\session.events.jsonl'
```

已知实际工作目录时才加 --reasonix-cwd。不知道时相对路径保持未知。直接浮窗观察不另存新副本。若需要保存脱敏快照或持续采集：

```powershell
python -B .\observe\launch.py --agent reasonix --source 'D:\明确选择\session.events.jsonl'
python -B .\observe\launch.py --agent reasonix --source 'D:\明确选择\session.events.jsonl' --follow
```

相同 --source 入口支持 Codex / Claude 原生日志。只读取明确路径，不复制原文。Reasonix 的快照压缩、增量修订、调用去重沿用原实现；缺少可靠状态时显示未知。Shell 整体退出码不证明其中删除子命令的磁盘效果。

## 留存、容量和清理

默认参数为 **7 天、单会话 16 MiB、单段 256 KiB、总量 256 MiB**，可在每次采集时调整。原始 stdout/stderr 留存没有开关，始终关闭。

```powershell
python -B .\observe\launch.py --agent codex --cwd 'D:\项目' --retention-days 14 --max-session-mb 32 --segment-kb 512 --max-total-mb 512
python -B .\observe\launch.py --capture-root 'D:\ObserveCaptures' --cleanup
python -B .\observe\launch.py --capture-root 'D:\ObserveCaptures' --delete-session 'D:\ObserveCaptures\明确的32位会话ID'
```

容量到达单会话上限时按完整段轮转，manifest 记录丢弃数量，恢复界面显示历史缺口。每会话最多 64 个段。达到总量上限时先清理非活动的旧安全会话，正在采集的会话受锁保护；仍没有空间就停止新采集并记录失败，不能默默继续写入。自动保留清理在启动和追加时执行，长期不运行时没有后台定时删除；--cleanup 可主动应用指定规则。

清理只处理带正确产品格式标记、位于所选根下、无链接或未知文件的安全会话目录。不会处理旧版原文目录或任意用户日志。UI 历史最多保留最近 2000 条，完整可用历史由磁盘段及其容量决定。退出后需要卸载时移除程序文件即可；对新安全采集目录使用上述清理命令，对旧版原始日志先自行检查再处理。

## 验证

```powershell
# 使用已安装 requirements-ci.lock 的项目 Python 环境
python -B tools\test_observe.py
python -B tools\test_observe_gui.py
```

第一入口保留 13 项历史回归，增加捕获隐私 canary、真实合成 CLI 子进程、容量/轮转/恢复/清理/异常输入测试，并逐条检查 event-v2。第二入口实际创建 Tk 窗口、通过 Windows UI Automation 核对窗口身份，执行键盘详情和历史按钮交互；测试只生成专用无敏感会话。证据写入 .work/completion/observe。正式固定版本客户端的真实账户会话验证需要独立运行，不由这些测试冒充。
