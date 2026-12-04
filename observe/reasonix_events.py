"""Read Reasonix Studio's persisted session journal without changing its state."""
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path, PureWindowsPath
import re
from uuid import NAMESPACE_URL, uuid5

from codex_events import READ, EventFeed, literal_path

SUFFIX = ".events.jsonl"
FILE_TOOLS = {"read_file": "file_read", "edit_file": "file_change", "write_file": "file_change"}
SHELL_VERBS = re.compile(
    r"(?i)^\s*(?:&\s*)?(powershell(?:\.exe)?|pwsh(?:\.exe)?|cmd(?:\.exe)?|python(?:\.exe)?|"
    r"node(?:\.exe)?|git(?:\.exe)?|rg(?:\.exe)?|dotnet|cargo|npm|curl(?:\.exe)?|Get-Item|"
    r"Set-Content|Add-Content|Copy-Item|Move-Item|New-Item)(?=\s|$)"
)
SECRET_PATH = re.compile(
    r"(?i)(?:sk-[a-z0-9_-]{8,}|gh[pousr]_[a-z0-9_]{8,}|github_pat_[a-z0-9_]+|"
    r"AKIA[A-Z0-9]{16}|xox[a-z]-[a-z0-9-]+|(?:token|secret|password|api[_-]?key)\s*[:=]|"
    r"eyJ[a-z0-9_-]{10,}\.[a-z0-9_-]{10,}|[a-z0-9_-]{48,}|"
    r"(?:api[_-]?key|access[_-]?token|password|passwd|client[_-]?secret|bearer)[_-][a-z0-9_-]{8,})"
)
SENSITIVE_FILE = re.compile(
    r"(?i)^(?:\.env(?:\..+)?|\.npmrc|\.netrc|credentials(?:\..+)?|provider-keys\.json|"
    r"id_(?:rsa|ed25519)|.+\.(?:pem|pfx|key))$"
)


# Retain quotes so command separators inside arguments cannot become commands.
SHELL_WORD = re.compile(
    r"""&&|\|\||[<>]+(?:&[0-9]+)?|[;&|\r\n]|(?:'[^'\r\n]*'|"(?:\\.|[^"\\\r\n])*"|\\[^\r\n]|[^\s'"\\;&|<>(){}]+)+"""
)
SHELL_FILE = re.compile(r"(?i)^(?:\.env(?:\.[\w-]+)?|[\w. -]+\.(?:tmp|bak|old|txt|md|log|json|ya?ml|"
                        r"csv|py|js|ts|tsx|html|css|png|zip|lock|pem|key|cfg|toml|ps1|sh))$")
BASH_FLAGS = {"-f": "不询问确认", "--force": "不询问确认",
              "-r": "递归处理目录", "-R": "递归处理目录", "--recursive": "递归处理目录"}
POWERSHELL_FLAGS = {"-force": "尝试移除隐藏或只读项", "-recurse": "递归处理目录",
                    "-whatif": "预览操作"}


def command_segments(command):
    """Yield simple command text and its preceding connector."""
    words, connector = [], None
    pos = 0
    for token in SHELL_WORD.finditer(command):
        if command[pos:token.start()].strip():
            return
        pos = token.end()
        value = token.group()
        if value.startswith("#"):
            break
        if value.startswith("<<"):
            return
        if value in ("&&", "||", ";", "&", "|", "\r", "\n"):
            if words:
                yield connector, words
            words, connector = [], value
        else:
            words.append(value)
    else:
        if command[pos:].strip():
            return
    if words:
        yield connector, words


def literal_word(word, *, powershell=False):
    if word[:1] in ('"', "'") and word[-1:] == word[:1]:
        quote = word[0]
        word = word[1:-1]
        if quote in word:
            return None
        if quote == '"' and not powershell:
            word = word.replace('\\\\', '\\')
    elif '"' in word or "'" in word or ('\\' in word and not powershell):
        return None
    return word


def shell_target(operand, cwd, *, powershell=False):
    value = literal_word(operand, powershell=powershell)
    if not value or value.startswith("~") or any(c in value for c in "#@!(){}"):
        return None
    if not ("/" in value or "\\" in value or SHELL_FILE.fullmatch(value) or value in (".", "..")):
        return None
    # A POSIX-rooted path can be a Git Bash mount. Preserve its spelling for display.
    if value.startswith("/") and not value.startswith("//") and not powershell:
        return value if safe_path(value[1:], PureWindowsPath()) else None
    if cwd is None:
        return safe_path(value, PureWindowsPath())
    base = PureWindowsPath(cwd)
    return safe_path(value, base)


