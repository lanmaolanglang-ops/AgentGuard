"""Windows Observe for Codex, Claude Code and selected Reasonix Studio sessions."""
import argparse
import ctypes
from datetime import datetime
import json
from ctypes.wintypes import RECT
from pathlib import Path, PureWindowsPath
import tkinter as tk
from tkinter import filedialog, ttk

from reasonix_events import SUFFIX
from session import FEEDS, Session

BG = "#101a2b"
CARD = "#17243a"
TEXT = "#f1f5ff"
MUTED = "#b3c1d9"
ACCENT = "#7cdfef"
HIGH = "#ffb397"
LINE = "#344664"
FONT = "Microsoft YaHei UI"
RISK = {"high": "高风险", "medium": "中风险", "unknown": "未知"}
WIDTH, HEIGHT = 504, 429


def work_area():
    rect = RECT()
    ctypes.windll.user32.SystemParametersInfoW(48, 0, ctypes.byref(rect), 0)
    return rect


class Monitor:
    def __init__(self, root, sessions):
        self.root = root
        self.sessions = sessions
        self.multi = len(sessions) > 1
        self.includes_reasonix = any(s.reasonix for s in sessions)
        self.latest = {}
        self.bindings = {}
        self.duplicates = set()
        self.rows = {}
        self.events = {}
        self.origins = {}
        self.history = None
        self.panel = None
        self.selected = None
        root.title("AgentGuard | Observe 0.6")
        root.configure(bg=BG)
        root.attributes("-topmost", True)
        root.minsize(425, 300)
        rect = work_area()
        preferred_width = (790 if self.includes_reasonix else 720) if self.multi else WIDTH
        width = min(preferred_width, rect.right - rect.left - 56)
        height = min(502 if self.multi else HEIGHT, rect.bottom - rect.top - 88)
        root.geometry(f"{width}x{height}+{rect.right - width - 38}+{rect.bottom - height - 70}")

        header = tk.Frame(root, bg=BG)
        header.pack(fill="x", padx=19, pady=(15, 7))
        self.label(header, "AgentGuard", 19, bold=True).pack(side="left")
        tk.Label(header, text="OBSERVE  ·  只读", bg="#21445b", fg=ACCENT,
                 font=("Segoe UI", 10, "bold"), padx=11, pady=5).pack(side="right")
        self.subtitle = self.label(root, "等待已选会话", 11, tone=MUTED)
        self.subtitle.pack(anchor="w", padx=20, pady=(0, 10))

        bar = tk.Frame(root, bg=CARD)
        bar.pack(fill="x", padx=19)
        self.status = self.label(bar, "等待日志", 10, bg=CARD, tone=ACCENT)
        self.status.pack(side="left", padx=11, pady=8)
        self.count = self.label(bar, "0 个操作", 10, bg=CARD, tone=MUTED)
        self.count.pack(side="right", padx=11)

        style = ttk.Style(root)
        style.theme_use("clam")
        style.configure("Observe.Treeview", background=CARD, fieldbackground=CARD,
                        foreground=TEXT, rowheight=34, borderwidth=0, font=(FONT, 10))
        style.map("Observe.Treeview", background=[("selected", "#325879")], foreground=[("selected", "#ffffff")])
        style.configure("Observe.Treeview.Heading", background=BG, foreground=MUTED,
                        font=(FONT, 9, "bold"), borderwidth=0, padding=(5, 5))
        descriptions = (("action", "操作", 195), ("risk", "风险", 68), ("state", "记录状态", 195))
        if self.multi:
            agent_width = 207 if self.includes_reasonix else 230
            descriptions = (("agent", "Agent / 会话", agent_width),) + descriptions
        self.tree = ttk.Treeview(root, style="Observe.Treeview", show="headings", selectmode="browse",
                                 columns=[key for key, _, _ in descriptions], height=4)
        for name, caption, width in descriptions:
            self.tree.heading(name, text=caption, anchor="w")
            self.tree.column(name, width=width, minwidth=58, anchor="w", stretch=True)
        self.tree.tag_configure("high", foreground=HIGH)
        self.tree.bind("<ButtonRelease-1>", self.open_high)
        self.tree.bind("<Return>", lambda _: self.open_selection())
        footer = tk.Frame(root, bg=BG)
        footer.pack(side="bottom", fill="x", padx=19, pady=(5, 11))
        self.button(footer, "会话历史", self.open_history).pack(side="left")
        self.button(footer, "查看详情", self.open_selection).pack(side="right")
        self.tree.pack(fill="both", expand=True, padx=19, pady=(6, 5))
        root.after(25, self.tick)

    @staticmethod
    def label(parent, text, size, tone=TEXT, bg=BG, bold=False):
        return tk.Label(parent, text=text, fg=tone, bg=bg, anchor="w",
                        justify="left", font=(FONT, size, "bold" if bold else "normal"))

    @staticmethod
    def button(parent, text, command):
        return tk.Button(parent, text=text, command=command, fg=TEXT, bg="#24425e",
                         activebackground="#325879", activeforeground=TEXT, font=(FONT, 10),
                         relief="flat", borderwidth=0, highlightthickness=1,
                         highlightbackground=LINE, highlightcolor=ACCENT, padx=12, pady=5,
                         cursor="hand2")

    def tick(self):
        changed = set()
        for session in self.sessions:
            if session in self.duplicates:
                continue
            was_closed = session.closed
            incoming = session.poll()
            if session.feed.session:
                identity = session.feed.agent_id, session.feed.session
                if self.bindings.setdefault(identity, session) is not session:
                    self.duplicates.add(session)
                    continue
            for event, detail in incoming:
                self.origins[event["event_id"]] = session
                self.add(event, detail)
            if was_closed != session.closed:
                changed.add(session)
        if changed:
            for row in self.tree.get_children():
                event, detail = self.rows[row]
                if self.origins[event["event_id"]] in changed:
                    self.tree.item(row, values=self.values(event, detail))
            if self.panel is not None and self.selected in self.rows:
                self.show_detail(self.selected)

        selected = [s for s in self.sessions if s not in self.duplicates]
        if self.multi and self.includes_reasonix:
            for session in reversed(selected):
                if (row := self.latest.get(session)) and self.tree.exists(row):
                    self.tree.move(row, "", 0)
        if self.multi:
            names = " + ".join(dict.fromkeys(s.feed.agent_name for s in selected))
            self.subtitle.configure(text=f"{names}  /  {len(selected)} 个会话")
            finished = sum(s.closed for s in selected)
            issues = sum(s.closed and s.status != "会话已结束" for s in selected)
            status = f"{len(selected) - finished} 个跟踪中 · {finished} 个已停止"
            if issues:
                status += f" · {issues} 个异常"
            if self.duplicates:
                status += " · 重复来源已忽略"
            reasonix = next((s for s in selected if s.reasonix), None)
            if reasonix:
                status += f" · Reasonix {reasonix.status}"
        else:
            session = selected[0]
            label = f"会话 {str(session.feed.session)[:8]}" if session.feed.session else "等待会话"
            self.subtitle.configure(text=f"{session.feed.agent_name}  /  {label}")
            status = session.status
        self.status.configure(text=status, fg=HIGH if ("中断" in status or "异常" in status or "不完整" in status) else ACCENT)
        self.root.after(200, self.tick)

    @staticmethod
    def origin(event, detail):
        return f"{detail['agent_name']} · {event['session_id'][:8]}"

    def values(self, event, detail):
        state = self.origins[event["event_id"]].state_label(event, detail)
        action = detail["action"]
        if event["agent_id"] == "A05":
            if event["target_paths"]:
                action += " · " + PureWindowsPath(event["target_paths"][0]["path"]).name
            elif event["tool_name"] == "bash" and detail["verb"] and "原文省略" not in detail["verb"]:
                action += " · " + detail["verb"]
        data = (action, RISK[event["risk_level"]], state)
        return (self.origin(event, detail), *data) if self.multi else data

    def add(self, event, detail):
        self.events[event["event_id"]] = event, detail
        if len(self.events) > 2000:
            oldest = next(iter(self.events))
            del self.events[oldest]
            if not any(row[0]["event_id"] == oldest for row in self.rows.values()):
                self.origins.pop(oldest, None)
            if self.history is not None and self.history_tree.exists(oldest):
                self.history_tree.delete(oldest)
        if self.history is not None:
            self.add_history(event, detail)
        row = event["correlation_id"]
        values = self.values(event, detail)
        tags = (event["risk_level"],)
        self.rows[row] = event, detail
        if self.tree.exists(row):
            self.tree.item(row, values=values, tags=tags)
        else:
            self.tree.insert("", 0, iid=row, values=values, tags=tags)
        session = self.origins[event["event_id"]]
        if event["event_type"] != "task.updated" or session not in self.latest:
            self.latest[session] = row
        children = self.tree.get_children()
        if len(children) > 100:
            pinned = set(self.latest.values()) if self.includes_reasonix and self.multi else set()
            expired = next((key for key in reversed(children) if key not in pinned), None)
            if expired:
                self.tree.delete(expired)
                self.rows.pop(expired, None)
        self.count.configure(text=f"{len(self.events)} 条记录（最多保留 2000 条）")
        if self.panel is not None and self.selected == row:
            self.show_detail(row)

    def close_history(self):
        if self.history is not None:
            self.history.destroy()
            self.history = None

    def open_history(self):
        if self.history is not None:
            self.history.lift()
            return
        self.history = tk.Toplevel(self.root, bg=BG)
        self.history.title("AgentGuard | 会话历史")
        self.history.attributes("-topmost", True)
        self.history.protocol("WM_DELETE_WINDOW", self.close_history)
        self.history.bind("<Escape>", lambda _: self.close_history())
        rect = work_area()
        width = min(920 if self.multi else 716, rect.right - rect.left - 48)
        self.history.geometry(f"{width}x485+{max(rect.left + 12, self.root.winfo_x()-width-18)}+{max(rect.top+12,rect.bottom-575)}")
        heading = tk.Frame(self.history, bg=BG)
        heading.pack(fill="x", padx=19, pady=13)
        self.label(heading, "会话历史", 17, bold=True).pack(side="left")
        self.button(heading, "查看记录", self.open_history_selection).pack(side="right")
        if self.includes_reasonix:
            self.history_high_only = tk.BooleanVar(self.history)
            tk.Checkbutton(heading, text="仅高风险", variable=self.history_high_only, command=self.populate_history,
                           bg=BG, fg=TEXT, activebackground=BG, activeforeground=TEXT,
                           selectcolor=CARD, font=(FONT, 10)).pack(side="right", padx=12)
        table = tk.Frame(self.history, bg=BG)
        table.pack(fill="both", expand=True, padx=19, pady=(0, 16))
        columns = (("seq", "序号", 52), ("action", "操作", 174),
                   ("stage", "记录阶段", 161), ("source", "来源", 180))
        if self.multi:
            columns = (("agent", "Agent / 会话", 212),) + columns[1:]
        self.history_tree = ttk.Treeview(table, style="Observe.Treeview", show="headings",
            selectmode="browse", columns=[key for key, _, _ in columns])
        self.history_tree.tag_configure("high", foreground=HIGH)
        for key, name, size in columns:
            self.history_tree.heading(key, text=name, anchor="w")
            self.history_tree.column(key, width=size, minwidth=48, stretch=key != "seq", anchor="w")
        scroll = ttk.Scrollbar(table, command=self.history_tree.yview)
        self.history_tree.configure(yscrollcommand=scroll.set)
        scroll.pack(side="right", fill="y")
        self.history_tree.pack(side="left", fill="both", expand=True)
        self.history_tree.bind("<Double-1>", lambda _: self.open_history_selection())
        self.history_tree.bind("<Return>", lambda _: self.open_history_selection())
        self.history_tree.bind("<ButtonRelease-1>", self.open_high_history)
        self.populate_history()

    def populate_history(self):
        self.history_tree.delete(*self.history_tree.get_children())
        for event, detail in self.events.values():
            self.add_history(event, detail)

    def add_history(self, event, detail):
        if self.includes_reasonix and self.history_high_only.get() and event["risk_level"] != "high":
            return
        label = self.origin(event, detail) if self.multi else event["ingest_seq"]
        self.history_tree.insert("", "end", iid=event["event_id"], tags=(event["risk_level"],),
            values=(label, detail["action"], detail["state"], detail["source_label"]))

    def open_high_history(self, mouse):
        item = self.history_tree.identify_row(mouse.y)
        if item in self.events and self.events[item][0]["risk_level"] == "high":
            self.show_detail(item, historical=True)

    def open_history_selection(self):
        if selected := self.history_tree.selection():
            self.show_detail(selected[0], historical=True)

    def open_high(self, event):
        row = self.tree.identify_row(event.y)
        if row in self.rows and self.rows[row][0]["risk_level"] == "high":
            self.show_detail(row)

    def open_selection(self):
        if selected := self.tree.selection():
            self.show_detail(selected[0])

    def close_panel(self):
        if self.panel is not None:
            self.panel.destroy()
            self.panel = None
        self.selected = None

    def show_detail(self, row, historical=False):
        event, detail = (self.events if historical else self.rows)[row]
        self.selected = None if historical else row
        state = detail["state"] if historical else self.origins[event["event_id"]].state_label(event, detail)
        if self.panel is None:
            self.panel = tk.Toplevel(self.root, bg=BG)
            self.panel.title("AgentGuard | 风险详情")
            self.panel.attributes("-topmost", True)
            self.panel.protocol("WM_DELETE_WINDOW", self.close_panel)
            self.panel.bind("<Escape>", lambda _: self.close_panel())
            rect = work_area()
            w, h = min(650, rect.right - rect.left - 32), min(785, rect.bottom - rect.top - 110)
            x = max(rect.left + 12, self.root.winfo_x() - w - 20)
            self.panel.geometry(f"{w}x{h}+{x}+{rect.bottom - h - 78}")
            self.panel.minsize(min(440, w), min(375, h))
            self.body = tk.Text(self.panel, bg=BG, fg=TEXT, bd=0, padx=23, pady=18, wrap="word",
                                font=(FONT, 10), selectbackground="#325879", spacing1=1, spacing3=1,
                                highlightthickness=0, takefocus=True)
            scroll = ttk.Scrollbar(self.panel, command=self.body.yview)
            self.body.configure(yscrollcommand=scroll.set)
            scroll.pack(side="right", fill="y")
            self.body.pack(fill="both", expand=True)
            self.body.tag_configure("title", font=(FONT, 17, "bold"), spacing3=6)
            self.body.tag_configure("heading", font=(FONT, 10, "bold"), foreground=ACCENT)
            self.body.tag_configure("meta", font=(FONT, 10), foreground=MUTED)
            self.body.tag_configure("high", foreground=HIGH)

        self.panel.lift()
        body = self.body
        body.configure(state="normal")
        body.delete("1.0", "end")
        body.insert("end", f"{self.origin(event, detail)}  /  Observe 只读\n", "heading")
        body.insert("end", detail["action"] + "\n", "title")
        body.insert("end", f"{RISK[event['risk_level']]}  ·  {state}\n", event["risk_level"])
        if note := detail.get("result_note"):
            body.insert("end", note + "\n", "meta")
        body.insert("end", "\n")
        paths = event["target_paths"]
        targets = "\n".join(p["path"] for p in paths) if paths else "具体目标未知"
        operation = detail["verb"] or event["tool_name"]
        if parameters := detail.get("parameters"):
            operation += f"\n{parameters}"
        for heading, content in (
            ("Agent 操作", operation),
            ("可能影响的资源", targets),
            ("风险原因", detail["why"]),
            ("可逆性", detail["reversible"]),
            ("日志记录", "\n".join(detail["verified"])),
            ("独立验证", "本会话未独立验证 OS 操作和资源影响。"),
            ("仍未知", "\n".join(detail["unknown"])),
        ):
            body.insert("end", heading + "\n", "heading")
            body.insert("end", content + "\n\n")
        body.insert("end", f"来源  {detail['source_label']}  ·  {event['source']['source_event_id']}\n", "meta")
        body.insert("end", f"会话 ID  {event['session_id']}\n", "meta")
        if event["agent_id"] == "A05":
            path = self.origins[event["event_id"]].tail.path
            body.insert("end", f"日志文件  {path.name}\n", "meta")
        body.configure(state="disabled")


