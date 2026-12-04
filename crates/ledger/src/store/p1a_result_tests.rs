use super::*;
use crate::s::ExecutionResult;

fn evidence() -> FixedFixtureEvidence {
    FixedFixtureEvidence {
        worker_exit_code: Some(0),
        broker_authenticated: true,
        observer_authenticated: true,
        sentinel_observed: true,
        fixture_digest_matches: true,
    }
}
fn result(n: u64) -> ExecutionResult {
    ExecutionResult::fixed_fixture(uid(n), uid(n + 6000), ReportedState::Succeeded, evidence())
        .unwrap()
}
fn setup(n: u64) -> Setup {
    let mut s = Setup::new();
    s.ledger = Some(s.ledger.take().unwrap().enable_results().unwrap());
    s.register(n, None);
    let wire = s.wire(n, None);
    s.consume(n, None, &wire).unwrap();
    s
}
fn inspect_result(s: &Setup, request: Id, n: u64) -> ResultReconcile {
    crate::Inspection::open(&s.root).unwrap().reconcile_result(
        request,
        id(uid(n)),
        id(uid(n + 6000)),
    )
}

#[test]
fn p1a_result_evidence_derives_conservative_states_without_caller_verdict() {
    assert_eq!(result(10).execution_state(), "succeeded");
    for variant in 0..6 {
        let mut e = evidence();
        match variant {
            0 => e.worker_exit_code = None,
            1 => e.worker_exit_code = Some(7),
            2 => e.broker_authenticated = false,
            3 => e.observer_authenticated = false,
            4 => e.sentinel_observed = false,
            _ => e.fixture_digest_matches = false,
        }
        let r = ExecutionResult::fixed_fixture(uid(10), uid(6010), ReportedState::Succeeded, e)
            .unwrap();
        assert_eq!(r.execution_state(), "unknown");
        assert_eq!(r.to_json()["read_syscall_independently_proven"], false);
    }
    let mut e = evidence();
    e.worker_exit_code = Some(7);
    e.observer_authenticated = false;
    assert_eq!(
        ExecutionResult::fixed_fixture(uid(10), uid(6010), ReportedState::Failed, e)
            .unwrap()
            .execution_state(),
        "failed"
    );
    assert_eq!(
        ExecutionResult::fixed_fixture(uid(10), uid(6010), ReportedState::Canceled, evidence())
            .unwrap()
            .execution_state(),
        "unknown"
    );
    assert!(
        ExecutionResult::fixed_fixture(
            Uuid::nil(),
            uid(6010),
            ReportedState::Succeeded,
            evidence()
        )
        .is_err()
    );
}

#[test]
fn p1a_result_optional_v5_exact_reconcile_and_no_execution_authority() {
    let mut plain = Setup::new();
    assert_eq!(
        db::recognized_version(&plain.ledger().connection).unwrap(),
        4
    );
    assert!(matches!(
        plain.run(SCommand::RecordResult { result: result(10) }),
        Err(Error::Version)
    ));
    let mut s = setup(10);
    assert_eq!(db::recognized_version(&s.ledger().connection).unwrap(), 5);
    let request = req();
    let SOutcome::Fresh(receipt) = s
        .run_id(request, SCommand::RecordResult { result: result(10) })
        .unwrap()
    else {
        panic!("fresh result")
    };
    let view = receipt.view();
    let peer = s.candidate(10, None).input().preparation.peer;
    assert!(s.ledger().take_s(receipt, peer).is_err());
    assert!(
        matches!(s.run_id(request,SCommand::RecordResult{result:result(10)}),Ok(SOutcome::StatusOnly(v)) if v==view)
    );
    let ResultReconcile::Committed {
        receipt,
        result,
        verification_scope,
    } = inspect_result(&s, request, 10)
    else {
        panic!("committed")
    };
    assert_eq!(receipt, view);
    assert_eq!(result.execution_state(), "succeeded");
    assert_eq!(verification_scope, "structure_only_no_runtime_key");
    let reader = crate::Inspection::open(&s.root).unwrap();
    assert_eq!(reader.grant(id(uid(10))).unwrap(), Some(State::Consumed));
    assert_eq!(
        reader.execution(id(uid(10))).unwrap(),
        Some(("unknown".into(), false))
    );
    assert_eq!(
        reader.reconcile_result(request, id(uid(11)), id(uid(6010))),
        ResultReconcile::Unavailable
    );
    assert_eq!(
        reader.reconcile_result(request, id(uid(10)), id(uid(6011))),
        ResultReconcile::Unavailable
    );
    assert_eq!(
        reader.reconcile_result(req(), id(uid(10)), id(uid(6010))),
        ResultReconcile::NotObserved
    );
}

