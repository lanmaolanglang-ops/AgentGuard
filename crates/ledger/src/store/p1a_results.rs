//! Bounded result facts for the approved fixed fixture. No permit or launch can
//! be recovered from this journal. A result never refunds or restores a grant.
use super::*;

const SCOPE: &str = "fixed_fixture_only: authenticated broker process-exit report plus independently authenticated observer sentinel and input-digest comparison; the file-read syscall and OS isolation are not independently proven";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReportedState {
    Unknown,
    Succeeded,
    Failed,
    Canceled,
}
impl ReportedState {
    pub fn name(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Canceled => "canceled",
        }
    }
    fn parse(s: &str) -> Result<Self> {
        match s {
            "unknown" => Ok(Self::Unknown),
            "succeeded" => Ok(Self::Succeeded),
            "failed" => Ok(Self::Failed),
            "canceled" => Ok(Self::Canceled),
            _ => Err(Error::Corrupt),
        }
    }
}

/// Observations supplied by the trusted Core after authenticating each process
/// channel and comparing the registered fixture. These are not OS certificates.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FixedFixtureEvidence {
    pub worker_exit_code: Option<i32>,
    pub broker_authenticated: bool,
    pub observer_authenticated: bool,
    pub sentinel_observed: bool,
    pub fixture_digest_matches: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExecutionResult {
    grant: Uuid,
    launch: Uuid,
    worker_reported: ReportedState,
    evidence: FixedFixtureEvidence,
    cancel_requested: bool,
    cancel_ack_received: bool,
    termination_confirmed: bool,
}
impl ExecutionResult {
    pub fn fixed_fixture(
        grant: Uuid,
        launch: Uuid,
        worker_reported: ReportedState,
        evidence: FixedFixtureEvidence,
    ) -> Result<Self> {
        if grant.is_nil() || launch.is_nil() {
            return Err(Error::Input);
        }
        Ok(Self {
            grant,
            launch,
            worker_reported,
            evidence,
            cancel_requested: false,
            cancel_ack_received: false,
            termination_confirmed: false,
        })
    }
    /// Core must obtain termination_confirmed from the bound Job's observed
    /// ActiveProcesses == 0. A cancellation ACK alone is never stop evidence.
    pub fn with_cancel(
        mut self,
        requested: bool,
        ack_received: bool,
        termination_confirmed: bool,
    ) -> Result<Self> {
        if !requested && (ack_received || termination_confirmed) {
            return Err(Error::Input);
        }
        self.cancel_requested = requested;
        self.cancel_ack_received = ack_received;
        self.termination_confirmed = termination_confirmed;
        Ok(self)
    }
    pub fn grant(&self) -> Uuid {
        self.grant
    }
    pub fn launch(&self) -> Uuid {
        self.launch
    }
    pub fn execution_state(&self) -> &'static str {
        if self.cancel_requested {
            return if self.termination_confirmed {
                "cancelled"
            } else {
                "unknown"
            };
        }
        let e = self.evidence;
        if self.worker_reported == ReportedState::Succeeded
            && e.broker_authenticated
            && e.worker_exit_code == Some(0)
            && e.observer_authenticated
            && e.sentinel_observed
            && e.fixture_digest_matches
        {
            "succeeded"
        } else if self.worker_reported == ReportedState::Failed
            && e.broker_authenticated
            && e.worker_exit_code.is_some_and(|code| code != 0)
        {
            "failed"
        } else {
            "unknown"
        }
    }
    pub fn to_json(&self) -> serde_json::Value {
        let mut value = json!({"record":"p1a_fixed_fixture_result","grant_id":self.grant.to_string(),
            "launch_id":self.launch.to_string(),"worker_reported":self.worker_reported.name(),
            "evidence":{"worker_exit_code":self.evidence.worker_exit_code,
                "broker_authenticated":self.evidence.broker_authenticated,
                "observer_authenticated":self.evidence.observer_authenticated,
                "sentinel_observed":self.evidence.sentinel_observed,
                "fixture_digest_matches":self.evidence.fixture_digest_matches},
            "execution_state":self.execution_state(),"verification_scope":SCOPE,
            "read_syscall_independently_proven":false,"authorization_available":false});
        if self.cancel_requested {
            value["cancellation"] = json!({"requested":true,"ack_received":self.cancel_ack_received,
            "job_empty_verified":self.termination_confirmed,
            "scope":if self.termination_confirmed {
                "Core observed ActiveProcesses == 0 for the bound fixed-fixture Job; no rollback of prior side effects is claimed"
            } else {
                "Cancellation was requested; Job termination is unverified and an ACK does not prove that execution stopped; no rollback of prior side effects is claimed"
            }});
        }
        value
    }
    fn from_json(value: &serde_json::Value) -> Result<Self> {
        let get_uuid = |key| {
            Uuid::parse_str(value[key].as_str().ok_or(Error::Corrupt)?).map_err(|_| Error::Corrupt)
        };
        let evidence = &value["evidence"];
        let flag = |key| evidence[key].as_bool().ok_or(Error::Corrupt);
        let worker_exit_code = if evidence["worker_exit_code"].is_null() {
            None
        } else {
            Some(
                i32::try_from(
                    evidence["worker_exit_code"]
                        .as_i64()
                        .ok_or(Error::Corrupt)?,
                )
                .map_err(|_| Error::Corrupt)?,
            )
        };
        let mut result = Self::fixed_fixture(
            get_uuid("grant_id")?,
            get_uuid("launch_id")?,
            ReportedState::parse(value["worker_reported"].as_str().ok_or(Error::Corrupt)?)?,
            FixedFixtureEvidence {
                worker_exit_code,
                broker_authenticated: flag("broker_authenticated")?,
                observer_authenticated: flag("observer_authenticated")?,
                sentinel_observed: flag("sentinel_observed")?,
                fixture_digest_matches: flag("fixture_digest_matches")?,
            },
        )
        .map_err(|_| Error::Corrupt)?;
        if let Some(cancel) = value.get("cancellation") {
            result = result
                .with_cancel(
                    cancel["requested"].as_bool().ok_or(Error::Corrupt)?,
                    cancel["ack_received"].as_bool().ok_or(Error::Corrupt)?,
                    cancel["job_empty_verified"]
                        .as_bool()
                        .ok_or(Error::Corrupt)?,
                )
                .map_err(|_| Error::Corrupt)?;
        }
        if result.to_json() != *value {
            return Err(Error::Corrupt);
        }
        Ok(result)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ResultReconcile {
    Committed {
        receipt: CommitView,
        result: ExecutionResult,
        verification_scope: &'static str,
    },
    NotObserved,
    Unavailable,
    Unknown,
}

impl Ledger {
    /// Explicit, atomic opt-in. Existing G0/S1 callers continue to create v3/v4.
    pub fn enable_results(mut self) -> Result<Self> {
        let runtime = self.s.as_ref().ok_or(Error::Scope)?;
        runtime.check_marker()?;
        db::integrity(&self.connection)?;
        match db::recognized_version(&self.connection)? {
            5 | 6 => {
                runtime.verify_audits(&self.connection)?;
                return Ok(self);
            }
            4 => {}
            _ => return Err(Error::Version),
        }
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(db::V5)?;
        tx.pragma_update(None, "user_version", 5)?;
        db::integrity(&tx)?;
        runtime.check_marker()?;
        tx.commit().map_err(|_| Error::UnknownCommit)?;
        Ok(self)
    }
}

pub(super) fn has_request(db: &Connection, request: Id) -> Result<bool> {
    if db::recognized_version(db)? < 5 {
        return Ok(false);
    }
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM p1a_results WHERE request=?)",
        [request],
        |r| r.get(0),
    )?)
}

