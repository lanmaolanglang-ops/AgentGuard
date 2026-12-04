//! Local control endpoint for the approved, fixed-file fixture candidate.
//! UI intent never includes a command, executable, path, permit or verdict.
use super::{
    authorization::{Authorization, monotonic_ms, now_ms},
    checked, error,
    execution::{self, PreparedExecution, RunningExecution},
    transport::{ClientChannel, Listener},
};
use agentguard_audit::{AuditKey, AuditLog, RetentionPolicy};
use agentguard_protocol::{Result, crypto::decode_mac, parse::parse_json};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::mpsc::TryRecvError,
};
use uuid::Uuid;

const MARKER: &[u8] = b"AgentGuard P1-A local control session v1\n";
fn session_root(path: &Path, create: bool) -> Result<PathBuf> {
    let temp = checked(std::env::temp_dir().canonicalize(), "session_temp")?;
    let parent = checked(
        path.parent()
            .ok_or_else(|| error("session_path"))?
            .canonicalize(),
        "session_parent",
    )?;
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| error("session_name"))?;
    let suffix = name
        .strip_prefix("agentguard-session-")
        .ok_or_else(|| error("session_name"))?;
    checked(Uuid::parse_str(suffix), "session_id")?;
    if parent != temp {
        return Err(error("session_scope"));
    }
    if !path.exists() && create {
        checked(fs::create_dir(path), "session_create")?;
        checked(
            fs::write(path.join("fixture.marker"), MARKER),
            "session_marker",
        )?;
    }
    let meta = checked(fs::symlink_metadata(path), "session_metadata")?;
    if !meta.is_dir() || meta.file_attributes() & 0x400 != 0 {
        return Err(error("session_reparse"));
    }
    let marker = checked(
        fs::symlink_metadata(path.join("fixture.marker")),
        "session_marker",
    )?;
    if !marker.is_file()
        || marker.file_attributes() & 0x400 != 0
        || marker.len() != MARKER.len() as u64
    {
        return Err(error("session_marker"));
    }
    super::fixture::check_fixed_file(&path.join("fixture.marker"), MARKER)?;
    checked(path.canonicalize(), "session_path")
}
fn safe_reader(path: &Path) -> Result<fs::File> {
    let meta = checked(fs::symlink_metadata(path), "session_metadata")?;
    if !meta.is_file() || meta.file_attributes() & 0x400 != 0 || meta.len() > 65536 {
        return Err(error("session_metadata"));
    }
    let file = checked(
        OpenOptions::new()
            .read(true)
            // Hold a stable read handle without blocking atomic publication of
            // the next snapshot. In-place writes remain excluded.
            .share_mode(1 | 4)
            .custom_flags(0x00200000)
            .open(path),
        "session_read",
    )?;
    let opened = checked(file.metadata(), "session_metadata")?;
    if !opened.is_file() || opened.file_attributes() & 0x400 != 0 || opened.len() > 65536 {
        return Err(error("session_metadata"));
    }
    Ok(file)
}
fn safe_read(path: &Path) -> Result<Value> {
    use std::io::Read;
    let file = safe_reader(path)?;
    let mut bytes = Vec::new();
    checked(file.take(65537).read_to_end(&mut bytes), "session_read")?;
    if bytes.len() > 65536 {
        return Err(error("session_metadata"));
    }
    parse_json(&bytes)
}
fn save(path: &Path, value: &Value) -> Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", Uuid::new_v4()));
    use std::io::Write;
    let mut file = checked(
        OpenOptions::new().write(true).create_new(true).open(&tmp),
        "session_write",
    )?;
    checked(
        file.write_all(&checked(serde_json::to_vec(value), "session_json")?),
        "session_write",
    )?;
    checked(file.sync_all(), "session_sync")?;
    drop(file);
    checked(fs::rename(tmp, path), "session_commit")
}

/// Used by the separately spawned Core bridge binary. Same-image authentication
/// applies to the bridge; the Tauri process only receives a redacted projection.
pub async fn request(session: &Path, body: Value) -> Result<Value> {
    let root = session_root(session, false)?;
    let started = tokio::time::Instant::now();
    let deadline = started + std::time::Duration::from_secs(10);
    let mut attempts = 0u32;
    let mut failure = "connect";
    let mut channel = loop {
        if tokio::time::Instant::now() >= deadline {
            // Fixed code/count/timing only; no request content or local paths.
            eprintln!(
                "control_connect_failed attempts={attempts} last_error={failure} elapsed_ms={}",
                started.elapsed().as_millis()
            );
            return Err(error("control_connect"));
        }
        let manifest = safe_read(&root.join("core.json"))?;
        let pipe = manifest["pipe"]
            .as_str()
            .ok_or_else(|| error("core_manifest"))?;
        let pid = manifest["pid"]
            .as_u64()
            .and_then(|p| u32::try_from(p).ok())
            .ok_or_else(|| error("core_manifest"))?;
        attempts += 1;
        failure = match tokio::time::timeout_at(
            deadline.min(tokio::time::Instant::now() + std::time::Duration::from_secs(2)),
            ClientChannel::connect_once(pipe, pid, "ui"),
        )
        .await
        {
            Ok(Ok(channel)) if tokio::time::Instant::now() < deadline => break channel,
            Ok(Ok(_)) => "handshake_deadline",
            Ok(Err(e)) => e.code,
            Err(_) => "handshake_timeout",
        };
        // Only establishment is retried. No body has been sent yet; mutations
        // below are sent once and are never replayed after an uncertain result.
        tokio::time::sleep_until(
            deadline.min(tokio::time::Instant::now() + std::time::Duration::from_millis(15)),
        )
        .await;
    };
    // Preparation includes authenticated Broker/Worker and lease handshakes.
    // Waiting for its response does not extend the durable 30-second prepare
    // deadline, retry a mutation, or issue additional authority.
    let result = channel
        .request_wait(body, std::time::Duration::from_secs(30))
        .await?;
    // DisconnectNamedPipe discards unread outbound bytes. Keep the server pipe
    // connected until the bridge has received the entire response.
    channel.acknowledge().await?;
    Ok(result)
}
pub(crate) fn test_session(session: &Path) -> Result<PathBuf> {
    let root = session_root(session, false)?;
    let manifest = safe_read(&root.join("core.json"))?;
    if manifest["control_mode"] != "test_control" {
        return Err(error("probe_scope"));
    }
    Ok(root)
}
pub async fn invalid_probe(session: &Path, mode: &str) -> Result<Value> {
    let root = test_session(session)?;
    let manifest = safe_read(&root.join("core.json"))?;
    let pipe = manifest["pipe"]
        .as_str()
        .ok_or_else(|| error("core_manifest"))?;
    let pid = manifest["pid"]
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| error("core_manifest"))?;
    let mut channel = ClientChannel::connect(pipe, pid, "ui").await?;
    channel.invalid_probe(mode).await
}

