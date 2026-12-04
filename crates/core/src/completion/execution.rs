use super::{
    authorization::{Authorization, Pending, PreparationPermit},
    cancel, checked, error,
    fixture::{self, PreparedRead},
    lease,
    process::{Process, current_exe},
    transport::{ClientChannel, Listener, ServerChannel},
};
use crate::windows::Identity;
use agentguard_protocol::Result;
use agentguard_typed_authorization::PeerBinding;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::AtomicBool,
        mpsc::{self, Receiver},
    },
    time::Duration,
};
use uuid::Uuid;

pub struct PreparedExecution {
    pub pending: Pending,
    pub process: Arc<Process>,
    channel: Option<ServerChannel>,
    pub root: PathBuf,
    pub prepared_evidence: Value,
    cancel: Option<ServerChannel>,
    cancel_generation: cancel::Generation,
    pub lease_withhold: Arc<AtomicBool>,
}
pub struct RunningExecution {
    pub process: Arc<Process>,
    pub receiver: Receiver<Result<Value>>,
    pub root: PathBuf,
    pub cancel: Option<ServerChannel>,
    pub cancel_binding: cancel::Binding,
}

pub async fn prepare(auth: &Authorization, scenario: &str) -> Result<PreparedExecution> {
    if ![
        "normal",
        "delayed",
        "observer-missing",
        "broker-before-launch",
        "worker-failure",
        "duplicate-launch",
        "cancel-ack-only",
        "broker-after-reserve",
        "consume-response-lost",
        "consume-take-lost",
        "forged-worker-success",
        "expired-before-launch",
        "audit-after-reserve",
        "forged-worker-manifest",
        "forged-worker-object",
        "core-unresponsive",
        "prepare-checkpoint",
        "expired-worker-preparation",
    ]
    .contains(&scenario)
    {
        return Err(error("scenario"));
    }
    let permit = auth.begin_preparation()?;
    let result = prepare_registered(auth, scenario, &permit).await;
    if result.is_err() {
        auth.close_preparation(permit.grant)?;
    }
    result
}