struct Row {
    seq: i64,
    request: Id,
    activation: i64,
    grant: Id,
    launch: Id,
    payload: String,
    fingerprint: Digest,
    event_digest: Digest,
    previous: Option<String>,
    mac: String,
}
fn rows(db: &Connection) -> Result<Vec<Row>> {
    Ok(db.prepare("SELECT seq,request,activation,grant_id,launch,payload,fingerprint,event_digest,previous_mac,mac FROM p1a_results ORDER BY seq")?
        .query_map([],|r|Ok(Row { seq:r.get(0)?,request:r.get(1)?,activation:r.get(2)?,grant:r.get(3)?,launch:r.get(4)?,
            payload:r.get(5)?,fingerprint:r.get(6)?,event_digest:r.get(7)?,previous:r.get(8)?,mac:r.get(9)? }))?
        .collect::<rusqlite::Result<_>>()?)
}
fn event(activation: i64, request: Id, result: ExecutionResult) -> serde_json::Value {
    json!({"stream":"p1a_results","activation":activation,"request_id":uuid(request).to_string(),"result":result.to_json()})
}
fn fingerprint(core: Id, result: ExecutionResult) -> Result<Digest> {
    Ok(digest(
        &agentguard_protocol::crypto::typed_encode(
            &json!({"request_activation":uuid(core).to_string(),"result":result.to_json()}),
        )
        .map_err(|_| Error::Input)?,
    ))
}
fn receipt(db: &Connection, row: &Row) -> Result<CommitView> {
    let reservation = db.query_row(
        "SELECT reservation FROM s_launch_once WHERE id=?",
        [row.launch],
        |r| r.get(0),
    )?;
    Ok(CommitView {
        request: row.request,
        sequence: row.seq,
        grant: Some(row.grant),
        reservation: Some(reservation),
        launch: Some(row.launch),
        activation: row.activation,
    })
}
fn parse(row: &Row) -> Result<ExecutionResult> {
    if row.payload.len() > 4096 {
        return Err(Error::Corrupt);
    }
    let value = serde_json::from_str(&row.payload).map_err(|_| Error::Corrupt)?;
    let result = ExecutionResult::from_json(&value)?;
    if id(result.grant) != row.grant || id(result.launch) != row.launch {
        return Err(Error::Corrupt);
    }
    Ok(result)
}

