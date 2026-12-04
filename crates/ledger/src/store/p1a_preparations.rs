//! Opt-in preparation sequencing. This journal never creates a reservation,
//! nonce, Permit, LaunchAuthorization, or recoverable preparation capability.
use super::*;
use crate::{Action, AuditKind, Binding, Mutation};

/// A closed proposal for the approved fixed fixture, before OS object capture.
/// This is intent data; only a fresh durable response may open the prepare gate.
pub struct PreparationProposal {
    grant: Uuid,
    decision: Uuid,
    invocation: Uuid,
    session: Uuid,
    deadline: d::Deadline,
    digest: Digest,
}
impl PreparationProposal {
    pub fn fixed_fixture(
        grant: Uuid,
        decision: Uuid,
        invocation: Uuid,
        session: Uuid,
        deadline: d::Deadline,
    ) -> Result<Self> {
        if [grant, decision, invocation, session]
            .iter()
            .any(Uuid::is_nil)
        {
            return Err(Error::Input);
        }
        let value = proposal_value(grant, decision, invocation, session, deadline);
        let encoded =
            agentguard_protocol::crypto::typed_encode(&value).map_err(|_| Error::Input)?;
        Ok(Self {
            grant,
            decision,
            invocation,
            session,
            deadline,
            digest: digest(&encoded),
        })
    }
    pub fn digest(&self) -> [u8; 32] {
        self.digest.0
    }
}
fn proposal_value(
    grant: Uuid,
    decision: Uuid,
    invocation: Uuid,
    session: Uuid,
    deadline: d::Deadline,
) -> serde_json::Value {
    json!({"domain":"AgentGuard/P1A/fixed-preparation-v1", "grant":grant.to_string(),
      "decision":decision.to_string(),"invocation":invocation.to_string(),"session":session.to_string(),
      "recipe":"file.read.v1","arguments":{"target_index":0,"max_bytes":4096},
      "resource_scope":"marked-owned-temp-fixed-fixture","max_preparations":1,
      "wall":deadline.utc.unix_millis(),"mono":deadline.monotonic_ms})
}
impl Ledger {
    pub fn enable_preparations(self) -> Result<Self> {
        let mut ledger = self.enable_results()?;
        let runtime = ledger.s.as_ref().ok_or(Error::Scope)?;
        runtime.check_marker()?;
        db::integrity(&ledger.connection)?;
        if db::recognized_version(&ledger.connection)? == 6 {
            return Ok(ledger);
        }
        let tx = ledger
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(db::V6)?;
        tx.pragma_update(None, "user_version", 6)?;
        db::integrity(&tx)?;
        runtime.check_marker()?;
        tx.commit().map_err(|_| Error::UnknownCommit)?;
        Ok(ledger)
    }
}
fn enabled(db: &Connection) -> Result<bool> {
    Ok(db::recognized_version(db)? >= 6)
}
pub(super) fn owns(db: &Connection, grant: Id) -> Result<bool> {
    if !enabled(db)? {
        return Ok(false);
    }
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM p1a_preparations WHERE grant_id=?)",
        [grant],
        |r| r.get(0),
    )?)
}
pub(super) fn unattested(db: &Connection, grant: Id) -> Result<bool> {
    if !enabled(db)? {
        return Ok(false);
    }
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM p1a_preparations WHERE grant_id=? AND attest_request IS NULL)",
        [grant],
        |r| r.get(0),
    )?)
}
pub(super) fn has_request(db: &Connection, request: Id) -> Result<bool> {
    Ok(find_request(db, request)?.is_some())
}
pub(super) fn find_request(db: &Connection, request: Id) -> Result<Option<(CommitView, Digest)>> {
    if !enabled(db)? {
        return Ok(None);
    }
    Ok(db.query_row("SELECT request,seq,grant_id,activation,fingerprint FROM p1a_preparation_events WHERE request=?", [request], |r|Ok((CommitView {request:r.get(0)?,sequence:r.get(1)?,grant:Some(r.get(2)?),reservation:None,launch:None,activation:r.get(3)?},r.get(4)?))).optional()?)
}
pub(super) fn close(db: &Connection, grant: Id) -> Result<()> {
    if enabled(db)? {
        db.execute(
            "UPDATE p1a_preparations SET phase='closed' WHERE grant_id=? AND phase!='closed'",
            [grant],
        )?;
    }
    Ok(())
}
pub(super) fn is_early_command(db: &Connection, command: &SCommand) -> Result<bool> {
    match command {
        SCommand::BeginPreparation { .. } => Ok(true),
        SCommand::Cancel { grant } | SCommand::ExpirePreparation { grant } => {
            unattested(db, id(*grant))
        }
        _ => Ok(false),
    }
}