struct Entry {
    prepared: PreparedExecution,
    running: Option<RunningExecution>,
    scenario: String,
    execution_state: &'static str,
    stage: &'static str,
    result: Value,
    cancel_requested: bool,
    cancel_acknowledged: bool,
    termination_confirmed: bool,
    started_ms: u64,
    force_stop_at: Option<u64>,
    result_request: Uuid,
}
impl Entry {
    fn view(&self) -> Value {
        json!({"operation_id":self.prepared.pending.id.to_string(),"grant_state":if self.prepared.pending.state=="unknown" {Value::Null}else{json!(self.prepared.pending.state)},
            "grant_confirmation":if self.prepared.pending.state=="unknown"{"unknown"}else{"confirmed"},
            "execution_state":self.execution_state,"stage":self.stage,
            "explanation":self.prepared.pending.classification.explanation,"result":self.result,
            "cancel_requested":self.cancel_requested,"cancel_acknowledged":self.cancel_acknowledged,
            "termination_confirmed":self.termination_confirmed,"fixture_root":self.prepared.root.to_string_lossy(),
            "result_request_id":self.result_request.to_string(),"prepared_evidence":self.prepared.prepared_evidence})
    }
}
struct State {
    auth: Authorization,
    audit: AuditLog,
    entries: BTreeMap<Uuid, Entry>,
    sequence: u64,
    last_error: Option<String>,
    settings: RetentionPolicy,
    stopping: bool,
    session: PathBuf,
    control_mode: &'static str,
}

#[derive(Clone, Copy)]
enum AuditContent {
    Runtime,
    FixedCanary,
}

fn fixed_audit_canary(event: &mut Value) {
    // Synthetic in-memory values only. The control request supplies no content,
    // and the ordinary audit writer must redact them before persistence.
    event["command"] = json!("AG_I08_E2E_COMMAND_FAKE_KEY_20261204");
    event["arguments"] = json!({
        "token": "AG_I08_E2E_ARGS_FAKE_KEY_20261204",
        "url": "https://example.invalid/?token=AG_I08_E2E_URL_FAKE_KEY_20261204",
    });
    event["extensions"] = json!({
        "diagnostic.stderr": "AG_I08_E2E_DIAGNOSTIC_FAKE_KEY_20261204",
        "diagnostic.tool_result": "AG_I08_E2E_TOOL_RESULT_FAKE_KEY_20261204",
    });
}

fn bind_audit_context(
    event: &mut Value,
    kind: &str,
    operation: Option<(&Value, &agentguard_policy::runtime::RuntimeDecision, Uuid)>,
    core_epoch: Uuid,
) {
    event["source"]["invocation_id"] = operation
        .map(|(value, _, _)| value["invocation_id"].clone())
        .unwrap_or(Value::Null);
    event["capabilities"]["scope_id"] = json!(
        operation
            .map(|(_, _, prepared)| prepared)
            .unwrap_or(core_epoch)
            .to_string()
    );
    event["policy_decision"] = if kind == "policy.decided" {
        json!(
            match operation.map(|(_, decision, _)| decision.disposition) {
                Some("review") => "ask",
                Some("deny") => "deny",
                _ => "not_evaluated",
            }
        )
    } else {
        Value::Null
    };
    if let Some((value, _, _)) = operation {
        event["agent_id"] = value["agent_id"].clone();
    }
}

