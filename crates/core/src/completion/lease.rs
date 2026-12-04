//! Fixed, nonrenewable P1-A process lease. Heartbeats convey health, never authority.
use super::{
    authorization::{monotonic_ms, now_ms},
    checked, error,
    transport::{ClientChannel, Listener},
};
use agentguard_protocol::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use uuid::Uuid;

pub const HEARTBEAT_INTERVAL_MS: u64 = 1000;
pub const HEARTBEAT_REPLY_MS: u64 = 2000;
pub const MAX_LEASE_MS: u64 = 120_000;
pub const LEASE_EXIT_CODE: i32 = 126;

mod uuid_text {
    use serde::{Deserialize, Deserializer, Serializer};
    use uuid::Uuid;

    pub fn serialize<S: Serializer>(value: &Uuid, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&value.to_string())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Uuid, D::Error> {
        let raw = String::deserialize(deserializer)?;
        let value = Uuid::parse_str(&raw).map_err(|_| serde::de::Error::custom("invalid UUID"))?;
        if raw != value.to_string() {
            return Err(serde::de::Error::custom("noncanonical UUID"));
        }
        Ok(value)
    }
}

/// This is an authenticated channel binding, not a Grant, Permit or Launch token.
/// Both peers retain the exact original value; no heartbeat can extend it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeaseBinding {
    version: u8,
    #[serde(with = "uuid_text")]
    core_epoch: Uuid,
    #[serde(with = "uuid_text")]
    os_boot_id: Uuid,
    #[serde(with = "uuid_text")]
    grant_id: Uuid,
    #[serde(with = "uuid_text")]
    prepared_id: Uuid,
    #[serde(with = "uuid_text")]
    holder_instance: Uuid,
    deadline_utc_ms: u64,
    deadline_monotonic_ms: u64,
}

impl LeaseBinding {
    pub fn new(
        core_epoch: Uuid,
        os_boot_id: Uuid,
        grant_id: Uuid,
        prepared_id: Uuid,
        holder_instance: Uuid,
        deadline_utc_ms: u64,
        deadline_monotonic_ms: u64,
    ) -> Result<Self> {
        let value = Self {
            version: 1,
            core_epoch,
            os_boot_id,
            grant_id,
            prepared_id,
            holder_instance,
            deadline_utc_ms,
            deadline_monotonic_ms,
        };
        value.validate_at(now_ms(), monotonic_ms(), os_boot_id)?;
        Ok(value)
    }

    pub fn to_value(&self) -> Result<Value> {
        checked(serde_json::to_value(self), "lease_encoding")
    }

    pub fn from_value(value: Value) -> Result<Self> {
        let binding: Self = checked(serde_json::from_value(value), "lease_structure")?;
        binding.validate_at(now_ms(), monotonic_ms(), crate::windows::os_boot_id()?)?;
        Ok(binding)
    }

    pub fn matches_context(
        &self,
        core_epoch: Uuid,
        os_boot_id: Uuid,
        grant_id: Uuid,
        prepared_id: Uuid,
        holder_instance: Uuid,
    ) -> bool {
        self.core_epoch == core_epoch
            && self.os_boot_id == os_boot_id
            && self.grant_id == grant_id
            && self.prepared_id == prepared_id
            && self.holder_instance == holder_instance
    }

