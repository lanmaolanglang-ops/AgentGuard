use super::{checked, error};
use agentguard_protocol::{
    Result,
    crypto::{hex, typed_encode},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    os::windows::io::{AsHandle, AsRawHandle},
    path::{Path, PathBuf},
};
use uuid::Uuid;
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
};

pub const CONTENT: &[u8] = b"AgentGuard P1-A approved synthetic read fixture. No user data.\n";
pub const MARKER: &[u8] = b"AgentGuard P1-A controlled process fixture v1\n";
pub const SENTINEL: &[u8] = b"one fixed recipe entered\n";

pub fn check_fixed_file(path: &Path, expected: &[u8]) -> Result<()> {
    let metadata = checked(fs::symlink_metadata(path), "fixed_marker")?;
    if !metadata.is_file()
        || metadata.file_attributes() & 0x400 != 0
        || metadata.len() != expected.len() as u64
    {
        return Err(error("fixed_marker"));
    }
    let mut file = checked(
        OpenOptions::new()
            .read(true)
            .share_mode(1)
            .custom_flags(0x00200000)
            .open(path),
        "fixed_marker",
    )?;
    let _ = identity(&file, path, "file", None)?;
    let mut content = Vec::new();
    checked(
        (&mut file)
            .take(expected.len() as u64 + 1)
            .read_to_end(&mut content),
        "fixed_marker",
    )?;
    if content != expected {
        return Err(error("fixed_marker"));
    }
    Ok(())
}

pub fn create() -> Result<PathBuf> {
    let root = std::env::temp_dir().join(format!("agentguard-p1a-{}", Uuid::new_v4()));
    checked(fs::create_dir(&root), "fixture_create")?;
    checked(
        fs::write(root.join("fixture.marker"), MARKER),
        "fixture_marker",
    )?;
    checked(fs::write(root.join("input.txt"), CONTENT), "fixture_input")?;
    Ok(root)
}

pub fn validate(root: &Path) -> Result<PathBuf> {
    let canonical = checked(root.canonicalize(), "fixture_root")?;
    let temp = checked(std::env::temp_dir().canonicalize(), "temp_root")?;
    let meta = checked(fs::symlink_metadata(root), "fixture_root")?;
    if canonical.parent() != Some(temp.as_path())
        || meta.file_attributes() & 0x400 != 0
        || !canonical
            .file_name()
            .is_some_and(|s| s.to_string_lossy().starts_with("agentguard-p1a-"))
    {
        return Err(error("fixture_scope"));
    }
    for name in ["input.txt", "fixture.marker"] {
        let info = checked(fs::symlink_metadata(root.join(name)), "fixture_file")?;
        if !info.is_file() || info.file_attributes() & 0x400 != 0 {
            return Err(error("fixture_reparse"));
        }
    }
    check_fixed_file(&root.join("fixture.marker"), MARKER)?;
    Ok(canonical)
}

fn identity(file: &File, path: &Path, kind: &str, content: Option<&str>) -> Result<Value> {
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: the File owns a live handle and info is a properly sized writable structure.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(error("file_identity"));
    }
    if info.dwFileAttributes & 0x400 != 0 || (kind == "file" && info.nNumberOfLinks != 1) {
        return Err(error("file_link"));
    }
    Ok(
        json!({"path":path.to_string_lossy().trim_start_matches(r"\\?\"),
        "volume_id":format!("{:08x}",info.dwVolumeSerialNumber),
        "file_id":format!("{:08x}{:08x}",info.nFileIndexHigh,info.nFileIndexLow),
        "content_digest":content,"kind":kind,"verification":"handle_verified"}),
    )
}

pub struct PreparedRead {
    root: PathBuf,
    directory: File,
    file: File,
    pub target: Value,
    pub cwd: Value,
    pub manifest: Value,
    access: u32,
}

