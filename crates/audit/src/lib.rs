//! Local audit projection. It never issues, reconstructs or executes authorization.
//! The authorization ledger remains the transactional authority for grants.
#![forbid(unsafe_code)]

mod projection;
mod storage;

pub use projection::{Explanation, explain_event, redact_event};
pub use storage::AuditLog;

use agentguard_protocol::crypto::{self, Domain};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidEvent,
    InvalidConfiguration,
    Storage,
    Busy,
    Integrity,
    Conflict,
    Capacity,
    Fenced,
    Key,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidEvent => "审计事件无效，未保存原始内容。",
            Self::InvalidConfiguration => "审计配置无效。",
            Self::Storage => "审计无法可靠保存，新许可已暂停。",
            Self::Busy => "审计写入器不可用，新许可已暂停。",
            Self::Integrity => "审计完整性校验失败，新许可已暂停。",
            Self::Conflict => "重复来源的内容不一致，事件已拒绝。",
            Self::Capacity => "审计达到容量上限，新许可已暂停。",
            Self::Fenced => "审计处于停止写入状态，需检查后重新打开。",
            Self::Key => "审计密钥不可用。",
        })
    }
}
impl std::error::Error for Error {}
impl From<rusqlite::Error> for Error {
    fn from(_: rusqlite::Error) -> Self {
        Self::Storage
    }
}
pub type Result<T> = std::result::Result<T, Error>;

/// Current activation only. No Debug, Clone or serialization of key material.
/// Production key persistence and independent anti-rollback anchors are not provided.
pub struct AuditKey {
    pub(crate) id: String,
    pub(crate) audit: [u8; 32],
    pub(crate) redaction: [u8; 32],
}
impl AuditKey {
    pub fn new(id: impl Into<String>, audit: [u8; 32], redaction: [u8; 32]) -> Result<Self> {
        let id = id.into();
        if id.is_empty()
            || id.len() > 64
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
            || audit == [0; 32]
            || redaction == [0; 32]
            || audit == redaction
        {
            return Err(Error::Key);
        }
        Ok(Self {
            id,
            audit,
            redaction,
        })
    }
    pub(crate) fn fingerprint(&self, event: &Value) -> Result<String> {
        // Internal input-identity MAC, never a semantic/operation digest or an authorization.
        let value = serde_json::to_string(event).map_err(|_| Error::InvalidEvent)?;
        let payload =
            json!({"parameter_pointer":"/audit_source_json", "value_kind":"utf8", "value":value});
        crypto::mac(&self.redaction, Domain::Secret, &payload)
            .map(|mac| crypto::hex(&mac))
            .map_err(|_| Error::InvalidEvent)
    }
    pub(crate) fn source_ref(&self, source_event_id: &str) -> Result<String> {
        let payload = json!({"parameter_pointer":"/source/source_event_id","value_kind":"utf8","value":source_event_id});
        crypto::mac(&self.redaction, Domain::Secret, &payload)
            .map(|mac| crypto::hex(&mac))
            .map_err(|_| Error::InvalidEvent)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RetentionPolicy {
    /// Only expired, sealed observation-only segments can be automatically removed.
    pub observation_max_age_ms: i64,
    /// Accounted event payload quota; SQLite has an additional bounded page budget.
    pub max_bytes: u64,
    pub segment_event_limit: u32,
}
impl Default for RetentionPolicy {
    fn default() -> Self {
        Self {
            observation_max_age_ms: 30 * 86_400_000,
            max_bytes: 1_073_741_824,
            segment_event_limit: 128,
        }
    }
}
impl RetentionPolicy {
    pub(crate) fn validate(&self) -> Result<()> {
        if !(0..=3650 * 86_400_000i64).contains(&self.observation_max_age_ms)
            || !(4096..=8_589_934_592).contains(&self.max_bytes)
            || !(1..=1024).contains(&self.segment_event_limit)
        {
            return Err(Error::InvalidConfiguration);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Anchor {
    pub segment_id: String,
    pub key_id: String,
    pub sequence: u64,
    pub chain_mac: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Receipt {
    pub ingest_seq: u64,
    pub segment_id: String,
    pub sequence: u64,
    pub event_digest: String,
    pub chain_mac: String,
    pub duplicate: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReplayEntry {
    pub event: Value,
    pub explanation: Explanation,
    pub receipt: Receipt,
    /// 'current_activation_mac' or 'historical_structure_only'.
    pub verification: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SourceGap {
    pub source_instance: String,
    pub first_missing: u64,
    pub last_missing: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Replay {
    pub entries: Vec<ReplayEntry>,
    pub source_gaps: Vec<SourceGap>,
    pub source_gaps_truncated: bool,
    pub pruned_segments: u64,
    pub read_only: bool,
    pub authorization_available: bool,
    /// Pass to replay_page to continue. The default replay returns at most 256 records.
    pub next_after_ingest: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Verification {
    pub current_activation_records: u64,
    pub historical_structure_records: u64,
    pub pruned_segments: u64,
    pub external_anchors_checked: u64,
    pub tail_protected_by_independent_anchor: bool,
    pub limitation: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct RetentionReport {
    pub deleted_observation_records: u64,
    pub deleted_segments: Vec<String>,
    pub retained_bytes: u64,
}

pub(crate) fn audit_payload(
    segment: &str,
    sequence: u64,
    previous: Option<&str>,
    digest: &str,
    key: &str,
) -> Value {
    json!({"segment_id":segment,"sequence":sequence,"previous_mac":previous,"event_digest":digest,"key_id":key})
}

#[cfg(test)]
mod tests;
