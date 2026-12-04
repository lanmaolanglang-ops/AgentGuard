use super::*;
use agentguard_protocol::schema::Schemas;
use agentguard_typed_authorization::{
    AuditLink, SyntheticKeys, redacted_event_digest, s_preflight::WriterVerifier,
};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::{fs, path::PathBuf};
use uuid::Uuid;

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!("agentguard-audit-{}", Uuid::new_v4()));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn open(&self) -> AuditLog {
        AuditLog::open(&self.0, key("audit-test"), RetentionPolicy::default(), 1000).unwrap()
    }
    fn db(&self) -> Connection {
        Connection::open(self.0.join("audit.sqlite3")).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn key(id: &str) -> AuditKey {
    AuditKey::new(id, [6; 32], [1; 32]).unwrap()
}
fn event(seq: u64) -> Value {
    let fixtures: Value =
        serde_json::from_str(include_str!("../../../fixtures/p0.1.json")).unwrap();
    let mut e = fixtures
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["id"] == "EV01")
        .unwrap()["value"]
        .clone();
    e["event_id"] = json!(Uuid::new_v4().to_string());
    e["source"]["sequence"] = json!(seq);
    e["source"]["source_event_id"] = json!(format!("source-{seq}"));
    e
}

#[test]
fn audit_v2_matches_accepted_typed_contract_and_map_order() {
    let f = Fixture::new();
    let mut log = f.open();
    let r = log.append(&event(1), 1000).unwrap();
    let replay = log.replay().unwrap();
    let e = &replay.entries[0].event;
    let keys = SyntheticKeys::new(
        "audit-test".into(),
        1,
        [[1; 32], [2; 32], [3; 32], [4; 32], [5; 32], [6; 32]],
    )
    .unwrap();
    let verifier = WriterVerifier::new(keys).unwrap();
    let link = AuditLink {
        segment_id: Uuid::parse_str(&r.segment_id).unwrap(),
        sequence: r.sequence,
        previous_mac: None,
        event_digest: redacted_event_digest(&serde_json::to_vec(e).unwrap()).unwrap(),
        key_id: "audit-test",
        key_generation: 1,
    };
    assert_eq!(verifier.audit_mac(&link).unwrap(), r.chain_mac);
    verifier.verify_audit(&link, &r.chain_mac).unwrap();
    assert_eq!(log.verify(&[]).unwrap().current_activation_records, 1);
}

#[test]
fn at34_no_canary_in_db_wal_errors_replay_or_explanation_and_secret_changes_conflict() {
    const SECRET: &str = "CANARY_FAKE_SECRET_6381_DO_NOT_RETAIN";
    let f = Fixture::new();
    let mut log = f.open();
    let mut e = event(1);
    e["command"] = json!(format!("echo {SECRET}"));
    e["arguments"] = json!({"token":SECRET,"stderr":SECRET,"url":format!("https://example.invalid/?token={SECRET}"),"nested":[SECRET]});
    e["working_directory"] = json!(format!("D:\\{SECRET}"));
    e["agent_version"] = json!(SECRET);
    e["provider_id"] = json!(SECRET);
    e["tool_name"] = json!(SECRET);
    e["source"]["source_event_id"] = json!(SECRET);
    e["target_paths"][0]["path"] = json!(SECRET);
    e["evidence"][0]["description"] = json!(SECRET);
    e["missing_fields"] = json!([SECRET]);
    e["extensions"] = json!({"diagnostic.stderr":SECRET});
    log.append(&e, 1000).unwrap();
    let serialized = serde_json::to_string(&log.replay().unwrap()).unwrap();
    assert!(!serialized.contains(SECRET));
    let mut changed = e.clone();
    changed["command"] = json!("changed secret");
    assert_eq!(log.append(&changed, 1001).unwrap_err(), Error::Conflict);
    let explanation = serde_json::to_string(&explain_event(&e).unwrap()).unwrap();
    assert!(!explanation.contains(SECRET));
    let mut invalid = e;
    invalid["event_type"] = json!(SECRET);
    let err = log.append(&invalid, 1002).unwrap_err();
    assert!(!err.to_string().contains(SECRET));
    for entry in fs::read_dir(&f.0).unwrap() {
        let path = entry.unwrap().path();
        if path.file_name().unwrap() == "writer.lock" {
            continue;
        }
        let data = fs::read(path).unwrap();
        assert!(!data.windows(SECRET.len()).any(|w| w == SECRET.as_bytes()));
        let utf16: Vec<u8> = SECRET.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert!(!data.windows(utf16.len()).any(|w| w == utf16));
    }
}

