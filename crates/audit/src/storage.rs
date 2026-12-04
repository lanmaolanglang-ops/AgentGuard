use crate::projection::{explain_safe, redact_with};
use crate::*;
use agentguard_protocol::{
    crypto::{self, Domain},
    schema::Schemas,
};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use sha2::{Digest, Sha256};
use std::{
    cell::Cell,
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
    time::Duration,
};
use uuid::Uuid;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta(id INTEGER PRIMARY KEY CHECK(id=1),next_ingest INTEGER NOT NULL);
INSERT OR IGNORE INTO meta VALUES(1,1);
CREATE TABLE IF NOT EXISTS segments(
 id TEXT PRIMARY KEY,key_id TEXT NOT NULL,opened_ms INTEGER NOT NULL,sealed INTEGER NOT NULL,
 critical INTEGER NOT NULL,record_count INTEGER NOT NULL,last_mac TEXT,pruned INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS records(
 ingest INTEGER PRIMARY KEY,segment TEXT NOT NULL REFERENCES segments(id),seq INTEGER NOT NULL,
 event_id TEXT NOT NULL UNIQUE,source_instance TEXT NOT NULL,source_seq INTEGER NOT NULL,
 source_ref TEXT NOT NULL,fingerprint TEXT NOT NULL,event_json TEXT NOT NULL,digest TEXT NOT NULL,previous_mac TEXT,mac TEXT NOT NULL,
 stored_ms INTEGER NOT NULL,accounted_bytes INTEGER NOT NULL,
 UNIQUE(segment,seq),UNIQUE(source_instance,source_seq),UNIQUE(source_instance,source_ref));
CREATE TABLE IF NOT EXISTS pruning(segment TEXT PRIMARY KEY REFERENCES segments(id),at_ms INTEGER NOT NULL,count INTEGER NOT NULL,last_mac TEXT NOT NULL);
";

/// Core-owned writer for an audit projection. Storage errors fence this activation.
pub struct AuditLog {
    root: PathBuf,
    db: Connection,
    _lock: File,
    key: AuditKey,
    policy: RetentionPolicy,
    schemas: Schemas,
    segment: String,
    expected: Anchor,
    fenced: Cell<bool>,
    high_water_ms: i64,
}

#[derive(Debug)]
struct Row {
    ingest: u64,
    segment: String,
    seq: u64,
    event_id: String,
    source: String,
    source_seq: u64,
    fingerprint: String,
    source_ref: String,
    json: String,
    digest: String,
    previous: Option<String>,
    mac: String,
    stored_ms: i64,
    bytes: u64,
}
struct Segment {
    id: String,
    key: String,
    sealed: bool,
    critical: bool,
    count: u64,
    mac: Option<String>,
    pruned: bool,
}

impl AuditLog {
    pub fn open(
        path: impl AsRef<Path>,
        key: AuditKey,
        policy: RetentionPolicy,
        now_ms: i64,
    ) -> Result<Self> {
        policy.validate()?;
        if now_ms < 0 {
            return Err(Error::InvalidConfiguration);
        }
        let root = prepare_root(path.as_ref())?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(root.join("writer.lock"))
            .map_err(|_| Error::Storage)?;
        lock.try_lock().map_err(|_| Error::Busy)?;
        let db = Connection::open(root.join("audit.sqlite3"))?;
        db.busy_timeout(Duration::from_millis(150))?;
        let extensions: bool = db.query_row("SELECT sqlite_compileoption_used('OMIT_LOAD_EXTENSION') AND NOT sqlite_compileoption_used('ENABLE_LOAD_EXTENSION')", [], |r| r.get(0))?;
        if !extensions {
            return Err(Error::InvalidConfiguration);
        }
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "FULL")?;
        db.pragma_update(None, "foreign_keys", "ON")?;
        db.pragma_update(None, "secure_delete", "ON")?;
        db.pragma_update(None, "wal_autocheckpoint", 32)?;
        let page_size = db.pragma_query_value(None, "page_size", |r| unsigned(r, 0))?;
        let page_limit = (policy.max_bytes.saturating_mul(2).saturating_add(1_048_576)) / page_size;
        db.pragma_update(None, "max_page_count", page_limit as i64)?;
        let version: u32 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
        let application: u32 = db.pragma_query_value(None, "application_id", |r| r.get(0))?;
        let tables: i64 = db.query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type='table'",
            [],
            |r| r.get(0),
        )?;
        if version > 1
            || (version == 0 && (tables != 0 || application != 0))
            || (version == 1 && application != 0x4147_4155)
        {
            return Err(Error::Integrity);
        }
        if version == 0 {
            db.execute_batch(SCHEMA)?;
            db.pragma_update(None, "user_version", 1)?;
            db.pragma_update(None, "application_id", 0x4147_4155u32)?;
        }
        verify_schema(&db)?;
        let used: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM segments WHERE key_id=?)",
            [&key.id],
            |r| r.get(0),
        )?;
        if used {
            return Err(Error::Key);
        }
        let segment = Uuid::new_v4().to_string();
        let expected = Anchor {
            segment_id: segment.clone(),
            key_id: key.id.clone(),
            sequence: 0,
            chain_mac: None,
        };
        let mut log = Self {
            root,
            db,
            _lock: lock,
            key,
            policy,
            schemas: Schemas::new().map_err(|_| Error::InvalidEvent)?,
            segment,
            expected,
            fenced: Cell::new(false),
            high_water_ms: now_ms,
        };
        log.verify_inner(&[], false)?;
        // Prior activations are read-only historical segments. No old authorization is restored.
        let tx = log.db.transaction()?;
        tx.execute("UPDATE segments SET sealed=1 WHERE sealed=0", [])?;
        tx.execute(
            "INSERT INTO segments VALUES(?,?,?,0,0,0,NULL,0)",
            params![log.segment, log.key.id, now_ms],
        )?;
        tx.commit()?;
        log.flush()?;
        Ok(log)
    }

    /// This is audit-writer health only, never a permit or a protection capability.
    pub fn authorization_available(&self) -> bool {
        !self.fenced.get()
    }

    pub fn append(&mut self, event: &Value, now_ms: i64) -> Result<Receipt> {
        if self.fenced.get() {
            return Err(Error::Fenced);
        }
        let result = self.append_inner(event, now_ms);
        if result.as_ref().is_err_and(|e| {
            matches!(
                e,
                Error::Storage | Error::Busy | Error::Integrity | Error::Capacity
            )
        }) {
            self.fenced.set(true);
        }
        result
    }

    fn append_inner(&mut self, event: &Value, now_ms: i64) -> Result<Receipt> {
        if now_ms < 0 {
            return Err(Error::InvalidConfiguration);
        }
        let mut safe = redact_with(&self.schemas, event)?;
        let fingerprint = self.key.fingerprint(event)?;
        let source_ref = self.key.source_ref(
            event["source"]["source_event_id"]
                .as_str()
                .ok_or(Error::InvalidEvent)?,
        )?;
        self.verify(&[])?;
        let old = self.db.query_row("SELECT ingest,segment,seq,digest,mac,fingerprint FROM records WHERE event_id=? OR (source_instance=? AND (source_seq=? OR source_ref=?))",
            params![event["event_id"].as_str(),event["source"]["instance_id"].as_str(),event["source"]["sequence"].as_i64(),source_ref],
            |r| Ok((unsigned(r,0)?,r.get::<_,String>(1)?,unsigned(r,2)?,r.get::<_,String>(3)?,r.get::<_,String>(4)?,r.get::<_,String>(5)?))).optional()?;
        if let Some((ingest_seq, segment_id, sequence, event_digest, chain_mac, prior)) = old {
            if prior != fingerprint {
                return Err(Error::Conflict);
            }
            return Ok(Receipt {
                ingest_seq,
                segment_id,
                sequence,
                event_digest,
                chain_mac,
                duplicate: true,
            });
        }
        self.high_water_ms = self.high_water_ms.max(now_ms);
        let critical = is_critical(&safe);
        let current_critical: bool = self.db.query_row(
            "SELECT critical FROM segments WHERE id=?",
            [&self.segment],
            |r| r.get(0),
        )?;
        if self.expected.sequence > 0
            && (current_critical != critical
                || self.expected.sequence >= u64::from(self.policy.segment_event_limit))
        {
            self.checkpoint()?;
        }
        let ingest = self
            .db
            .query_row("SELECT next_ingest FROM meta WHERE id=1", [], |r| {
                unsigned(r, 0)
            })?;
        if ingest >= 9_007_199_254_740_991 {
            return Err(Error::Capacity);
        }
        safe["ingest_seq"] = json!(ingest);
        safe["extensions"]["diagnostic.source_fingerprint"] = json!(fingerprint);
        safe["extensions"]["diagnostic.stored_ms"] = json!(self.high_water_ms.to_string());
        safe["extensions"]["diagnostic.source_reference"] = json!(source_ref);
        self.schemas
            .validate("event-v2", &safe)
            .map_err(|_| Error::InvalidEvent)?;
        let encoded = crypto::typed_encode(&safe).map_err(|_| Error::InvalidEvent)?;
        let digest = crypto::hex(&Sha256::digest(encoded));
        let text = serde_json::to_string(&safe).map_err(|_| Error::InvalidEvent)?;
        let bytes = text.len() as u64 + 512;
        self.prune_inner(self.high_water_ms)?;
        if self.used_bytes()?.saturating_add(bytes) > self.policy.max_bytes {
            return Err(Error::Capacity);
        }
        let seq = self.expected.sequence + 1;
        let payload = audit_payload(
            &self.segment,
            seq,
            self.expected.chain_mac.as_deref(),
            &digest,
            &self.key.id,
        );
        let mac = crypto::hex(
            &crypto::mac(&self.key.audit, Domain::Audit, &payload).map_err(|_| Error::Integrity)?,
        );
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT INTO records VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            params![
                ingest as i64,
                self.segment,
                seq as i64,
                safe["event_id"].as_str(),
                safe["source"]["instance_id"].as_str(),
                safe["source"]["sequence"].as_i64(),
                source_ref,
                fingerprint,
                text,
                digest,
                self.expected.chain_mac,
                mac,
                self.high_water_ms,
                bytes as i64
            ],
        )?;
        tx.execute(
            "UPDATE segments SET critical=?,record_count=?,last_mac=? WHERE id=? AND sealed=0",
            params![critical, seq as i64, mac, self.segment],
        )?;
        tx.execute(
            "UPDATE meta SET next_ingest=? WHERE id=1",
            [(ingest + 1) as i64],
        )?;
        tx.commit()?;
        self.expected.sequence = seq;
        self.expected.chain_mac = Some(mac.clone());
        self.flush()?;
        Ok(Receipt {
            ingest_seq: ingest,
            segment_id: self.segment.clone(),
            sequence: seq,
            event_digest: digest,
            chain_mac: mac,
            duplicate: false,
        })
    }

    /// Seal the current segment and return a checkpoint for explicit external storage.
    /// A checkpoint kept beside this DB is not an independent anti-rollback anchor.
    pub fn checkpoint(&mut self) -> Result<Anchor> {
        if self.fenced.get() {
            return Err(Error::Fenced);
        }
        let result = self.checkpoint_inner();
        if result.is_err() {
            self.fenced.set(true);
        }
        result
    }
    fn checkpoint_inner(&mut self) -> Result<Anchor> {
        self.verify(&[])?;
        let anchor = self.expected.clone();
        let next = Uuid::new_v4().to_string();
        let tx = self.db.transaction()?;
        tx.execute("UPDATE segments SET sealed=1 WHERE id=?", [&self.segment])?;
        tx.execute(
            "INSERT INTO segments VALUES(?,?,?,0,0,0,NULL,0)",
            params![next, self.key.id, self.high_water_ms],
        )?;
        tx.commit()?;
        self.segment = next;
        self.expected = Anchor {
            segment_id: self.segment.clone(),
            key_id: self.key.id.clone(),
            sequence: 0,
            chain_mac: None,
        };
        self.flush()?;
        Ok(anchor)
    }

    pub fn verify(&self, anchors: &[Anchor]) -> Result<Verification> {
        let result = self.verify_inner(anchors, true);
        if result.is_err() {
            self.fenced.set(true);
        }
        result
    }

    fn verify_inner(&self, anchors: &[Anchor], check_head: bool) -> Result<Verification> {
        let db = self.reader()?;
        db.execute_batch("BEGIN")?;
        self.verify_snapshot(&db, anchors, check_head)
    }

    fn verify_snapshot(
        &self,
        db: &Connection,
        anchors: &[Anchor],
        check_head: bool,
    ) -> Result<Verification> {
        verify_schema(db)?;
        let integrity: String = db.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        if integrity != "ok" {
            return Err(Error::Integrity);
        }
        let foreign: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_foreign_key_check)",
            [],
            |r| r.get(0),
        )?;
        if foreign {
            return Err(Error::Integrity);
        }
        let segments = segments(db)?;
        let mut current = 0;
        let mut historical = 0;
        let mut pruned = 0;
        let mut max_ingest = 0;
        let mut head_seen = !check_head;
        for segment in &segments {
            if Uuid::parse_str(&segment.id).is_err()
                || segment.key.is_empty()
                || segment.key.len() > 64
                || !segment
                    .key
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
                || segment.count > 1024
            {
                return Err(Error::Integrity);
            }
            let rows = rows(db, Some(&segment.id), 0, 1025)?;
            if segment.pruned {
                let tombstone: Option<(u64, String)> = db
                    .query_row(
                        "SELECT count,last_mac FROM pruning WHERE segment=?",
                        [&segment.id],
                        |r| Ok((unsigned(r, 0)?, r.get(1)?)),
                    )
                    .optional()?;
                if !segment.sealed
                    || segment.critical
                    || !rows.is_empty()
                    || tombstone != segment.mac.clone().map(|mac| (segment.count, mac))
                {
                    return Err(Error::Integrity);
                }
                pruned += 1;
                continue;
            }
            if rows.len() as u64 != segment.count {
                return Err(Error::Integrity);
            }
            let mut prior = None::<String>;
            for (index, row) in rows.iter().enumerate() {
                let event = agentguard_protocol::parse::parse_json(row.json.as_bytes())
                    .map_err(|_| Error::Integrity)?;
                self.schemas
                    .validate("event-v2", &event)
                    .map_err(|_| Error::Integrity)?;
                // Even historical rows must remain the exact safe projection. Recomputed plain
                // hashes cannot smuggle arbitrary command/output strings into replay.
                let mut projected =
                    redact_with(&self.schemas, &event).map_err(|_| Error::Integrity)?;
                crypto::decode_mac(&row.fingerprint).map_err(|_| Error::Integrity)?;
                crypto::decode_mac(&row.source_ref).map_err(|_| Error::Integrity)?;
                projected["extensions"]["diagnostic.source_fingerprint"] = json!(row.fingerprint);
                projected["extensions"]["diagnostic.stored_ms"] = json!(row.stored_ms.to_string());
                projected["extensions"]["diagnostic.source_reference"] = json!(row.source_ref);
                if projected != event {
                    return Err(Error::Integrity);
                }
                let digest = crypto::hex(&Sha256::digest(
                    crypto::typed_encode(&event).map_err(|_| Error::Integrity)?,
                ));
                if row.seq != index as u64 + 1
                    || row.previous != prior
                    || row.digest != digest
                    || event["event_id"].as_str() != Some(&row.event_id)
                    || event["source"]["instance_id"].as_str() != Some(&row.source)
                    || event["source"]["sequence"].as_u64() != Some(row.source_seq)
                    || event["ingest_seq"].as_u64() != Some(row.ingest)
                    || event["extensions"]["diagnostic.source_fingerprint"].as_str()
                        != Some(&row.fingerprint)
                    || event["extensions"]["diagnostic.stored_ms"].as_str()
                        != Some(&row.stored_ms.to_string())
                    || row.bytes != row.json.len() as u64 + 512
                    || segment.critical != is_critical(&event)
                {
                    return Err(Error::Integrity);
                }
                if segment.key == self.key.id {
                    crypto::verify(
                        &self.key.audit,
                        Domain::Audit,
                        &audit_payload(
                            &segment.id,
                            row.seq,
                            row.previous.as_deref(),
                            &digest,
                            &segment.key,
                        ),
                        &row.mac,
                    )
                    .map_err(|_| Error::Integrity)?;
                    current += 1;
                } else {
                    crypto::decode_mac(&row.mac).map_err(|_| Error::Integrity)?;
                    historical += 1;
                }
                explain_safe(&event)?;
                prior = Some(row.mac.clone());
                max_ingest = max_ingest.max(row.ingest);
            }
            if segment.mac != prior {
                return Err(Error::Integrity);
            }
            if check_head && segment.id == self.segment {
                head_seen = true;
                if segment.sealed
                    || segment.count != self.expected.sequence
                    || segment.mac != self.expected.chain_mac
                {
                    return Err(Error::Integrity);
                }
            }
        }
        let next = db.query_row("SELECT next_ingest FROM meta WHERE id=1", [], |r| {
            unsigned(r, 0)
        })?;
        if !head_seen || next <= max_ingest {
            return Err(Error::Integrity);
        }
        for anchor in anchors {
            let seg = segments
                .iter()
                .find(|s| s.id == anchor.segment_id)
                .ok_or(Error::Integrity)?;
            if !seg.sealed
                || seg.key != anchor.key_id
                || seg.count != anchor.sequence
                || seg.mac != anchor.chain_mac
            {
                return Err(Error::Integrity);
            }
        }
        Ok(Verification { current_activation_records:current,historical_structure_records:historical,pruned_segments:pruned,external_anchors_checked:anchors.len() as u64,
            tail_protected_by_independent_anchor:false,
            limitation:"仅当前 activation 验证 MAC；历史无密钥时只验结构与链接。传入独立锚点只覆盖该封口段；未锚定的尾部截断、同 SID 整体重算或数据库与锚一起回滚不可保证检测。".into() })
    }

    pub fn replay(&self) -> Result<Replay> {
        self.replay_page(0, 256)
    }

    pub fn replay_page(&self, after_ingest: u64, limit: u32) -> Result<Replay> {
        if !(1..=1024).contains(&limit) || after_ingest > 9_007_199_254_740_991 {
            return Err(Error::InvalidConfiguration);
        }
        let db = self.reader()?;
        db.execute_batch("BEGIN")?;
        let verification = self
            .verify_snapshot(&db, &[], true)
            .inspect_err(|_| self.fenced.set(true))?;
        let segments = segments(&db)?;
        let mut entries = Vec::new();
        let fetched = rows(&db, None, after_ingest, u64::from(limit) + 1)?;
        let mut has_more = fetched.len() > limit as usize;
        let mut replay_bytes = 0usize;
        for row in fetched.into_iter().take(limit as usize) {
            if !entries.is_empty() && replay_bytes.saturating_add(row.json.len()) > 4 * 1024 * 1024
            {
                has_more = true;
                break;
            }
            replay_bytes = replay_bytes.saturating_add(row.json.len());
            let event: Value = serde_json::from_str(&row.json).map_err(|_| Error::Integrity)?;
            let segment = segments
                .iter()
                .find(|s| s.id == row.segment)
                .ok_or(Error::Integrity)?;
            let explanation = explain_safe(&event)?;
            entries.push(ReplayEntry {
                event,
                explanation,
                receipt: Receipt {
                    ingest_seq: row.ingest,
                    segment_id: row.segment,
                    sequence: row.seq,
                    event_digest: row.digest,
                    chain_mac: row.mac,
                    duplicate: false,
                },
                verification: if segment.key == self.key.id {
                    "current_activation_mac"
                } else {
                    "historical_structure_only"
                }
                .into(),
            });
        }
        // Compute gaps across the whole retained snapshot, not only this replay page.
        let mut source_gaps:Vec<SourceGap> = db.prepare("SELECT source_instance,prior+1,source_seq-1 FROM (SELECT source_instance,source_seq,LAG(source_seq) OVER(PARTITION BY source_instance ORDER BY source_seq) AS prior FROM records) WHERE prior IS NOT NULL AND source_seq>prior+1 LIMIT 1025")?
            .query_map([],|r|Ok(SourceGap{source_instance:r.get(0)?,first_missing:unsigned(r,1)?,last_missing:unsigned(r,2)?}))?.collect::<rusqlite::Result<_>>()?;
        let source_gaps_truncated = source_gaps.len() > 1024;
        source_gaps.truncate(1024);
        let next_after_ingest = has_more
            .then(|| entries.last().map(|entry| entry.receipt.ingest_seq))
            .flatten();
        Ok(Replay {
            entries,
            source_gaps,
            source_gaps_truncated,
            pruned_segments: verification.pruned_segments,
            read_only: true,
            authorization_available: false,
            next_after_ingest,
        })
    }

    pub fn prune(&mut self, now_ms: i64) -> Result<RetentionReport> {
        if self.fenced.get() {
            return Err(Error::Fenced);
        }
        self.verify(&[])?;
        let result = self.prune_inner(now_ms);
        if result.is_err() {
            self.fenced.set(true);
        }
        result
    }
    fn prune_inner(&mut self, now_ms: i64) -> Result<RetentionReport> {
        if now_ms < 0 {
            return Err(Error::InvalidConfiguration);
        }
        let cutoff = now_ms.saturating_sub(self.policy.observation_max_age_ms);
        let eligible: Vec<(String,u64,String)> = self.db.prepare("SELECT s.id,s.record_count,s.last_mac FROM segments s WHERE sealed=1 AND critical=0 AND pruned=0 AND record_count>0 AND NOT EXISTS(SELECT 1 FROM records r WHERE r.segment=s.id AND r.stored_ms>?)")?
            .query_map([cutoff],|r|Ok((r.get(0)?,unsigned(r,1)?,r.get(2)?)))?.collect::<rusqlite::Result<_>>()?;
        let mut report = RetentionReport::default();
        if !eligible.is_empty() {
            let tx = self.db.transaction()?;
            for (id, count, mac) in eligible {
                tx.execute(
                    "INSERT INTO pruning VALUES(?,?,?,?)",
                    params![id, now_ms, count as i64, mac],
                )?;
                tx.execute("DELETE FROM records WHERE segment=?", [&id])?;
                tx.execute("UPDATE segments SET pruned=1 WHERE id=?", [&id])?;
                report.deleted_observation_records += count;
                report.deleted_segments.push(id);
            }
            tx.commit()?;
            self.flush()?;
        }
        report.retained_bytes = self.used_bytes()?;
        Ok(report)
    }

    pub fn retention_policy(&self) -> &RetentionPolicy {
        &self.policy
    }
    pub fn update_retention(&mut self, policy: RetentionPolicy) -> Result<()> {
        policy.validate()?;
        if self.fenced.get() {
            return Err(Error::Fenced);
        }
        let page_size = self
            .db
            .pragma_query_value(None, "page_size", |r| unsigned(r, 0))?;
        let limit = policy.max_bytes.saturating_mul(2).saturating_add(1_048_576) / page_size;
        self.db
            .pragma_update(None, "max_page_count", limit as i64)
            .inspect_err(|_| self.fenced.set(true))?;
        self.policy = policy;
        Ok(())
    }

    fn used_bytes(&self) -> Result<u64> {
        Ok(self.db.query_row(
            "SELECT coalesce(sum(accounted_bytes),0) FROM records",
            [],
            |r| unsigned(r, 0),
        )?)
    }
    fn reader(&self) -> Result<Connection> {
        let db = Connection::open_with_flags(
            self.root.join("audit.sqlite3"),
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        db.busy_timeout(Duration::from_millis(150))?;
        db.pragma_update(None, "query_only", true)?;
        Ok(db)
    }
    fn flush(&self) -> Result<()> {
        let (busy, _, _): (i64, i64, i64) =
            self.db
                .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })?;
        if busy != 0 {
            return Err(Error::Storage);
        }
        Ok(())
    }
}

