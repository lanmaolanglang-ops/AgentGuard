# AgentGuard Observe V0.5

Windows 上的 Codex、Claude Code 与 Reasonix Studio 只读观察。Codex 和 Claude Code 继续使用同次 CLI 采集，Reasonix 可直接选择已在运行的桌面会话日志。浮窗按 Agent 和会话标记事件。各来源独立增量读取，并按原生调用去重。

## 启动

需要 Windows、带 Tk 的 Python 3.11+、已登录的相应 CLI。两个 PowerShell 窗口分别启动。

~~~powershell
python -B .\observe\launch.py --agent codex --cwd 'D:\你的工作目录'
python -B .\observe\launch.py --agent claude --cwd 'D:\你的工作目录'
~~~

输入任务，启动器自动保存该次调用的 stdout 和 stderr，并打开会话浮窗。Codex 仍使用现有只读沙箱参数。Claude Code 使用官方 print-mode stream-json，启动器将本版会话的工具范围限定为 Read。可用 --codex-exe 或 --claude-exe 指定已安装的原生 exe。

从启动器终端复制会话目录，在一个浮窗中打开两路实时或历史捕获：

~~~powershell
python -B .\observe\launch.py --open $CodexCapture --open $ClaudeCapture
~~~

既有 V0.2 会话目录直接沿用。手动提供原生日志时仍可使用 app.py --agent codex 或 --agent claude，并传入 --source、--cwd 及可选的同次调用 --diagnostics。关闭浮窗不会停止启动器采集。默认存储为 %LOCALAPPDATA%\AgentGuard\Observe\sessions。

## 接入正在运行的 Reasonix Studio

在项目根目录启动。按最近写入时间选择当前会话，或用「浏览日志」打开自定义根目录中的会话。

~~~powershell
python -B .\observe\app.py --pick-reasonix
~~~

在一个浮窗中同时观察三路来源，并且可以用相同选择恢复历史。

~~~powershell
python -B .\observe\app.py --run $CodexCapture --run $ClaudeCapture --pick-reasonix
~~~

已知文件时用 --reasonix-log $ReasonixJournal 替换 --pick-reasonix。只选目标会话的 .events.jsonl。搜索范围包括 REASONIX_STATE_HOME、REASONIX_HOME、%APPDATA%\reasonix、%LOCALAPPDATA%\reasonix 和用户目录 .reasonix。确知工作目录时可加 --reasonix-cwd。否则相对目标按日志文本显示。浮窗关闭、重开只影响 AgentGuard。重开时从 Reasonix 保留的日志恢复历史。同一会话压缩日志后继续跟踪，已经显示的工具调用保留原记录引用。压缩可能移除旧日志行，重新载入后的引用和日志提交时间以压缩快照为准。详情中的 r/l/m 分别指日志修订、非空行号和从零开始的会话消息索引，末段为脱敏引用标识，事件附有 JSONL 记录 SHA-256。

Reasonix 支持 read_file、edit_file、write_file、bash、计划更新和自报摘要标记。无结构化状态的工具返回显示「结果未知」。针对真实会话中的 Shell 删除请求，详情显示可确认的 `rm` 或 `Remove-Item`、字面目标路径和风险参数。动态路径、疑似凭据、原始命令与工具输出均省略。整条 Shell 调用的退出码与删除子命令的实际影响分别呈现。历史可切换到「仅高风险」。工具返回和原生拒绝来自 Reasonix 日志，AgentGuard 保持 Observe。日志按批写入，浮窗增量跟随已写入的记录。浏览器、自定义工具、后台任务最终退出和 OS 级文件副作用目前没有对应的独立观察结果。

## 观察范围

Claude Code V0.3 解析 Read 的 tool_use 与 tool_result、自报及明确归属到该工具的原生拒绝记录。工具请求和返回独立展示，异常或缺失保留未知。浮窗不会用文件名推断文件内容。目标文本、工具返回与独立 OS 事实分别标记。两个适配器使用现有 event-v2，正式保护能力标志保持原状态。

原始日志可能含命令和文件内容。请保存在仅自己可访问的位置，分享前先核对内容。浮窗、风险解释和归一化记录均省略工具原始输出、原始命令参数和代理消息正文。

[Claude Code CLI 参考](https://code.claude.com/docs/en/cli-reference)