impl State {
    fn audit_event(&mut self, kind: &str, entry: Option<&Entry>) -> Result<()> {
        self.audit_event_with_content(kind, entry, AuditContent::Runtime)
            .map(|_| ())
    }
    fn audit_event_with_content(
        &mut self,
        kind: &str,
        entry: Option<&Entry>,
        content: AuditContent,
    ) -> Result<agentguard_audit::Receipt> {
        if matches!(content, AuditContent::FixedCanary)
            && (self.control_mode != "test_control" || entry.is_some() || kind != "task.updated")
        {
            return Err(error("test_scenario_scope"));
        }
        // A failed or ambiguous state change must never fabricate a transition.
        // Keep it as a status observation until the ledger confirms the state.
        let kind = if kind.starts_with("grant.")
            && entry.is_some_and(|e| {
                let p = &e.prepared.pending;
                kind.strip_prefix("grant.") != Some(p.state)
                    || p.previous_state.is_none()
                    || (["reserved", "consumed"].contains(&p.state) && p.binding.is_null())
            }) {
            "task.updated"
        } else {
            kind
        };
        self.sequence += 1;
        // Schema template supplies only nullable/default structure, never a verdict.
        let fixtures: Value = checked(
            serde_json::from_str(include_str!("../../../../fixtures/p0.1.json")),
            "event_template",
        )?;
        let mut event = fixtures
            .as_array()
            .ok_or_else(|| error("event_template"))?
            .iter()
            .find(|f| f["id"] == "EV01")
            .ok_or_else(|| error("event_template"))?["value"]
            .clone();
        let id = Uuid::new_v4();
        event["event_id"] = json!(id.to_string());
        event["event_type"] = json!(kind);
        event["received_at"] = json!(timestamp());
        event["correlation_id"] = json!(
            entry
                .map(|e| e.prepared.pending.id)
                .unwrap_or(id)
                .to_string()
        );
        event["source"] = json!({"kind":"core","instance_id":self.auth.epoch.core.0.to_string(),"sequence":self.sequence,
            "invocation_id":null,"authenticated":true,"source_event_id":id.to_string()});
        bind_audit_context(
            &mut event,
            kind,
            entry.map(|e| {
                let p = &e.prepared.pending;
                (&p.operation, &p.classification, p.preparation.id)
            }),
            self.auth.epoch.core.0,
        );
        event["ingest_seq"] = json!(self.sequence);
        event["command"] = Value::Null;
        event["arguments"] = Value::Null;
        event["working_directory"] = Value::Null;
        event["target_paths"] = json!([]);
        event["evidence"] = json!([]);
        event["missing_fields"] = json!([]);
        event["tool_name"] = json!(entry.map(|_| "file.read.v1"));
        event["execution_state"] = json!(entry.map(|e| e.execution_state).unwrap_or("unknown"));
        event["risk_level"] = json!(
            entry
                .map(|e| e.prepared.pending.classification.risk)
                .unwrap_or("unknown")
        );
        if let Some(e) = entry {
            let p = &e.prepared.pending;
            event["session_id"] = p.operation["session_id"].clone();
            event["broker_instance"] = json!(p.preparation.peer.broker_instance.to_string());
            event["prepared_id"] = json!(p.preparation.id.to_string());
            event["semantic_digest"] = p.binding["semantic_digest"].clone();
            event["operation_digest"] = p.binding["operation_digest"].clone();
            event["decision_id"] = json!(p.decision_id.to_string());
            if kind.starts_with("grant.") {
                let consumed = p.state == "consumed";
                event["grant"] = json!({"grant_id":p.grant.to_string(),"state":p.state,
                    "previous_state":p.previous_state,"reason":"approved fixed fixture lifecycle",
                    "reservation_id":if p.binding.is_null(){None}else{Some(p.reservation.to_string())},
                    "operation_digest":p.binding["operation_digest"],"nonce_hash":p.binding["nonce_hash"],
                    "key_id":if p.binding.is_null(){None}else{Some(self.auth.key_id.as_str())},
                    "core_boot_epoch":self.auth.epoch.core.0.to_string(),"policy_epoch":self.auth.epoch.policy.0,"sequence":self.sequence,
                    "consumed_by_broker":if consumed{Some(p.preparation.peer.broker_instance.to_string())}else{None},
                    "consumed_at":if consumed{Some(timestamp())}else{None}});
            }
            event["extensions"] = json!({"diagnostic.scope":"approved_fixed_fixture"});
        }
        if matches!(content, AuditContent::FixedCanary) {
            fixed_audit_canary(&mut event);
        }
        match self.audit.append(&event, now_ms() as i64) {
            Ok(receipt) => Ok(receipt),
            Err(_) => {
                self.last_error = Some("audit_unavailable".into());
                Err(error("audit_unavailable"))
            }
        }
    }
    fn available(&self) -> bool {
        self.last_error.is_none() && self.audit.authorization_available()
    }
    fn entry_view(&self, entry: &Entry) -> Value {
        let mut view = entry.view();
        if self.control_mode != "test_control" {
            view["fixture_root"] = json!("本次临时测试目录");
            view["prepared_evidence"]["root"] = json!("本次临时测试目录");
        }
        view
    }
    fn status(&self) -> Value {
        let names = [
            "Codex",
            "Claude Code",
            "DSH",
            "豆包 · App 工作模式",
            "Reasonix",
            "WorkBuddy",
            "ZCode",
        ];
        let agents:Vec<_>=names.iter().enumerate().map(|(i,name)|json!({"id":format!("A{:02}",i+1),"name":name,"level":"L0","status":"未接入",
            "scope":null,"flags":{"telemetry_verified":false,"pre_execution_block_verified":false,"parameter_binding_verified":false,
                "single_use_grant_verified":false,"os_isolation_verified":false},"version":null,"evidence":null,"fault_behavior":"unknown"})).collect();
        let pending: Vec<_> = self
            .entries
            .values()
            .filter(|e| e.prepared.pending.state == "pending")
            .map(|e| {
                let mut view = e.prepared.pending.view();
                view["execution_state"] = json!(e.execution_state);
                if !self.available() {
                    view["allow_enabled"] = json!(false);
                }
                view
            })
            .collect();
        json!({"core_epoch":self.auth.epoch.core.0.to_string(),"pid":std::process::id(),"connected":true,
            "authorization_available":self.available(),"agents":agents,"pending":pending,
            "executions":self.entries.values().map(|e|self.entry_view(e)).collect::<Vec<_>>(),"last_error":self.last_error,
            "scope":"approved_fixed_fixture","control_mode":self.control_mode,"settings":self.settings_view()})
    }
    fn settings_view(&self) -> Value {
        json!({"retention_days":self.settings.observation_max_age_ms/86_400_000,"max_bytes":self.settings.max_bytes})
    }
    fn record_result(&mut self, entry: &mut Entry) -> Result<()> {
        use agentguard_ledger::s::{ExecutionResult, FixedFixtureEvidence, ReportedState};
        let value = &entry.result;
        let reported = match value["worker_reported"]["state"].as_str() {
            Some("succeeded") => ReportedState::Succeeded,
            Some("failed") => ReportedState::Failed,
            _ => ReportedState::Unknown,
        };
        let target = &entry.prepared.pending.operation["targets"][0]["content_digest"];
        let evidence = FixedFixtureEvidence {
            worker_exit_code: value["worker_exit_code"]
                .as_i64()
                .and_then(|n| i32::try_from(n).ok()),
            broker_authenticated: value["type"] == "result",
            observer_authenticated: value["observer"]["process_evidence"]["source"]
                == "windows_process_query",
            sentinel_observed: value["observer"]["started_sentinel_observed"] == true,
            fixture_digest_matches: !target.is_null()
                && value["observer"]["expected_sha256"] == *target
                && value["worker_reported"]["result"]["sha256"] == *target,
        };
        let result = checked(
            ExecutionResult::fixed_fixture(
                entry.prepared.pending.grant,
                entry.prepared.pending.launch,
                reported,
                evidence,
            ),
            "result_evidence",
        )?;
        let result = checked(
            result.with_cancel(
                entry.cancel_requested,
                entry.cancel_acknowledged && entry.cancel_requested,
                entry.termination_confirmed && entry.cancel_requested,
            ),
            "cancel_evidence",
        )?;
        let confirmed_state = result.execution_state();
        self.auth.record_result(entry.result_request, result)?;
        let reconciliation = self.auth.reconcile_result(
            entry.result_request,
            entry.prepared.pending.grant,
            entry.prepared.pending.launch,
        )?;
        if reconciliation["status"] != "committed"
            || reconciliation["result"]["execution_state"] != confirmed_state
        {
            return Err(error("result_reconciliation_unknown"));
        }
        entry.execution_state = confirmed_state;
        entry.result["ledger_reconciliation"] = json!({"status":reconciliation["status"],
            "execution_state":reconciliation["result"]["execution_state"],"verification":reconciliation["verification"],"authorization_available":false});
        Ok(())
    }
    async fn poll(&mut self) {
        let ids: Vec<_> = self.entries.keys().copied().collect();
        for id in ids {
            let mut entry = self.entries.remove(&id).expect("existing id");
            let pending_expired = entry.prepared.pending.expires <= now_ms()
                || entry.prepared.pending.expires_monotonic <= monotonic_ms();
            if ["pending", "reserved"].contains(&entry.prepared.pending.state)
                && (pending_expired || !self.available() || !entry.prepared.process.alive())
            {
                let expired = pending_expired;
                let closure = if expired {
                    self.auth.expire(&mut entry.prepared.pending)
                } else {
                    self.auth.deny(&mut entry.prepared.pending)
                };
                if closure.is_err() {
                    self.last_error = Some("preparation_closure_unconfirmed".into());
                }
                let _ = entry.prepared.close().await;
                entry.execution_state = "unknown";
                entry.stage = "closed_before_launch";
                let _ = self.audit_event(
                    if entry.prepared.pending.state == "expired" {
                        "grant.expired"
                    } else if entry.prepared.pending.state == "revoked" {
                        "grant.revoked"
                    } else {
                        "task.updated"
                    },
                    Some(&entry),
                );
            }
            if let Some(running) = entry.running.as_ref() {
                let force = entry.force_stop_at.is_some_and(|t| monotonic_ms() >= t)
                    || monotonic_ms().saturating_sub(entry.started_ms) > 30_000;
                if force && running.process.active_processes().unwrap_or(1) > 0 {
                    if !entry.cancel_requested {
                        if self.auth.deny(&mut entry.prepared.pending).is_ok() {
                            entry.cancel_requested = true;
                        } else {
                            self.last_error = Some("cancel_journal_unavailable".into());
                        }
                    }
                    let _ = running.process.terminate();
                    entry.termination_confirmed = running.process.wait_job_empty(2000).is_ok();
                }
                let result = match running.receiver.try_recv() {
                    Ok(result) => Some(result),
                    Err(TryRecvError::Disconnected) => Some(Err(error("result_disconnected"))),
                    Err(TryRecvError::Empty) => None,
                };
                if let Some(result) = result {
                    if let Ok(value) = &result
                        && value["type"] == "started"
                    {
                        if !entry.cancel_requested {
                            entry.execution_state = "running";
                            entry.stage = "worker_started";
                        }
                        let _ = self.audit_event("execution.started", Some(&entry));
                        self.entries.insert(id, entry);
                        continue;
                    }
                    entry.running.take();
                    match result {
                        Ok(value) => {
                            entry.execution_state = if value["execution_state"] == "succeeded" {
                                "succeeded"
                            } else {
                                "unknown"
                            };
                            entry.result = value;
                        }
                        Err(e) => {
                            entry.execution_state = "unknown";
                            // Observe the original retained process handle,
                            // never a reused PID or an inferred exit status.
                            let broker_exit_code = entry.prepared.process.wait(0).ok();
                            entry.result = json!({
                                "error":e.code,"worker_reported":null,"observer":null,
                                "broker_exit_code":broker_exit_code,
                                "broker_exit_observed":broker_exit_code.is_some()
                            });
                        }
                    }
                    if entry.cancel_requested {
                        entry.termination_confirmed =
                            entry.prepared.process.wait_job_empty(2000).is_ok();
                        entry.execution_state = if entry.termination_confirmed {
                            "cancelled"
                        } else {
                            "unknown"
                        };
                    }
                    entry.stage = "result_received";
                    if self.record_result(&mut entry).is_err() {
                        self.last_error = Some("result_journal_unavailable".into());
                        entry.execution_state = "unknown";
                        entry.stage = "result_persistence_unknown";
                    }
                    let _ = self.audit_event("execution.result", Some(&entry));
                }
            }
            self.entries.insert(id, entry);
        }
    }
    async fn handle(&mut self, request: Value, context: (Uuid, Uuid)) -> Result<Value> {
        let op = request["op"].as_str().ok_or_else(|| error("control_op"))?;
        let fields: &[&str] = match op {
            "status" | "shutdown" | "audit-canary" => &["op"],
            "propose" => &["op", "scenario"],
            "approve" => &["op", "operation_id", "snapshot_digest", "intent_id"],
            "deny" | "cancel" | "withhold-heartbeat" => &["op", "operation_id"],
            "history" => &["op", "after"],
            "settings" => &["op", "retention_days", "max_bytes"],
            _ => return Err(error("control_op")),
        };
        if request
            .as_object()
            .is_none_or(|o| o.keys().any(|k| !fields.contains(&k.as_str())))
        {
            return Err(error("control_fields"));
        }
        match op {
            "status" => Ok(self.status()),
            "audit-canary" => {
                let receipt =
                    self.audit_event_with_content("task.updated", None, AuditContent::FixedCanary)?;
                // This observation never calls the authorization or execution
                // paths. Return only coverage and committed audit counters.
                Ok(json!({
                    "events_written": 1,
                    "coverage": ["command", "arguments", "url", "diagnostic", "tool_result"],
                    "ingest_seq": receipt.ingest_seq,
                    "source_sequence": self.sequence,
                }))
            }
            "withhold-heartbeat" => {
                if self.control_mode != "test_control" {
                    return Err(error("test_scenario_scope"));
                }
                let id = checked(
                    Uuid::parse_str(
                        request["operation_id"]
                            .as_str()
                            .ok_or_else(|| error("operation_id"))?,
                    ),
                    "operation_id",
                )?;
                let entry = self
                    .entries
                    .get(&id)
                    .ok_or_else(|| error("operation_not_current"))?;
                if entry.scenario != "core-unresponsive"
                    || entry.prepared.pending.state != "pending"
                {
                    return Err(error("test_scenario_scope"));
                }
                entry
                    .prepared
                    .lease_withhold
                    .store(true, std::sync::atomic::Ordering::SeqCst);
                Ok(
                    json!({"core_alive":true,"heartbeat_replies_withheld":true,"launch_authorized":false}),
                )
            }
            "propose" => {
                if !self.available()
                    || self
                        .entries
                        .values()
                        .filter(|e| e.running.is_some() || e.prepared.pending.state == "pending")
                        .count()
                        >= 8
                    || self.entries.len() >= 64
                {
                    return Err(error("authorization_unavailable"));
                }
                let scenario = request["scenario"].as_str().unwrap_or("normal");
                if self.control_mode != "test_control" && scenario != "normal" {
                    return Err(error("test_scenario_scope"));
                }
                let prepared = match execution::prepare(&self.auth, scenario).await {
                    Ok(prepared) => prepared,
                    Err(cause) => {
                        if [
                            "preparation_registration_unconfirmed",
                            "preparation_closure_unconfirmed",
                        ]
                        .contains(&cause.code)
                        {
                            self.last_error = Some(cause.code.to_owned());
                        }
                        return Err(cause);
                    }
                };
                let mut entry = Entry {
                    prepared,
                    running: None,
                    scenario: scenario.into(),
                    execution_state: "prepared",
                    stage: "awaiting_approval",
                    result: Value::Null,
                    cancel_requested: false,
                    cancel_acknowledged: false,
                    termination_confirmed: false,
                    started_ms: 0,
                    force_stop_at: None,
                    result_request: Uuid::new_v4(),
                };
                if let Err(cause) = self.audit_event("tool.proposed", Some(&entry)) {
                    let _ = entry.prepared.close().await;
                    let _ = self.auth.deny(&mut entry.prepared.pending);
                    return Err(cause);
                }
                let mut view = entry.prepared.pending.view();
                view["execution_state"] = json!("prepared");
                self.entries.insert(entry.prepared.pending.id, entry);
                Ok(view)
            }
            "approve" | "deny" | "cancel" => {
                let id = checked(
                    Uuid::parse_str(
                        request["operation_id"]
                            .as_str()
                            .ok_or_else(|| error("operation_id"))?,
                    ),
                    "operation_id",
                )?;
                let mut entry = self
                    .entries
                    .remove(&id)
                    .ok_or_else(|| error("operation_not_current"))?;
                let result = self.change(op, &request, &mut entry, context).await;
                if let Err(ref cause) = result
                    && [
                        "writer_closed",
                        "writer_queue",
                        "writer_timeout",
                        "ledger_rejected",
                        "permit_queue",
                        "permit_timeout",
                        "permit_unavailable",
                        "permit_type",
                        "permit_nonce",
                        "launch_queue",
                        "launch_timeout",
                        "launch_unavailable",
                        "launch_type",
                    ]
                    .contains(&cause.code)
                {
                    // A failed approval write can fence the ledger before any
                    // reservation exists. Propagate that loss of authority even
                    // while the in-memory grant still says pending/reserved.
                    self.last_error = Some("authorization_journal_unavailable".into());
                }
                if let Err(ref cause) = result
                    && ["consumed", "unknown"].contains(&entry.prepared.pending.state)
                    && entry.running.is_none()
                    && entry.result.is_null()
                {
                    let _ = entry.prepared.close().await;
                    entry.execution_state = "unknown";
                    entry.stage = "launch_unconfirmed";
                    entry.result =
                        json!({"worker_reported":null,"observer":null,"cause":cause.code});
                    if entry.prepared.pending.state == "unknown" {
                        self.last_error = Some("consume_commit_unconfirmed".into());
                    } else if self.record_result(&mut entry).is_err() {
                        self.last_error = Some("result_journal_unavailable".into());
                    }
                    let _ = self.audit_event("execution.result", Some(&entry));
                }
                self.entries.insert(id, entry);
                result
            }
            "history" => {
                let after = request
                    .get("after")
                    .map(|v| v.as_u64().ok_or_else(|| error("history_cursor")))
                    .transpose()?
                    .unwrap_or(0);
                let mut replay = checked(
                    serde_json::to_value(checked(
                        self.audit.replay_page(after, 64),
                        "history_unavailable",
                    )?),
                    "history_json",
                )?;
                let mut reconciliations = Vec::new();
                for entry in checked(fs::read_dir(&self.session), "history_directory")? {
                    let path = checked(entry, "history_directory")?.path();
                    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
                    if !name.starts_with("result-") || !name.ends_with(".json") {
                        continue;
                    }
                    if reconciliations.len() >= 64 {
                        break;
                    }
                    let record = safe_read(&path)?;
                    let parse = |key| {
                        checked(
                            Uuid::parse_str(
                                record[key]
                                    .as_str()
                                    .ok_or_else(|| error("reconcile_metadata"))?,
                            ),
                            "reconcile_metadata",
                        )
                    };
                    let view = self.auth.reconcile_result(
                        parse("request_id")?,
                        parse("grant_id")?,
                        parse("launch_id")?,
                    )?;
                    reconciliations
                        .push(json!({"operation_id":record["operation_id"],"reconciliation":view}));
                }
                replay["result_reconciliation"] = json!(reconciliations);
                Ok(replay)
            }
            "settings" => {
                let days = request["retention_days"]
                    .as_i64()
                    .ok_or_else(|| error("retention"))?;
                let max = request["max_bytes"]
                    .as_u64()
                    .ok_or_else(|| error("retention"))?;
                if !(0..=3650).contains(&days) {
                    return Err(error("retention"));
                }
                let settings = RetentionPolicy {
                    observation_max_age_ms: days * 86_400_000,
                    max_bytes: max,
                    segment_event_limit: 128,
                };
                checked(self.audit.update_retention(settings.clone()), "retention")?;
                save(
                    &self.session.join("settings.json"),
                    &checked(serde_json::to_value(&settings), "settings_json")?,
                )?;
                self.settings = settings;
                Ok(self.settings_view())
            }
            "shutdown" => {
                self.stopping = true;
                Ok(json!({"shutdown_requested":true,"ui_close_is_shutdown":false}))
            }
            _ => Err(error("control_op")),
        }
    }
    async fn change(
        &mut self,
        op: &str,
        request: &Value,
        entry: &mut Entry,
        context: (Uuid, Uuid),
    ) -> Result<Value> {
        match op {
            "approve" => {
                if !self.available() {
                    return Err(error("authorization_unavailable"));
                }
                let digest = request["snapshot_digest"]
                    .as_str()
                    .ok_or_else(|| error("snapshot_digest"))?;
                let intent = checked(
                    Uuid::parse_str(
                        request["intent_id"]
                            .as_str()
                            .ok_or_else(|| error("intent_id"))?,
                    ),
                    "intent_id",
                )?;
                self.audit_event("policy.decided", Some(entry))?;
                self.auth
                    .approve(&mut entry.prepared.pending, digest, intent, context)?;
                if entry.scenario == "broker-after-reserve" {
                    entry.prepared.process.terminate()?;
                    entry.prepared.process.wait_job_empty(2000)?;
                    entry.stage = "reservation_orphaned";
                    return Err(error("broker_exit_before_consume"));
                }
                if entry.scenario == "audit-after-reserve" {
                    save(
                        &self.session.join("reserve-ready.json"),
                        &json!({"checkpoint":"reserve_committed","grant_state":"reserved"}),
                    )?;
                    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
                    while !self.session.join("continue-audit-check").exists() {
                        if std::time::Instant::now() >= deadline {
                            return Err(error("fault_checkpoint_timeout"));
                        }
                        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                    }
                }
                self.audit_event("grant.reserved", Some(entry))?;
                // Persist the read-only locator before consumption: a lost
                // response must remain reconcilable even after Core restart.
                save(
                    &self
                        .session
                        .join(format!("result-{}.json", entry.prepared.pending.id)),
                    &json!({
                    "request_id":entry.result_request.to_string(),"grant_id":entry.prepared.pending.grant.to_string(),
                    "launch_id":entry.prepared.pending.launch.to_string(),"operation_id":entry.prepared.pending.id.to_string(),
                    "core_epoch":self.auth.epoch.core.0.to_string(),"authorization_available":false}),
                )?;
                let launch = self.auth.consume_with_fault(
                    &mut entry.prepared.pending,
                    entry.scenario == "consume-take-lost",
                )?;
                entry.execution_state = "launch_authorized";
                entry.stage = "authorized";
                self.audit_event("grant.consumed", Some(entry))?;
                entry.started_ms = monotonic_ms();
                if entry.scenario == "consume-response-lost" {
                    let _discarded_launch = launch;
                    entry.prepared.close().await?;
                    entry.execution_state = "unknown";
                    entry.stage = "launch_unconfirmed";
                    entry.result = json!({"worker_reported":null,"observer":null,"cause":"consume_response_lost"});
                    self.record_result(entry)?;
                    self.audit_event("execution.result", Some(entry))?;
                    return Ok(self.entry_view(entry));
                }
                match entry.prepared.launch(launch).await {
                    Ok(running) => {
                        entry.running = Some(running);
                        entry.stage = "launch_sent";
                    }
                    Err(e) => {
                        entry.execution_state = "unknown";
                        entry.stage = "launch_unconfirmed";
                        let _ = entry.prepared.close().await;
                        return Err(e);
                    }
                }
                Ok(self.entry_view(entry))
            }
            "deny" => {
                if entry.prepared.pending.state != "pending"
                    && entry.prepared.pending.state != "reserved"
                {
                    return Err(error("approval_closed"));
                }
                self.auth.deny(&mut entry.prepared.pending)?;
                entry.prepared.close().await?;
                entry.execution_state = "denied";
                entry.stage = "denied_before_launch";
                self.audit_event("grant.revoked", Some(entry))?;
                Ok(self.entry_view(entry))
            }
            "cancel" => {
                if entry.prepared.pending.state != "consumed"
                    || entry.running.is_none()
                    || entry.cancel_requested
                {
                    return Err(error("cancel_state"));
                }
                self.auth.deny(&mut entry.prepared.pending)?;
                entry.cancel_requested = true;
                entry.execution_state = "unknown";
                entry.stage = "cancel_requested";
                let running = entry.running.as_mut().expect("checked");
                // Expired/invalid cancellation or ACK closes only the message
                // path. Core still stops and observes its own Job below.
                if let Some(mut channel) = running.cancel.take()
                    && let Ok(command) = running.cancel_binding.command()
                    && channel.send(&command).await.is_ok()
                    && let Ok(ack) = channel.receive().await
                {
                    entry.cancel_acknowledged = running.cancel_binding.accept_ack(ack).is_ok();
                    let _ = channel.send(&json!({"received":true})).await;
                }
                if entry.scenario == "cancel-ack-only" {
                    entry.force_stop_at = Some(monotonic_ms() + 2000);
                    entry.stage = "cancel_ack_stop_unconfirmed";
                } else {
                    running.process.terminate()?;
                    entry.termination_confirmed = running.process.wait_job_empty(2000).is_ok();
                    entry.execution_state = if entry.termination_confirmed {
                        "cancelled"
                    } else {
                        "unknown"
                    };
                    entry.stage = "cancel_reconciled";
                }
                self.audit_event("task.updated", Some(entry))?;
                Ok(self.entry_view(entry))
            }
            _ => Err(error("control_op")),
        }
    }
}