async fn prepare_registered(
    auth: &Authorization,
    scenario: &str,
    permit: &PreparationPermit,
) -> Result<PreparedExecution> {
    if !permit.current() {
        return Err(error("preparation_expired"));
    }
    if scenario == "prepare-checkpoint" {
        checked(
            std::fs::write(
                auth.root.join("prepare-ready.json"),
                checked(
                    serde_json::to_vec(
                        &json!({"grant_id":permit.grant.to_string(),"state":"pending","checkpoint":"before_fixture_and_process_creation"}),
                    ),
                    "prepare_checkpoint",
                )?,
            ),
            "prepare_checkpoint",
        )?;
        let until = std::time::Instant::now() + Duration::from_secs(8);
        while !auth.root.join("continue-preparation").exists() {
            if std::time::Instant::now() >= until || !permit.current() {
                return Err(error("prepare_checkpoint_timeout"));
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
    if !permit.current() {
        return Err(error("preparation_expired"));
    }
    let root = fixture::create()?;
    let listener = Listener::new()?;
    let cancel_listener = Listener::new()?;
    if !permit.current() {
        return Err(error("preparation_expired"));
    }
    let process = Arc::new(Process::spawn(
        &current_exe()?,
        &[
            "completion-broker".into(),
            listener.name.clone(),
            std::process::id().to_string(),
            root.to_string_lossy().into_owned(),
            auth.boot.to_string(),
            scenario.into(),
            cancel_listener.name.clone(),
        ],
    )?);
    // Keep the original process handle until failure diagnostics are captured;
    // dropping the Job first would replace a natural exit with our cleanup.
    let diagnostic_process = process.clone();
    let started = std::time::Instant::now();
    let mut phase = "broker_accept";
    let result: Result<PreparedExecution> = async {
    let mut channel = listener.accept(process.pid, "broker").await?;
    phase = "broker_ready";
    let ready = channel.receive().await?;
    if ready["type"] != "prepare_ready" || !permit.current() {
        return Err(error("prepare_not_ready"));
    }
    let broker_instance = checked(
        Uuid::parse_str(
            ready["broker_instance"]
                .as_str()
                .ok_or_else(|| error("broker_id"))?,
        ),
        "broker_id",
    )?;
    let binding = lease::LeaseBinding::new(
        auth.epoch.core.0,
        auth.boot,
        permit.grant,
        permit.prepared,
        broker_instance,
        super::authorization::now_ms() + 120_000,
        super::authorization::monotonic_ms() + 120_000,
    )?;
    let lease_withhold = Arc::new(AtomicBool::new(false));
    phase = "lease_server_start";
    let lease_pipe =
        lease::start_core_server(process.pid, binding.clone(), lease_withhold.clone()).await?;
    let mut authorization = permit.view(auth, broker_instance);
    authorization["lease_pipe"] = json!(lease_pipe);
    authorization["lease"] = binding.to_value()?;
    if !permit.current() {
        return Err(error("preparation_expired"));
    }
    phase = "send_preparation";
    channel.send(&authorization).await?;
    phase = "await_prepared";
    let message = channel.receive().await?;
    if message["type"] == "preparation_diagnostic" {
        // Diagnostic packets can only close preparation; they never create a
        // Pending execution or supply evidence for an authorization.
        eprintln!("preparation_broker_diagnostic:{}", json!({
            "stage":message["stage"], "error_code":message["error_code"],
            "startup":message["startup"], "diagnostic_only":true
        }));
        channel.send(&json!({"received":true,"launch_authorized":false})).await?;
        return Err(error("broker_lease_start"));
    }
    if message["type"] == "prepared_rejected" {
        process.terminate()?;
        process.wait_job_empty(2000)?;
        if message["reason"] == "worker_preparation_expired" {
            return Err(error("worker_preparation_expired"));
        }
        return Err(error("worker_prepared_evidence"));
    }
    if message["type"] != "prepared" {
        return Err(error("broker_prepared"));
    }
    let operation = message["operation"].clone();
    let worker_pid = message["worker_pid"]
        .as_u64()
        .and_then(|v| u32::try_from(v).ok())
        .ok_or_else(|| error("worker_pid"))?;
    phase = "worker_identity";
    let worker = Identity::capture(worker_pid)?;
    let own = Identity::capture(std::process::id())?;
    if !own.same_principal(&worker)
        || own.image_sha256 != worker.image_sha256
        || operation["executor_principal"] != worker.principal(auth.boot, &operation["runtime"])
        || operation["requestor_principal"]
            != channel.peer.principal(auth.boot, &operation["runtime"])
    {
        return Err(error("prepared_identity"));
    }
    let peer = PeerBinding {
        connection: Uuid::new_v4(),
        broker_instance: Uuid::parse_str(
            message["broker_instance"]
                .as_str()
                .ok_or_else(|| error("broker_id"))?,
        )
        .map_err(|_| error("broker_id"))?,
        worker_instance: Uuid::parse_str(
            message["worker_instance"]
                .as_str()
                .ok_or_else(|| error("worker_id"))?,
        )
        .map_err(|_| error("worker_id"))?,
    };
    if peer.broker_instance != broker_instance {
        return Err(error("prepared_instance"));
    }
    phase = "attestation";
    let pending = auth.attest(operation, peer, permit)?;
    let cancel_generation = cancel::Generation::new(
        auth.epoch.core.0,
        auth.boot,
        pending.preparation.id,
        pending.preparation.peer.broker_instance,
        pending.preparation.peer.worker_instance,
    );
    let evidence = json!({"broker":channel.peer.evidence(),"worker":worker.evidence(),"os_isolation_verified":false,"root":root.to_string_lossy(),"scenario":scenario,
        "object_evidence_source":"broker_independent_retained_handles","worker_claim_matched":true,
            "pending_committed_before_spawn":true,"proposal_digest":agentguard_protocol::crypto::hex(&permit.proposal_digest),
            "lease_startup_diagnostic":message["lease_startup_diagnostic"]});
    phase = "cancel_ready";
    let mut cancel = cancel_listener.accept(process.pid, "cancel").await?;
    if cancel.receive().await?["type"] != "cancel_ready" {
        return Err(error("cancel_channel"));
    }
    Ok(PreparedExecution {
        pending,
        process,
        channel: Some(channel),
        root,
        prepared_evidence: evidence,
        cancel: Some(cancel),
        cancel_generation,
        lease_withhold,
    })
    }.await;
    if let Err(cause) = &result {
        eprintln!(
            "preparation_failure:{}",
            json!({
                "stage":phase,"error_code":cause.code,"elapsed_ms":started.elapsed().as_millis(),
                "broker_exit_code":diagnostic_process.wait(0).ok(),
                "broker_alive_at_observation":diagnostic_process.alive(),
                "diagnostic_only":true
            })
        );
    }
    result
}

impl PreparedExecution {
    pub async fn launch(
        &mut self,
        launch: agentguard_ledger::s::LaunchAuthorization,
    ) -> Result<RunningExecution> {
        let metadata = launch.metadata();
        if metadata.prepared != self.pending.preparation.id
            || metadata.peer != self.pending.preparation.peer
        {
            return Err(error("launch_binding"));
        }
        let mut channel = self
            .channel
            .take()
            .ok_or_else(|| error("launch_duplicate"))?;
        let mut command = json!({"op":"launch","launch_id":self.pending.launch.to_string(),"operation_id":self.pending.id.to_string(),
            "expected_target":self.pending.operation["targets"][0],"deadline_ms":metadata.deadline.utc.unix_millis(),
            "deadline_monotonic_ms":metadata.deadline.monotonic_ms,
            "os_boot_id":Uuid::from_bytes(metadata.activation.os_boot.0).to_string()});
        let cancel_binding = cancel::Binding::from_launch(
            &command,
            self.cancel_generation.clone(),
            self.pending.id,
        )?;
        // Closed fixture fault: a deadline made stale must never reach the recipe.
        if self.prepared_evidence["scenario"] == "expired-before-launch" {
            command["deadline_monotonic_ms"] =
                json!(super::authorization::monotonic_ms().saturating_sub(1));
        }
        channel.send(&command).await?;
        let process = self.process.clone();
        let (send, receiver) = mpsc::sync_channel(1);
        let owned = process.clone();
        checked(
            std::thread::Builder::new()
                .name("broker-result".into())
                .spawn(move || {
                    let result = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(|_| error("result_runtime"))
                        .and_then(|runtime| {
                            runtime.block_on(async {
                                loop {
                                    let result = channel.receive().await?;
                                    channel
                                        .send(&json!({"received":true,"relaunch":false}))
                                        .await?;
                                    if result["type"] == "started" {
                                        let _ = send.send(Ok(result));
                                        continue;
                                    }
                                    return Ok(result);
                                }
                            })
                        });
                    let _ = owned.wait(3000);
                    let _ = send.send(result);
                }),
            "result_thread",
        )?;
        Ok(RunningExecution {
            process,
            receiver,
            root: self.root.clone(),
            cancel: self.cancel.take(),
            cancel_binding,
        })
    }
    pub async fn close(&mut self) -> Result<()> {
        if let Some(mut channel) = self.channel.take() {
            let _ = channel.send(&json!({"op":"deny"})).await;
        }
        if self.process.alive() {
            self.process.terminate()?;
        }
        let _ = self.process.wait(2000);
        Ok(())
    }
}

pub async fn broker(
    pipe: &str,
    parent: u32,
    root: &Path,
    boot: Uuid,
    scenario: &str,
    cancel_pipe: &str,
) -> Result<()> {
    let mut core = ClientChannel::connect(pipe, parent, "broker").await?;
    let instance = Uuid::new_v4();
    let permission = core
        .request(json!({"type":"prepare_ready","broker_instance":instance.to_string()}))
        .await?;
    if permission["op"] != "prepare"
        || permission["broker_instance"] != instance.to_string()
        || permission["recipe"] != "file.read.v1"
        || permission["max_bytes"] != 4096
        || permission["launch_authorized"] != false
        || !launch_current(&permission)?
    {
        return Err(error("preparation_permission"));
    }
    let parse_id = |field: &str| {
        checked(
            Uuid::parse_str(
                permission[field]
                    .as_str()
                    .ok_or_else(|| error("preparation_permission"))?,
            ),
            "preparation_permission",
        )
    };
    for field in [
        "grant_id",
        "decision_id",
        "invocation_id",
        "session_id",
        "prepared_id",
        "core_epoch",
    ] {
        if parse_id(field)?.is_nil() {
            return Err(error("preparation_permission"));
        }
    }
    let binding = lease::LeaseBinding::from_value(permission["lease"].clone())?;
    if !binding.matches_context(
        parse_id("core_epoch")?,
        boot,
        parse_id("grant_id")?,
        parse_id("prepared_id")?,
        instance,
    ) {
        return Err(error("preparation_lease_binding"));
    }
    let mut startup_diagnostic = Value::Null;
    let lease = match lease::start_broker_watchdog(
        permission["lease_pipe"]
            .as_str()
            .ok_or_else(|| error("lease_pipe"))?,
        parent,
        binding,
        &mut startup_diagnostic,
    )
    .await
    {
        Ok(lease) => lease,
        Err(cause) => {
            let _ = core
                .request(json!({
                    "type":"preparation_diagnostic","stage":"lease_start",
                    "error_code":cause.code,"startup":startup_diagnostic,
                    "diagnostic_only":true
                }))
                .await;
            return Err(cause);
        }
    };
    lease.check()?;
    if !launch_current(&permission)? {
        return Err(error("preparation_expired"));
    }
    let broker_prepared = PreparedRead::open(root)?;
    let listener = Listener::new()?;
    if !launch_current(&permission)? {
        return Err(error("preparation_expired"));
    }
    let worker = Arc::new(Process::spawn(
        &current_exe()?,
        &[
            "completion-worker".into(),
            listener.name.clone(),
            std::process::id().to_string(),
            root.to_string_lossy().into_owned(),
            scenario.into(),
        ],
    )?);
    let mut worker_channel = listener.accept(worker.pid, "worker").await?;
    let worker_ready = worker_channel.receive().await?;
    let worker_instance = checked(
        Uuid::parse_str(
            worker_ready["instance"]
                .as_str()
                .ok_or_else(|| error("worker_preparation_ready"))?,
        ),
        "worker_preparation_ready",
    )?;
    if worker_ready["type"] != "prepare_ready"
        || worker_instance.is_nil()
        || !launch_current(&permission)?
    {
        return Err(error("worker_preparation_ready"));
    }
    let mut worker_permission = json!({"op":"prepare","worker_instance":worker_instance.to_string(),
        "prepared_id":permission["prepared_id"],"grant_id":permission["grant_id"],
        "recipe":"file.read.v1","max_bytes":4096,"launch_authorized":false,
        "deadline_ms":permission["deadline_ms"],"deadline_monotonic_ms":permission["deadline_monotonic_ms"],
        "os_boot_id":permission["os_boot_id"]});
    if scenario == "expired-worker-preparation" {
        worker_permission["deadline_monotonic_ms"] =
            json!(super::authorization::monotonic_ms().saturating_sub(1));
    }
    worker_channel.send(&worker_permission).await?;
    let prepared = worker_channel.receive().await?;
    if prepared["type"] == "prepared_rejected" && prepared["reason"] == "preparation_expired" {
        let _ = core
            .request(json!({"type":"prepared_rejected","reason":"worker_preparation_expired"}))
            .await;
        return Err(error("worker_preparation_expired"));
    }
    if prepared["type"] != "prepared" || prepared["instance"] != worker_instance.to_string() {
        return Err(error("worker_prepared"));
    }
    if broker_prepared
        .verify_peer_claim(&prepared["target"], &prepared["cwd"], &prepared["manifest"])
        .is_err()
    {
        let _ = core
            .request(
                json!({"type":"prepared_rejected","reason":"worker_object_or_manifest_mismatch"}),
            )
            .await;
        return Err(error("worker_prepared_evidence"));
    }
    let cancel_name = cancel_pipe.to_owned();
    let cancel_generation = cancel::Generation::new(
        parse_id("core_epoch")?,
        boot,
        parse_id("prepared_id")?,
        instance,
        worker_instance,
    );
    let (cancel_binding_tx, cancel_binding_rx) = tokio::sync::oneshot::channel::<cancel::Binding>();
    let cancel_task = tokio::spawn(async move {
        let mut channel = ClientChannel::connect(&cancel_name, parent, "cancel").await?;
        let request = channel
            .request_wait(json!({"type":"cancel_ready"}), Duration::from_secs(120))
            .await?;
        // Preparation needs this channel connected before Launch. The binding
        // arrives only from the separate authenticated Launch path, never from
        // the cancellation packet, and waiting cannot extend its deadline.
        let binding = checked(
            checked(
                tokio::time::timeout(Duration::from_secs(2), cancel_binding_rx).await,
                "cancel_launch_wait",
            )?,
            "cancel_launch_binding",
        )?;
        let acknowledgement = binding.acknowledge(request)?;
        let _ = channel.request(acknowledgement).await?;
        Ok::<(), agentguard_protocol::ProtocolError>(())
    });
    let runtime = json!({"product":"agentguard-approved-fixture-worker","version":env!("CARGO_PKG_VERSION"),
        "binary_sha256":worker_channel.peer.image_sha256,"generation":prepared["instance"]});
    let me = Identity::capture(std::process::id())?;
    let operation = json!({"schema_version":"2.0.0","agent_id":"A01","runtime":runtime,
        "adapter_id":"agentguard-p1a-fixture","adapter_digest":me.image_sha256,
        "provider_id":"agentguard-fixed-recipe","provider_digest":me.image_sha256,"config_digest":me.image_sha256,
        "session_id":permission["session_id"],"invocation_id":permission["invocation_id"],
        "requestor_principal":me.principal(boot,&runtime),"executor_principal":worker_channel.peer.principal(boot,&runtime),
        "recipe":"file.read.v1","command":null,"arguments":{"target_index":0,"max_bytes":4096},
        "working_directory":broker_prepared.cwd,"targets":[broker_prepared.target],"executable_digest":null,
        "script_digest":null,"input_digest":broker_prepared.target["content_digest"],"environment_digest":me.image_sha256,
        "stdin_digest":me.image_sha256,"native_permission":"allow","network_authorization":null,
        "secret_parameters":{"key_id":"preparation-only","entries":[]},"handle_manifest":broker_prepared.manifest});
    if !launch_current(&permission)? {
        return Err(error("preparation_expired"));
    }
    let command = core
        .request_wait(
            json!({"type":"prepared","operation":operation,"worker_pid":worker.pid,
        "broker_instance":instance.to_string(),"worker_instance":prepared["instance"],
        "lease_startup_diagnostic":startup_diagnostic}),
            Duration::from_secs(75),
        )
        .await?;
    if command["op"] != "launch" {
        let _ = worker.terminate();
        return Ok(());
    }
    if scenario == "broker-before-launch" {
        return Err(error("broker_injected_exit"));
    }
    lease.check()?;
    broker_prepared.verify()?;
    if command["expected_target"] != broker_prepared.target || !launch_current(&command)? {
        return Err(error("launch_target"));
    }
    let cancel_binding =
        cancel::Binding::from_launch(&command, cancel_generation, parse_id("operation_id")?)?;
    checked(
        cancel_binding_tx.send(cancel_binding),
        "cancel_launch_channel",
    )?;
    worker_channel.send(&command).await?;
    let mut outcome = worker_channel.receive().await?;
    if outcome["type"] == "started" {
        let _=core.request(json!({"type":"started","worker_reported":outcome,"sentinel_observed":root.join("started.sentinel").is_file()})).await?;
        worker_channel.send(&json!({"op":"continue"})).await?;
        outcome = worker_channel.receive().await?;
    }
    let mut duplicate_rejected = false;
    if scenario == "duplicate-launch" {
        worker_channel.send(&command).await?;
        let duplicate = worker_channel.receive().await?;
        duplicate_rejected = duplicate["duplicate_rejected"] == true;
    }
    let finish_started = std::time::Instant::now();
    let mut finish_phase = "worker_finish_send";
    let mut wait_started = None;
    let finished = async {
        worker_channel.send(&json!({"op":"finish"})).await?;
        finish_phase = "worker_exit_wait";
        wait_started = Some(std::time::Instant::now());
        worker.wait(3000)
    }
    .await;
    let exit = match finished {
        Ok(exit) => exit,
        Err(cause) => {
            // Capture the failed boundary before diagnostic IPC yields to the
            // reactor; the Worker may finish once that reactor resumes.
            let worker_alive_at_failure = worker.alive();
            let finish_elapsed_ms = finish_started.elapsed().as_millis();
            let worker_wait_elapsed_ms = wait_started.map(|start| start.elapsed().as_millis());
            let _ = core
                .request(json!({
                    "type":"result", "execution_state":"unknown",
                    "worker_reported":outcome, "worker_exit_code":null, "observer":null,
                    "duplicate_launch_rejected":duplicate_rejected,
                    "error_stage":finish_phase, "error_code":cause.code,
                    "finish_elapsed_ms":finish_elapsed_ms,
                    "worker_wait_elapsed_ms":worker_wait_elapsed_ms,
                    "worker_alive_at_failure":worker_alive_at_failure,
                    "diagnostic_only":true
                }))
                .await;
            return Err(cause);
        }
    };
    let observation = if scenario == "observer-missing" {
        Value::Null
    } else {
        let listener = Listener::new()?;
        let observer = Process::spawn(
            &current_exe()?,
            &[
                "completion-observer".into(),
                listener.name.clone(),
                std::process::id().to_string(),
                root.to_string_lossy().into_owned(),
            ],
        )?;
        let mut channel = listener.accept(observer.pid, "observer").await?;
        let mut value = channel.receive().await?;
        value["process_evidence"] = channel.peer.evidence();
        channel.send(&json!({"received":true})).await?;
        let _ = observer.wait(2000);
        value
    };
    let _=core.request(json!({"type":"result","worker_reported":outcome,"worker_exit_code":exit,
        "observer":observation,"duplicate_launch_rejected":duplicate_rejected,
        "executed":outcome["state"]=="succeeded","execution_state":if outcome["state"]=="succeeded" && observation["started_sentinel_observed"]==true && observation["expected_sha256"]==outcome["result"]["sha256"] && exit==0 {"succeeded"}else{"unknown"},
        "independently_verified":"process exit and sentinel plus fixed input digest; file-read syscall not independently traced"})).await?;
    cancel_task.abort();
    Ok(())
}

pub async fn worker(pipe: &str, parent: u32, root: &Path, scenario: &str) -> Result<()> {
    let mut channel = ClientChannel::connect(pipe, parent, "worker").await?;
    let instance = Uuid::new_v4();
    let permission = channel
        .request(json!({"type":"prepare_ready","instance":instance.to_string()}))
        .await?;
    if permission["op"] != "prepare"
        || permission["worker_instance"] != instance.to_string()
        || permission["recipe"] != "file.read.v1"
        || permission["max_bytes"] != 4096
        || permission["launch_authorized"] != false
    {
        return Err(error("worker_preparation_permission"));
    }
    for field in ["prepared_id", "grant_id"] {
        let id = checked(
            Uuid::parse_str(
                permission[field]
                    .as_str()
                    .ok_or_else(|| error("worker_preparation_permission"))?,
            ),
            "worker_preparation_permission",
        )?;
        if id.is_nil() {
            return Err(error("worker_preparation_permission"));
        }
    }
    if !launch_current(&permission)? {
        let _ = channel
            .request(json!({"type":"prepared_rejected","reason":"preparation_expired"}))
            .await;
        return Err(error("worker_preparation_expired"));
    }
    let mut prepared = PreparedRead::open(root)?;
    if !launch_current(&permission)? {
        return Err(error("worker_preparation_expired"));
    }
    let mut claim = json!({"type":"prepared","instance":instance.to_string(),"target":prepared.target,
        "cwd":prepared.cwd,"manifest":prepared.manifest});
    if scenario == "forged-worker-manifest" {
        claim["manifest"][0]["granted_access"] = json!(0x1f_ffffu32);
    }
    if scenario == "forged-worker-object" {
        claim["target"]["file_id"] = json!("0000000000000000");
    }
    let command = channel.request_wait(claim, Duration::from_secs(75)).await?;
    if command["op"] != "launch" {
        return Ok(());
    }
    if command["expected_target"] != prepared.target || !launch_current(&command)? {
        return Err(error("worker_launch_binding"));
    }
    if scenario == "worker-failure" {
        return Err(error("worker_injected_failure"));
    }
    if scenario == "delayed" || scenario == "cancel-ack-only" {
        tokio::time::sleep(Duration::from_millis(8000)).await;
    }
    if !launch_current(&command)? {
        return Err(error("worker_expired"));
    }
    let result = if scenario == "forged-worker-success" {
        json!({"bytes":fixture::CONTENT.len(),"sha256":prepared.target["content_digest"],"reported_by":"worker","content_retained":false})
    } else {
        prepared.mark_started()?;
        let receipt = channel
            .request(json!({"type":"started","reported_by":"worker"}))
            .await?;
        if receipt["op"] != "continue" || !launch_current(&command)? {
            return Err(error("start_receipt"));
        }
        prepared.execute()?
    };
    let next = channel
        .request(json!({"state":"succeeded","result":result}))
        .await?;
    if next["op"] == "launch" {
        let _ = channel
            .request(json!({"duplicate_rejected":true,"executed_again":false}))
            .await?;
    }
    Ok(())
}
pub async fn observer(pipe: &str, parent: u32, root: &Path) -> Result<()> {
    let mut channel = ClientChannel::connect(pipe, parent, "observer").await?;
    let _ = channel.request(fixture::observe(root)?).await?;
    Ok(())
}
fn launch_current(command: &Value) -> Result<bool> {
    let boot = crate::windows::os_boot_id()?.to_string();
    Ok(command["deadline_ms"]
        .as_u64()
        .is_some_and(|n| n > super::authorization::now_ms())
        && command["deadline_monotonic_ms"]
            .as_u64()
            .is_some_and(|n| n > super::authorization::monotonic_ms())
        && command["os_boot_id"] == boot)
}
