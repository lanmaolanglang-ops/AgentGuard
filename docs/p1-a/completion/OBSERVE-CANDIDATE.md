# Observe 0.6 集成候选

日期：2026-12-04。范围是独立观察产品线，L0 与五项保护标志均未改变。

## 实际变更

- `observe/storage.py`：以闭合字段投影生成 event-v2，删除命令、参数、工具输出、Agent 正文、工作目录及目标路径；任意工具名变成 `unknown_tool`，source 引用取摘要，说明仅采用固定模板。归一化数据再次回放时重新投影，避免显示注入自由文本。
- `observe/launch.py`：同时有界读取 stdout/stderr，不将两路原文写盘。新会话保存分段脱敏 JSONL 和原子 manifest；CLI 子进程退出、采集中断和错误只记录固定状态。显式 `--source` 支持三个已有来源的脱敏快照及跟随。
- 默认留存 7 天、单会话 16 MiB、单段 256 KiB、总量 256 MiB，可调。最多 64 段；轮转清理有 manifest 缺口计数。跨进程文件锁保护活动捕获，容量耗尽停止采集。
- 清理仅删除明确根下带产品标记、目录名匹配、无重解析点及未知文件的非活动安全会话。旧版原文目录不自动迁移或删除。
- `observe/session.py`：兼容显式选择的旧捕获，并支持安全段的增量读取、恢复、序列检查、manifest 回退拒绝及轮转缺口显示。
- `observe/app.py`：保留浮窗、详情、历史；限制历史内存条数；Reasonix 只允许用户明确选择文件，不扫描已有会话内容。
- 独立代码审查后收紧：cleanup 在 resolve 前拒绝 junction；JSON metadata 64 KiB 上限、最多64段；首条、分段与 next_sequence 必须连续且与丢弃数相符；每次回放最多512条或约4 MiB，分批未结束时不误报会话已结束。

## 可复现检查

`python -B tools/test_observe.py` 使用项目的锁定 Python 依赖，运行原有 13 项加存储/捕获回归并验证 event-v2。真实合成子进程分别模拟 Codex 与 Claude stdout/stderr，canary 注入命令、参数、工具结果、消息、未知工具名、引用及错误路径后扫描全部新捕获文件。Reasonix 使用专门生成的 journal，保持旧压缩/修订测试。

`python -B tools/test_observe_gui.py` 实际创建 Tk/Win32 窗口，通过独立 PowerShell 的 Windows UI Automation 核对窗口身份，在事件循环中运行键盘详情、Escape、历史按钮及历史回放交互。证据为 `.work/completion/observe/tests.json`、`tests.log`、`gui.json`、`observe-gui.png`。

完整入口汇总时应调用以上脚本。未对真实账号客户端发起任务，也未打开用户既有会话内容。固定版本真实客户端认证、客户端后台任务清理和正式能力升级不由合成回归替代。Observe 的 JSONL 本地摘要引用不是带生产密钥的审计完整性认证；正式 audit-v2 由 I08 独立实现。

2026-12-04 审查后实测：27项回归全部通过，1,248条event-v2输出校验、0条不合格；真实Tk窗口7项交互/证据检查通过。证据根 `.work/completion/observe-reviewed`，正式整体验收仍应对最终提交重复运行。

## 生命周期

安装、采集、打开旧/新会话、显式导入、容量设置、退出、主动清理和卸载说明位于 `observe/README.md`。关闭查看窗口不终止采集；采集终端 Ctrl+C 终止直接 CLI 子进程。没有常驻定时清理服务，保留策略在启动、追加或显式 `--cleanup` 时应用。