// RFC3339 UTC from SystemTime without shell/date locale dependencies.
fn timestamp() -> String {
    let seconds = now_ms() / 1000;
    let z = (seconds / 86400) as i64 + 719468;
    let era = z / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        seconds / 3600 % 24,
        seconds / 60 % 60,
        seconds % 60
    )
}

pub async fn serve(session: &Path, ui_image: Option<&Path>, test_control: bool) -> Result<()> {
    if ui_image.is_some() == test_control {
        return Err(error("control_mode"));
    }
    let ui_hash = if let Some(path) = ui_image {
        use sha2::{Digest, Sha256};
        let metadata = checked(fs::symlink_metadata(path), "ui_image")?;
        if !metadata.is_file()
            || metadata.file_attributes() & 0x400 != 0
            || metadata.len() > 256 * 1024 * 1024
        {
            return Err(error("ui_image"));
        }
        Some(agentguard_protocol::crypto::hex(&Sha256::digest(checked(
            fs::read(path),
            "ui_image",
        )?)))
    } else {
        None
    };
    let control_mode = if test_control {
        "test_control"
    } else {
        "ui_bridge"
    };
    let root = session_root(session, true)?;
    let _lock = checked(
        OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .share_mode(0)
            .open(root.join("core.lock")),
        "core_already_running",
    )?;
    let previous = if root.join("core.json").exists() {
        let old = safe_read(&root.join("core.json"))?;
        Some((
            PathBuf::from(
                old["ledger_root"]
                    .as_str()
                    .ok_or_else(|| error("recovery_manifest"))?,
            ),
            PathBuf::from(
                old["ledger_fence"]
                    .as_str()
                    .ok_or_else(|| error("recovery_manifest"))?,
            ),
        ))
    } else {
        None
    };
    let auth = Authorization::open(previous)?;
    let settings = if root.join("settings.json").exists() {
        checked(
            serde_json::from_value(safe_read(&root.join("settings.json"))?),
            "settings_json",
        )?
    } else {
        RetentionPolicy::default()
    };
    let audit_root = root.join("audit");
    if !audit_root.exists() {
        checked(fs::create_dir(&audit_root), "audit_directory")?;
    }
    if checked(fs::symlink_metadata(&audit_root), "audit_directory")?.file_attributes() & 0x400 != 0
    {
        return Err(error("audit_reparse"));
    }
    let key = checked(
        AuditKey::new(
            format!("audit-{}", Uuid::new_v4()),
            decode_mac(&crate::windows::challenge()?)?,
            decode_mac(&crate::windows::challenge()?)?,
        ),
        "audit_key",
    )?;
    let audit = checked(
        AuditLog::open(&audit_root, key, settings.clone(), now_ms() as i64),
        "audit_start",
    )?;
    let mut listener = Listener::new()?;
    let manifest = json!({"pipe":listener.name,"pid":std::process::id(),"core_epoch":auth.epoch.core.0.to_string(),
        "identity":crate::windows::Identity::capture(std::process::id())?.evidence(),"ledger_root":auth.root,"ledger_fence":auth.fence,
        "authorization_restored":false,"scope":"approved_fixed_fixture","control_mode":control_mode,"ui_image_sha256":ui_hash});
    save(&root.join("core.json"), &manifest)?;
    let mut state = State {
        auth,
        audit,
        entries: BTreeMap::new(),
        sequence: 0,
        last_error: None,
        settings,
        stopping: false,
        session: root.clone(),
        control_mode,
    };
    state.audit_event("session.started", None)?;
    println!(
        "{}",
        json!({"ready":true,"session":root,"pid":std::process::id(),"core_epoch":state.auth.epoch.core.0.to_string()})
    );
    while !state.stopping {
        state.poll().await;
        match listener.control_accept().await {
            Ok(Some(mut channel)) => {
                let mut next = manifest.clone();
                next["pipe"] = json!(listener.name);
                save(&root.join("core.json"), &next)?;
                let body = channel.receive().await;
                let parent = if let Some(hash) = ui_hash.as_ref() {
                    match crate::windows::parent_identity(channel.peer.pid) {
                        Ok(parent)
                            if parent.image_sha256 == *hash
                                && channel.peer.same_principal(&parent) =>
                        {
                            Some(Ok(parent))
                        }
                        _ => Some(Err(error("ui_image_mismatch"))),
                    }
                } else {
                    None
                };
                let outcome = match (body, parent) {
                    (Ok(body), Some(Ok(parent))) => match parent.revalidate() {
                        Ok(()) => {
                            state
                                .handle(body, channel.approval_context(Some(&parent))?)
                                .await
                        }
                        Err(e) => Err(e),
                    },
                    (_, Some(Err(e))) => Err(e),
                    (Ok(body), None) => state.handle(body, channel.approval_context(None)?).await,
                    (Err(e), _) => Err(e),
                };
                if let Err(ref e) = outcome {
                    eprintln!("control_rejected:{}", e.code);
                }
                let reply = match outcome {
                    Ok(value) => json!({"ok":true,"result":value,"error":null}),
                    Err(e) => json!({"ok":false,"result":null,"error":e}),
                };
                let _ = channel.send(&reply).await;
                let _ = channel.receive().await;
                // A fresh pipe instance prevents stale completion/EOF state from
                // one connection becoming input for the next connection.
            }
            Ok(None) => {}
            Err(_) => {
                listener = Listener::new()?;
                let mut next = manifest.clone();
                next["pipe"] = json!(listener.name);
                save(&root.join("core.json"), &next)?;
            }
        }
    }
    let ids: Vec<_> = state.entries.keys().copied().collect();
    for id in ids {
        let mut entry = state.entries.remove(&id).expect("entry");
        if entry.running.is_some() {
            if !entry.cancel_requested {
                if state.auth.deny(&mut entry.prepared.pending).is_ok() {
                    entry.cancel_requested = true;
                } else {
                    state.last_error = Some("cancel_journal_unavailable".into());
                }
            }
            let _ = entry.prepared.close().await;
            entry.termination_confirmed = entry.prepared.process.wait_job_empty(2000).is_ok();
            entry.execution_state = "unknown";
            entry.stage = "core_shutdown";
            entry.result = json!({"worker_reported":null,"observer":null,"cause":"core_shutdown"});
            let _ = state.record_result(&mut entry);
            let _ = state.audit_event("execution.result", Some(&entry));
        } else if ["pending", "reserved"].contains(&entry.prepared.pending.state) {
            let _ = state.auth.deny(&mut entry.prepared.pending);
            let _ = entry.prepared.close().await;
            entry.execution_state = "denied";
            entry.stage = "core_shutdown";
            let _ = state.audit_event("grant.revoked", Some(&entry));
        }
    }
    let _ = state.audit_event("session.ended", None);
    let _ = state.audit.checkpoint();
    Ok(())
}