pub(super) fn execute(
    runtime: &mut Runtime,
    db: &mut Connection,
    epoch: Epoch,
    rejected: &HashSet<Id>,
    request: SRequest,
) -> Result<SOutcome> {
    runtime.reap_abandoned_slots();
    runtime.check_marker()?;
    if !enabled(db)? {
        return Err(Error::Version);
    }
    if request.request.0 == [0; 16] || request.activation != runtime.activation.core {
        return Err(Error::Epoch);
    }
    let intent = match &request.command {
        SCommand::BeginPreparation { proposal: p } => {
            proposal_value(p.grant, p.decision, p.invocation, p.session, p.deadline)
        }
        SCommand::Cancel { grant } => json!({"cancel":grant.to_string()}),
        SCommand::ExpirePreparation { grant } => json!({"expire":grant.to_string()}),
        _ => return Err(Error::Scope),
    };
    let fp =
        digest(&serde_json::to_vec(&(request.activation.0, &intent)).map_err(|_| Error::Input)?);
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    db::integrity(&tx)?;
    runtime.verify_audits(&tx)?;
    if let Some((view, old)) = find_request(&tx, request.request)? {
        return if old == fp {
            Ok(SOutcome::StatusOnly(view))
        } else {
            Err(Error::Conflict)
        };
    }
    if transaction::find_request(&tx, request.request)?.is_some()
        || results::has_request(&tx, request.request)?
        || db::find_receipt(&tx, request.request)?.is_some()
    {
        return Err(Error::Conflict);
    }
    if rejected.contains(&request.request) {
        return Err(Error::Replay);
    }
    if db::epoch(&tx)? != (epoch, false) || read_activation(&tx)? != runtime.activation {
        return Err(Error::Epoch);
    }
    let now = runtime.now()?;
    let (kind, grant, g0_seq) = match request.command {
        SCommand::BeginPreparation { proposal: p } => {
            let wall = integer(p.deadline.utc.unix_millis())?;
            let mono = integer(p.deadline.monotonic_ms)?;
            let issued_wall = integer(now.utc.unix_millis())?;
            let issued_mono = integer(now.monotonic_ms)?;
            if wall <= issued_wall
                || mono <= issued_mono
                || wall - issued_wall > 30_000
                || mono - issued_mono > 30_000
            {
                return Err(Error::Clock);
            }
            let (total,active):(i64,i64) = tx.query_row("SELECT count(*),coalesce(sum(phase='pending'),0) FROM p1a_preparations WHERE activation=?",[runtime.activation.sequence],|r|Ok((r.get(0)?,r.get(1)?)))?;
            if total >= 256 || active >= 8 {
                return Err(Error::Ineligible);
            }
            let binding = Binding {
                grant: id(p.grant),
                decision: id(p.decision),
                input: p.digest,
                epoch,
            };
            let (k, prior, state) = super::super::mutate(
                &tx,
                Mutation {
                    request: request.request,
                    binding,
                    action: Action::Create { eligible: true },
                },
                &mut Time {
                    clock: Box::new(ProcessClock(Instant::now())),
                    wall_high: 0,
                    mono_high: 0,
                },
            )?;
            super::super::insert_audit(&tx, binding.grant, k, prior, state, None)?;
            super::super::transition(&tx, binding.grant, State::Created, State::Pending, None)?;
            let g0 = super::super::insert_audit(
                &tx,
                binding.grant,
                AuditKind::Transition,
                Some(State::Created),
                State::Pending,
                None,
            )?;
            tx.execute(
                "INSERT INTO p1a_preparations VALUES(?,?,?,?,?,?,?,?,?,?,'pending',?,NULL,NULL)",
                params![
                    binding.grant,
                    binding.decision,
                    id(p.invocation),
                    id(p.session),
                    p.digest,
                    runtime.activation.sequence,
                    issued_wall,
                    issued_mono,
                    wall,
                    mono,
                    request.request
                ],
            )?;
            ("begin", binding.grant, g0.sequence)
        }
        SCommand::Cancel { grant } => {
            let g = id(grant);
            require_pending(&tx, g, runtime.activation.sequence)?;
            super::super::transition(&tx, g, State::Pending, State::Revoked, None)?;
            let a = super::super::insert_audit(
                &tx,
                g,
                AuditKind::Transition,
                Some(State::Pending),
                State::Revoked,
                None,
            )?;
            close(&tx, g)?;
            ("cancel", g, a.sequence)
        }
        SCommand::ExpirePreparation { grant } => {
            let g = id(grant);
            let seq = expire(&tx, g, runtime.activation.sequence, now)?;
            ("expire", g, seq)
        }
        _ => return Err(Error::Scope),
    };
    runtime.reach(FaultPoint::G0Audit, &tx)?;
    let seq = append(runtime, &tx, Some(request.request), grant, g0_seq, kind, fp)?;
    runtime.reach(FaultPoint::Audit, &tx)?;
    db::integrity(&tx)?;
    runtime.verify_audits(&tx)?;
    runtime.reach(FaultPoint::BeforeCommit, &tx)?;
    runtime.check_marker()?;
    if kind == "begin" {
        check_open_deadline(&tx, grant, runtime.now()?)?;
    }
    runtime.reach(FaultPoint::CommitUnknown, &tx)?;
    tx.commit().map_err(|_| Error::UnknownCommit)?;
    runtime
        .reach(FaultPoint::AfterCommit, db)
        .map_err(|_| Error::UnknownCommit)?;
    Ok(SOutcome::Fresh(DurableCommitReceipt {
        view: CommitView {
            request: request.request,
            sequence: seq,
            grant: Some(grant),
            reservation: None,
            launch: None,
            activation: runtime.activation.sequence,
        },
        slot: None,
    }))
}
fn require_pending(db: &Connection, grant: Id, activation: i64) -> Result<()> {
    let valid:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM p1a_preparations p JOIN grants g ON g.id=p.grant_id WHERE p.grant_id=? AND p.activation=? AND p.phase='pending' AND g.state='pending')",(grant,activation),|r|r.get(0))?;
    if !valid {
        return Err(Error::Transition);
    }
    Ok(())
}
pub(super) fn check_open_deadline(db: &Connection, grant: Id, now: d::ClockSample) -> Result<()> {
    let (wall, mono): (i64, i64) = db.query_row(
        "SELECT wall,mono FROM p1a_preparations WHERE grant_id=?",
        [grant],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if integer(now.utc.unix_millis())? >= wall || integer(now.monotonic_ms)? >= mono {
        return Err(Error::Transition);
    }
    Ok(())
}
pub(super) fn expire(
    db: &rusqlite::Transaction<'_>,
    grant: Id,
    activation: i64,
    now: d::ClockSample,
) -> Result<i64> {
    if !enabled(db)? {
        return Err(Error::Version);
    }
    let (phase,owner,current,wall,mono):(String,i64,State,i64,i64)=db.query_row("SELECT p.phase,p.activation,g.state,coalesce(s.wall,p.wall),coalesce(s.mono,p.mono) FROM p1a_preparations p JOIN grants g ON g.id=p.grant_id LEFT JOIN s_grants f ON f.grant_id=p.grant_id LEFT JOIN s_prepared s ON s.id=f.prepared WHERE p.grant_id=?",[grant],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?)))?;
    if phase == "closed"
        || owner != activation
        || !matches!(current, State::Pending | State::Reserved)
        || (integer(now.utc.unix_millis())? < wall && integer(now.monotonic_ms)? < mono)
    {
        return Err(Error::Transition);
    }
    super::super::transition(db, grant, current, State::Expired, None)?;
    let audit = super::super::insert_audit(
        db,
        grant,
        AuditKind::Transition,
        Some(current),
        State::Expired,
        None,
    )?;
    close(db, grant)?;
    Ok(audit.sequence)
}