impl PreparedRead {
    pub fn open(root: &Path) -> Result<Self> {
        let root = validate(root)?;
        let directory = checked(
            OpenOptions::new()
                .read(true)
                .share_mode(1)
                .custom_flags(0x02000000 | 0x00200000)
                .open(&root),
            "directory_handle",
        )?;
        let mut file = checked(
            OpenOptions::new()
                .read(true)
                .share_mode(1)
                .custom_flags(0x00200000)
                .open(root.join("input.txt")),
            "input_handle",
        )?;
        let mut content = Vec::new();
        checked(
            (&mut file).take(4097).read_to_end(&mut content),
            "input_hash",
        )?;
        if content != CONTENT {
            return Err(error("fixture_content"));
        }
        checked(file.seek(SeekFrom::Start(0)), "input_seek")?;
        let digest = hex(&Sha256::digest(&content));
        let target = identity(&file, &root.join("input.txt"), "file", Some(&digest))?;
        let cwd = identity(&directory, &root, "directory", None)?;
        let access = crate::windows::handle_granted_access(file.as_handle())?;
        if access & !0x0012_0089 != 0 || access & 1 == 0 {
            return Err(error("file_access"));
        }
        let manifest = json!([{"handle_ref":Uuid::new_v4().to_string(),"object_type":"file",
            "object_identity_digest":hex(&Sha256::digest(typed_encode(&target)?)),
            "granted_access":access,"inherit_to_worker":false,"purpose":"target"}]);
        Ok(Self {
            root,
            directory,
            file,
            target,
            cwd,
            manifest,
            access,
        })
    }
    pub fn verify(&self) -> Result<()> {
        validate(&self.root)?;
        if crate::windows::handle_granted_access(self.file.as_handle())? != self.access
            || identity(
                &self.file,
                &self.root.join("input.txt"),
                "file",
                self.target["content_digest"].as_str(),
            )? != self.target
            || identity(&self.directory, &self.root, "directory", None)? != self.cwd
        {
            return Err(error("prepared_changed"));
        }
        Ok(())
    }
    /// Match a peer's claim against this process's independently opened objects.
    /// handle_ref is only a logical reference; no peer integer becomes a HANDLE.
    pub fn verify_peer_claim(&self, target: &Value, cwd: &Value, manifest: &Value) -> Result<()> {
        self.verify()?;
        if target != &self.target || cwd != &self.cwd {
            return Err(error("worker_object_claim"));
        }
        let entries = manifest
            .as_array()
            .ok_or_else(|| error("worker_manifest_claim"))?;
        let [entry] = entries.as_slice() else {
            return Err(error("worker_manifest_claim"));
        };
        let reference = entry["handle_ref"]
            .as_str()
            .ok_or_else(|| error("worker_manifest_claim"))?;
        if checked(Uuid::parse_str(reference), "worker_manifest_claim")?.is_nil() {
            return Err(error("worker_manifest_claim"));
        }
        let mut comparable = entry.clone();
        comparable["handle_ref"] = self.manifest[0]["handle_ref"].clone();
        if comparable != self.manifest[0] {
            return Err(error("worker_manifest_claim"));
        }
        Ok(())
    }
    pub fn mark_started(&self) -> Result<()> {
        self.verify()?;
        let mut sentinel = checked(
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(self.root.join("started.sentinel")),
            "duplicate_launch",
        )?;
        checked(sentinel.write_all(SENTINEL), "sentinel_write")?;
        checked(sentinel.sync_all(), "sentinel_sync")?;
        Ok(())
    }
    pub fn execute(&mut self) -> Result<Value> {
        self.verify()?;
        checked(self.file.seek(SeekFrom::Start(0)), "input_seek")?;
        let mut bytes = Vec::new();
        checked(
            (&mut self.file).take(4097).read_to_end(&mut bytes),
            "input_read",
        )?;
        let digest = hex(&Sha256::digest(&bytes));
        if bytes.len() > 4096 || Some(digest.as_str()) != self.target["content_digest"].as_str() {
            return Err(error("read_changed"));
        }
        Ok(
            json!({"bytes":bytes.len(),"sha256":digest,"reported_by":"worker","content_retained":false}),
        )
    }
}

pub fn observe(root: &Path) -> Result<Value> {
    let root = validate(root)?;
    let prepared = PreparedRead::open(&root)?;
    let started = if root.join("started.sentinel").exists() {
        check_fixed_file(&root.join("started.sentinel"), SENTINEL)?;
        true
    } else {
        false
    };
    Ok(
        json!({"started_sentinel_observed":started,"expected_sha256":prepared.target["content_digest"],
        "source":"independent_observer_process","read_side_effect_proven":false}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_handles_accept_exact_claims_and_reject_manifest_confusion() {
        let root = create().unwrap();
        let broker = PreparedRead::open(&root).unwrap();
        let worker = PreparedRead::open(&root).unwrap();
        assert_ne!(
            broker.manifest[0]["handle_ref"],
            worker.manifest[0]["handle_ref"]
        );
        broker
            .verify_peer_claim(&worker.target, &worker.cwd, &worker.manifest)
            .unwrap();
        for (key, value) in [
            ("object_type", json!("process")),
            ("object_identity_digest", json!("0".repeat(64))),
            ("granted_access", json!(0x1f_ffffu32)),
            ("inherit_to_worker", json!(true)),
            ("purpose", json!("unexpected")),
            ("handle_ref", json!(42)),
            ("raw_handle", json!(42)),
        ] {
            let mut claim = worker.manifest.clone();
            claim[0][key] = value;
            assert!(
                broker
                    .verify_peer_claim(&worker.target, &worker.cwd, &claim)
                    .is_err(),
                "{key}"
            );
        }
        let mut target = worker.target.clone();
        target["file_id"] = json!("different");
        assert!(
            broker
                .verify_peer_claim(&target, &worker.cwd, &worker.manifest)
                .is_err()
        );
        let mut cwd = worker.cwd.clone();
        cwd["file_id"] = json!("different");
        assert!(
            broker
                .verify_peer_claim(&worker.target, &cwd, &worker.manifest)
                .is_err()
        );
        assert!(!root.join("started.sentinel").exists());
    }
}