#[cfg(test)]
mod connection_tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn held_snapshot_allows_atomic_replacement_but_rejects_in_place_write() {
        use std::io::Read;
        let session = std::env::temp_dir().join(format!("agentguard-session-{}", Uuid::new_v4()));
        let root = session_root(&session, true).unwrap();
        let path = root.join("core.json");
        save(&path, &json!({"generation":1})).unwrap();
        let mut held = safe_reader(&path).unwrap();
        assert!(OpenOptions::new().write(true).open(&path).is_err());
        save(&path, &json!({"generation":2})).unwrap();
        let mut original = Vec::new();
        held.read_to_end(&mut original).unwrap();
        assert_eq!(parse_json(&original).unwrap(), json!({"generation":1}));
        assert_eq!(safe_read(&path).unwrap(), json!({"generation":2}));
        drop(held);
        fs::remove_file(path).unwrap();
        fs::remove_file(root.join("fixture.marker")).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[tokio::test]
    async fn request_reloads_rotated_endpoint_before_old_open_retry_expires() {
        let session = std::env::temp_dir().join(format!("agentguard-session-{}", Uuid::new_v4()));
        let root = session_root(&session, true).unwrap();
        let listener = Listener::new().unwrap();
        let manifest = root.join("core.json");
        // The first published endpoint is already gone. Poll the actual client
        // before publishing the replacement, just as another bridge rotates it.
        save(
            &manifest,
            &json!({"pipe":super::super::transport::pipe_name(),"pid":std::process::id()}),
        )
        .unwrap();
        let exchange = tokio::time::timeout(Duration::from_millis(1500), async {
            tokio::join!(
                biased;
                request(&session, json!({"op":"status"})),
                async {
                    tokio::task::yield_now().await;
                    save(&manifest, &json!({"pipe":listener.name,"pid":std::process::id()})).unwrap();
                    let mut channel = listener.accept(std::process::id(), "ui").await.unwrap();
                    assert_eq!(channel.receive().await.unwrap(), json!({"op":"status"}));
                    channel.send(&json!({"fixed_reply":true})).await.unwrap();
                    // Exactly one request body, followed by its receipt.
                    assert_eq!(channel.receive().await.unwrap(), json!({"receipt":true}));
                }
            )
        }).await;
        fs::remove_file(manifest).unwrap();
        fs::remove_file(root.join("fixture.marker")).unwrap();
        fs::remove_dir(root).unwrap();
        assert_eq!(
            exchange
                .expect("client kept waiting for a retired endpoint")
                .0
                .unwrap(),
            json!({"fixed_reply":true})
        );
    }
}