#[test]
fn p1a_result_conflicts_and_cross_request_namespace_do_not_refund() {
    let mut s = setup(10);
    let request = req();
    let mut e = evidence();
    e.observer_authenticated = false;
    let unknown =
        ExecutionResult::fixed_fixture(uid(10), uid(6010), ReportedState::Succeeded, e).unwrap();
    s.run_id(request, SCommand::RecordResult { result: unknown })
        .unwrap();
    assert!(matches!(
        s.run_id(request, SCommand::RecordResult { result: result(10) }),
        Err(Error::Conflict)
    ));
    assert!(matches!(
        s.run(SCommand::RecordResult { result: result(10) }),
        Err(Error::Conflict)
    ));
    assert!(matches!(
        s.run_id(request, SCommand::Cancel { grant: uid(10) }),
        Err(Error::Conflict)
    ));
    let ResultReconcile::Committed { result, .. } = inspect_result(&s, request, 10) else {
        panic!("result")
    };
    assert_eq!(result.execution_state(), "unknown");
    assert_eq!(
        crate::Inspection::open(&s.root)
            .unwrap()
            .grant(id(uid(10)))
            .unwrap(),
        Some(State::Consumed)
    );
}

#[test]
fn p1a_result_rejects_unconsumed_wrong_launch_and_prior_activation() {
    let mut s = setup(10);
    s.register(11, None);
    assert!(matches!(
        s.run(SCommand::RecordResult { result: result(11) }),
        Err(Error::Binding)
    ));
    let wrong =
        ExecutionResult::fixed_fixture(uid(10), uid(6011), ReportedState::Succeeded, evidence())
            .unwrap();
    assert!(matches!(
        s.run(SCommand::RecordResult { result: wrong }),
        Err(Error::Binding)
    ));
    s.restart(2);
    assert!(matches!(
        s.run(SCommand::RecordResult { result: result(10) }),
        Err(Error::Binding)
    ));
    let reader = crate::Inspection::open(&s.root).unwrap();
    assert_eq!(reader.grant(id(uid(10))).unwrap(), Some(State::Consumed));
    assert_eq!(reader.grant(id(uid(11))).unwrap(), Some(State::Invalidated));
}

#[test]
fn p1a_result_atomic_faults_and_lost_commit_response_are_reconcilable() {
    for point in [
        FaultPoint::Facts,
        FaultPoint::Audit,
        FaultPoint::Receipt,
        FaultPoint::BeforeCommit,
        FaultPoint::CommitUnknown,
        FaultPoint::AfterCommit,
    ] {
        let mut s = setup(10);
        let request = req();
        s.inject(point);
        assert!(
            s.run_id(request, SCommand::RecordResult { result: result(10) })
                .is_err()
        );
        if point == FaultPoint::AfterCommit {
            assert!(matches!(
                inspect_result(&s, request, 10),
                ResultReconcile::Committed { .. }
            ));
            assert!(matches!(
                s.run(SCommand::Cancel { grant: uid(10) }),
                Err(Error::Fenced)
            ));
        } else {
            assert_eq!(
                inspect_result(&s, request, 10),
                ResultReconcile::NotObserved
            );
        }
        assert_eq!(
            crate::Inspection::open(&s.root)
                .unwrap()
                .grant(id(uid(10)))
                .unwrap(),
            Some(State::Consumed)
        );
    }
}

#[test]
fn p1a_result_restart_preserves_result_and_invalidates_pending_reserved() {
    let mut s = setup(10);
    let request = req();
    s.run_id(request, SCommand::RecordResult { result: result(10) })
        .unwrap();
    s.register(11, None);
    s.register(12, None);
    let _ = s.wire(12, None);
    s.restart(2);
    s.ledger = Some(s.ledger.take().unwrap().enable_results().unwrap());
    let reader = crate::Inspection::open(&s.root).unwrap();
    reader.verify().unwrap();
    assert!(
        matches!(inspect_result(&s,request,10),ResultReconcile::Committed{result:r,..} if r.execution_state()=="succeeded")
    );
    assert_eq!(reader.grant(id(uid(10))).unwrap(), Some(State::Consumed));
    assert_eq!(reader.grant(id(uid(11))).unwrap(), Some(State::Invalidated));
    assert_eq!(reader.grant(id(uid(12))).unwrap(), Some(State::Invalidated));
    assert!(matches!(
        s.run_id(request, SCommand::RecordResult { result: result(10) }),
        Err(Error::Conflict)
    ));
}