    fn validate_at(&self, utc: u64, mono: u64, boot: Uuid) -> Result<()> {
        if self.version != 1
            || [
                self.core_epoch,
                self.os_boot_id,
                self.grant_id,
                self.prepared_id,
                self.holder_instance,
            ]
            .iter()
            .any(Uuid::is_nil)
            || self.os_boot_id != boot
            || self.deadline_utc_ms <= utc
            || self.deadline_monotonic_ms <= mono
            || self.deadline_utc_ms - utc > MAX_LEASE_MS
            || self.deadline_monotonic_ms - mono > MAX_LEASE_MS
        {
            return Err(error("lease_expired_or_invalid"));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Heartbeat,
    HeartbeatAck,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Heartbeat {
    kind: Kind,
    binding: LeaseBinding,
    last_seq: u64,
}

struct State {
    binding: LeaseBinding,
    boot: Uuid,
    sequence: u64,
    previous_utc: u64,
    previous_monotonic: u64,
    closed: bool,
}

impl State {
    fn new(binding: LeaseBinding, boot: Uuid, utc: u64, mono: u64) -> Result<Self> {
        binding.validate_at(utc, mono, boot)?;
        Ok(Self {
            binding,
            boot,
            sequence: 0,
            previous_utc: utc,
            previous_monotonic: mono,
            closed: false,
        })
    }

    fn current(&mut self, utc: u64, mono: u64) -> Result<()> {
        if self.closed
            || utc < self.previous_utc
            || mono < self.previous_monotonic
            || self.binding.validate_at(utc, mono, self.boot).is_err()
        {
            self.closed = true;
            return Err(error("lease_closed"));
        }
        self.previous_utc = utc;
        self.previous_monotonic = mono;
        Ok(())
    }

    fn packet(&mut self, kind: Kind, utc: u64, mono: u64) -> Result<Value> {
        self.current(utc, mono)?;
        checked(
            serde_json::to_value(Heartbeat {
                kind,
                binding: self.binding.clone(),
                last_seq: self.sequence + u64::from(kind == Kind::Heartbeat),
            }),
            "heartbeat_encoding",
        )
    }

    fn accept(&mut self, value: Value, kind: Kind, utc: u64, mono: u64) -> Result<()> {
        self.current(utc, mono)?;
        let packet: Heartbeat = match serde_json::from_value(value) {
            Ok(packet) => packet,
            Err(_) => {
                self.closed = true;
                return Err(error("heartbeat_structure"));
            }
        };
        if packet.kind != kind
            || packet.binding != self.binding
            || packet.last_seq != self.sequence + 1
            || self.sequence >= 127
        {
            self.closed = true;
            return Err(error("heartbeat_binding"));
        }
        self.sequence += 1;
        Ok(())
    }
}

/// Create the pipe on its own reactor. Moving a pipe created on the Core's
/// current-thread reactor would still depend on that reactor making progress.
/// Synchronous preparation and identity checks must not starve healthy replies.
pub async fn start_core_server(
    expected_broker_pid: u32,
    binding: LeaseBinding,
    withhold_after_first_ack: Arc<AtomicBool>,
) -> Result<String> {
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    checked(
        std::thread::Builder::new()
            .name("fixed-lease-owner".into())
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build();
                let Ok(runtime) = runtime else {
                    let _ = ready_tx.send(Err(error("lease_runtime")));
                    return;
                };
                runtime.block_on(async move {
                    let listener = match Listener::new() {
                        Ok(listener) => listener,
                        Err(cause) => {
                            let _ = ready_tx.send(Err(cause));
                            return;
                        }
                    };
                    if ready_tx.send(Ok(listener.name.clone())).is_err() {
                        return;
                    }
                    if let Err(cause) = serve_controlled(
                        listener,
                        expected_broker_pid,
                        binding,
                        withhold_after_first_ack,
                    )
                    .await
                    {
                        eprintln!("fixed-lease-owner: {}", cause.code);
                    }
                });
            }),
        "lease_thread",
    )?;
    match tokio::task::spawn_blocking(move || ready_rx.recv_timeout(Duration::from_secs(10))).await
    {
        Ok(Ok(result)) => result,
        _ => Err(error("lease_server_start")),
    }
}

/// Core owns this task and the authenticated server end. Test withholding is
/// only selected by the separately gated fixed-fixture scenario.
pub async fn serve(
    listener: Listener,
    expected_broker_pid: u32,
    binding: LeaseBinding,
    withhold_after_first_ack: bool,
) -> Result<()> {
    serve_controlled(
        listener,
        expected_broker_pid,
        binding,
        Arc::new(AtomicBool::new(withhold_after_first_ack)),
    )
    .await
}

pub async fn serve_controlled(
    listener: Listener,
    expected_broker_pid: u32,
    binding: LeaseBinding,
    withhold_after_first_ack: Arc<AtomicBool>,
) -> Result<()> {
    let boot = crate::windows::os_boot_id()?;
    let mut state = State::new(binding, boot, now_ms(), monotonic_ms())?;
    let mut channel = listener.accept(expected_broker_pid, "lease").await?;
    loop {
        let value = checked(
            tokio::time::timeout(
                Duration::from_millis(HEARTBEAT_INTERVAL_MS + HEARTBEAT_REPLY_MS),
                channel.receive(),
            )
            .await,
            "heartbeat_timeout",
        )??;
        state.accept(value, Kind::Heartbeat, now_ms(), monotonic_ms())?;
        if withhold_after_first_ack.load(Ordering::SeqCst) && state.sequence > 1 {
            // The owner remains alive, with an open pipe. The Broker must
            // independently stop when its reply deadline expires.
            tokio::time::sleep(Duration::from_millis(HEARTBEAT_REPLY_MS + 1500)).await;
            return Err(error("heartbeat_withheld"));
        }
        let reply = state.packet(Kind::HeartbeatAck, now_ms(), monotonic_ms())?;
        checked(
            tokio::time::timeout(
                Duration::from_millis(HEARTBEAT_REPLY_MS),
                channel.send(&reply),
            )
            .await,
            "heartbeat_timeout",
        )??;
    }
}

/// The guard is held in the Broker's outer scope. Dropping it on ordinary Broker
/// completion stops heartbeat work; heartbeat failure exits only this process.
pub struct BrokerLeaseGuard {
    stop: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
    binding: LeaseBinding,
    boot: Uuid,
}

impl BrokerLeaseGuard {
    pub fn check(&self) -> Result<()> {
        if self.stop.load(Ordering::SeqCst) || !self.alive.load(Ordering::SeqCst) {
            return Err(error("lease_closed"));
        }
        self.binding
            .validate_at(now_ms(), monotonic_ms(), self.boot)
    }
}

impl Drop for BrokerLeaseGuard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

async fn exchange(channel: &mut ClientChannel, state: &mut State) -> Result<()> {
    let started = Instant::now();
    let packet = state.packet(Kind::Heartbeat, now_ms(), monotonic_ms())?;
    let reply = checked(
        tokio::time::timeout(
            Duration::from_millis(HEARTBEAT_REPLY_MS),
            channel.request_wait(packet, Duration::from_millis(HEARTBEAT_REPLY_MS)),
        )
        .await,
        "heartbeat_timeout",
    )??;
    // Tokio timeouts cannot preempt synchronous peer verification. Check the
    // complete exchange duration as well, so a late ACK never restores health.
    if started.elapsed() >= Duration::from_millis(HEARTBEAT_REPLY_MS) {
        state.closed = true;
        return Err(error("heartbeat_timeout"));
    }
    state.accept(reply, Kind::HeartbeatAck, now_ms(), monotonic_ms())
}

pub async fn start_broker_watchdog(
    pipe: &str,
    parent_pid: u32,
    binding: LeaseBinding,
    startup_diagnostic: &mut Value,
) -> Result<BrokerLeaseGuard> {
    *startup_diagnostic = Value::Null;
    if !matches!(
        std::env::args().nth(1).as_deref(),
        Some("completion-broker" | "completion-lease-probe-child")
    ) {
        return Err(error("lease_process_scope"));
    }
    let boot = crate::windows::os_boot_id()?;
    let mut state = State::new(binding.clone(), boot, now_ms(), monotonic_ms())?;
    let stop = Arc::new(AtomicBool::new(false));
    let alive = Arc::new(AtomicBool::new(true));
    let thread_stop = stop.clone();
    let thread_alive = alive.clone();
    let pipe = pipe.to_owned();
    let (ready_tx, ready_rx) = mpsc::sync_channel::<(Result<()>, Value)>(1);
    // A dedicated runtime keeps synchronous object/identity hashing in the
    // Broker's main task from starving its own heartbeat transport.
    checked(
        std::thread::Builder::new()
            .name("fixed-lease".into())
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build();
                let Ok(runtime) = runtime else {
                    let _ = ready_tx.send((Err(error("lease_runtime")), Value::Null));
                    thread_alive.store(false, Ordering::SeqCst);
                    return;
                };
                runtime.block_on(async move {
                    let connect_started = Instant::now();
                    let mut channel = match ClientChannel::connect(&pipe, parent_pid, "lease").await
                    {
                        Ok(channel) => channel,
                        Err(cause) => {
                            eprintln!("fixed-lease-broker-start: {}", cause.code);
                            let diagnostic = serde_json::json!({
                                "stage": "initial_connect",
                                "error_code": cause.code,
                                "connect_elapsed_ms": connect_started.elapsed().as_millis(),
                                "seq": state.sequence,
                            });
                            let _ = ready_tx.send((Err(cause), diagnostic));
                            thread_alive.store(false, Ordering::SeqCst);
                            return;
                        }
                    };
                    let exchange_started = Instant::now();
                    let exchange_result = exchange(&mut channel, &mut state).await;
                    let diagnostic = serde_json::json!({
                        "stage": "initial_exchange",
                        "error_code": exchange_result.as_ref().err().map(|cause| cause.code),
                        "exchange_elapsed_ms": exchange_started.elapsed().as_millis(),
                        "seq": state.sequence,
                    });
                    if let Err(cause) = exchange_result {
                        eprintln!("fixed-lease-broker-start: {}", cause.code);
                        let _ = ready_tx.send((Err(cause), diagnostic));
                        thread_alive.store(false, Ordering::SeqCst);
                        return;
                    }
                    if ready_tx.send((Ok(()), diagnostic)).is_err() {
                        thread_alive.store(false, Ordering::SeqCst);
                        return;
                    }
                    loop {
                        tokio::time::sleep(Duration::from_millis(HEARTBEAT_INTERVAL_MS)).await;
                        if thread_stop.load(Ordering::SeqCst) {
                            break;
                        }
                        if let Err(cause) = exchange(&mut channel, &mut state).await
                            && !thread_stop.load(Ordering::SeqCst)
                        {
                            eprintln!("fixed-lease-broker: {}", cause.code);
                            // This closes only this Broker's own handles,
                            // including its Worker Job. No supplied PID is killed.
                            std::process::exit(LEASE_EXIT_CODE);
                        }
                    }
                    thread_alive.store(false, Ordering::SeqCst);
                });
            }),
        "lease_thread",
    )?;
    let ready =
        tokio::task::spawn_blocking(move || ready_rx.recv_timeout(Duration::from_secs(10))).await;
    match ready {
        Ok(Ok((Ok(()), diagnostic))) => *startup_diagnostic = diagnostic,
        Ok(Ok((Err(cause), diagnostic))) => {
            stop.store(true, Ordering::SeqCst);
            if diagnostic.is_null() {
                return Err(error("lease_handshake"));
            }
            *startup_diagnostic = diagnostic;
            return Err(cause);
        }
        _ => {
            stop.store(true, Ordering::SeqCst);
            return Err(error("lease_handshake"));
        }
    }
    Ok(BrokerLeaseGuard {
        stop,
        alive,
        binding,
        boot,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn binding() -> LeaseBinding {
        LeaseBinding {
            version: 1,
            core_epoch: Uuid::from_u128(1),
            os_boot_id: Uuid::from_u128(2),
            grant_id: Uuid::from_u128(3),
            prepared_id: Uuid::from_u128(4),
            holder_instance: Uuid::from_u128(5),
            deadline_utc_ms: 10_000,
            deadline_monotonic_ms: 9000,
        }
    }

    fn state() -> State {
        State::new(binding(), Uuid::from_u128(2), 1000, 100).unwrap()
    }

    #[test]
    fn heartbeat_only_confirms_health_and_cannot_extend_absolute_deadline() {
        let mut sender = state();
        let mut receiver = state();
        let request = sender.packet(Kind::Heartbeat, 1001, 101).unwrap();
        receiver
            .accept(request, Kind::Heartbeat, 1002, 102)
            .unwrap();
        sender
            .accept(
                receiver.packet(Kind::HeartbeatAck, 1003, 103).unwrap(),
                Kind::HeartbeatAck,
                1004,
                104,
            )
            .unwrap();
        assert_eq!(sender.sequence, 1);
        assert_eq!(sender.binding, binding());
        assert!(sender.binding.matches_context(
            Uuid::from_u128(1),
            Uuid::from_u128(2),
            Uuid::from_u128(3),
            Uuid::from_u128(4),
            Uuid::from_u128(5)
        ));
        assert!(!sender.binding.matches_context(
            Uuid::from_u128(1),
            Uuid::from_u128(2),
            Uuid::from_u128(3),
            Uuid::from_u128(4),
            Uuid::from_u128(99)
        ));
        assert!(sender.packet(Kind::Heartbeat, 10_000, 110).is_err());
        assert!(sender.packet(Kind::Heartbeat, 1005, 105).is_err());
        assert!(state().packet(Kind::Heartbeat, 1001, 9000).is_err());
        assert!(state().packet(Kind::Heartbeat, 999, 101).is_err());
        assert!(state().packet(Kind::Heartbeat, 1001, 99).is_err());
    }

    #[test]
    fn replay_role_binding_and_extra_fields_permanently_close_lease() {
        let packet = state().packet(Kind::Heartbeat, 1001, 101).unwrap();
        let mut receiver = state();
        receiver
            .accept(packet.clone(), Kind::Heartbeat, 1002, 102)
            .unwrap();
        assert!(
            receiver
                .accept(packet.clone(), Kind::Heartbeat, 1003, 103)
                .is_err()
        );
        for field in [
            "core_epoch",
            "os_boot_id",
            "grant_id",
            "prepared_id",
            "holder_instance",
        ] {
            let mut changed = packet.clone();
            changed["binding"][field] = serde_json::json!(Uuid::from_u128(99).to_string());
            assert!(state().accept(changed, Kind::Heartbeat, 1002, 102).is_err());
        }
        for field in ["deadline_utc_ms", "deadline_monotonic_ms"] {
            let mut changed = packet.clone();
            changed["binding"][field] = serde_json::json!(11_000);
            assert!(state().accept(changed, Kind::Heartbeat, 1002, 102).is_err());
        }
        let mut changed = packet.clone();
        changed["allow"] = serde_json::json!(true);
        assert!(state().accept(changed, Kind::Heartbeat, 1002, 102).is_err());
        assert!(
            state()
                .accept(packet, Kind::HeartbeatAck, 1002, 102)
                .is_err()
        );
    }
}