#[cfg(test)]
mod audit_context_tests {
    use super::*;
    use agentguard_policy::runtime::PreparedScope;

    fn fixture(id: &str) -> Value {
        let fixtures: Vec<Value> =
            serde_json::from_str(include_str!("../../../../fixtures/p0.1.json")).unwrap();
        fixtures.into_iter().find(|item| item["id"] == id).unwrap()["value"].clone()
    }

    #[tokio::test]
    async fn fixed_canary_uses_audit_writer_without_accepting_content_or_creating_operations() {
        let canaries = [
            "AG_I08_E2E_COMMAND_FAKE_KEY_20261204",
            "AG_I08_E2E_ARGS_FAKE_KEY_20261204",
            "AG_I08_E2E_URL_FAKE_KEY_20261204",
            "AG_I08_E2E_DIAGNOSTIC_FAKE_KEY_20261204",
            "AG_I08_E2E_TOOL_RESULT_FAKE_KEY_20261204",
        ];
        let mut raw = fixture("EV01");
        fixed_audit_canary(&mut raw);
        assert_eq!(raw["command"], canaries[0]);
        assert_eq!(raw["arguments"]["token"], canaries[1]);
        assert_eq!(
            raw["arguments"]["url"],
            format!("https://example.invalid/?token={}", canaries[2])
        );
        assert_eq!(raw["extensions"]["diagnostic.stderr"], canaries[3]);
        assert_eq!(raw["extensions"]["diagnostic.tool_result"], canaries[4]);
        agentguard_audit::redact_event(&raw).unwrap();

        let session = std::env::temp_dir().join(format!(
            "agentguard-control-audit-canary-{}",
            Uuid::new_v4()
        ));
        let audit_root = session.join("audit");
        fs::create_dir(&session).unwrap();
        fs::create_dir(&audit_root).unwrap();
        let settings = RetentionPolicy::default();
        let auth = Authorization::new().unwrap();
        let ledger_root = auth.root.clone();
        let ledger_fence = auth.fence.clone();
        let mut state = State {
            auth,
            audit: AuditLog::open(
                &audit_root,
                AuditKey::new("control-canary-test", [6; 32], [1; 32]).unwrap(),
                settings.clone(),
                now_ms() as i64,
            )
            .unwrap(),
            entries: BTreeMap::new(),
            sequence: 0,
            last_error: None,
            settings,
            stopping: false,
            session: session.clone(),
            control_mode: "ui_bridge",
        };
        let context = (Uuid::new_v4(), Uuid::new_v4());
        assert_eq!(
            state
                .handle(json!({"op":"audit-canary"}), context)
                .await
                .unwrap_err()
                .code,
            "test_scenario_scope"
        );
        state.control_mode = "test_control";
        for field in ["command", "arguments", "url", "path", "event", "scenario"] {
            let mut request = json!({"op":"audit-canary"});
            request[field] = json!("caller-supplied-content");
            assert_eq!(
                state.handle(request, context).await.unwrap_err().code,
                "control_fields"
            );
        }
        assert_eq!(state.sequence, 0);
        assert!(state.audit.replay().unwrap().entries.is_empty());
        let before = state.status();
        let reply = state
            .handle(json!({"op":"audit-canary"}), context)
            .await
            .unwrap();
        assert_eq!(state.status(), before);
        assert_eq!(state.entries.len(), 0);
        assert!(!state.stopping);
        let replay = state.audit.replay().unwrap();
        assert_eq!(replay.entries.len(), 1);
        let entry = &replay.entries[0];
        assert_eq!(
            reply,
            json!({
                "events_written": 1,
                "coverage": ["command", "arguments", "url", "diagnostic", "tool_result"],
                "ingest_seq": entry.receipt.ingest_seq,
                "source_sequence": 1,
            })
        );
        assert_eq!(entry.event["event_type"], "task.updated");
        assert_eq!(entry.event["source"]["sequence"], 1);
        assert_eq!(entry.event["execution_state"], "unknown");
        assert!(entry.event["grant"].is_null());
        assert!(entry.event["command"].is_null());
        assert!(entry.event["arguments"].is_null());
        assert_eq!(entry.verification, "current_activation_mac");
        let rendered = format!("{}{}", reply, serde_json::to_string(&replay).unwrap());
        for canary in canaries {
            assert!(!rendered.contains(canary));
        }
        drop(state);
        for directory in [session, ledger_root, ledger_fence] {
            fs::remove_dir_all(directory).unwrap();
        }
    }