def deletion_intent(command, cwd):
    """Extract literal rm/Remove-Item targets and a fixed list of risk switches."""
    if len(command) > 16384:
        return None
    scope = cwd
    for connector, segment in command_segments(command):
        if connector and connector != "&&":
            scope = None
        verb = segment[0].casefold()
        args = segment[1:]
        if verb == "cd":
            target = shell_target(args[0], None) if len(args) == 1 else None
            scope = target if target and PureWindowsPath(target).is_absolute() else None
        elif verb in ("eval", "source", ".", "pushd", "popd"):
            scope = None
        elif verb in ("rm", "remove-item"):
            return deletion_arguments(verb, args, scope)
    return None


def deletion_arguments(verb, args, cwd):
    powershell = verb == "remove-item"
    known = POWERSHELL_FLAGS if powershell else BASH_FLAGS
    flags = {}
    paths = []
    options = True
    omitted = False
    for arg in args:
        if arg.startswith(("<", ">")):
            break
        if options and not powershell and arg == "--":
            options = False
        elif options and arg.startswith("-"):
            flag = arg.casefold() if powershell else arg
            if flag in known:
                flags[flag] = known[flag]
            elif powershell and flag in ("-path", "-literalpath"):
                continue
            elif not powershell and re.fullmatch(r"-[frR]{2,3}", flag):
                flags[flag] = "、".join(dict.fromkeys(known["-" + c] for c in flag[1:]))
            else:
                omitted = True
                break
        elif path := shell_target(arg, cwd, powershell=powershell):
            paths.append(path)
        else:
            omitted = True
    return {"verb": "Remove-Item" if powershell else "rm", "paths": list(dict.fromkeys(paths)),
            "flags": flags, "omitted": omitted}


def object_value(value):
    return value if isinstance(value, dict) else {}


def safe_path(value, cwd):
    if (not isinstance(value, str) or len(value) > 2048 or any(c in value for c in '="\'')
            or any(ord(c) < 32 or ord(c) == 127 for c in value)):
        return None
    path = literal_path(value, cwd)
    if path is None or ":" in path[2:] or SECRET_PATH.search(path):
        return None
    return path


def discover_reasonix():
    roots = [os.getenv("REASONIX_STATE_HOME"), os.getenv("REASONIX_HOME")]
    if appdata := os.getenv("APPDATA"):
        roots.append(Path(appdata) / "reasonix")
    if local := os.getenv("LOCALAPPDATA"):
        roots.append(Path(local) / "reasonix")
    roots.append(Path.home() / ".reasonix")
    found = {}
    for root in dict.fromkeys(Path(x) for x in roots if x):
        for pattern in ("sessions/*" + SUFFIX, "projects/*/sessions/*" + SUFFIX):
            for path in root.glob(pattern):
                try:
                    found[path.resolve()] = path.stat().st_mtime
                except OSError:
                    continue
    return sorted(found.items(), key=lambda e: e[1], reverse=True)


def journal_sidecar(source, suffix):
    return source.with_name(source.name.removesuffix(SUFFIX) + suffix)


def record_time(value):
    if not isinstance(value, str):
        return None
    try:
        stamp = datetime.fromisoformat(value)
    except ValueError:
        return None
    return stamp.astimezone(timezone.utc).isoformat(timespec="milliseconds") if stamp.tzinfo else None