pub(super) fn verify_structure(db: &Connection) -> Result<()> {
    if db::recognized_version(db)? < 5 {
        return Ok(());
    }
    let bad: bool=db.query_row("SELECT EXISTS(SELECT 1 FROM p1a_results r JOIN s_launch_once l ON l.id=r.launch JOIN s_grants s ON s.grant_id=r.grant_id JOIN grants g ON g.id=r.grant_id WHERE l.grant_id!=r.grant_id OR s.activation!=r.activation OR g.state!='consumed' OR EXISTS(SELECT 1 FROM s_requests q WHERE q.id=r.request) OR EXISTS(SELECT 1 FROM audit a WHERE a.request=r.request))",[],|r|r.get(0))?;
    if bad {
        return Err(Error::Corrupt);
    }
    let mut prior: HashMap<i64, String> = HashMap::new();
    let mut last_activation = 0;
    for (index, row) in rows(db)?.into_iter().enumerate() {
        let result = parse(&row)?;
        if result.cancel_requested
            && !db.query_row::<bool, _, _>(
                "SELECT cancel_requested FROM execution WHERE grant_id=?",
                [row.grant],
                |r| r.get(0),
            )?
        {
            return Err(Error::Corrupt);
        }
        let core: Id = db.query_row(
            "SELECT core FROM s_activation_history WHERE seq=?",
            [row.activation],
            |r| r.get(0),
        )?;
        let bytes =
            agentguard_protocol::crypto::typed_encode(&event(row.activation, row.request, result))
                .map_err(|_| Error::Corrupt)?;
        if row.seq != index as i64 + 1
            || row.activation < last_activation
            || row.request.0 == [0; 16]
            || row.fingerprint != fingerprint(core, result)?
            || row.event_digest != digest(&bytes)
            || row.previous.as_ref() != prior.get(&row.activation)
            || row.mac.len() != 64
            || !row.mac.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(Error::Corrupt);
        }
        last_activation = row.activation;
        prior.insert(row.activation, row.mac);
    }
    Ok(())
}

