#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::process::CommandExt;
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tauri::{Emitter, Manager, State};
use uuid::Uuid;
const HIDDEN: u32 = 0x08000000;
struct Bridge {
    session: PathBuf,
    core: PathBuf,
    start_lock: Arc<Mutex<()>>,
    initialization_error: Option<String>,
    status_cache: Arc<Mutex<Option<(Instant, Value)>>>,
}
#[derive(Serialize)]
struct Connection {
    session: String,
    executable_available: bool,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SessionLocator {
    session: String,
}
fn new_session() -> PathBuf {
    std::env::temp_dir().join(format!("agentguard-session-{}", Uuid::new_v4()))
}
fn default_session() -> Result<PathBuf, String> {
    use std::io::Write;
    let failure = || "会话定位文件无效，未启动 Core。请检查本地 AgentGuard 配置。".to_string();
    let base = std::env::var_os("LOCALAPPDATA").ok_or_else(failure)?;
    let root = PathBuf::from(base).join("AgentGuard/P1A");
    std::fs::create_dir_all(&root).map_err(|_| failure())?;
    let meta = std::fs::symlink_metadata(&root).map_err(|_| failure())?;
    if !meta.is_dir() || meta.file_attributes() & 0x400 != 0 {
        return Err(failure());
    }
    let path = root.join("ui-session.json");
    if !path.exists() {
        let locator = SessionLocator {
            session: new_session().to_string_lossy().into_owned(),
        };
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                let bytes = serde_json::to_vec(&locator).map_err(|_| failure())?;
                file.write_all(&bytes).map_err(|_| failure())?;
                file.sync_all().map_err(|_| failure())?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return Err(failure()),
        }
    }
    read_locator(&path)
}
fn read_locator(path: &Path) -> Result<PathBuf, String> {
    let failure = || "会话定位文件无效，未启动 Core。请检查本地 AgentGuard 配置。".to_string();
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(0x00200000)
        .open(path)
        .map_err(|_| failure())?;
    let meta = file.metadata().map_err(|_| failure())?;
    if !meta.is_file() || meta.file_attributes() & 0x400 != 0 || meta.len() > 4096 {
        return Err(failure());
    }
    let mut bytes = Vec::new();
    file.take(4097)
        .read_to_end(&mut bytes)
        .map_err(|_| failure())?;
    if bytes.len() > 4096 {
        return Err(failure());
    }
    let locator: SessionLocator = serde_json::from_slice(&bytes).map_err(|_| failure())?;
    let session = PathBuf::from(locator.session);
    if !session_ok(&session) {
        return Err(failure());
    }
    Ok(session)
}