pub(super) fn attest(
    runtime: &Runtime,
    tx: &rusqlite::Transaction<'_>,
    request: Id,
    candidate: &PrecommitCandidate,
    now: d::ClockSample,
) -> Result<()> {
    if !enabled(tx)? {
        return Err(Error::Version);
    }
    let i = candidate.input();
    let grant = id(i.grant);
    require_pending(tx, grant, runtime.activation.sequence)?;
    check_open_deadline(tx, grant, now)?;
    let (decision, invocation, session): (Id, Id, Id) = tx.query_row(
        "SELECT decision,invocation,session FROM p1a_preparations WHERE grant_id=?",
        [grant],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let operation: serde_json::Value =
        serde_json::from_slice(&i.operation).map_err(|_| Error::Binding)?;
    if decision != id(i.decision.id)
        || operation["invocation_id"] != uuid(invocation).to_string()
        || operation["session_id"] != uuid(session).to_string()
        || operation["recipe"] != "file.read.v1"
        || !operation["command"].is_null()
        || operation["arguments"] != json!({"target_index":0,"max_bytes":4096})
        || i.parent.is_some()
    {
        return Err(Error::Binding);
    }
    let verified = typed(runtime.verifier.verify_reserve(candidate, now))?;
    let scope = Bytes(typed(verified.scope_digest())?);
    let p = i.preparation;
    tx.execute(
        "INSERT INTO s_policy_inputs VALUES(?,?,?)",
        (
            decision,
            Bytes(candidate.fingerprint()),
            runtime.activation.sequence,
        ),
    )?;
    tx.execute(
        "INSERT INTO s_prepared VALUES(?,?,?,?,?,?,?,?)",
        params![
            id(p.id),
            integer(p.generation)?,
            id(p.peer.connection),
            id(p.peer.broker_instance),
            id(p.peer.worker_instance),
            integer(p.deadline.utc.unix_millis())?,
            integer(p.deadline.monotonic_ms)?,
            runtime.activation.sequence
        ],
    )?;
    tx.execute(
        "INSERT INTO s_grants VALUES(?,?,?,?,?,?,?,?)",
        params![
            grant,
            decision,
            id(p.id),
            invocation,
            Bytes(candidate.fingerprint()),
            verified.semantic(),
            scope,
            runtime.activation.sequence
        ],
    )?;
    tx.execute("UPDATE p1a_preparations SET phase='attested',attest_request=?,final_binding=? WHERE grant_id=? AND phase='pending'",(request,Bytes(candidate.fingerprint()),grant))?;
    Ok(())
}
pub(super) fn require_attested(
    db: &Connection,
    candidate: &PrecommitCandidate,
    activation: i64,
) -> Result<()> {
    if !enabled(db)? {
        return Err(Error::Version);
    }
    let valid:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM p1a_preparations WHERE grant_id=? AND decision=? AND activation=? AND phase='attested' AND final_binding=?)",(id(candidate.input().grant),id(candidate.input().decision.id),activation,Bytes(candidate.fingerprint())),|r|r.get(0))?;
    if !valid {
        return Err(Error::Binding);
    }
    Ok(())
}
pub(super) fn initial_binding(db: &Connection, grant: Id) -> Result<Digest> {
    Ok(db.query_row(
        "SELECT d.input_digest FROM decisions d JOIN grants g ON g.decision=d.id WHERE g.id=?",
        [grant],
        |r| r.get(0),
    )?)
}