class ReasonixFeed(EventFeed):
    agent_id = "A05"
    agent_name = "Reasonix"

    def __init__(self, cwd, source):
        super().__init__(cwd if cwd is not None else PureWindowsPath())
        self.has_cwd = cwd is not None
        self.session = uuid5(NAMESPACE_URL, "reasonix:" + os.path.normcase(str(source.resolve())))
        self.requests = {}
        self.line = 0
        self.revision = None
        self.message_count = 0
        self.snapshot_floor = None

    def resume_snapshot(self):
        if self.revision is not None:
            self.snapshot_floor = self.revision
        self.revision = None
        self.line = 0
        self.message_count = 0

    def events(self, raw):
        self.line += 1
        entry = object_value(json.loads(raw))
        version = entry.get("schema_version")
        if type(version) is not int or version not in (1, 3) or entry.get("type") not in ("append", "replace"):
            raise ValueError("Reasonix 日志记录格式不受支持")
        revision, base = entry.get("revision"), entry.get("base_revision")
        messages = entry.get("messages")
        if type(revision) is not int or type(base) is not int or not isinstance(messages, list):
            raise ValueError("Reasonix 日志缺少修订或消息")
        if self.revision is not None and revision <= self.revision:
            return []
        kind = entry["type"]
        if self.snapshot_floor is not None:
            if kind != "replace" or revision < self.snapshot_floor:
                self.conflict = True
                return []
            self.snapshot_floor = None
        index = 0 if kind == "replace" else entry.get("message_index")
        if ((kind == "append" and (self.revision is None or type(index) is not int or index != self.message_count))
                or (self.revision is not None and base != self.revision)):
            self.conflict = True
            return []
        self.revision = revision
        self.message_count = index + len(messages)
        pending = []
        for offset, value in enumerate(messages):
            message = object_value(value)
            role = message.get("role")
            if role == "assistant":
                calls = message.get("tool_calls")
                for item in calls if isinstance(calls, list) else ():
                    if row := self.request(item):
                        pending.append((offset, *row))
                if "content" in message and not calls:
                    report = f"report-{index + offset}"
                    pending.append((offset, "agent.report", {"id": report, "type": "agent_message"}))
            elif role == "tool":
                pending.extend((offset, phase, fields) for phase, fields in self.result(message))

        if not pending:
            return []
        stamp = record_time(entry.get("created_at"))
        digest = hashlib.sha256(raw).hexdigest()
        rows = []
        for offset, phase, item in pending:
            key = (item["id"], phase)
            if key in self.seen:
                continue
            self.seen.add(key)
            self.seq += 1
            locator = f"r{revision}/l{self.line}/m{index + offset}/{phase}/{item['id'][:12]}"
            event, detail = self.convert(raw, phase, item, artifact_digest=digest,
                                         source_event_id=locator, timestamp=stamp)
            self.decorate(event, detail, item, phase)
            rows.append((event, detail))
        return rows

    def request(self, value):
        call = object_value(value)
        key, name = call.get("id"), call.get("name")
        if not isinstance(key, str) or not key or key in self.requests or not isinstance(name, str):
            return None
        if name not in (*FILE_TOOLS, "bash", "todo_write", "complete_step"):
            return None
        given = call.get("arguments")
        try:
            args = object_value(json.loads(given)) if isinstance(given, str) else object_value(given)
        except ValueError:
            args = {}
        item = {"id": hashlib.sha256(key.encode("utf-8", "surrogatepass")).hexdigest()[:32],
                "type": FILE_TOOLS.get(name, "command_execution"), "name": name}
        if name in FILE_TOOLS:
            target = safe_path(args.get("path"), self.cwd)
            if name == "read_file":
                item["path"] = target
            else:
                item["changes"] = [{"kind": "update", "path": target}]
        elif name == "bash" and isinstance(command := args.get("command"), str):
            base = self.cwd if self.has_cwd else None
            if deletion := deletion_intent(command, base):
                item["deletion"] = deletion
            elif match := READ.match(command.lstrip()) or SHELL_VERBS.match(command):
                item["command"] = " ".join(match.group(1).split())
        self.requests[key] = item
        return ("agent.plan" if name == "todo_write" else "agent.report"
                if name == "complete_step" else "tool.requested"), item

    def result(self, message):
        key = message.get("tool_call_id")
        item = self.requests.get(key) if isinstance(key, str) else None
        if not item or item["name"] != message.get("name") or item["name"] in ("todo_write", "complete_step"):
            return []
        execution = object_value(message.get("tool_execution"))
        failure = message.get("tool_failure")
        state, code = execution.get("state"), execution.get("exitCode")
        result = dict(item)
        if execution.get("shell") == "git-bash":
            result["shell"] = "Git Bash"
        if isinstance(failure, dict) and failure.get("blocked") is True:
            return [("native.denied", result)]
        if state == "background_started":
            return [("item.started", {**result, "background": True})]
        if type(code) is int and -(2**31) <= code < 2**32:
            result["exit_code"] = code
        if isinstance(failure, dict) or state in ("failed", "not_run") or (type(code) is int and code != 0):
            result["status"] = "failed"
        elif state == "completed" and type(code) is int and code == 0:
            result["status"] = "completed"
        if state == "not_run":
            result["not_run"] = True
        return [("item.completed", result)]

    def decorate(self, event, detail, item, phase):
        if not self.has_cwd:
            event["working_directory"] = None
        event["evidence"][0]["description"] = "Reasonix 会话日志记录，OS 副作用未独立核验。"
        detail["source_label"] = "Reasonix 会话日志 · " + {
            "agent.plan": "计划", "agent.report": "自报", "tool.requested": "工具调用",
            "native.denied": "原生拒绝", "item.started": "后台尝试", "item.completed": "工具返回",
        }[phase]
        if phase == "tool.requested":
            detail["state"] = "工具调用 · 结果未知"
            detail["verified"][0] = "日志记录了关联的工具调用，尚无执行结果。"
        elif phase == "item.completed" and event["execution_state"] == "unknown":
            detail["state"] = "工具已返回 · 结果未知"
            detail["unknown"].append("返回未提供可确认成功或失败的结构化状态。")
        elif item.get("not_run"):
            detail["state"] = "工具报告未运行"
        elif item.get("background"):
            detail["state"] = "工具报告后台启动"
        if item.get("name") in ("edit_file", "write_file"):
            detail["why"] = "日志指向文件写入或编辑工具，目标内容可能被修改。"
        if any(SENSITIVE_FILE.match(PureWindowsPath(p["path"]).name) for p in event["target_paths"]):
            event["risk_level"] = "high"
            detail["action"] = "读取疑似敏感配置" if item["type"] == "file_read" else "修改疑似敏感配置"
            detail["why"] = "目标名称匹配常用凭据或敏感配置文件，内容与实际影响未知。"
        if item.get("name") == "bash":
            if deletion := item.get("deletion"):
                self.explain_deletion(event, detail, deletion)
                if shell := item.get("shell"):
                    detail["verified"].append(f"Reasonix 报告的 Shell 为 {shell}。")
                if event["execution_state"] in ("succeeded", "failed"):
                    code = item.get("exit_code")
                    note = f"整条 Shell 调用退出码为 {code}。" if code is not None else ""
                    detail["result_note"] = note + "删除子命令和磁盘变化未单独核验。"
            elif not detail["verb"]:
                detail["verb"] = item.get("command", "Shell 命令（原文省略）")
            state = event["execution_state"]
            if not item.get("not_run") and state in ("succeeded", "failed"):
                detail["state"] = "Shell 返回成功" if state == "succeeded" else "Shell 返回失败"
        if event["timestamp"]:
            detail["verified"].append(f"日志提交时间（UTC） {event['timestamp']}。")



    @staticmethod
    def explain_deletion(event, detail, deletion):
        flags = deletion["flags"]
        preview = "-whatif" in flags
        event["risk_level"] = "unknown" if preview else "high"
        detail["action"] = "请求预览删除范围" if preview else "请求删除文件或目录"
        detail["verb"] = deletion["verb"]
        if flags:
            spellings = {"-force": "-Force", "-recurse": "-Recurse", "-whatif": "-WhatIf"}
            detail["parameters"] = " · ".join(
                f"{spellings.get(flag, flag)}（{description}）" for flag, description in flags.items())
        detail["why"] = ("识别到预览参数。实际运行范围取决于 Shell 解释。"
                         if preview else "若删除指令执行，目标可能被移除，通常无法通过回收站恢复。")
        if any("递归" in description for description in flags.values()):
            detail["why"] += " 递归参数可能影响目录内的子项。"
        detail["reversible"] = "依赖备份或版本历史，恢复能力未知。"
        paths = deletion["paths"]
        if paths:
            event["target_paths"] = [{"path": value, "verification": "lexical", "object_digest": None}
                                     for value in paths]
            event["missing_fields"].remove("target_paths")
            detail["unknown"].pop(0)
            detail["verified"].append("目标来自命令中的字面路径，仅按文本解析。")
            if any(not (p.startswith("/") or PureWindowsPath(p).is_absolute()) for p in paths):
                detail["unknown"].append("相对目标的实际所在目录未确认。")
        if deletion["omitted"]:
            detail["unknown"].append("部分参数或目标无法安全解析，已省略。")