fn session_ok(path: &Path) -> bool {
    let temp = std::env::temp_dir().canonicalize().ok();
    path.is_absolute()
        && temp.is_some()
        && path.parent().and_then(|p| p.canonicalize().ok()) == temp
        && path
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix("agentguard-session-"))
            .is_some_and(|s| Uuid::parse_str(s).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn locator_accepts_only_fixed_temp_session_and_rejects_extra_fields() {
        let path = std::env::temp_dir().join(format!(
            "agentguard-ui-locator-test-{}.json",
            Uuid::new_v4()
        ));
        let session = new_session();
        std::fs::write(
            &path,
            serde_json::to_vec(&json!({"session":session})).unwrap(),
        )
        .unwrap();
        assert_eq!(read_locator(&path).unwrap(), session);
        for value in [
            json!({"session":"C:\\Windows"}),
            json!({"session":session,"command":"not permitted"}),
            json!({"session":"agentguard-session-81f32390-06a5-4b34-b20e-568604ea70d5"}),
        ] {
            std::fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
            assert!(read_locator(&path).is_err());
        }
        std::fs::remove_file(&path).unwrap();
    }
    #[test]
    fn oversized_or_malformed_locator_is_not_loaded() {
        let path = std::env::temp_dir().join(format!(
            "agentguard-ui-locator-test-{}.json",
            Uuid::new_v4()
        ));
        for bytes in [vec![b' '; 4097], b"not-json".to_vec()] {
            std::fs::write(&path, bytes).unwrap();
            assert!(read_locator(&path).is_err());
        }
        std::fs::remove_file(&path).unwrap();
    }
    #[test]
    fn audit_export_excludes_raw_operation_session_mac_and_grants() {
        let page = json!({"entries":[{"event":{"event_type":"tool.proposed","operation":{"secret":"CANARY"},"session_id":"PRIVATE","capability":"TICKET"},"explanation":{"unknown":["未确认"],"extra_private_field":"EXPLANATION_SECRET"},"receipt":{"ingest_seq":1,"chain_mac":"MACSECRET"},"verification":"historical_structure_only"}],"next_after_ingest":null});
        let value = export_projection(&page).unwrap();
        let output = serde_json::to_string(&value).unwrap();
        for secret in [
            "CANARY",
            "PRIVATE",
            "TICKET",
            "MACSECRET",
            "EXPLANATION_SECRET",
        ] {
            assert!(!output.contains(secret));
        }
        assert_eq!(value["entries"][0]["ingest_seq"], 1);
        assert_eq!(value["authorization_available"], false);
    }
    #[test]
    fn export_is_bounded_and_directory_handle_prevents_replacement() {
        let session = new_session();
        std::fs::create_dir(&session).unwrap();
        assert!(write_export(&session, &vec![b'x'; 4 * 1024 * 1024 + 1]).is_err());
        let path = write_export(&session, b"{} ").unwrap();
        assert_eq!(path.parent(), Some(session.join("exports").as_path()));
        let held = held_directory(&session.join("exports")).unwrap();
        assert!(std::fs::rename(session.join("exports"), session.join("replaced")).is_err());
        drop(held);
        assert!(held_directory(&path).is_err());
        assert!(write_export(Path::new("C:\\Windows"), b"{}").is_err());
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(session.join("exports")).unwrap();
        std::fs::remove_dir(session).unwrap();
    }
}
fn core_process_alive(session: &Path) -> bool {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, WAIT_TIMEOUT},
        System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
    };
    let read = || -> Option<u32> {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(0x00200000)
            .open(session.join("core.json"))
            .ok()?;
        let meta = file.metadata().ok()?;
        if !meta.is_file() || meta.file_attributes() & 0x400 != 0 || meta.len() > 65536 {
            return None;
        }
        let mut bytes = Vec::new();
        file.take(65537).read_to_end(&mut bytes).ok()?;
        let value: Value = serde_json::from_slice(&bytes).ok()?;
        u32::try_from(value["pid"].as_u64()?).ok()
    };
    let Some(pid) = read() else {
        return false;
    };
    // Liveness can only reject early; the Core channel still authenticates identity.
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if process.is_null() {
            return false;
        }
        let live = WaitForSingleObject(process, 0) == WAIT_TIMEOUT;
        CloseHandle(process);
        live
    }
}
fn invoke_core(core: &Path, session: &Path, body: Value) -> Result<Value, String> {
    #[cfg(debug_assertions)]
    let started = Instant::now();
    if !session_ok(session) || !core.is_file() {
        return Err("Core 不可用；未获得安全决策。".into());
    }
    if !core_process_alive(session) {
        return Err("Core 未运行；许可不可用。".into());
    }
    let op = body.get("op").and_then(Value::as_str).unwrap_or("");
    if ![
        "status", "propose", "approve", "deny", "cancel", "history", "settings", "shutdown",
    ]
    .contains(&op)
        || (op == "propose" && body.get("scenario") != Some(&json!("normal")))
    {
        return Err("请求超出受控界面范围。".into());
    }
    let request = serde_json::to_string(&body).map_err(|_| "请求无效。")?;
    if request.len() > 8192 {
        return Err("请求过长。".into());
    }
    let mut child = Command::new(core)
        .arg("completion-client")
        .arg("--session")
        .arg(session)
        .arg("--request")
        .arg(request)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(HIDDEN)
        .spawn()
        .map_err(|_| "无法连接 Core；未获得安全决策。")?;
    let stdout = child.stdout.take().ok_or("Core 响应不可用。")?;
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = stdout.take(4 * 1024 * 1024 + 1).read_to_end(&mut bytes);
        (result, bytes)
    });
    let deadline = Instant::now() + Duration::from_secs(35);
    while child
        .try_wait()
        .map_err(|_| "Core 客户端状态未知。")?
        .is_none()
    {
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Core 响应超时；结果未知，请查看历史后再决定。".into());
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    let (read, bytes) = reader.join().map_err(|_| "Core 响应不可用。")?;
    if read.is_err() || bytes.len() > 4 * 1024 * 1024 {
        return Err("Core 响应超出限制。".into());
    }
    let response: Value = serde_json::from_slice(&bytes)
        .map_err(|_| "Core 响应格式无效；未获得安全决策。".to_string())?;
    #[cfg(debug_assertions)]
    eprintln!(
        "bridge_request_duration op={op} milliseconds={}",
        started.elapsed().as_millis()
    );
    if response["error"]["code"] == "ui_image_mismatch"
        || (op == "status"
            && response["ok"] == true
            && response["result"]["control_mode"] != "ui_bridge")
    {
        return Err("连接不允许：当前会话的 UI 身份或控制模式不匹配。".into());
    }
    Ok(response)
}
#[tauri::command]
fn connection(state: State<'_, Bridge>) -> Connection {
    Connection {
        session: state.session.to_string_lossy().into_owned(),
        executable_available: state.core.is_file(),
    }
}
#[tauri::command]
async fn core_request(
    app: tauri::AppHandle,
    body: Value,
    state: State<'_, Bridge>,
) -> Result<Value, String> {
    if let Some(error) = &state.initialization_error {
        return Err(error.clone());
    }
    let core = state.core.clone();
    let session = state.session.clone();
    let lock = state.start_lock.clone();
    let cache = state.status_cache.clone();
    let mutation = !matches!(body["op"].as_str(), Some("status" | "history"));
    let result = tauri::async_runtime::spawn_blocking(move || {
        let _guard = lock.lock().map_err(|_| "连接状态不可用。")?;
        let status = body["op"] == "status";
        if status {
            if let Some((time, value)) = cache.lock().map_err(|_| "连接状态不可用。")?.as_ref()
                && time.elapsed() < Duration::from_secs(1)
            {
                return Ok(value.clone());
            }
        } else {
            *cache.lock().map_err(|_| "连接状态不可用。")? = None;
        }
        let result = invoke_core(&core, &session, body);
        let mut cached = cache.lock().map_err(|_| "连接状态不可用。")?;
        *cached = match &result {
            Ok(value) if status && value["ok"] == true => Some((Instant::now(), value.clone())),
            _ => None,
        };
        result
    })
    .await
    .map_err(|_| "连接任务失败。".to_string())?;
    // Hidden/occluded WebViews do not poll. Invalidate them after every mutation,
    // including failures whose outcome may be unknown; they must reread Core.
    if mutation {
        let _ = app.emit("core-state-changed", ());
    }
    result
}
#[tauri::command]
async fn start_core(state: State<'_, Bridge>) -> Result<Value, String> {
    if let Some(error) = &state.initialization_error {
        return Err(error.clone());
    }
    let core = state.core.clone();
    let session = state.session.clone();
    let lock = state.start_lock.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _lock = lock.lock().map_err(|_| "启动状态不可用。")?;
        match invoke_core(&core, &session, json!({"op":"status"})) {
            Ok(value) if value["ok"] == true => return Ok(value),
            Err(error) if error.starts_with("连接不允许") => return Err(error),
            _ => {}
        }
        if !session_ok(&session) || !core.is_file() {
            return Err("未找到 Core 可执行文件。".into());
        }
        Command::new(&core)
            .arg("completion-core")
            .arg("--session")
            .arg(&session)
            .arg("--ui-image")
            .arg(std::env::current_exe().map_err(|_| "UI 身份不可用。")?)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(HIDDEN)
            .spawn()
            .map_err(|_| "Core 启动失败。")?;
        let until = Instant::now() + Duration::from_secs(8);
        loop {
            if let Ok(value) = invoke_core(&core, &session, json!({"op":"status"}))
                && value["ok"] == true
            {
                return Ok(value);
            }
            if Instant::now() > until {
                return Err("Core 启动未确认。".into());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    })
    .await
    .map_err(|_| "启动任务失败。".to_string())?
}
#[tauri::command]
fn open_window(
    app: tauri::AppHandle,
    window: String,
    operation_id: Option<String>,
) -> Result<(), String> {
    if !["main", "monitor", "approval"].contains(&window.as_str()) {
        return Err("未知窗口。".into());
    }
    let target = app.get_webview_window(&window).ok_or("窗口不可用。")?;
    if window == "monitor"
        && let Some(main) = app.get_webview_window("main")
        && let Ok(Some(monitor)) = main.current_monitor()
        && let Ok(size) = target.outer_size()
    {
        let area = monitor.work_area();
        let gap = (16.0 * monitor.scale_factor()) as i32;
        let x = area.position.x + (area.size.width.saturating_sub(size.width)) as i32 - gap;
        let y = area.position.y + (area.size.height.saturating_sub(size.height)) as i32 - gap;
        let _ = target.set_position(tauri::PhysicalPosition::new(
            x.max(area.position.x),
            y.max(area.position.y),
        ));
    }
    if let Some(id) = operation_id {
        if Uuid::parse_str(&id).is_err() {
            return Err("操作标识无效。".into());
        }
        target
            .emit("selected-operation", id)
            .map_err(|_| "窗口消息失败。")?;
    }
    target.show().map_err(|_| "窗口无法打开。")?;
    if window != "monitor" {
        target.set_focus().map_err(|_| "窗口无法聚焦。")?;
    }
    Ok(())
}
#[tauri::command]
fn hide_monitor(app: tauri::AppHandle) -> Result<(), String> {
    app.get_webview_window("monitor")
        .ok_or("浮窗不可用。")?
        .hide()
        .map_err(|_| "浮窗无法收起。".to_string())
}
#[tauri::command]
async fn export_history(after: u64, state: State<'_, Bridge>) -> Result<Value, String> {
    if let Some(error) = &state.initialization_error {
        return Err(error.clone());
    }
    let core = state.core.clone();
    let session = state.session.clone();
    let lock = state.start_lock.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = lock.lock().map_err(|_| "连接状态不可用。")?;
        let envelope = invoke_core(&core, &session, json!({"op":"history","after":after}))?;
        let page = &envelope["result"];
        if envelope["ok"] != true
            || page["read_only"] != true
            || page["authorization_available"] != false
        {
            return Err("不是可导出的只读脱敏页。".to_string());
        }
        let projected = export_projection(page)?;
        let entries = projected["entries"].as_array().map_or(0, Vec::len);
        let bytes = serde_json::to_vec_pretty(&projected).map_err(|_| "导出内容无效。")?;
        let path = write_export(&session, &bytes)?;
        Ok(json!({"path":path,"entries":entries,"next_after_ingest":page["next_after_ingest"]}))
    })
    .await
    .map_err(|_| "导出任务失败。".to_string())?
}
fn export_projection(page: &Value) -> Result<Value, String> {
    let entries = page["entries"].as_array().ok_or("审计页无效。")?;
    let rows:Vec<Value>=entries.iter().map(|row|{
        let mut event=serde_json::Map::new();
        for key in ["event_type","received_at","occurred_at","risk_level","execution_state","grant_state","stage","agent_id"] {
            if let Some(value)=row["event"].get(key) {event.insert(key.into(),value.clone());}
        }
            let mut explanation=serde_json::Map::new();
            for key in ["version","verified_facts","agent_reason","inference","unknown"] {
                if let Some(value)=row["explanation"].get(key) {explanation.insert(key.into(),value.clone());}
            }
            json!({"event":event,"explanation":explanation,"ingest_seq":row["receipt"]["ingest_seq"],"verification":row["verification"]})
    }).collect();
    Ok(
        json!({"format":"agentguard-redacted-audit-page-v1","read_only":true,"authorization_available":false,"partial_page":true,
        "next_after_ingest":page["next_after_ingest"],"pruned_segments":page["pruned_segments"],
        "source_gap_count":page["source_gaps"].as_array().map_or(0,Vec::len),"entries":rows}),
    )
}
fn held_directory(path: &Path) -> Result<std::fs::File, String> {
    // Hold each directory without delete/write sharing while creating children.
    // OPEN_REPARSE_POINT checks the actual opened object rather than a prior path probe.
    let file = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(0x02200000)
        .open(path)
        .map_err(|_| "导出目录不可安全打开。")?;
    let meta = file.metadata().map_err(|_| "导出目录不可核验。")?;
    if !meta.is_dir() || meta.file_attributes() & 0x400 != 0 {
        return Err("导出目录不可为重解析点。".into());
    }
    Ok(file)
}
fn write_export(session: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    use std::io::Write;
    if !session_ok(session) || bytes.len() > 4 * 1024 * 1024 {
        return Err("导出超出固定范围。".into());
    }
    let _session_handle = held_directory(session)?;
    let directory = session.join("exports");
    match std::fs::create_dir(&directory) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(_) => return Err("无法创建导出目录。".into()),
    }
    let _export_handle = held_directory(&directory)?;
    let path = directory.join(format!("redacted-audit-{}.json", Uuid::new_v4()));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .custom_flags(0x00200000)
        .open(&path)
        .map_err(|_| "无法安全创建导出文件。")?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|_| "导出未完成。")?;
    Ok(path)
}
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let option = |name: &str| {
        args.windows(2)
            .find(|p| p[0] == name)
            .map(|p| PathBuf::from(&p[1]))
    };
    let selected_session = option("--session").map(Ok).unwrap_or_else(default_session);
    let initialization_error = selected_session.as_ref().err().cloned();
    let session = selected_session.unwrap_or_else(|_| new_session());
    let sibling = std::env::current_exe()
        .unwrap()
        .with_file_name("agentguard-core.exe");
    let core = option("--core-exe").unwrap_or_else(|| {
        if sibling.is_file() {
            sibling
        } else {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/debug/agentguard-core.exe")
        }
    });
    tauri::Builder::default()
        .manage(Bridge {
            session,
            core,
            start_lock: Arc::new(Mutex::new(())),
            initialization_error,
            status_cache: Arc::new(Mutex::new(None)),
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    window.app_handle().exit(0);
                } else {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            connection,
            core_request,
            start_core,
            open_window,
            hide_monitor,
            export_history
        ])
        .run(tauri::generate_context!())
        .expect("AgentGuard desktop runtime failed");
}