def pick_reasonix(root):
    root.withdraw()
    dialog = tk.Toplevel(root, bg=BG)
    dialog.title("AgentGuard | 选择 Reasonix 会话")
    dialog.geometry("840x390")
    dialog.minsize(550, 280)
    dialog.attributes("-topmost", True)
    found = []
    selected = None

    def choose(path=None):
        nonlocal selected
        if path is not None:
            selected = Path(path).resolve()
            dialog.destroy()

    def choose_row():
        if rows := table.selection():
            choose(found[int(rows[0])][0])

    def browse():
        choose(filedialog.askopenfilename(parent=dialog, title="选择 Reasonix 会话事件日志",
               filetypes=[("Reasonix session journal", "*.events.jsonl")]) or None)

    Monitor.label(dialog, "选择要观察的 Reasonix 会话", 16, bold=True).pack(anchor="w", padx=16, pady=(14, 3))
    Monitor.label(dialog, "点击浏览日志选择明确文件；不会扫描已有会话内容", 10, tone=MUTED).pack(anchor="w", padx=16)
    bar = tk.Frame(dialog, bg=BG)
    bar.pack(side="bottom", fill="x", padx=16, pady=12)
    Monitor.button(bar, "浏览日志…", browse).pack(side="left")
    Monitor.button(bar, "开始观察", choose_row).pack(side="right")
    frame = tk.Frame(dialog, bg=BG)
    frame.pack(fill="both", expand=True, padx=16, pady=(12, 0))
    table = ttk.Treeview(frame, show="headings", selectmode="browse", columns=("project", "updated", "session"))
    table.heading("project", text="项目")
    table.heading("updated", text="最近写入")
    table.heading("session", text="会话日志")
    table.column("project", width=130, stretch=False)
    table.column("updated", width=150, stretch=False)
    table.column("session", width=490)
    scroll = ttk.Scrollbar(frame, command=table.yview)
    table.configure(yscrollcommand=scroll.set)
    scroll.pack(side="right", fill="y")
    table.pack(fill="both", expand=True)
    for i, (path, updated) in enumerate(found):
        table.insert("", "end", iid=str(i), values=(
            path.parent.parent.name, datetime.fromtimestamp(updated).strftime("%m-%d %H:%M:%S"),
            path.name.removesuffix(SUFFIX),
        ))
    if found:
        table.selection_set("0")
        table.focus("0")
    table.bind("<Double-1>", lambda mouse: choose_row() if table.identify_row(mouse.y) else None)
    table.bind("<Return>", lambda _: choose_row())
    dialog.bind("<Escape>", lambda _: dialog.destroy())
    table.focus_set()
    root.wait_window(dialog)
    return selected


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, help="Official per-session CLI JSON stream")
    parser.add_argument("--cwd", type=Path, help="Working directory used by the selected CLI")
    parser.add_argument("--diagnostics", type=Path, help="Optional stderr from the same CLI invocation")
    parser.add_argument("--agent", choices=FEEDS, default="codex", help="Source format for --source")
    parser.add_argument("--run", type=Path, action="append", help="Select a session folder; repeat to combine")
    reasonix_source = parser.add_mutually_exclusive_group()
    reasonix_source.add_argument("--pick-reasonix", action="store_true", help="Choose a Reasonix session in the UI")
    reasonix_source.add_argument("--reasonix-log", type=Path, help="Attach to an existing Reasonix session journal")
    parser.add_argument("--reasonix-cwd", type=Path, help="Known working directory for relative Reasonix targets")
    args = parser.parse_args()
    sessions = []
    if args.run:
        if any((args.source, args.cwd, args.diagnostics)):
            parser.error("Use --run or the explicit --source/--cwd selection")
        for folder in dict.fromkeys(path.resolve() for path in args.run):
            metadata = json.loads((folder / "session.json").read_text(encoding="utf-8"))
            sessions.append(Session(folder / "events.jsonl", Path(metadata["workspace"]) if metadata.get("workspace") else None,
                                    folder / "codex.stderr.log", folder))
    elif args.source and args.cwd and args.cwd.is_absolute():
        if args.agent == "reasonix":
            parser.error("Use --reasonix-log and --reasonix-cwd for Reasonix")
        diagnostics = args.diagnostics.resolve() if args.diagnostics else None
        sessions.append(Session(args.source.resolve(), args.cwd.resolve(), diagnostics, agent=args.agent))
    elif args.source or args.cwd or args.diagnostics:
        parser.error("Provide --source and an absolute --cwd")
    if args.reasonix_cwd and not (args.reasonix_cwd.is_absolute() and (args.reasonix_log or args.pick_reasonix)):
        parser.error("--reasonix-cwd requires an absolute path and a Reasonix source")
    if not sessions and not (args.reasonix_log or args.pick_reasonix):
        parser.error("Provide --run, --source and --cwd, --pick-reasonix or --reasonix-log")
    ctypes.windll.user32.SetProcessDPIAware()
    root = tk.Tk()
    journal = pick_reasonix(root) if args.pick_reasonix else args.reasonix_log
    if journal:
        journal = journal.resolve()
        if not journal.name.endswith(SUFFIX) or not journal.is_file():
            root.destroy()
            parser.error("Select an existing Reasonix *.events.jsonl journal")
        sessions.append(Session(journal, args.reasonix_cwd, agent="reasonix"))
    if sessions:
        Monitor(root, sessions)
        root.deiconify()
        root.mainloop()
    else:
        root.destroy()


if __name__ == "__main__":
    main()