fn snapshot(db: &Connection, grant: Id) -> Result<serde_json::Value> {
    let row:(Id,Id,Id,Digest,i64,i64,i64,i64,i64)=db.query_row("SELECT decision,invocation,session,proposal_digest,activation,issued_wall,issued_mono,wall,mono FROM p1a_preparations WHERE grant_id=?",[grant],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?,r.get(7)?,r.get(8)?)))?;
    let proposal = PreparationProposal::fixed_fixture(
        uuid(grant),
        uuid(row.0),
        uuid(row.1),
        uuid(row.2),
        d::Deadline {
            utc: d::UtcMillis::from_unix_millis(row.7 as u64).map_err(|_| Error::Corrupt)?,
            monotonic_ms: row.8 as u64,
        },
    )
    .map_err(|_| Error::Corrupt)?;
    if proposal.digest != row.3 {
        return Err(Error::Corrupt);
    }
    Ok(
        json!({"grant":uuid(grant).to_string(),"decision":uuid(row.0).to_string(),"invocation":uuid(row.1).to_string(),"session":uuid(row.2).to_string(),"proposal_digest":row.3.0,"activation":row.4,"issued_wall":row.5,"issued_mono":row.6,"wall":row.7,"mono":row.8}),
    )
}
fn append(
    runtime: &Runtime,
    db: &Connection,
    request: Option<Id>,
    grant: Id,
    g0: i64,
    kind: &str,
    fp: Digest,
) -> Result<i64> {
    let seq: i64 = db.query_row(
        "SELECT coalesce(max(seq),0)+1 FROM p1a_preparation_events",
        [],
        |r| r.get(0),
    )?;
    let previous: Option<String> = db
        .query_row(
            "SELECT mac FROM p1a_preparation_events WHERE activation=? ORDER BY seq DESC LIMIT 1",
            [runtime.activation.sequence],
            |r| r.get(0),
        )
        .optional()?;
    let value = json!({"domain":"AgentGuard/P1A/preparation-event-v1","activation":runtime.activation.sequence,"request":request.map(|r|uuid(r).to_string()),"grant":uuid(grant).to_string(),"g0":g0,"kind":kind,"fingerprint":fp.0,"proposal":snapshot(db,grant)?});
    let payload = serde_json::to_string(&value).map_err(|_| Error::Input)?;
    let event_digest = typed(d::redacted_event_digest(payload.as_bytes()))?;
    let mac = typed(runtime.verifier.audit_mac(&d::AuditLink {
        segment_id: uuid(runtime.activation.clock_domain),
        sequence: seq as u64,
        previous_mac: previous.as_deref(),
        event_digest,
        key_id: runtime.verifier.key_id(),
        key_generation: runtime.activation.generation,
    }))?;
    let encoded = agentguard_protocol::crypto::typed_encode(&value).map_err(|_| Error::Input)?;
    tx_insert_event(
        db,
        seq,
        request,
        runtime.activation.sequence,
        grant,
        g0,
        kind,
        &payload,
        fp,
        digest(&encoded),
        previous,
        mac,
    )?;
    Ok(seq)
}
#[allow(clippy::too_many_arguments)]
fn tx_insert_event(
    db: &Connection,
    seq: i64,
    request: Option<Id>,
    activation: i64,
    grant: Id,
    g0: i64,
    kind: &str,
    payload: &str,
    fp: Digest,
    event: Digest,
    previous: Option<String>,
    mac: String,
) -> Result<()> {
    db.execute(
        "INSERT INTO p1a_preparation_events VALUES(?,?,?,?,?,?,?,?,?,?,?)",
        params![
            seq, request, activation, grant, g0, kind, payload, fp, event, previous, mac
        ],
    )?;
    Ok(())
}
pub(super) fn recover(runtime: &Runtime, db: &Connection, grant: Id, g0: i64) -> Result<()> {
    append(
        runtime,
        db,
        None,
        grant,
        g0,
        "recovery",
        digest(b"recovery-no-authority"),
    )?;
    Ok(())
}

