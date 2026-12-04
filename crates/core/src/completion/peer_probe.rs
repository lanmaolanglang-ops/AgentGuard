//! Test-control-only OS identity rejection probe using newly owned child Jobs.
use super::{
    control, error,
    process::{Process, current_exe},
    transport::{ClientChannel, Listener},
};
use crate::windows::Identity;
use agentguard_protocol::Result;
use serde_json::{Value, json};
use std::{path::Path, time::Duration};
use tokio::net::windows::named_pipe::ClientOptions;

pub async fn run(session: &Path) -> Result<Value> {
    let session = control::test_session(session)?;
    let own = Identity::capture(std::process::id())?;
    let listener = Listener::new()?;
    let pipe = listener.name.clone();
    let spawn = |mode: &str| {
        Process::spawn(
            &current_exe()?,
            &[
                "completion-peer-probe-child".into(),
                session.to_string_lossy().into_owned(),
                pipe.clone(),
                std::process::id().to_string(),
                mode.into(),
            ],
        )
    };
    let expected = spawn("hold")?;
    let actual = spawn("connect")?;
    let expected_identity = Identity::capture(expected.pid)?;
    let actual_identity = Identity::capture(actual.pid)?;
    if expected.pid == actual.pid
        || !own.same_principal(&actual_identity)
        || !own.same_principal(&expected_identity)
        || own.image_sha256 != actual_identity.image_sha256
        || own.image_sha256 != expected_identity.image_sha256
    {
        return Err(error("peer_probe_identity"));
    }
    let rejection = match listener.accept(expected.pid, "broker").await {
        Ok(_) => return Err(error("peer_probe_unexpected_accept")),
        Err(cause) if cause.code == "peer_mismatch" => cause.code,
        Err(cause) => return Err(cause),
    };
    let actual_exit = actual.wait(10000)?;
    if actual_exit != 1 {
        return Err(error("peer_probe_exit"));
    }
    // The denied Listener is gone. Its old name has no replacement endpoint.
    let stale_open = ClientOptions::new().open(&pipe);
    let stale_error = match stale_open {
        Ok(_) => return Err(error("peer_probe_stale_connected")),
        Err(cause) => cause.raw_os_error(),
    };
    expected.terminate()?;
    let expected_exit = expected.wait(5000)?;
    expected.wait_job_empty(2000)?;
    actual.wait_job_empty(2000)?;
    Ok(
        json!({"scope":"new_owned_fixture_processes_only","test_control":true,
        "server":own.evidence(),"expected_peer":expected_identity.evidence(),
        "connecting_peer":actual_identity.evidence(),"same_image":true,"same_principal":true,
        "expected_pid_differs":true,"rejection":rejection,"client_exit_code":actual_exit,
        "holder_exit_code":expected_exit,"owned_jobs_empty":true,
        "stale_pipe_reconnect_rejected":true,"stale_pipe_win32_error":stale_error,
        "authorization_available":false,"os_isolation_verified":false}),
    )
}

pub async fn child(session: &Path, pipe: &str, parent: u32, mode: &str) -> Result<()> {
    control::test_session(session)?;
    crate::windows::validate_pipe_name(pipe)?;
    let own = Identity::capture(std::process::id())?;
    let owner = crate::windows::parent_identity(std::process::id())?;
    if owner.pid != parent || !own.same_principal(&owner) || own.image_sha256 != owner.image_sha256
    {
        return Err(error("peer_probe_parent"));
    }
    match mode {
        "hold" => {
            tokio::time::sleep(Duration::from_secs(15)).await;
            Ok(())
        }
        "connect" => {
            // Success is a probe failure: the supervisor expects another PID.
            let _ = ClientChannel::connect(pipe, parent, "broker").await?;
            Err(error("peer_probe_unexpected_connection"))
        }
        _ => Err(error("peer_probe_mode")),
    }
}