#[test]
fn p1a_result_immutable_schema_and_current_mac_fence_tampering() {
    let mut s = setup(10);
    let request = req();
    s.run_id(request, SCommand::RecordResult { result: result(10) })
        .unwrap();
    let db = &s.ledger().connection;
    assert!(
        db.execute("UPDATE p1a_results SET mac=?", ["a".repeat(64)])
            .is_err()
    );
    assert!(db.execute("DELETE FROM p1a_results", []).is_err());
    let trigger: String = db
        .query_row(
            "SELECT sql FROM sqlite_schema WHERE name='p1a_results_no_update'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    db.execute_batch("DROP TRIGGER p1a_results_no_update")
        .unwrap();
    db.execute("UPDATE p1a_results SET mac=?", ["a".repeat(64)])
        .unwrap();
    db.execute_batch(&trigger).unwrap();
    // Read-only inspection has no runtime keys and explicitly says so.
    assert!(matches!(
        inspect_result(&s, request, 10),
        ResultReconcile::Committed {
            verification_scope: "structure_only_no_runtime_key",
            ..
        }
    ));
    assert!(matches!(
        s.run(SCommand::Cancel { grant: uid(10) }),
        Err(Error::Corrupt)
    ));
    assert!(matches!(
        s.run(SCommand::Cancel { grant: uid(10) }),
        Err(Error::Fenced)
    ));
}

#[test]
fn p1a_result_cancel_ack_is_unknown_and_job_empty_is_separate_stop_evidence() {
    assert!(result(10).with_cancel(false, true, false).is_err());
    assert!(result(10).with_cancel(false, false, true).is_err());
    let ack = result(10).with_cancel(true, true, false).unwrap();
    let stopped = result(10).with_cancel(true, false, true).unwrap();
    assert_eq!(ack.execution_state(), "unknown");
    assert_eq!(stopped.execution_state(), "cancelled");
    assert_eq!(ack.to_json()["cancellation"]["job_empty_verified"], false);
    let ack_json=ack.to_json();
    assert!(ack_json["cancellation"]["scope"].as_str().unwrap().contains("termination is unverified"));
    assert!(!ack_json["cancellation"]["scope"].as_str().unwrap().contains("Core observed"));
    assert!(stopped.to_json()["cancellation"]["scope"].as_str().unwrap().contains("Core observed ActiveProcesses == 0"));
    let mut s = setup(10);
    assert!(matches!(
        s.run(SCommand::RecordResult { result: ack }),
        Err(Error::Binding)
    ));
    s.run(SCommand::Cancel { grant: uid(10) }).unwrap();
    let request = req();
    s.run_id(request, SCommand::RecordResult { result: ack })
        .unwrap();
    assert!(
        matches!(inspect_result(&s,request,10),ResultReconcile::Committed{result:r,..} if r.execution_state()=="unknown")
    );
    let mut s = setup(11);
    s.run(SCommand::Cancel { grant: uid(11) }).unwrap();
    let stopped = result(11).with_cancel(true, false, true).unwrap();
    let request = req();
    s.run_id(request, SCommand::RecordResult { result: stopped })
        .unwrap();
    let ResultReconcile::Committed { result: r, .. } = inspect_result(&s, request, 11) else {
        panic!("cancel result")
    };
    assert_eq!(r.execution_state(), "cancelled");
    assert_eq!(r.to_json()["cancellation"]["ack_received"], false);
    assert_eq!(
        crate::Inspection::open(&s.root)
            .unwrap()
            .grant(id(uid(11)))
            .unwrap(),
        Some(State::Consumed)
    );
}

#[test]
fn p1a_result_closes_an_unclaimed_launch_response_even_if_result_commit_fails() {
    for fail in [false,true] {
        let mut s=Setup::new();s.ledger=Some(s.ledger.take().unwrap().enable_results().unwrap());
        s.register(10,None);let wire=s.wire(10,None);
        let SOutcome::Fresh(launch)=s.consume(10,None,&wire).unwrap() else {panic!("launch")};
        let peer=s.candidate(10,None).input().preparation.peer;
        if fail {s.inject(FaultPoint::BeforeCommit);}
        let recorded=s.run(SCommand::RecordResult{result:result(10)});
        assert_eq!(recorded.is_err(),fail);
        assert!(s.ledger().take_s(launch,peer).is_err());
        assert_eq!(crate::Inspection::open(&s.root).unwrap().grant(id(uid(10))).unwrap(),Some(State::Consumed));
    }
}