type EventRow = (
    i64,
    Option<Id>,
    i64,
    Id,
    i64,
    String,
    String,
    Digest,
    Digest,
    Option<String>,
    String,
);
fn rows(db: &Connection) -> Result<Vec<EventRow>> {
    Ok(db.prepare("SELECT seq,request,activation,grant_id,g0_seq,kind,payload,fingerprint,event_digest,previous_mac,mac FROM p1a_preparation_events ORDER BY seq")?.query_map([],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?,r.get(7)?,r.get(8)?,r.get(9)?,r.get(10)?)))?.collect::<rusqlite::Result<_>>()?)
}
pub(super) fn verify_structure(db: &Connection) -> Result<()> {
    if !enabled(db)? {
        return Ok(());
    }
    let invalid:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM p1a_preparations p JOIN grants g ON g.id=p.grant_id JOIN decisions d ON d.id=g.decision WHERE p.decision!=d.id OR p.proposal_digest!=d.input_digest OR NOT EXISTS(SELECT 1 FROM p1a_preparation_events e WHERE e.request=p.begin_request AND e.kind='begin' AND e.grant_id=p.grant_id AND e.activation=p.activation) OR (p.phase='pending' AND (g.state!='pending' OR p.attest_request IS NOT NULL)) OR (p.phase='attested' AND g.state NOT IN ('pending','reserved','consumed')) OR (p.phase='closed' AND g.state IN ('created','pending','reserved')) OR (p.final_binding IS NOT NULL AND NOT EXISTS(SELECT 1 FROM s_grants s JOIN s_requests r ON r.id=p.attest_request WHERE s.grant_id=p.grant_id AND s.binding=p.final_binding AND s.invocation=p.invocation AND r.grant_id=p.grant_id AND r.kind='policy')))",[],|r|r.get(0))?;
    if invalid {
        return Err(Error::Corrupt);
    }
    let missing_companion: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM audit a JOIN p1a_preparations p ON p.grant_id=a.grant_id
          WHERE NOT (a.kind='transition' AND a.state='created')
          AND NOT EXISTS(SELECT 1 FROM p1a_preparation_events e WHERE e.g0_seq=a.seq AND e.grant_id=a.grant_id)
          AND NOT EXISTS(SELECT 1 FROM s_audit s WHERE s.g0_seq=a.seq AND s.grant_id=a.grant_id))",
        [],
        |r| r.get(0),
    )?;
    if missing_companion {
        return Err(Error::Corrupt);
    }
    let mut prior = HashMap::new();
    let mut last_activation = 0;
    for (index, row) in rows(db)?.into_iter().enumerate() {
        let value: serde_json::Value = serde_json::from_str(&row.6).map_err(|_| Error::Corrupt)?;
        let expected = json!({"domain":"AgentGuard/P1A/preparation-event-v1","activation":row.2,"request":row.1.map(|r|uuid(r).to_string()),"grant":uuid(row.3).to_string(),"g0":row.4,"kind":row.5,"fingerprint":row.7.0,"proposal":snapshot(db,row.3)?});
        let (state, grant): (State, Id) = db.query_row(
            "SELECT state,grant_id FROM audit WHERE seq=?",
            [row.4],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let expected_state = match row.5.as_str() {
            "begin" => State::Pending,
            "cancel" => State::Revoked,
            "expire" => State::Expired,
            "recovery" => State::Invalidated,
            _ => return Err(Error::Corrupt),
        };
        let encoded =
            agentguard_protocol::crypto::typed_encode(&value).map_err(|_| Error::Corrupt)?;
        if row.0 != index as i64 + 1
            || row.2 < last_activation
            || row.6.len() > 4096
            || value != expected
            || row.8 != digest(&encoded)
            || row.9.as_ref() != prior.get(&row.2)
            || grant != row.3
            || state != expected_state
            || row.10.len() != 64
            || !row.10.bytes().all(|v| v.is_ascii_hexdigit())
        {
            return Err(Error::Corrupt);
        }
        last_activation = row.2;
        prior.insert(row.2, row.10);
    }
    Ok(())
}
pub(super) fn verify_current(runtime: &Runtime, db: &Connection) -> Result<()> {
    if !enabled(db)? {
        return Ok(());
    }
    verify_structure(db)?;
    for row in rows(db)?
        .into_iter()
        .filter(|r| r.2 == runtime.activation.sequence)
    {
        runtime
            .verifier
            .verify_audit(
                &d::AuditLink {
                    segment_id: uuid(runtime.activation.clock_domain),
                    sequence: row.0 as u64,
                    previous_mac: row.9.as_deref(),
                    event_digest: typed(d::redacted_event_digest(row.6.as_bytes()))?,
                    key_id: runtime.verifier.key_id(),
                    key_generation: runtime.activation.generation,
                },
                &row.10,
            )
            .map_err(|_| Error::Corrupt)?;
    }
    Ok(())
}