pub(super) fn verify_current(runtime: &Runtime, db: &Connection) -> Result<()> {
    if db::recognized_version(db)? < 5 {
        return Ok(());
    }
    verify_structure(db)?;
    for row in rows(db)?
        .into_iter()
        .filter(|r| r.activation == runtime.activation.sequence)
    {
        let result = parse(&row)?;
        let encoded = serde_json::to_vec(&event(row.activation, row.request, result))
            .map_err(|_| Error::Corrupt)?;
        runtime
            .verifier
            .verify_audit(
                &d::AuditLink {
                    segment_id: uuid(runtime.activation.clock_domain),
                    sequence: row.seq as u64,
                    previous_mac: row.previous.as_deref(),
                    event_digest: typed(d::redacted_event_digest(&encoded))?,
                    key_id: runtime.verifier.key_id(),
                    key_generation: runtime.activation.generation,
                },
                &row.mac,
            )
            .map_err(|_| Error::Corrupt)?;
    }
    Ok(())
}

pub(super) fn execute(
    runtime: &mut Runtime,
    db: &mut Connection,
    epoch: Epoch,
    rejected: &HashSet<Id>,
    request: Id,
    activation: Id,
    result: ExecutionResult,
) -> Result<SOutcome> {
    runtime.reap_abandoned_slots();
    runtime.check_marker()?;
    if request.0 == [0; 16] || activation != runtime.activation.core {
        return Err(Error::Epoch);
    }
    if db::recognized_version(db)? < 5 {
        return Err(Error::Version);
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    db::integrity(&tx)?;
    runtime.verify_audits(&tx)?;
    let fp = fingerprint(activation, result)?;
    if let Some(row) = rows(&tx)?.into_iter().find(|r| r.request == request) {
        return if row.fingerprint == fp {
            Ok(SOutcome::StatusOnly(receipt(&tx, &row)?))
        } else {
            Err(Error::Conflict)
        };
    }
    if rejected.contains(&request) {
        return Err(Error::Replay);
    }
    if transaction::find_request(&tx, request)?.is_some()
        || preparations::has_request(&tx, request)?
        || db::find_receipt(&tx, request)?.is_some()
    {
        return Err(Error::Conflict);
    }
    if db::epoch(&tx)? != (epoch, false) || read_activation(&tx)? != runtime.activation {
        return Err(Error::Epoch);
    }
    runtime.now()?;
    let bound: bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM s_launch_once l JOIN s_grants s ON s.grant_id=l.grant_id JOIN grants g ON g.id=s.grant_id WHERE l.id=? AND l.grant_id=? AND s.activation=? AND g.state='consumed')",(id(result.launch),id(result.grant),runtime.activation.sequence),|r|r.get(0))?;
    if !bound {
        return Err(Error::Binding);
    }
    if result.cancel_requested
        && !tx.query_row::<bool, _, _>(
            "SELECT cancel_requested FROM execution WHERE grant_id=?",
            [id(result.grant)],
            |r| r.get(0),
        )?
    {
        return Err(Error::Binding);
    }
    // Once terminal/unknown result handling starts, an unclaimed launch reply
    // cannot escape afterwards. A failed result transaction never reopens it.
    runtime
        .slots
        .retain(|_, (_, slot)| slot.grant != id(result.grant));
    if tx.query_row::<bool, _, _>(
        "SELECT EXISTS(SELECT 1 FROM p1a_results WHERE grant_id=? OR launch=?)",
        (id(result.grant), id(result.launch)),
        |r| r.get(0),
    )? {
        return Err(Error::Conflict);
    }
    let seq: i64 = tx.query_row("SELECT coalesce(max(seq),0)+1 FROM p1a_results", [], |r| {
        r.get(0)
    })?;
    let previous: Option<String> = tx
        .query_row(
            "SELECT mac FROM p1a_results WHERE activation=? ORDER BY seq DESC LIMIT 1",
            [runtime.activation.sequence],
            |r| r.get(0),
        )
        .optional()?;
    let value = event(runtime.activation.sequence, request, result);
    let encoded = serde_json::to_vec(&value).map_err(|_| Error::Input)?;
    let event_digest =
        digest(&agentguard_protocol::crypto::typed_encode(&value).map_err(|_| Error::Input)?);
    let mac = typed(runtime.verifier.audit_mac(&d::AuditLink {
        segment_id: uuid(runtime.activation.clock_domain),
        sequence: seq as u64,
        previous_mac: previous.as_deref(),
        event_digest: typed(d::redacted_event_digest(&encoded))?,
        key_id: runtime.verifier.key_id(),
        key_generation: runtime.activation.generation,
    }))?;
    let row = Row {
        seq,
        request,
        activation: runtime.activation.sequence,
        grant: id(result.grant),
        launch: id(result.launch),
        payload: serde_json::to_string(&result.to_json()).map_err(|_| Error::Input)?,
        fingerprint: fp,
        event_digest,
        previous,
        mac,
    };
    tx.execute(
        "INSERT INTO p1a_results VALUES(?,?,?,?,?,?,?,?,?,?)",
        params![
            row.seq,
            row.request,
            row.activation,
            row.grant,
            row.launch,
            row.payload,
            row.fingerprint,
            row.event_digest,
            row.previous,
            row.mac
        ],
    )?;
    runtime.reach(FaultPoint::Facts, &tx)?;
    runtime.reach(FaultPoint::Audit, &tx)?;
    db::integrity(&tx)?;
    runtime.verify_audits(&tx)?;
    let view = receipt(&tx, &row)?;
    runtime.reach(FaultPoint::Receipt, &tx)?;
    runtime.reach(FaultPoint::BeforeCommit, &tx)?;
    runtime.check_marker()?;
    runtime.reach(FaultPoint::CommitUnknown, &tx)?;
    tx.commit().map_err(|_| Error::UnknownCommit)?;
    runtime
        .reach(FaultPoint::AfterCommit, db)
        .map_err(|_| Error::UnknownCommit)?;
    Ok(SOutcome::Fresh(DurableCommitReceipt { view, slot: None }))
}