    #[test]
    fn actual_operation_and_preparation_survive_audit_redaction() {
        let mut operation = fixture("OP01");
        operation["invocation_id"] = json!(Uuid::new_v4().to_string());
        operation["agent_id"] = json!("A02");
        let prepared = Uuid::new_v4();
        let core_epoch = Uuid::new_v4();
        let correlation = Uuid::new_v4();
        let scope = PreparedScope::register(&operation, 7).unwrap();
        let decision = scope.classify(&serde_json::to_vec(&operation).unwrap());
        assert!(decision.eligible());
        let mut event = fixture("EV01");
        event["event_type"] = json!("policy.decided");
        event["correlation_id"] = json!(correlation.to_string());
        bind_audit_context(
            &mut event,
            "policy.decided",
            Some((&operation, &decision, prepared)),
            core_epoch,
        );
        let safe = agentguard_audit::redact_event(&event).unwrap();
        assert_eq!(safe["source"]["invocation_id"], operation["invocation_id"]);
        assert_ne!(safe["source"]["invocation_id"], safe["correlation_id"]);
        assert_eq!(safe["capabilities"]["scope_id"], prepared.to_string());
        assert_ne!(safe["capabilities"]["scope_id"], core_epoch.to_string());
        assert_eq!(safe["agent_id"], "A02");
        assert_eq!(safe["policy_decision"], "ask");
        assert_eq!(safe["capabilities"]["level"], "L0");
    }

