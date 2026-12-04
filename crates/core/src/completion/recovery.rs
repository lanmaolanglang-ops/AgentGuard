//! Reopen the same synthetic ledger with fresh activation keys. Never fall back
//! to creating an empty ledger when history, fence or recovery validation fails.
use super::{checked, error};
use agentguard_ledger::{
    Inspection, Ledger,
    s::{FixtureConfig, SyntheticClock, SyntheticNonces},
};
use agentguard_protocol::Result;
use agentguard_typed_authorization::SyntheticKeys;
use std::{
    fs::{self, OpenOptions},
    io::Read,
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RecoveryPlan {
    pub policy_epoch: u32,
    pub grant_epoch: u32,
    pub key_generation: u64,
}

/// This is read-only planning, not recovery authorization. Ledger::reopen_s
/// performs the authoritative fence, key-history and atomic invalidation checks.
pub fn inspect(root: &Path, fence: &Path) -> Result<RecoveryPlan> {
    let reader = checked(Inspection::open(root), "recovery_history")?;
    checked(reader.verify(), "recovery_integrity")?;
    let epoch = checked(reader.epoch(), "recovery_epoch")?;
    let canonical_root = checked(root.canonicalize(), "recovery_root")?;
    let canonical_fence = checked(fence.canonicalize(), "recovery_fence")?;
    let canonical_temp = checked(std::env::temp_dir().canonicalize(), "recovery_temp")?;
    if canonical_root == canonical_fence
        || canonical_fence.parent() != Some(canonical_temp.as_path())
        || !canonical_fence
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with("agentguard-ledger-"))
        || checked(fs::symlink_metadata(fence), "recovery_fence")?.file_attributes() & 0x400 != 0
    {
        return Err(error("recovery_scope"));
    }
    let marker_path = fence.join("s-fence");
    let metadata = checked(fs::symlink_metadata(&marker_path), "recovery_marker")?;
    if !metadata.is_file() || metadata.len() > 512 || metadata.file_attributes() & 0x400 != 0 {
        return Err(error("recovery_marker"));
    }
    let file = checked(
        OpenOptions::new()
            .read(true)
            .share_mode(1)
            .custom_flags(0x0020_0000)
            .open(marker_path),
        "recovery_marker",
    )?;
    let mut marker = String::new();
    checked(
        file.take(513).read_to_string(&mut marker),
        "recovery_marker",
    )?;
    let lines = marker.lines().collect::<Vec<_>>();
    if marker.len() > 512
        || !marker.ends_with('\n')
        || lines.len() != 7
        || lines[0] != "AgentGuard S1 synthetic fence"
    {
        return Err(error("recovery_marker"));
    }
    for field in [lines[1], lines[3], lines[4], lines[5]] {
        if checked(Uuid::parse_str(field), "recovery_marker")?.is_nil() {
            return Err(error("recovery_marker"));
        }
    }
    if checked(Uuid::parse_str(lines[3]), "recovery_marker")?.as_bytes() != &epoch.boot.0
        || checked(lines[2].parse::<i64>(), "recovery_marker")? <= 0
    {
        return Err(error("recovery_mismatch"));
    }
    let old_generation = checked(lines[6].parse::<u64>(), "recovery_marker")?;
    let key_generation = old_generation
        .checked_add(1)
        .filter(|n| *n <= i64::MAX as u64)
        .ok_or_else(|| error("recovery_generation"))?;
    if old_generation == 0 {
        return Err(error("recovery_generation"));
    }
    let grant_epoch = epoch
        .grant
        .checked_add(1)
        .ok_or_else(|| error("recovery_epoch"))?;
    Ok(RecoveryPlan {
        policy_epoch: epoch.policy,
        grant_epoch,
        key_generation,
    })
}

/// Fresh key bytes stay in memory. The same existing root/fence must be supplied
/// from the session manifest; errors leave the caller closed to new dispatch.
pub fn reopen(
    root: &Path,
    fence: &Path,
    key_id: String,
    keys: [[u8; 32]; 6],
    clock: SyntheticClock,
    nonces: SyntheticNonces,
) -> Result<Ledger> {
    let plan = inspect(root, fence)?;
    let config = FixtureConfig {
        keys: checked(
            SyntheticKeys::new(key_id, plan.key_generation, keys),
            "recovery_keys",
        )?,
        clock,
        nonces,
    };
    checked(
        Ledger::reopen_s(root, fence, plan.policy_epoch, plan.grant_epoch, config),
        "recovery_reopen",
    )
}