fn is_critical(event: &Value) -> bool {
    !matches!(
        event["event_type"].as_str(),
        Some("file.observed" | "network.observed" | "process.observed" | "task.updated")
    ) || !event["grant"].is_null()
        || !event["decision_id"].is_null()
        || event["policy_decision"] == "allow"
}

fn prepare_root(path: &Path) -> Result<PathBuf> {
    // Reject links/reparse points before creating or opening any audit data.
    for part in path.ancestors() {
        if let Ok(info) = fs::symlink_metadata(part)
            && (!info.is_dir() || is_link(&info))
        {
            return Err(Error::InvalidConfiguration);
        }
    }
    fs::create_dir_all(path).map_err(|_| Error::Storage)?;
    let root = path.canonicalize().map_err(|_| Error::Storage)?;
    #[cfg(windows)]
    if !matches!(root.components().next(),Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)))
    {
        return Err(Error::InvalidConfiguration);
    }
    for name in [
        "audit.sqlite3",
        "audit.sqlite3-wal",
        "audit.sqlite3-shm",
        "writer.lock",
    ] {
        if let Ok(info) = fs::symlink_metadata(root.join(name))
            && (!info.is_file() || is_link(&info))
        {
            return Err(Error::InvalidConfiguration);
        }
    }
    Ok(root)
}
fn is_link(info: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        info.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        info.file_type().is_symlink()
    }
}
fn segments(db: &Connection) -> Result<Vec<Segment>> {
    Ok(db.prepare("SELECT id,key_id,sealed,critical,record_count,last_mac,pruned FROM segments ORDER BY rowid")?
        .query_map([],|r|Ok(Segment{id:r.get(0)?,key:r.get(1)?,sealed:r.get(2)?,critical:r.get(3)?,count:unsigned(r,4)?,mac:r.get(5)?,pruned:r.get(6)?}))?.collect::<rusqlite::Result<_>>()?)
}
fn unsigned(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<u64> {
    let value: i64 = row.get(index)?;
    u64::try_from(value).map_err(|_| rusqlite::Error::IntegralValueOutOfRange(index, value))
}
fn verify_schema(db: &Connection) -> Result<()> {
    let expected = Connection::open_in_memory()?;
    expected.execute_batch(SCHEMA)?;
    let read = |connection: &Connection| -> rusqlite::Result<Vec<(String, String, String)>> {
        connection.prepare("SELECT type,name,coalesce(sql,'') FROM sqlite_schema WHERE name NOT LIKE 'sqlite_%' ORDER BY type,name")?
            .query_map([],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?.collect()
    };
    if read(db)? != read(&expected)? {
        return Err(Error::Integrity);
    }
    Ok(())
}
fn rows(db: &Connection, segment: Option<&str>, after: u64, limit: u64) -> Result<Vec<Row>> {
    Ok(db.prepare("SELECT ingest,segment,seq,event_id,source_instance,source_seq,fingerprint,event_json,digest,previous_mac,mac,stored_ms,accounted_bytes,source_ref FROM records WHERE (? IS NULL OR segment=?) AND ingest>? ORDER BY ingest LIMIT ?")?
        .query_map(params![segment,segment,after as i64,limit as i64],|r|Ok(Row{ingest:unsigned(r,0)?,segment:r.get(1)?,seq:unsigned(r,2)?,event_id:r.get(3)?,source:r.get(4)?,source_seq:unsigned(r,5)?,fingerprint:r.get(6)?,json:r.get(7)?,digest:r.get(8)?,previous:r.get(9)?,mac:r.get(10)?,stored_ms:r.get(11)?,bytes:unsigned(r,12)?,source_ref:r.get(13)?}))?.collect::<rusqlite::Result<_>>()?)
}