    #[test]
    fn runtime_denial_and_unclassified_events_never_become_allow() {
        let mut operation = fixture("OP01");
        let scope = PreparedScope::register(&operation, 7).unwrap();
        operation["native_permission"] = json!("deny");
        let mut decision = scope.classify(&serde_json::to_vec(&operation).unwrap());
        assert_eq!(decision.disposition, "deny");
        let prepared = Uuid::new_v4();
        let core_epoch = Uuid::new_v4();
        let mut event = fixture("EV01");
        event["event_type"] = json!("policy.decided");
        bind_audit_context(
            &mut event,
            "policy.decided",
            Some((&operation, &decision, prepared)),
            core_epoch,
        );
        assert_eq!(
            agentguard_audit::redact_event(&event).unwrap()["policy_decision"],
            "deny"
        );
        for disposition in ["unknown", "allow"] {
            decision.disposition = disposition;
            bind_audit_context(
                &mut event,
                "policy.decided",
                Some((&operation, &decision, prepared)),
                core_epoch,
            );
            assert_eq!(
                agentguard_audit::redact_event(&event).unwrap()["policy_decision"],
                "not_evaluated"
            );
        }
        bind_audit_context(&mut event, "policy.decided", None, core_epoch);
        assert_eq!(event["policy_decision"], "not_evaluated");
        event["event_type"] = json!("session.started");
        bind_audit_context(&mut event, "session.started", None, core_epoch);
        let safe = agentguard_audit::redact_event(&event).unwrap();
        assert!(safe["source"]["invocation_id"].is_null());
        assert_eq!(safe["capabilities"]["scope_id"], core_epoch.to_string());
        assert!(safe["policy_decision"].is_null());
    }
}