impl crate::Inspection {
    /// Exact request/grant/launch scope, read-only snapshot. No old Permit or
    /// LaunchAuthorization is returned. MAC verification requires runtime keys;
    /// this read-only API explicitly reports structural verification only.
    pub fn reconcile_result(&self, request: Id, grant: Id, launch: Id) -> ResultReconcile {
        let query = || -> Result<ResultReconcile> {
            let tx = self.0.unchecked_transaction()?;
            if db::recognized_version(&tx)? < 5 {
                return Ok(ResultReconcile::Unavailable);
            }
            db::integrity(&tx)?;
            let Some(row) = rows(&tx)?.into_iter().find(|r| r.request == request) else {
                return Ok(ResultReconcile::NotObserved);
            };
            if row.grant != grant || row.launch != launch {
                return Ok(ResultReconcile::Unavailable);
            }
            let result = parse(&row)?;
            let receipt = receipt(&tx, &row)?;
            tx.commit()?;
            Ok(ResultReconcile::Committed {
                receipt,
                result,
                verification_scope: "structure_only_no_runtime_key",
            })
        };
        match query() {
            Ok(view) => view,
            Err(Error::Corrupt) => ResultReconcile::Unknown,
            Err(_) => ResultReconcile::Unavailable,
        }
    }
}