#[test]
fn at21_dedup_conflict_late_events_and_source_gap_are_distinct() {
    let f = Fixture::new();
    let mut log = f.open();
    let first = event(1);
    let r = log.append(&first, 1000).unwrap();
    let duplicate = log.append(&first, 1001).unwrap();
    assert!(duplicate.duplicate);
    assert_eq!(r.ingest_seq, duplicate.ingest_seq);
    log.append(&event(3), 1002).unwrap();
    assert_eq!(log.replay().unwrap().source_gaps[0].first_missing, 2);
    log.append(&event(2), 1003).unwrap();
    let replay = log.replay().unwrap();
    assert!(replay.source_gaps.is_empty());
    assert_eq!(
        replay
            .entries
            .iter()
            .map(|x| x.event["source"]["sequence"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        vec![1, 3, 2]
    );
    let conflict = event(1);
    assert_eq!(log.append(&conflict, 1004).unwrap_err(), Error::Conflict);
    let mut duplicate_source_id = event(4);
    duplicate_source_id["source"]["source_event_id"] = first["source"]["source_event_id"].clone();
    assert_eq!(
        log.append(&duplicate_source_id, 1004).unwrap_err(),
        Error::Conflict
    );
    let mut independent = event(1);
    independent["source"]["instance_id"] = json!(Uuid::new_v4().to_string());
    log.append(&independent, 1005).unwrap();
}

#[test]
fn at24_at40_replay_never_upgrades_claimed_success_or_disconnect() {
    let f = Fixture::new();
    let mut log = f.open();
    let mut e = event(1);
    e["event_type"] = json!("execution.result");
    e["execution_state"] = json!("succeeded");
    e["decision_id"] = json!(Uuid::new_v4().to_string());
    e["source"]["invocation_id"] = json!(Uuid::new_v4().to_string());
    log.append(&e, 1000).unwrap();
    let mut lost = event(2);
    lost["event_type"] = json!("connection.lost");
    lost["execution_state"] = json!("unknown");
    log.append(&lost, 1001).unwrap();
    let replay = log.replay().unwrap();
    assert!(replay.read_only);
    assert!(!replay.authorization_available);
    assert!(
        replay.entries[0]
            .explanation
            .unknown
            .iter()
            .any(|s| s.contains("未提供独立"))
    );
    assert!(
        replay.entries[1]
            .explanation
            .unknown
            .iter()
            .any(|s| s.contains("不能证明后台操作已停止"))
    );
    assert_eq!(replay.entries[0].event["decision_id"], e["decision_id"]);
    assert_eq!(
        replay.entries[0].event["source"]["invocation_id"],
        e["source"]["invocation_id"]
    );
    let before: i64 = f
        .db()
        .query_row("SELECT count(*) FROM records", [], |r| r.get(0))
        .unwrap();
    log.replay().unwrap();
    let after: i64 = f
        .db()
        .query_row("SELECT count(*) FROM records", [], |r| r.get(0))
        .unwrap();
    assert_eq!(before, after);
}

#[test]
fn at27_mutation_chain_recalculation_truncation_and_bad_anchor_fail() {
    for mode in 0..4 {
        let f = Fixture::new();
        let mut log = f.open();
        log.append(&event(1), 1000).unwrap();
        log.append(&event(2), 1001).unwrap();
        let mut anchor = log.checkpoint().unwrap();
        match mode {
            0 => {
                f.db().execute("UPDATE records SET event_json=replace(event_json,'unknown','high') WHERE ingest=1",[]).unwrap();
            }
            1 => {
                f.db()
                    .execute("UPDATE records SET mac=? WHERE ingest=2", ["a".repeat(64)])
                    .unwrap();
            }
            2 => {
                f.db()
                    .execute("DELETE FROM records WHERE ingest=2", [])
                    .unwrap();
            }
            _ => {
                anchor.chain_mac = Some("b".repeat(64));
            }
        }
        assert!(log.verify(&[anchor]).is_err());
        assert!(!log.authorization_available());
        assert_eq!(log.append(&event(3), 1002).unwrap_err(), Error::Fenced);
    }
}

#[test]
fn restart_rotates_activation_and_reports_historical_key_boundary() {
    let f = Fixture::new();
    let mut log = f.open();
    log.append(&event(1), 1000).unwrap();
    let anchor = log.checkpoint().unwrap();
    drop(log);
    assert!(matches!(
        AuditLog::open(&f.0, key("audit-test"), RetentionPolicy::default(), 2000),
        Err(Error::Key)
    ));
    let mut reopened =
        AuditLog::open(&f.0, key("audit-next"), RetentionPolicy::default(), 2000).unwrap();
    let report = reopened.verify(&[anchor]).unwrap();
    assert_eq!(report.historical_structure_records, 1);
    assert_eq!(report.current_activation_records, 0);
    assert!(!report.tail_protected_by_independent_anchor);
    reopened.append(&event(2), 2001).unwrap();
    assert_eq!(
        reopened.replay().unwrap().entries[0].verification,
        "historical_structure_only"
    );
}

#[test]
fn retention_only_removes_expired_sealed_observations_and_preserves_checkpoints() {
    let f = Fixture::new();
    let policy = RetentionPolicy {
        observation_max_age_ms: 100,
        max_bytes: 65536,
        segment_event_limit: 128,
    };
    let mut log = AuditLog::open(&f.0, key("retention"), policy, 1000).unwrap();
    let mut observed = event(1);
    observed["event_type"] = json!("file.observed");
    log.append(&observed, 1000).unwrap();
    let anchor = log.checkpoint().unwrap();
    let mut critical = event(2);
    critical["event_type"] = json!("policy.decided");
    critical["policy_decision"] = json!("deny");
    log.append(&critical, 1001).unwrap();
    log.checkpoint().unwrap();
    assert_eq!(log.prune(1050).unwrap().deleted_observation_records, 0);
    assert_eq!(log.prune(1200).unwrap().deleted_observation_records, 1);
    let replay = log.replay().unwrap();
    assert_eq!(replay.entries.len(), 1);
    assert_eq!(replay.pruned_segments, 1);
    log.verify(&[anchor]).unwrap();
    assert_eq!(replay.entries[0].event["event_type"], "policy.decided");
}

#[test]
fn capacity_and_real_commit_failure_fence_without_success_receipt() {
    let f = Fixture::new();
    let mut log = AuditLog::open(
        &f.0,
        key("capacity"),
        RetentionPolicy {
            max_bytes: 4096,
            ..RetentionPolicy::default()
        },
        1000,
    )
    .unwrap();
    let mut count = 0;
    loop {
        count += 1;
        match log.append(&event(count), 1000) {
            Ok(_) => assert!(count < 10),
            Err(e) => {
                assert_eq!(e, Error::Capacity);
                break;
            }
        }
    }
    assert!(!log.authorization_available());
    let other = Fixture::new();
    let mut failing = other.open();
    let blocker = other.db();
    blocker.execute_batch("BEGIN IMMEDIATE").unwrap();
    let err = failing.append(&event(1), 1000).unwrap_err();
    assert_eq!(err, Error::Storage);
    assert!(!err.to_string().contains("CANARY"));
    assert!(!failing.authorization_available());
    blocker.execute_batch("ROLLBACK").unwrap();
    let rows: i64 = other
        .db()
        .query_row("SELECT count(*) FROM records", [], |r| r.get(0))
        .unwrap();
    assert_eq!(rows, 0);
}

#[test]
fn writer_lock_and_readonly_projection_are_enforced() {
    let f = Fixture::new();
    let mut log = f.open();
    assert!(matches!(
        AuditLog::open(&f.0, key("second"), RetentionPolicy::default(), 1000),
        Err(Error::Busy)
    ));
    log.append(&event(1), 1000).unwrap();
    let projected = redact_event(&event(2)).unwrap();
    Schemas::new()
        .unwrap()
        .validate("event-v2", &projected)
        .unwrap();
    assert!(AuditKey::new("bad", [1; 32], [1; 32]).is_err());
    let mut upgraded = event(2);
    upgraded["capabilities"]["level"] = json!("L1");
    assert_eq!(
        log.append(&upgraded, 1001).unwrap_err(),
        Error::InvalidEvent
    );
}

#[test]
fn bounded_replay_uses_cursor_and_preserves_original_ingest_order() {
    let f = Fixture::new();
    let mut log = f.open();
    for i in 1..=5 {
        log.append(&event(i), 1000).unwrap();
    }
    let first = log.replay_page(0, 2).unwrap();
    assert_eq!(first.entries.len(), 2);
    assert_eq!(first.next_after_ingest, Some(2));
    let next = log
        .replay_page(first.next_after_ingest.unwrap(), 2)
        .unwrap();
    assert_eq!(next.entries[0].receipt.ingest_seq, 3);
    let last = log.replay_page(next.next_after_ingest.unwrap(), 2).unwrap();
    assert_eq!(last.entries.len(), 1);
    assert_eq!(last.next_after_ingest, None);
    assert!(log.replay_page(0, 0).is_err());
}

#[test]
fn external_anchor_detects_historical_segment_removal_but_never_claims_same_sid_security() {
    let f = Fixture::new();
    let mut log = f.open();
    log.append(&event(1), 1000).unwrap();
    let anchor = log.checkpoint().unwrap();
    drop(log);
    let db = f.db();
    db.execute("DELETE FROM records WHERE segment=?", [&anchor.segment_id])
        .unwrap();
    db.execute("DELETE FROM segments WHERE id=?", [&anchor.segment_id])
        .unwrap();
    drop(db);
    let reopened = AuditLog::open(&f.0, key("next"), RetentionPolicy::default(), 2000).unwrap();
    assert!(reopened.verify(&[]).is_ok());
    assert_eq!(reopened.verify(&[anchor]).unwrap_err(), Error::Integrity);
}

#[test]
fn grant_request_execution_linkage_is_preserved_without_freeform_reason() {
    let fixtures: Value =
        serde_json::from_str(include_str!("../../../fixtures/p0.1.json")).unwrap();
    let mut e = fixtures
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["schema"] == "event-v2" && f["valid"] == true)
        .map(|f| f["value"].clone())
        .find(|e| !e["grant"].is_null())
        .unwrap();
    e["grant"]["reason"] = json!("FAKE_SECRET_GRANT_REASON");
    e["capabilities"] = event(0)["capabilities"].clone();
    e["event_type"] = json!("grant.reserved");
    e["policy_decision"] = Value::Null;
    let f = Fixture::new();
    let mut log = f.open();
    log.append(&e, 1000).unwrap();
    let replay = log.replay().unwrap();
    let safe = &replay.entries[0].event;
    assert_eq!(safe["grant"]["grant_id"], e["grant"]["grant_id"]);
    assert_eq!(safe["correlation_id"], e["correlation_id"]);
    assert_eq!(safe["grant"]["state"], e["grant"]["state"]);
    assert!(!safe.to_string().contains("FAKE_SECRET_GRANT_REASON"));
}

#[test]
fn network_observation_survives_redaction_with_no_host_or_redirect_secrets() {
    let fixtures: Value =
        serde_json::from_str(include_str!("../../../fixtures/p0.1.json")).unwrap();
    let mut e = fixtures
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["schema"] == "event-v2" && f["valid"] == true)
        .map(|f| f["value"].clone())
        .find(|e| e["event_type"] == "network.observed")
        .unwrap();
    e["capabilities"] = event(0)["capabilities"].clone();
    e["network_requests"][0]["host"] = json!("canary-fake-secret.invalid");
    e["network_requests"][0]["resolver_id"] = json!("CANARY_FAKE_RESOLVER");
    e["network_requests"][0]["proxy"]["proxy_id"] = json!("CANARY_FAKE_PROXY");
    let f = Fixture::new();
    let mut log = f.open();
    log.append(&e, 1000).unwrap();
    let replay = log.replay().unwrap();
    let safe = &replay.entries[0].event;
    assert_eq!(safe["network_requests"].as_array().unwrap().len(), 1);
    assert_eq!(
        safe["network_requests"][0]["request_method"],
        e["network_requests"][0]["request_method"]
    );
    assert!(safe["network_requests"][0]["host"].is_null());
    assert!(!safe.to_string().to_lowercase().contains("canary_fake"));
    assert!(!safe.to_string().contains("canary-fake-secret"));
}

