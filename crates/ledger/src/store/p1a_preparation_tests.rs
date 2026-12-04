use super::*;
use crate::s::ExecutionResult;

fn setup() -> Setup {
    let mut s = Setup::new();
    s.ledger = Some(s.ledger.take().unwrap().enable_preparations().unwrap());
    s
}
fn proposal(s: &Setup, n: u64) -> PreparationProposal {
    let candidate = s.candidate(n, None);
    let op: Value = serde_json::from_slice(&candidate.input().operation).unwrap();
    PreparationProposal::fixed_fixture(
        uid(n),
        uid(n + 4000),
        uid(n + 3000),
        Uuid::parse_str(op["session_id"].as_str().unwrap()).unwrap(),
        Deadline {
            utc: utc(NOW + 30_000),
            monotonic_ms: 31_000,
        },
    )
    .unwrap()
}
fn begin(s: &mut Setup, n: u64) -> Id {
    let request = req();
    let p = proposal(s, n);
    match s.run_id(request, SCommand::BeginPreparation { proposal: p }) {
        Ok(SOutcome::Fresh(_)) => {}
        Ok(_) => panic!("fresh expected"),
        Err(e) => panic!("begin {n}: {e:?}"),
    }
    request
}
fn attest(s: &mut Setup, n: u64) {
    let candidate = s.candidate(n, None);
    s.run(SCommand::AttestPreparation { candidate }).unwrap();
}
fn approve(s: &mut Setup, n: u64) {
    let candidate = s.candidate(n, None);
    let approval = UiApproval::confirm(
        Role::Ui,
        uid(700),
        Uuid::new_v4(),
        Uuid::new_v4(),
        &candidate,
        candidate.input().preparation.deadline,
    )
    .unwrap();
    s.run(SCommand::RegisterPrepared {
        candidate,
        approval,
    })
    .unwrap();
}
#[test]
fn preparation_is_durable_pending_before_attest_and_never_returns_authority() {
    let mut s = setup();
    let request = begin(&mut s, 10);
    let db = &s.ledger().connection;
    assert_eq!(
        db.query_row::<State, _, _>("SELECT state FROM grants WHERE id=?", [id(uid(10))], |r| r
            .get(0))
            .unwrap(),
        State::Pending
    );
    for table in ["s_grants", "s_reservations", "nonces", "s_launch_once"] {
        assert_eq!(
            db.query_row::<i64, _, _>(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
                .unwrap(),
            0
        );
    }
    assert!(matches!(
        crate::Inspection::open(&s.root)
            .unwrap()
            .reconcile_s(request, id(uid(10))),
        ReconcileView::Committed {
            current_state: Some(State::Pending),
            ..
        }
    ));
    let p = proposal(&s, 10);
    assert!(matches!(
        s.run_id(request, SCommand::BeginPreparation { proposal: p }),
        Ok(SOutcome::StatusOnly(_))
    ));
    attest(&mut s, 10);
    approve(&mut s, 10);
    let wire = s.wire(10, None);
    s.consume(10, None, &wire).unwrap();
    db::integrity(&s.ledger().connection).unwrap();
    let pair: (Digest, Digest) = s
        .ledger()
        .connection
        .query_row(
            "SELECT d.input_digest,s.binding FROM decisions d JOIN s_grants s ON s.decision=d.id",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_ne!(pair.0, pair.1);
}

#[test]
fn preparation_cancel_and_expiry_close_the_authoritative_grant_before_attest() {
    for expiry in [false, true] {
        let mut s = setup();
        begin(&mut s, 10);
        if expiry {
            assert!(matches!(
                s.run(SCommand::ExpirePreparation { grant: uid(10) }),
                Err(Error::Transition)
            ));
            s.clock.set(Some(ClockSample {
                utc: utc(NOW + 30_000),
                monotonic_ms: 31_000,
                ..sample()
            }));
        }
        s.run(if expiry {
            SCommand::ExpirePreparation { grant: uid(10) }
        } else {
            SCommand::Cancel { grant: uid(10) }
        })
        .unwrap();
        let db = &s.ledger().connection;
        let row: (State, String) = db
            .query_row(
                "SELECT g.state,p.phase FROM grants g JOIN p1a_preparations p ON p.grant_id=g.id",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(
            row,
            (
                if expiry {
                    State::Expired
                } else {
                    State::Revoked
                },
                "closed".into()
            )
        );
        let c = s.candidate(10, None);
        assert!(s.run(SCommand::AttestPreparation { candidate: c }).is_err());
        db::integrity(&s.ledger().connection).unwrap();
    }
}

#[test]
fn preparation_absence_binding_and_legacy_bypasses_are_rejected() {
    let mut s = setup();
    let c = s.candidate(10, None);
    assert!(s.run(SCommand::AttestPreparation { candidate: c }).is_err());
    begin(&mut s, 10);
    let p = proposal(&s, 10);
    let epoch = s.epoch;
    assert!(matches!(
        s.ledger().apply(Mutation {
            request: req(),
            binding: Binding {
                grant: id(uid(10)),
                decision: id(uid(4010)),
                input: Bytes(p.digest()),
                epoch
            },
            action: Action::Reserve {
                nonce: digest(b"no"),
                ttl_ms: 1000
            }
        }),
        Err(Error::Scope)
    ));
    for field in ["session_id", "invocation_id"] {
        let mut input = s.candidate(10, None).into_input();
        let mut op: Value = serde_json::from_slice(&input.operation).unwrap();
        op[field] = json!(Uuid::new_v4().to_string());
        input.operation = serde_json::to_vec(&op).unwrap();
        let candidate = preflight_s_reserve(input).unwrap();
        assert!(matches!(
            s.run(SCommand::AttestPreparation { candidate }),
            Err(Error::Binding)
        ));
    }
    assert!(s.reserve(10, None).is_err());
    attest(&mut s, 10);
    let candidate = s.candidate(10, None);
    let approval = UiApproval::confirm(
        Role::Ui,
        uid(700),
        Uuid::new_v4(),
        Uuid::new_v4(),
        &candidate,
        candidate.input().preparation.deadline,
    )
    .unwrap();
    assert!(matches!(
        s.run(SCommand::Register {
            candidate,
            approval
        }),
        Err(Error::Scope)
    ));
    approve(&mut s, 10);
    let c = s.candidate(10, None);
    assert!(s.run(SCommand::AttestPreparation { candidate: c }).is_err());
    db::integrity(&s.ledger().connection).unwrap();
}

#[test]
fn preparation_bounds_and_final_commit_deadline_are_enforced() {
    let mut s = setup();
    let invalid = PreparationProposal::fixed_fixture(
        uid(1),
        uid(4001),
        uid(3001),
        uid(9001),
        Deadline {
            utc: utc(NOW + 30_001),
            monotonic_ms: 31_001,
        },
    )
    .unwrap();
    assert!(matches!(
        s.run(SCommand::BeginPreparation { proposal: invalid }),
        Err(Error::Clock)
    ));
    let mut s = setup();
    for n in 10..18 {
        begin(&mut s, n);
    }
    let p = proposal(&s, 18);
    assert!(matches!(
        s.run(SCommand::BeginPreparation { proposal: p }),
        Err(Error::Ineligible)
    ));
    s.run(SCommand::Cancel { grant: uid(10) }).unwrap();
    begin(&mut s, 18);
    let clock = s.clock.clone();
    s.ledger().s.as_mut().unwrap().hook = Some(Box::new(move |point, _| {
        if point == FaultPoint::BeforeCommit {
            clock.set(Some(ClockSample {
                utc: utc(NOW + 30_000),
                monotonic_ms: 31_000,
                ..sample()
            }));
        }
        Ok(())
    }));
    let c = s.candidate(11, None);
    assert!(matches!(
        s.run(SCommand::AttestPreparation { candidate: c }),
        Err(Error::Transition)
    ));
    let phase: String = s
        .ledger()
        .connection
        .query_row(
            "SELECT phase FROM p1a_preparations WHERE grant_id=?",
            [id(uid(11))],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(phase, "pending");
    assert_eq!(
        s.ledger()
            .connection
            .query_row::<i64, _, _>("SELECT count(*) FROM s_grants", [], |r| r.get(0))
            .unwrap(),
        0
    );
}

#[test]
fn preparation_atomic_faults_and_lost_receipt_only_reconcile_state() {
    for point in [
        FaultPoint::G0Audit,
        FaultPoint::Audit,
        FaultPoint::BeforeCommit,
        FaultPoint::CommitUnknown,
        FaultPoint::AfterCommit,
    ] {
        let mut s = setup();
        let request = req();
        let p = proposal(&s, 10);
        s.ledger().s.as_mut().unwrap().hook = Some(Box::new(move |current, _| {
            if current == point {
                Err(Error::Storage)
            } else {
                Ok(())
            }
        }));
        assert!(
            s.run_id(request, SCommand::BeginPreparation { proposal: p })
                .is_err()
        );
        let reader = crate::Inspection::open(&s.root).unwrap();
        reader.verify().unwrap();
        if point == FaultPoint::AfterCommit {
            assert!(matches!(
                reader.reconcile_s(request, id(uid(10))),
                ReconcileView::Committed {
                    current_state: Some(State::Pending),
                    ..
                }
            ));
        } else {
            assert_eq!(
                reader.reconcile_s(request, id(uid(10))),
                ReconcileView::NotObserved
            );
            assert_eq!(reader.grant(id(uid(10))).unwrap(), None);
        }
    }
}

#[test]
fn preparation_recovery_invalidates_early_and_attested_pending_but_preserves_consumed() {
    let mut s = setup();
    let request = begin(&mut s, 10);
    begin(&mut s, 11);
    attest(&mut s, 11);
    begin(&mut s, 12);
    attest(&mut s, 12);
    approve(&mut s, 12);
    let wire = s.wire(12, None);
    s.consume(12, None, &wire).unwrap();
    let result = ExecutionResult::fixed_fixture(
        uid(12),
        uid(6012),
        ReportedState::Unknown,
        FixedFixtureEvidence {
            worker_exit_code: None,
            broker_authenticated: false,
            observer_authenticated: false,
            sentinel_observed: false,
            fixture_digest_matches: false,
        },
    )
    .unwrap();
    let result_request = req();
    s.run_id(result_request, SCommand::RecordResult { result })
        .unwrap();
    s.restart(2);
    s.ledger = Some(s.ledger.take().unwrap().enable_preparations().unwrap());
    let reader = crate::Inspection::open(&s.root).unwrap();
    reader.verify().unwrap();
    assert_eq!(reader.grant(id(uid(10))).unwrap(), Some(State::Invalidated));
    assert_eq!(reader.grant(id(uid(11))).unwrap(), Some(State::Invalidated));
    assert_eq!(reader.grant(id(uid(12))).unwrap(), Some(State::Consumed));
    assert!(matches!(
        reader.reconcile_s(request, id(uid(10))),
        ReconcileView::Committed {
            current_state: Some(State::Invalidated),
            ..
        }
    ));
    assert!(matches!(
        reader.reconcile_result(result_request, id(uid(12)), id(uid(6012))),
        ResultReconcile::Committed { .. }
    ));
    assert_eq!(
        s.ledger()
            .connection
            .query_row::<i64, _, _>(
                "SELECT count(*) FROM p1a_preparations WHERE phase='closed'",
                [],
                |r| r.get(0)
            )
            .unwrap(),
        2
    );
}

#[test]
fn preparation_attested_uses_final_deadline_for_expiry() {
    let mut s = setup();
    begin(&mut s, 10);
    attest(&mut s, 10);
    s.clock.set(Some(ClockSample {
        utc: utc(NOW + 30_000),
        monotonic_ms: 31_000,
        ..sample()
    }));
    assert!(matches!(
        s.run(SCommand::ExpirePreparation { grant: uid(10) }),
        Err(Error::Transition)
    ));
    s.clock.set(Some(ClockSample {
        utc: utc(NOW + 1_200_000),
        monotonic_ms: 1_201_000,
        ..sample()
    }));
    s.run(SCommand::ExpirePreparation { grant: uid(10) })
        .unwrap();
    assert_eq!(
        crate::Inspection::open(&s.root)
            .unwrap()
            .grant(id(uid(10)))
            .unwrap(),
        Some(State::Expired)
    );
}

#[test]
fn preparation_transition_requires_its_atomic_journal_companion() {
    let mut s = setup();
    begin(&mut s, 10);
    let tx = s.ledger().connection.transaction().unwrap();
    super::super::super::transition(&tx, id(uid(10)), State::Pending, State::Revoked, None)
        .unwrap();
    super::super::super::insert_audit(
        &tx,
        id(uid(10)),
        crate::AuditKind::Transition,
        Some(State::Pending),
        State::Revoked,
        None,
    )
    .unwrap();
    tx.execute(
        "UPDATE p1a_preparations SET phase='closed' WHERE grant_id=?",
        [id(uid(10))],
    )
    .unwrap();
    assert!(matches!(db::integrity(&tx), Err(Error::Corrupt)));
    tx.rollback().unwrap();
    db::integrity(&s.ledger().connection).unwrap();
}
