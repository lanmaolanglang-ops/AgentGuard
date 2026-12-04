use super::{checked, error};
use agentguard_ledger::{
    Bytes, Client, Ledger, Writer,
    s::{
        self, FixtureConfig, SCommand, SOutcome, SRequest, SResponse, SyntheticClock,
        SyntheticNonces, UiApproval,
    },
};
use agentguard_policy::runtime::{PreparedScope, RuntimeDecision};
use agentguard_protocol::{Result, crypto::hex};
use agentguard_typed_authorization as d;
use d::{
    ClockSample, CoreEpoch, Deadline, Epochs, GrantEpoch, PeerBinding, PolicyEpoch, Preparation,
    UtcMillis,
    s_preflight::{ReserveInput, preflight_s_consume, preflight_s_reserve},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
pub fn monotonic_ms() -> u64 {
    // SAFETY: GetTickCount64 has no arguments or mutable memory and is shared
    // across processes in this OS boot. No wall-clock adjustment affects it.
    unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() }
}
fn uid() -> Uuid {
    Uuid::new_v4()
}
fn sample(boot: Uuid, mono: u64) -> Result<ClockSample> {
    Ok(ClockSample {
        os_boot_id: boot,
        utc: checked(UtcMillis::from_unix_millis(now_ms()), "clock")?,
        monotonic_ms: mono,
    })
}
fn ledger_dir() -> Result<PathBuf> {
    let root = std::env::temp_dir().join(format!("agentguard-ledger-{}", uid()));
    checked(fs::create_dir(&root), "ledger_directory")?;
    checked(
        fs::write(root.join("fixture"), b"AgentGuard I05 synthetic ledger\n"),
        "ledger_marker",
    )?;
    Ok(root)
}
pub struct Authorization {
    writer: Option<Writer>,
    client: Option<Client>,
    clock: SyntheticClock,
    pub root: PathBuf,
    pub fence: PathBuf,
    pub boot: Uuid,
    pub epoch: Epochs,
    pub key_id: String,
    activation: agentguard_ledger::Id,
}
pub struct Pending {
    pub id: Uuid,
    pub grant: Uuid,
    pub approval: Uuid,
    pub decision_id: Uuid,
    pub operation: Value,
    pub classification: RuntimeDecision,
    pub scope: PreparedScope,
    pub preparation: Preparation,
    pub expires: u64,
    pub intent: Option<Uuid>,
    pub state: &'static str,
    pub permit: Option<Vec<u8>>,
    pub reservation: Uuid,
    pub launch: Uuid,
    pub binding: Value,
    pub expires_monotonic: u64,
    pub previous_state: Option<&'static str>,
    pub consume_request: Option<Uuid>,
}
/// A fresh durable pending Grant permits only the bounded preparation step.
/// This value has no Permit or Launch authority and is never recovered/replayed.
pub struct PreparationPermit {
    pub id: Uuid,
    pub grant: Uuid,
    pub decision: Uuid,
    pub invocation: Uuid,
    pub session: Uuid,
    pub prepared: Uuid,
    pub deadline: Deadline,
    pub proposal_digest: [u8; 32],
}
impl PreparationPermit {
    pub fn current(&self) -> bool {
        self.deadline.utc.unix_millis() > now_ms() && self.deadline.monotonic_ms > monotonic_ms()
    }
    pub fn view(&self, auth: &Authorization, broker: Uuid) -> Value {
        json!({"op":"prepare","grant_id":self.grant.to_string(),"decision_id":self.decision.to_string(),
            "operation_id":self.id.to_string(),"invocation_id":self.invocation.to_string(),"session_id":self.session.to_string(),
            "prepared_id":self.prepared.to_string(),"proposal_digest":hex(&self.proposal_digest),
            "deadline_ms":self.deadline.utc.unix_millis(),"deadline_monotonic_ms":self.deadline.monotonic_ms,
            "core_epoch":auth.epoch.core.0.to_string(),"os_boot_id":auth.boot.to_string(),"broker_instance":broker.to_string(),
            "recipe":"file.read.v1","max_bytes":4096,"launch_authorized":false})
    }
}
impl Authorization {
    pub fn new() -> Result<Self> {
        Self::open(None)
    }
    pub fn open(previous: Option<(PathBuf, PathBuf)>) -> Result<Self> {
        let boot = crate::windows::os_boot_id()?;
        let clock = SyntheticClock::new(sample(boot, monotonic_ms())?);
        let recovering = previous.is_some();
        let (root, fence) = match previous {
            Some(paths) => paths,
            None => (ledger_dir()?, ledger_dir()?),
        };
        let key_id = format!("p1a-{}", uid());
        let mut keys = [[0; 32]; 6];
        for key in &mut keys {
            *key = agentguard_protocol::crypto::decode_mac(&crate::windows::challenge()?)?;
        }
        let mut nonces = Vec::new();
        for _ in 0..256 {
            nonces.push(agentguard_protocol::crypto::decode_mac(
                &crate::windows::challenge()?,
            )?);
        }
        let ledger = if recovering {
            super::recovery::reopen(
                &root,
                &fence,
                key_id.clone(),
                keys,
                clock.clone(),
                SyntheticNonces::new(nonces),
            )?
        } else {
            checked(
                Ledger::create_s(
                    &root,
                    &fence,
                    1,
                    1,
                    FixtureConfig {
                        keys: checked(d::SyntheticKeys::new(key_id.clone(), 1, keys), "keys")?,
                        clock: clock.clone(),
                        nonces: SyntheticNonces::new(nonces),
                    },
                ),
                "ledger_start",
            )?
        };
        let ledger = checked(ledger.enable_preparations(), "preparation_schema")?;
        let activation = checked(ledger.s_activation(), "activation")?.core;
        let e = ledger.epoch();
        let epoch = Epochs {
            policy: PolicyEpoch(u64::from(e.policy)),
            grant: GrantEpoch(u64::from(e.grant)),
            core: CoreEpoch(Uuid::from_bytes(e.boot.0)),
        };
        let writer = checked(Writer::start(ledger), "writer_start")?;
        let client = writer.client();
        Ok(Self {
            writer: Some(writer),
            client: Some(client),
            clock,
            root,
            fence,
            boot,
            epoch,
            key_id,
            activation,
        })
    }
    fn tick(&self) -> Result<ClockSample> {
        let current = sample(self.boot, monotonic_ms())?;
        self.clock.set(Some(current));
        Ok(current)
    }
    fn command(&self, command: SCommand) -> Result<SOutcome> {
        self.command_with(uid(), command)
    }
    fn command_with(&self, request: Uuid, command: SCommand) -> Result<SOutcome> {
        self.tick()?;
        let receiver = checked(
            self.client
                .as_ref()
                .ok_or_else(|| error("writer_closed"))?
                .submit_s(SRequest {
                    request: Bytes(*request.as_bytes()),
                    activation: self.activation,
                    command,
                }),
            "writer_queue",
        )?;
        checked(
            checked(
                receiver.recv_timeout(Duration::from_secs(5)),
                "writer_timeout",
            )?,
            "ledger_rejected",
        )
    }
    fn candidate(&self, p: &Pending) -> Result<d::s_preflight::PrecommitCandidate> {
        let raw = checked(serde_json::to_vec(&p.operation), "operation_json")?;
        let decision = p.scope.classify(&raw);
        if !decision.eligible()
            || decision.digest != p.classification.digest
            || p.expires <= now_ms()
            || p.expires_monotonic <= monotonic_ms()
        {
            return Err(error("policy_binding"));
        }
        checked(
            preflight_s_reserve(ReserveInput {
                grant: p.grant,
                approval: p.approval,
                approval_version: 1,
                parent: None,
                epochs: self.epoch,
                preparation: p.preparation,
                decision: d::Decision {
                    id: p.decision_id,
                    hard_deny: !decision.eligible(),
                    native_permission: d::NativePermission::Allow,
                    identity: d::SafetyEvidence::Known,
                    safety: d::SafetyEvidence::Known,
                },
                operation: raw,
                secret_kinds: vec![],
                ttl_ms: 30_000,
            }),
            "candidate",
        )
    }
    pub fn begin_preparation(&self) -> Result<PreparationPermit> {
        let current = self.tick()?;
        let mut permit = PreparationPermit {
            id: uid(),
            grant: uid(),
            decision: uid(),
            invocation: uid(),
            session: uid(),
            prepared: uid(),
            deadline: Deadline {
                utc: checked(
                    UtcMillis::from_unix_millis(current.utc.unix_millis() + 30_000),
                    "prepare_deadline",
                )?,
                monotonic_ms: current.monotonic_ms + 30_000,
            },
            proposal_digest: [0; 32],
        };
        let proposal = checked(
            s::PreparationProposal::fixed_fixture(
                permit.grant,
                permit.decision,
                permit.invocation,
                permit.session,
                permit.deadline,
            ),
            "prepare_proposal",
        )?;
        permit.proposal_digest = proposal.digest();
        match self.command(SCommand::BeginPreparation { proposal }) {
            Ok(SOutcome::Fresh(_)) if permit.current() => Ok(permit),
            Ok(_) => {
                self.close_preparation(permit.grant)?;
                Err(error("prepare_not_fresh"))
            }
            Err(_) => {
                // A timed-out writer may still commit. Cleanup cannot create
                // authority; if its outcome is unknown the caller fences all
                // further dispatch and restart invalidates the old preparation.
                let _ = self.close_preparation(permit.grant);
                Err(error("preparation_registration_unconfirmed"))
            }
        }
    }
    pub fn close_preparation(&self, grant: Uuid) -> Result<()> {
        let _ = self.command(SCommand::Cancel { grant });
        let state = agentguard_ledger::Inspection::open(&self.root)
            .and_then(|reader| reader.grant(Bytes(*grant.as_bytes())));
        if matches!(
            state,
            Ok(Some(
                agentguard_ledger::State::Revoked
                    | agentguard_ledger::State::Expired
                    | agentguard_ledger::State::Invalidated
                    | agentguard_ledger::State::Failed
            ))
        ) {
            Ok(())
        } else {
            Err(error("preparation_closure_unconfirmed"))
        }
    }
    pub fn propose(&self, mut operation: Value, peer: PeerBinding) -> Result<Pending> {
        let permit = self.begin_preparation()?;
        operation["invocation_id"] = json!(permit.invocation.to_string());
        operation["session_id"] = json!(permit.session.to_string());
        self.attest(operation, peer, &permit)
    }
    pub fn attest(
        &self,
        mut operation: Value,
        peer: PeerBinding,
        permit: &PreparationPermit,
    ) -> Result<Pending> {
        if !permit.current()
            || operation["invocation_id"] != permit.invocation.to_string()
            || operation["session_id"] != permit.session.to_string()
        {
            return Err(error("prepare_binding"));
        }
        let current = self.tick()?;
        operation["secret_parameters"]["key_id"] = json!(self.key_id);
        let scope = checked(
            PreparedScope::register(&operation, self.epoch.policy.0),
            "policy_scope",
        )?;
        let classification =
            scope.classify(&checked(serde_json::to_vec(&operation), "operation_json")?);
        let p = Pending {
            id: permit.id,
            grant: permit.grant,
            approval: uid(),
            decision_id: permit.decision,
            operation,
            classification,
            scope,
            preparation: Preparation {
                id: permit.prepared,
                peer,
                generation: 1,
                deadline: Deadline {
                    utc: checked(
                        UtcMillis::from_unix_millis(current.utc.unix_millis() + 60_000),
                        "deadline",
                    )?,
                    monotonic_ms: current.monotonic_ms + 60_000,
                },
            },
            expires: now_ms() + 60_000,
            expires_monotonic: monotonic_ms() + 60_000,
            intent: None,
            state: "pending",
            permit: None,
            reservation: uid(),
            launch: uid(),
            binding: Value::Null,
            previous_state: Some("created"),
            consume_request: None,
        };
        if !p.classification.eligible() {
            return Err(error("policy_denied"));
        }
        self.command(SCommand::AttestPreparation {
            candidate: self.candidate(&p)?,
        })?;
        Ok(p)
    }
    pub fn approve(
        &self,
        p: &mut Pending,
        digest: &str,
        intent: Uuid,
        context: (Uuid, Uuid),
    ) -> Result<()> {
        if p.state != "pending"
            || p.intent.is_some()
            || intent.is_nil()
            || digest != hex(&p.classification.digest)
        {
            return Err(error("approval_stale"));
        }
        let candidate = self.candidate(p)?;
        let approval = checked(
            UiApproval::confirm(
                d::Role::Ui,
                context.0,
                intent,
                context.1,
                &candidate,
                p.preparation.deadline,
            ),
            "approval",
        )?;
        self.command(SCommand::RegisterPrepared {
            candidate,
            approval,
        })?;
        p.intent = Some(intent);
        let outcome = self.command(SCommand::Reserve {
            candidate: self.candidate(p)?,
            reservation: p.reservation,
        })?;
        let SOutcome::Fresh(receipt) = outcome else {
            return Err(error("reservation_replay"));
        };
        p.transition("reserved");
        let receiver = checked(
            self.client
                .as_ref()
                .ok_or_else(|| error("writer_closed"))?
                .take_s(receipt, p.preparation.peer),
            "permit_queue",
        )?;
        let response = checked(
            checked(
                receiver.recv_timeout(Duration::from_secs(5)),
                "permit_timeout",
            )?,
            "permit_unavailable",
        )?;
        let SResponse::Permit(permit) = response else {
            return Err(error("permit_type"));
        };
        let wire = permit.into_wire();
        let payload = agentguard_protocol::parse::parse_json(&wire)?;
        let nonce = agentguard_protocol::crypto::decode_mac(
            payload["nonce"]
                .as_str()
                .ok_or_else(|| error("permit_nonce"))?,
        )?;
        p.binding = json!({"semantic_digest":payload["semantic_digest"],"operation_digest":payload["operation_digest"],
            "nonce_hash":hex(&Sha256::digest(nonce))});
        p.permit = Some(wire);
        Ok(())
    }
    pub fn consume(&self, p: &mut Pending) -> Result<s::LaunchAuthorization> {
        self.consume_with_fault(p, false)
    }
    /// Only the separately gated fixture scenario requests this real response loss.
    pub fn consume_with_fault(
        &self,
        p: &mut Pending,
        lose_take: bool,
    ) -> Result<s::LaunchAuthorization> {
        if p.state != "reserved" {
            return Err(error("not_reserved"));
        }
        let wire = p.permit.take().ok_or_else(|| error("permit_missing"))?;
        let candidate = checked(
            preflight_s_consume(self.candidate(p)?, &wire),
            "consume_candidate",
        )?;
        let request = uid();
        p.consume_request = Some(request);
        let outcome = self.command_with(
            request,
            SCommand::Consume {
                candidate,
                launch: p.launch,
            },
        );
        let receipt = match outcome {
            Ok(SOutcome::Fresh(receipt)) => receipt,
            Ok(SOutcome::StatusOnly(_)) => {
                self.reconcile_consume(p, request);
                return Err(error("consume_replay"));
            }
            Err(cause) => {
                self.reconcile_consume(p, request);
                return Err(cause);
            }
        };
        // COMMIT establishes the irreversible grant state. Failure delivering
        // its one-shot Launch response can never restore a reservation.
        p.transition("consumed");
        if lose_take {
            drop(receipt);
            return Err(error("launch_response_lost"));
        }
        let response = checked(
            self.client
                .as_ref()
                .ok_or_else(|| error("writer_closed"))?
                .take_s(receipt, p.preparation.peer),
            "launch_queue",
        )?;
        let response = checked(
            checked(
                response.recv_timeout(Duration::from_secs(5)),
                "launch_timeout",
            )?,
            "launch_unavailable",
        )?;
        let SResponse::Launch(auth) = response else {
            return Err(error("launch_type"));
        };
        Ok(auth)
    }
    fn reconcile_consume(&self, p: &mut Pending, request: Uuid) {
        p.permit = None;
        let view = agentguard_ledger::Inspection::open(&self.root)
            .ok()
            .map(|reader| {
                reader.reconcile_s(Bytes(*request.as_bytes()), Bytes(*p.grant.as_bytes()))
            });
        if matches!(view, Some(s::ReconcileView::Committed { receipt,
            current_state: Some(agentguard_ledger::State::Consumed), .. })
            if receipt.launch == Some(Bytes(*p.launch.as_bytes())))
        {
            p.transition("consumed");
        } else {
            // NotObserved is a read snapshot: a queued writer might still commit.
            // It never proves revocation, a refund, or permission to retry.
            p.transition("unknown");
        }
    }
    pub fn deny(&self, p: &mut Pending) -> Result<()> {
        p.permit = None;
        let request = uid();
        let outcome = self.command_with(request, SCommand::Cancel { grant: p.grant });
        let view = agentguard_ledger::Inspection::open(&self.root)
            .ok()
            .map(|reader| {
                reader.reconcile_s(Bytes(*request.as_bytes()), Bytes(*p.grant.as_bytes()))
            });
        match view {
            Some(s::ReconcileView::Committed {
                current_state: Some(state),
                ..
            }) => {
                p.transition(state.name());
                Ok(())
            }
            _ => {
                if p.state != "consumed" {
                    p.transition("unknown");
                }
                Err(outcome.err().unwrap_or_else(|| error("cancel_unconfirmed")))
            }
        }
    }
    pub fn expire(&self, p: &mut Pending) -> Result<()> {
        p.permit = None;
        self.command(SCommand::ExpirePreparation { grant: p.grant })?;
        let reader = checked(
            agentguard_ledger::Inspection::open(&self.root),
            "expiry_reader",
        )?;
        let state = checked(reader.grant(Bytes(*p.grant.as_bytes())), "expiry_read")?
            .ok_or_else(|| error("expiry_missing"))?;
        p.transition(state.name());
        if p.state != "expired" {
            return Err(error("expiry_unconfirmed"));
        }
        Ok(())
    }
    pub fn record_result(&self, request: Uuid, result: s::ExecutionResult) -> Result<()> {
        self.command_with(request, SCommand::RecordResult { result })?;
        Ok(())
    }
    pub fn reconcile_result(&self, request: Uuid, grant: Uuid, launch: Uuid) -> Result<Value> {
        let reader = checked(
            agentguard_ledger::Inspection::open(&self.root),
            "result_reader",
        )?;
        let view = reader.reconcile_result(
            Bytes(*request.as_bytes()),
            Bytes(*grant.as_bytes()),
            Bytes(*launch.as_bytes()),
        );
        Ok(match view {
            s::ResultReconcile::Committed {
                result,
                verification_scope,
                ..
            } => {
                json!({"status":"committed","result":result.to_json(),"verification":verification_scope,"authorization_available":false})
            }
            s::ResultReconcile::NotObserved => {
                json!({"status":"not_observed","execution_state":"unknown","authorization_available":false})
            }
            s::ResultReconcile::Unavailable => {
                json!({"status":"unavailable","execution_state":"unknown","authorization_available":false})
            }
            s::ResultReconcile::Unknown => {
                json!({"status":"unknown","execution_state":"unknown","authorization_available":false})
            }
        })
    }
}
impl Drop for Authorization {
    fn drop(&mut self) {
        drop(self.client.take());
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
    }
}
impl Pending {
    pub fn transition(&mut self, state: &'static str) {
        if state == self.state {
            return;
        }
        self.previous_state = match state {
            "reserved" => Some("pending"),
            "consumed" => Some("reserved"),
            _ if ["created", "pending", "reserved"].contains(&self.state) => Some(self.state),
            _ => None,
        };
        self.state = state;
    }
    pub fn view(&self) -> Value {
        json!({"operation_id":self.id.to_string(),"snapshot_digest":hex(&self.classification.digest),
            "grant_id":self.grant.to_string(),"grant_state":if self.state=="unknown"{Value::Null}else{json!(self.state)},
            "grant_confirmation":if self.state=="unknown"{"unknown"}else{"confirmed"},"risk":self.classification.risk,
            "explanation":self.classification.explanation,"recipe":"file.read.v1","agent_id":"A01",
            "target":"本次受控测试文件 input.txt","max_bytes":4096,"expires_at_ms":self.expires,
            "evidence_scope":"approved synthetic fixture; actual process and object observations",
            "allow_enabled":self.state=="pending" && self.classification.eligible() && self.expires>now_ms() && self.expires_monotonic>monotonic_ms(),
            "continuous_authorization_available":false})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending(auth: &Authorization) -> Pending {
        let fixtures: Vec<Value> =
            serde_json::from_str(include_str!("../../../../fixtures/p0.1.json")).unwrap();
        let mut op = fixtures.into_iter().find(|v| v["id"] == "OP01").unwrap()["value"].clone();
        op["invocation_id"] = json!(uid().to_string());
        op["session_id"] = json!(uid().to_string());
        for name in ["requestor_principal", "executor_principal"] {
            op[name]["process_instance"]["os_boot_id"] = json!(auth.boot.to_string());
            if !op[name]["parent_process_instance"].is_null() {
                op[name]["parent_process_instance"]["os_boot_id"] = json!(auth.boot.to_string());
            }
        }
        let encoded = agentguard_protocol::crypto::typed_encode(&op["targets"][0]).unwrap();
        op["handle_manifest"][0]["object_identity_digest"] = json!(hex(&Sha256::digest(encoded)));
        let mut p = auth
            .propose(
                op,
                PeerBinding {
                    connection: uid(),
                    broker_instance: uid(),
                    worker_instance: uid(),
                },
            )
            .unwrap();
        let digest = hex(&p.classification.digest);
        auth.approve(&mut p, &digest, uid(), (uid(), uid()))
            .unwrap();
        p
    }

    #[test]
    fn committed_consume_survives_lost_launch_response_and_cancel_is_not_revocation() {
        let auth = Authorization::new().unwrap();
        let mut p = pending(&auth);
        assert!(auth.consume_with_fault(&mut p, true).is_err());
        assert_eq!(p.state, "consumed");
        assert_eq!(p.previous_state, Some("reserved"));
        assert!(p.permit.is_none());
        let reader = agentguard_ledger::Inspection::open(&auth.root).unwrap();
        assert_eq!(
            reader.grant(Bytes(*p.grant.as_bytes())).unwrap(),
            Some(agentguard_ledger::State::Consumed)
        );
        let request = p.consume_request.unwrap();
        p.state = "reserved";
        auth.reconcile_consume(&mut p, request);
        assert_eq!(p.state, "consumed");
        assert!(auth.consume(&mut p).is_err());
        auth.deny(&mut p).unwrap();
        assert_eq!(p.state, "consumed");
        assert_eq!(
            reader.grant(Bytes(*p.grant.as_bytes())).unwrap(),
            Some(agentguard_ledger::State::Consumed)
        );
    }

    #[test]
    fn missing_consume_receipt_is_unknown_and_reserved_revocation_records_its_actual_predecessor() {
        let auth = Authorization::new().unwrap();
        let mut p = pending(&auth);
        auth.reconcile_consume(&mut p, uid());
        assert_eq!(p.state, "unknown");
        assert!(p.permit.is_none());
        assert!(auth.consume(&mut p).is_err());
        auth.deny(&mut p).unwrap();
        assert_eq!(p.state, "revoked");
        assert_eq!(p.previous_state, None);
        let mut p = pending(&auth);
        auth.deny(&mut p).unwrap();
        assert_eq!(p.state, "revoked");
        assert_eq!(p.previous_state, Some("reserved"));
    }
}