#[test]
fn unknown_schema_and_historical_unsafe_projection_are_rejected() {
    let f = Fixture::new();
    let log = f.open();
    drop(log);
    f.db()
        .execute_batch("ALTER TABLE records ADD COLUMN unexpected TEXT")
        .unwrap();
    assert!(matches!(
        AuditLog::open(&f.0, key("new"), RetentionPolicy::default(), 2000),
        Err(Error::Integrity)
    ));
    let f = Fixture::new();
    let mut log = f.open();
    log.append(&event(1), 1000).unwrap();
    drop(log);
    let db = f.db();
    let text: String = db
        .query_row("SELECT event_json FROM records WHERE ingest=1", [], |r| {
            r.get(0)
        })
        .unwrap();
    let mut e: Value = serde_json::from_str(&text).unwrap();
    e["command"] = json!("CANARY_FAKE_SECRET_REINSERTED");
    let text = serde_json::to_string(&e).unwrap();
    use sha2::{Digest, Sha256};
    let digest = agentguard_protocol::crypto::hex(&Sha256::digest(
        agentguard_protocol::crypto::typed_encode(&e).unwrap(),
    ));
    db.execute(
        "UPDATE records SET event_json=?,digest=?,accounted_bytes=? WHERE ingest=1",
        rusqlite::params![text, digest, (text.len() + 512) as i64],
    )
    .unwrap();
    drop(db);
    assert!(matches!(
        AuditLog::open(&f.0, key("new"), RetentionPolicy::default(), 2000),
        Err(Error::Integrity)
    ));
}
