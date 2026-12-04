"""Real Tk windows and event-loop interaction using only generated safe sessions."""
import argparse
import ctypes
import json
from pathlib import Path
import sys
import subprocess
import tempfile
import time
import tkinter as tk
from tkinter import ttk

ROOT = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(ROOT / "observe")]
from app import Monitor
from session import Session
from storage import SafeCapture
from test_storage import example


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ROOT / ".work/completion/observe")
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    findings = []
    error = []
    with tempfile.TemporaryDirectory(prefix="agentguard-observe-gui-") as folder:
        store = SafeCapture(folder, "codex")
        store.append(*example())
        store.manifest["terminal"] = "turn.completed"
        store.finish()
        session = Session(store.folder / "unused", None, folder=store.folder)
        ctypes.windll.user32.SetProcessDPIAware()
        root = tk.Tk()
        monitor = Monitor(root, [session])
        root.update()

        def verify():
            try:
                root.update_idletasks()
                if not root.winfo_viewable() or not ctypes.windll.user32.IsWindow(root.winfo_id()):
                    raise AssertionError("native_window_not_created")
                findings.append("native_visible_window")
                handle = ctypes.windll.user32.GetAncestor(root.winfo_id(), 2)
                script = ("Add-Type -AssemblyName UIAutomationClient; Add-Type -AssemblyName UIAutomationTypes; "
                          f"$e=[System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]{handle}); "
                          "$e.Current.Name")
                probe = subprocess.Popen(["powershell", "-NoProfile", "-Command", script],
                    stdout=subprocess.PIPE, stderr=subprocess.PIPE, creationflags=subprocess.CREATE_NO_WINDOW)
                deadline = time.monotonic() + 10
                while probe.poll() is None and time.monotonic() < deadline:
                    root.update()
                    time.sleep(0.02)
                if probe.poll() is None:
                    probe.kill()
                stdout, _ = probe.communicate()
                assert probe.returncode == 0 and b"AgentGuard" in stdout, "uia_native_window_missing"
                findings.append("independent_windows_uia_window_identity")
                rows = monitor.tree.get_children()
                assert len(rows) == 1
                assert monitor.tree.item(rows[0], "values")[1] == "高风险"
                findings.append("rendered_high_risk_row")
                monitor.tree.selection_set(rows[0])
                monitor.tree.focus(rows[0])
                monitor.tree.focus_force()
                monitor.tree.event_generate("<Return>")
                root.update()
                assert monitor.panel and monitor.panel.winfo_viewable()
                contents = monitor.body.get("1.0", "end")
                assert "Observe 只读" in contents and "独立验证" in contents
                assert "PRIVATE_CANARY" not in contents
                findings.append("keyboard_detail_and_private_render")
                monitor.panel.focus_force()
                root.update()
                monitor.panel.event_generate("<Escape>")
                root.update()
                assert monitor.panel is None, "escape_did_not_close_panel"
                buttons = []
                def walk(widget):
                    for child in widget.winfo_children():
                        if isinstance(child, tk.Button):
                            buttons.append(child)
                        walk(child)
                walk(root)
                history = next(button for button in buttons if "历史" in button.cget("text"))
                history.invoke()
                root.update()
                assert monitor.history and len(monitor.history_tree.get_children()) == 1
                findings.append("history_button_and_rows")
                monitor.history_tree.selection_set(monitor.history_tree.get_children()[0])
                monitor.history_tree.focus_force()
                monitor.history_tree.event_generate("<Return>")
                root.update()
                assert monitor.panel is not None
                findings.append("history_keyboard_replay")
                monitor.close_panel()
                monitor.close_history()
                root.geometry("560x430+80+80")
                root.update()
                try:
                    from PIL import ImageGrab
                    box = (root.winfo_rootx(), root.winfo_rooty(), root.winfo_rootx() + root.winfo_width(),
                           root.winfo_rooty() + root.winfo_height())
                    ImageGrab.grab(bbox=box).save(args.output / "observe-gui.png")
                    findings.append("native_window_screenshot")
                except ImportError:
                    pass
            except BaseException as exception:
                error.append(type(exception).__name__ + ": " + str(exception))
            finally:
                root.destroy()
        root.after(600, verify)
        root.after(15000, lambda: (error.append("gui_timeout"), root.destroy()))
        root.mainloop()
    report = {"result": "FAIL" if error else "PASS", "checks": findings, "errors": error,
              "scope": "Real native Tk windows and event-loop callbacks/keyboard events on synthetic safe capture. No real client."}
    (args.output / "gui.json").write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps(report, ensure_ascii=False))
    return 1 if error else 0


if __name__ == "__main__":
    sys.exit(main())
