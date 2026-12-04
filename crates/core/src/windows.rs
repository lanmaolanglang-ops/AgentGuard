//! Audited Win32 boundary for synthetic IPC only. No sandbox, service or token modification.
use agentguard_protocol::{ProtocolError, Result, crypto::hex};
use sha2::{Digest, Sha256};
use std::ffi::c_void;
use std::fs::File;
use std::io::Read;
use std::mem::{offset_of, size_of, zeroed};
use std::os::windows::io::{AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::ptr::null_mut;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tokio::net::windows::named_pipe::{NamedPipeClient, NamedPipeServer, ServerOptions};
use windows_sys::Win32::Foundation::{
    FILETIME, HANDLE, INVALID_HANDLE_VALUE, LocalFree, SYSTEMTIME, WAIT_TIMEOUT,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::Cryptography::{
    BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom,
};
use windows_sys::Win32::Security::*;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::Pipes::{GetNamedPipeClientProcessId, GetNamedPipeServerProcessId};
use windows_sys::Win32::System::SystemInformation::{GetSystemDirectoryW, GetSystemTime};
use windows_sys::Win32::System::Threading::*;

// winnt.h SE_GROUP_USE_FOR_DENY_ONLY. This token attribute is an unsigned DWORD.
const DENY_ONLY: u32 = 0x0000_0010;

fn failure() -> ProtocolError {
    ProtocolError::new(
        "peer_identity",
        "无法核实当前连接的进程身份，本次请求已拒绝。",
    )
}

/// Stable for the running OS boot. This is a namespaced UUID derived from the
/// documented WMI LastBootUpTime and CSName, not Windows' native BootIdentifier.
/// No host name or WMI output is logged. A failed/ambiguous query fails closed.
pub fn os_boot_id() -> Result<uuid::Uuid> {
    static BOOT: OnceLock<uuid::Uuid> = OnceLock::new();
    if let Some(value) = BOOT.get() {
        return Ok(*value);
    }
    let mut directory = vec![0u16; 32768];
    // SAFETY: writable UTF-16 buffer and its actual length are provided.
    let length = unsafe { GetSystemDirectoryW(directory.as_mut_ptr(), directory.len() as u32) };
    if length == 0 || length as usize >= directory.len() {
        return Err(failure());
    }
    let system = std::path::PathBuf::from(
        String::from_utf16(&directory[..length as usize]).map_err(|_| failure())?,
    );
    // Absolute Windows PowerShell path, no profile, no script file/module search,
    // and only constant program text. The strong-named framework assembly uses
    // WMI directly; no user input can become code or a query.
    const QUERY: &str = r#"$ErrorActionPreference='Stop';[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false);$null=[Reflection.Assembly]::Load('System.Management, Version=4.0.0.0, Culture=neutral, PublicKeyToken=b03f5f7f11d50a3a');$q=[System.Management.ManagementObjectSearcher]::new('SELECT LastBootUpTime,CSName FROM Win32_OperatingSystem');$rows=@($q.Get());if($rows.Count -ne 1){exit 2};$r=$rows[0];$ticks=[System.Management.ManagementDateTimeConverter]::ToDateTime([string]$r['LastBootUpTime']).ToUniversalTime().Ticks;[Console]::Write($ticks.ToString([Globalization.CultureInfo]::InvariantCulture)+[char]10+([string]$r['CSName']).ToUpperInvariant());$q.Dispose()"#;
    let mut child = Command::new(system.join("WindowsPowerShell/v1.0/powershell.exe"))
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            QUERY,
        ])
        .current_dir(system)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| failure())?;
    let deadline = Instant::now() + Duration::from_secs(10);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(failure());
            }
        }
    };
    if !status.success() {
        return Err(failure());
    }
    let mut output = String::new();
    child
        .stdout
        .take()
        .ok_or_else(failure)?
        .take(2049)
        .read_to_string(&mut output)
        .map_err(|_| failure())?;
    let (ticks, machine) = output.split_once('\n').ok_or_else(failure)?;
    if output.len() > 2048
        || ticks.len() > 20
        || machine.is_empty()
        || machine.len() > 255
        || machine.chars().any(char::is_control)
        || ticks.parse::<u64>().ok().is_none_or(|value| value == 0)
    {
        return Err(failure());
    }
    let derived = uuid::Uuid::new_v5(
        &uuid::Uuid::NAMESPACE_OID,
        format!("AgentGuard/Windows/WMI-LastBootUpTime-CSName/v1\0{ticks}\0{machine}").as_bytes(),
    );
    let _ = BOOT.set(derived);
    Ok(*BOOT.get().ok_or_else(failure)?)
}

/// UTC wall-clock timestamp for audit presentation; never an authorization TTL.
pub fn timestamp_utc() -> String {
    // SAFETY: GetSystemTime fills a writable SYSTEMTIME with UTC fields.
    let mut time: SYSTEMTIME = unsafe { zeroed() };
    unsafe { GetSystemTime(&mut time) };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        time.wYear,
        time.wMonth,
        time.wDay,
        time.wHour,
        time.wMinute,
        time.wSecond,
        time.wMilliseconds
    )
}

fn bool_ok(value: i32) -> Result<()> {
    if value == 0 { Err(failure()) } else { Ok(()) }
}

fn owned(handle: HANDLE) -> Result<OwnedHandle> {
    if handle.is_null() {
        return Err(failure());
    }
    // SAFETY: the preceding successful Win32 call transfers ownership of this real handle.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

fn token_data(token: &OwnedHandle, class: TOKEN_INFORMATION_CLASS) -> Result<Vec<u8>> {
    let mut needed = 0;
    // SAFETY: first call only queries required size. Null output has zero length.
    unsafe { GetTokenInformation(token.as_raw_handle(), class, null_mut(), 0, &mut needed) };
    if needed == 0 || needed > 65536 {
        return Err(failure());
    }
    let mut bytes = vec![0; needed as usize];
    // SAFETY: buffer has the exact capacity requested by GetTokenInformation.
    bool_ok(unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            class,
            bytes.as_mut_ptr().cast(),
            needed,
            &mut needed,
        )
    })?;
    if needed as usize > bytes.len() {
        return Err(failure());
    }
    bytes.truncate(needed as usize);
    Ok(bytes)
}

fn token_bool(token: &OwnedHandle, class: TOKEN_INFORMATION_CLASS) -> Result<bool> {
    let bytes = token_data(token, class)?;
    // TokenHasRestrictions is documented as DWORD but current Windows also
    // returns the native one-byte BOOLEAN. Read only the returned allocation.
    match bytes.as_slice() {
        [value] => Ok(*value != 0),
        [a, b, c, d] => Ok(u32::from_ne_bytes([*a, *b, *c, *d]) != 0),
        _ => Err(failure()),
    }
}

fn token_u32(token: &OwnedHandle, class: TOKEN_INFORMATION_CLASS) -> Result<u32> {
    let bytes = token_data(token, class)?;
    let data: [u8; 4] = bytes.as_slice().try_into().map_err(|_| failure())?;
    Ok(u32::from_ne_bytes(data))
}

fn token_groups(bytes: &[u8]) -> Result<Vec<(String, u32)>> {
    if bytes.len() < size_of::<u32>() {
        return Err(failure());
    }
    let count = u32::from_ne_bytes(bytes[..4].try_into().map_err(|_| failure())?) as usize;
    // Windows may return only GroupCount for an empty restricting SID list.
    if count == 0 {
        return Ok(Vec::new());
    }
    let offset = offset_of!(TOKEN_GROUPS, Groups);
    let length = count
        .checked_mul(size_of::<SID_AND_ATTRIBUTES>())
        .and_then(|n| n.checked_add(offset))
        .ok_or_else(failure)?;
    if length > bytes.len() {
        return Err(failure());
    }
    let mut groups = Vec::with_capacity(count);
    for index in 0..count {
        // SAFETY: every array element is bounded above. SID pointers refer to
        // the live GetTokenInformation allocation and never escape this call.
        let item = unsafe {
            std::ptr::read_unaligned(
                bytes
                    .as_ptr()
                    .add(offset + index * size_of::<SID_AND_ATTRIBUTES>())
                    .cast::<SID_AND_ATTRIBUTES>(),
            )
        };
        groups.push((sid_string(item.Sid)?, item.Attributes));
    }
    groups.sort();
    Ok(groups)
}

fn token_privileges(bytes: &[u8]) -> Result<Vec<(u64, u32)>> {
    if bytes.len() < size_of::<u32>() {
        return Err(failure());
    }
    let count = u32::from_ne_bytes(bytes[..4].try_into().map_err(|_| failure())?) as usize;
    let offset = offset_of!(TOKEN_PRIVILEGES, Privileges);
    let length = count
        .checked_mul(size_of::<LUID_AND_ATTRIBUTES>())
        .and_then(|n| n.checked_add(offset))
        .ok_or_else(failure)?;
    if length > bytes.len() {
        return Err(failure());
    }
    let mut privileges = Vec::with_capacity(count);
    for index in 0..count {
        // SAFETY: flexible array bounds were checked; no alignment is assumed.
        let item = unsafe {
            std::ptr::read_unaligned(
                bytes
                    .as_ptr()
                    .add(offset + index * size_of::<LUID_AND_ATTRIBUTES>())
                    .cast::<LUID_AND_ATTRIBUTES>(),
            )
        };
        privileges.push((luid(item.Luid), item.Attributes));
    }
    privileges.sort();
    Ok(privileges)
}

fn sid_string(sid: PSID) -> Result<String> {
    let mut text = null_mut();
    // SAFETY: SID comes from a live GetTokenInformation buffer during this call.
    bool_ok(unsafe { ConvertSidToStringSidW(sid, &mut text) })?;
    let mut length = 0;
    // SAFETY: the API returned a null-terminated allocation. Bound SID text to 184 units.
    unsafe {
        while length < 184 && *text.add(length) != 0 {
            length += 1;
        }
        let result = String::from_utf16(std::slice::from_raw_parts(text, length));
        LocalFree(text.cast());
        result.map_err(|_| failure())
    }
}

fn luid(value: windows_sys::Win32::Foundation::LUID) -> u64 {
    ((value.HighPart as u32 as u64) << 32) | u64::from(value.LowPart)
}

fn image_digest(process: &OwnedHandle) -> Result<String> {
    let mut buffer = vec![0u16; 32768];
    let mut size = buffer.len() as u32;
    // SAFETY: process is live and buffer is writable with length size.
    bool_ok(unsafe {
        QueryFullProcessImageNameW(process.as_raw_handle(), 0, buffer.as_mut_ptr(), &mut size)
    })?;
    let path = String::from_utf16(&buffer[..size as usize]).map_err(|_| failure())?;
    const MAX_IMAGE_BYTES: u64 = 256 * 1024 * 1024;
    let file = File::open(path).map_err(|_| failure())?;
    if file.metadata().map_err(|_| failure())?.len() > MAX_IMAGE_BYTES {
        return Err(failure());
    }
    let mut file = file.take(MAX_IMAGE_BYTES + 1);
    let mut digest = Sha256::new();
    let mut block = [0; 65536];
    let mut total = 0;
    loop {
        let count = file.read(&mut block).map_err(|_| failure())?;
        if count == 0 {
            break;
        }
        total += count as u64;
        if total > MAX_IMAGE_BYTES {
            return Err(failure());
        }
        digest.update(&block[..count]);
    }
    Ok(hex(&digest.finalize()))
}

pub struct Identity {
    process: OwnedHandle,
    pub pid: u32,
    created: u64,
    sid: String,
    logon_sid: String,
    authentication_luid: u64,
    modified_luid: u64,
    integrity_sid: String,
    restricted: bool,
    restricting_sids: Vec<String>,
    deny_only_sids: Vec<String>,
    token_groups: Vec<(String, u32)>,
    token_privileges: Vec<(u64, u32)>,
    token_has_restrictions: bool,
    token_elevation: u32,
    token_app_container: bool,
    token_mandatory_policy: u32,
    token_digest: String,
    pub image_sha256: String,
}

impl Identity {
    /// Read-only process evidence for the approved fixed-recipe fixture runner.
    /// `agent_native` denotes the runner's closed recipe code, never OS isolation.
    pub fn principal(&self, boot: uuid::Uuid, runtime: &serde_json::Value) -> serde_json::Value {
        let integrity = match self.integrity_sid.rsplit('-').next() {
            Some("4096") => "low",
            Some("8192") => "medium",
            Some("12288") => "high",
            Some("16384") => "system",
            _ => "unknown",
        };
        serde_json::json!({
            "windows_sid":self.sid,"logon_luid":format!("0x{:016x}",self.authentication_luid),
            "integrity_level":integrity,
            "token_restrictions":{"is_restricted":self.restricted,"restricting_sids":self.restricting_sids,
                "deny_only_sids":self.deny_only_sids,"removed_privileges":[],
                "modified_luid":format!("0x{:016x}",self.modified_luid),"token_digest":self.token_digest},
            "process_instance":{"pid":self.pid,"created_filetime":self.created.to_string(),"os_boot_id":boot.to_string()},
            "parent_process_instance":null,
            "sandbox_identity":{"mechanism":"agent_native","identity_id":"agentguard-approved-fixed-read",
                "capability_sids":[],"policy_digest":hex(&Sha256::digest(b"AgentGuard/P1A/fixed-file.read.v1/no-shell/no-network/v1"))},
            "agent_runtime_identity":runtime
        })
    }

    pub fn evidence(&self) -> serde_json::Value {
        serde_json::json!({"pid":self.pid,"created_filetime":self.created.to_string(),
            "image_sha256":self.image_sha256,"same_logon_checked":true,
            "token_restricted":self.restricted,"source":"windows_process_query",
            "restricting_sid_count":self.restricting_sids.len(),"deny_only_sid_count":self.deny_only_sids.len(),
            "token_has_restrictions":self.token_has_restrictions,"token_elevation_type":self.token_elevation,
            "token_is_app_container":self.token_app_container,"token_digest":self.token_digest,
            "removed_privileges_evidence":"unknown_no_original_token_baseline; empty array makes no removal claim",
            "os_boot_id_source":"UUIDv5 derived from OS WMI LastBootUpTime UTC ticks and CSName; not native BootIdentifier"})
    }
    pub fn capture(pid: u32) -> Result<Self> {
        // SAFETY: read-only query rights plus wait access. No write/terminate/token modification.
        let process = owned(unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                0,
                pid,
            )
        })?;
        let mut raw_token = null_mut();
        // SAFETY: output pointer is valid and process is owned.
        bool_ok(unsafe { OpenProcessToken(process.as_raw_handle(), TOKEN_QUERY, &mut raw_token) })?;
        let token = owned(raw_token)?;
        let user_buffer = token_data(&token, TokenUser)?;
        let groups_buffer = token_data(&token, TokenLogonSid)?;
        let statistics_buffer = token_data(&token, TokenStatistics)?;
        let integrity_buffer = token_data(&token, TokenIntegrityLevel)?;
        if user_buffer.len() < size_of::<TOKEN_USER>()
            || groups_buffer.len() < size_of::<TOKEN_GROUPS>()
            || statistics_buffer.len() < size_of::<TOKEN_STATISTICS>()
            || integrity_buffer.len() < size_of::<TOKEN_MANDATORY_LABEL>()
        {
            return Err(failure());
        }
        // SAFETY: byte lengths checked. read_unaligned avoids relying on Vec<u8> alignment.
        let (user, groups, statistics, integrity) = unsafe {
            (
                std::ptr::read_unaligned(user_buffer.as_ptr().cast::<TOKEN_USER>()),
                std::ptr::read_unaligned(groups_buffer.as_ptr().cast::<TOKEN_GROUPS>()),
                std::ptr::read_unaligned(statistics_buffer.as_ptr().cast::<TOKEN_STATISTICS>()),
                std::ptr::read_unaligned(integrity_buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()),
            )
        };
        if groups.GroupCount != 1 {
            return Err(failure());
        }
        let sid = sid_string(user.User.Sid)?;
        let logon_sid = sid_string(groups.Groups[0].Sid)?;
        let integrity_sid = sid_string(integrity.Label.Sid)?;
        let all_groups = token_groups(&token_data(&token, TokenGroups)?)?;
        let restricting_sids = token_groups(&token_data(&token, TokenRestrictedSids)?)?
            .into_iter()
            .map(|(sid, _)| sid)
            .collect::<Vec<_>>();
        let mut deny_only_sids = all_groups
            .iter()
            .filter(|(_, attributes)| attributes & DENY_ONLY != 0)
            .map(|(sid, _)| sid.clone())
            .collect::<Vec<_>>();
        if user.User.Attributes & DENY_ONLY != 0 {
            deny_only_sids.push(sid.clone());
        }
        deny_only_sids.sort();
        deny_only_sids.dedup();
        let privileges = token_privileges(&token_data(&token, TokenPrivileges)?)?;
        let token_has_restrictions = token_bool(&token, TokenHasRestrictions)?;
        let token_elevation = token_u32(&token, TokenElevationType)?;
        let token_app_container = token_bool(&token, TokenIsAppContainer)?;
        let token_mandatory_policy = token_u32(&token, TokenMandatoryPolicy)?;
        // IsTokenRestricted is intentionally retained for the original IPC
        // principal comparison. It reports restricting SIDs, not a privilege
        // removal history; that history cannot be inferred without a baseline.
        let restricted = unsafe { IsTokenRestricted(token.as_raw_handle()) } != 0;
        let final_statistics = token_data(&token, TokenStatistics)?;
        if final_statistics.len() < size_of::<TOKEN_STATISTICS>() {
            return Err(failure());
        }
        // SAFETY: fixed structure length checked; the buffer may be unaligned.
        let final_statistics = unsafe {
            std::ptr::read_unaligned(final_statistics.as_ptr().cast::<TOKEN_STATISTICS>())
        };
        if luid(final_statistics.ModifiedId) != luid(statistics.ModifiedId)
            || luid(final_statistics.TokenId) != luid(statistics.TokenId)
        {
            return Err(failure());
        }
        let token_facts = serde_json::json!({"domain":"AgentGuard/Windows/TokenState/v1",
            "sid":sid,"user_attributes":user.User.Attributes,"logon_sid":logon_sid,
            "token_id":luid(statistics.TokenId),"authentication_id":luid(statistics.AuthenticationId),
            "modified_id":luid(statistics.ModifiedId),"token_type":statistics.TokenType,
            "integrity_sid":integrity_sid,"groups":all_groups,"restricting_sids":restricting_sids,
            "deny_only_sids":deny_only_sids,"privileges":privileges,"restricted":restricted,
            "has_restrictions":token_has_restrictions,"elevation_type":token_elevation,
            "is_app_container":token_app_container,"mandatory_policy":token_mandatory_policy});
        let token_digest = hex(&Sha256::digest(
            serde_json::to_vec(&token_facts).map_err(|_| failure())?,
        ));
        // SAFETY: all output FILETIMEs are initialized and writable.
        let (mut created, mut exit, mut kernel, mut user_time): (
            FILETIME,
            FILETIME,
            FILETIME,
            FILETIME,
        ) = unsafe { zeroed() };
        bool_ok(unsafe {
            GetProcessTimes(
                process.as_raw_handle(),
                &mut created,
                &mut exit,
                &mut kernel,
                &mut user_time,
            )
        })?;
        Ok(Self {
            image_sha256: image_digest(&process)?,
            process,
            pid,
            created: (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime),
            sid,
            logon_sid,
            authentication_luid: luid(statistics.AuthenticationId),
            modified_luid: luid(statistics.ModifiedId),
            integrity_sid,
            restricted,
            restricting_sids,
            deny_only_sids,
            token_groups: all_groups,
            token_privileges: privileges,
            token_has_restrictions,
            token_elevation,
            token_app_container,
            token_mandatory_policy,
            token_digest,
        })
    }

    pub fn same_principal(&self, other: &Self) -> bool {
        self.sid == other.sid
            && self.logon_sid == other.logon_sid
            && self.authentication_luid == other.authentication_luid
            && self.integrity_sid == other.integrity_sid
            && self.restricted == other.restricted
            && self.restricting_sids == other.restricting_sids
            && self.deny_only_sids == other.deny_only_sids
            && self.token_groups == other.token_groups
            && self.token_privileges == other.token_privileges
            && self.token_has_restrictions == other.token_has_restrictions
            && self.token_elevation == other.token_elevation
            && self.token_app_container == other.token_app_container
            && self.token_mandatory_policy == other.token_mandatory_policy
    }

    /// Boolean-only diagnostics for the existing cross-process comparison.
    /// These facts never replace the acceptance predicate or expose token values.
    pub fn principal_match_diagnostics(&self, other: &Self) -> serde_json::Value {
        serde_json::json!({
            "sid_matches": self.sid == other.sid,
            "logon_sid_matches": self.logon_sid == other.logon_sid,
            "authentication_luid_matches": self.authentication_luid == other.authentication_luid,
            "integrity_sid_matches": self.integrity_sid == other.integrity_sid,
            "restricted_matches": self.restricted == other.restricted,
            "restricting_sids_matches": self.restricting_sids == other.restricting_sids,
            "deny_only_sids_matches": self.deny_only_sids == other.deny_only_sids,
            "token_groups_matches": self.token_groups == other.token_groups,
            "token_privileges_matches": self.token_privileges == other.token_privileges,
            "token_has_restrictions_matches": self.token_has_restrictions == other.token_has_restrictions,
            "token_elevation_matches": self.token_elevation == other.token_elevation,
            "token_app_container_matches": self.token_app_container == other.token_app_container,
            "token_mandatory_policy_matches": self.token_mandatory_policy == other.token_mandatory_policy,
        })
    }

    /// Distinguishes privilege membership from attributes without logging LUIDs.
    pub fn privilege_luid_set_matches(&self, other: &Self) -> bool {
        self.token_privileges
            .iter()
            .map(|(luid, _)| luid)
            .eq(other.token_privileges.iter().map(|(luid, _)| luid))
    }

    pub fn revalidate(&self) -> Result<()> {
        // SAFETY: the owned process handle has SYNCHRONIZE access and is retained for this connection.
        if unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) } != WAIT_TIMEOUT {
            return Err(failure());
        }
        let current = Self::capture(self.pid)?;
        if self.created != current.created
            || self.modified_luid != current.modified_luid
            || self.image_sha256 != current.image_sha256
            || !self.same_principal(&current)
        {
            return Err(failure());
        }
        Ok(())
    }
}

/// Observe the live Windows-recorded parent, retaining its process handle.
/// Capturing and revalidating the child across the snapshot closes PID reuse;
/// the parent's creation time must precede the child. This is not protection
/// against a same-principal attacker that can set a process's designated parent.
pub fn parent_identity(pid: u32) -> Result<Identity> {
    let child = Identity::capture(pid)?;
    child.revalidate()?;
    // SAFETY: process-only snapshot; the PID parameter is ignored for this flag.
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if raw == INVALID_HANDLE_VALUE {
        return Err(failure());
    }
    let snapshot = owned(raw)?;
    // SAFETY: the documented size is initialized before enumeration, and the
    // owned snapshot stays live throughout the Process32First/Next calls.
    let mut entry: PROCESSENTRY32W = unsafe { zeroed() };
    entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
    bool_ok(unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) })?;
    let parent_pid = loop {
        if entry.th32ProcessID == pid {
            break entry.th32ParentProcessID;
        }
        // SAFETY: same live snapshot and writable initialized entry.
        bool_ok(unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) })?;
    };
    if parent_pid == 0 || parent_pid == pid {
        return Err(failure());
    }
    let parent = Identity::capture(parent_pid)?;
    if parent.created > child.created {
        return Err(failure());
    }
    child.revalidate()?;
    parent.revalidate()?;
    Ok(parent)
}

/// Query the actual access mask of this retained handle, never the requested
/// access or a guessed GENERIC_READ mapping. Microsoft documents this public
/// NtQueryObject layout and requires dynamic linking; unavailable or changed
/// results fail closed. This performs only ObjectBasicInformation (class 0).
pub fn handle_granted_access(handle: BorrowedHandle<'_>) -> Result<u32> {
    #[repr(C)]
    struct PublicObjectBasicInformation {
        attributes: u32,
        granted_access: u32,
        handle_count: u32,
        pointer_count: u32,
        reserved: [u32; 10],
    }
    type QueryObject = unsafe extern "system" fn(HANDLE, u32, *mut c_void, u32, *mut u32) -> i32;
    let failed = || {
        ProtocolError::new(
            "handle_access",
            "无法核验句柄的实际访问权限，本次操作已拒绝。",
        )
    };
    let module_name: Vec<u16> = "ntdll.dll".encode_utf16().chain([0]).collect();
    // SAFETY: only an already loaded system module is queried; GetModuleHandle
    // does not add a reference and must not be paired with FreeLibrary here.
    let module = unsafe { GetModuleHandleW(module_name.as_ptr()) };
    if module.is_null() {
        return Err(failed());
    }
    // SAFETY: exact exported function name with a terminating NUL.
    let address =
        unsafe { GetProcAddress(module, c"NtQueryObject".as_ptr().cast()) }.ok_or_else(failed)?;
    // SAFETY: NtQueryObject's documented ABI and signature are reproduced
    // above. No private information classes or undocumented buffer are used.
    let query = unsafe {
        std::mem::transmute::<unsafe extern "system" fn() -> isize, QueryObject>(address)
    };
    let mut info: PublicObjectBasicInformation = unsafe { zeroed() };
    let mut returned = 0;
    // SAFETY: handle is borrowed from a live owner; output is a properly aligned
    // initialized structure, with its actual byte size and writable length.
    let status = unsafe {
        query(
            handle.as_raw_handle(),
            0,
            (&mut info as *mut PublicObjectBasicInformation).cast(),
            size_of::<PublicObjectBasicInformation>() as u32,
            &mut returned,
        )
    };
    if status < 0 || returned as usize != size_of::<PublicObjectBasicInformation>() {
        return Err(failed());
    }
    Ok(info.granted_access)
}

fn peer_pid(pipe: HANDLE, client: bool) -> Result<u32> {
    let mut pid = 0;
    // SAFETY: caller holds the live NamedPipe handle. PID is obtained from the OS, not payload.
    let success = unsafe {
        if client {
            GetNamedPipeClientProcessId(pipe, &mut pid)
        } else {
            GetNamedPipeServerProcessId(pipe, &mut pid)
        }
    };
    bool_ok(success)?;
    Ok(pid)
}

pub fn client_pid(pipe: &NamedPipeServer) -> Result<u32> {
    peer_pid(pipe.as_raw_handle(), true)
}

pub fn server_pid(pipe: &NamedPipeClient) -> Result<u32> {
    peer_pid(pipe.as_raw_handle(), false)
}

pub fn challenge() -> Result<String> {
    let mut bytes = [0; 32];
    // SAFETY: system-preferred RNG requires null algorithm and a 32-byte writable buffer.
    let status = unsafe {
        BCryptGenRandom(
            null_mut(),
            bytes.as_mut_ptr(),
            32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if status < 0 {
        return Err(ProtocolError::new(
            "rng_unavailable",
            "无法建立安全连接，本次请求已拒绝。",
        ));
    }
    Ok(hex(&bytes))
}

pub fn validate_pipe_name(name: &str) -> Result<()> {
    let suffix = name
        .strip_prefix(r"\\.\pipe\AgentGuard.Synthetic.")
        .ok_or_else(failure)?;
    uuid::Uuid::parse_str(suffix).map_err(|_| failure())?;
    Ok(())
}

struct LocalAllocation(*mut c_void);
impl Drop for LocalAllocation {
    fn drop(&mut self) {
        // SAFETY: conversion API allocated this descriptor with LocalAlloc.
        unsafe {
            LocalFree(self.0);
        }
    }
}

pub fn create_pipe(name: &str, identity: &Identity) -> Result<NamedPipeServer> {
    validate_pipe_name(name)?;
    let sddl: Vec<u16> = format!("D:P(A;;GA;;;{})", identity.logon_sid)
        .encode_utf16()
        .chain([0])
        .collect();
    let mut descriptor = null_mut();
    // SAFETY: SDDL is null-terminated, output is owned by LocalAllocation below.
    bool_ok(unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        )
    })?;
    let descriptor = LocalAllocation(descriptor);
    let mut attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: 0,
    };
    // SAFETY: descriptor and SECURITY_ATTRIBUTES stay alive until CreateNamedPipe returns.
    unsafe {
        ServerOptions::new()
            .first_pipe_instance(true)
            .reject_remote_clients(true)
            .max_instances(1)
            .create_with_security_attributes_raw(
                name,
                (&mut attributes as *mut SECURITY_ATTRIBUTES).cast(),
            )
    }
    .map_err(|_| ProtocolError::new("pipe_create", "无法创建专用连接，名称可能已被占用。"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_process_token_is_observed_and_revalidates() {
        let identity = Identity::capture(std::process::id()).unwrap();
        identity.revalidate().unwrap();
        let principal = identity.principal(os_boot_id().unwrap(), &serde_json::json!({}));
        assert_eq!(
            principal["token_restrictions"]["restricting_sids"],
            serde_json::json!(identity.restricting_sids)
        );
        assert_eq!(
            principal["token_restrictions"]["deny_only_sids"],
            serde_json::json!(identity.deny_only_sids)
        );
        assert!(
            identity.evidence()["removed_privileges_evidence"]
                .as_str()
                .unwrap()
                .starts_with("unknown_")
        );
        assert_eq!(identity.token_digest.len(), 64);
        assert!(!identity.token_groups.is_empty());
        assert_eq!(timestamp_utc().len(), 24);
    }

    #[test]
    fn malformed_flexible_token_arrays_are_rejected() {
        assert!(token_groups(&[]).is_err());
        assert!(token_groups(&[255; 16]).is_err());
        assert!(token_privileges(&[255; 16]).is_err());
        assert!(token_groups(&[0; 8]).unwrap().is_empty());
        assert!(token_groups(&[0; 4]).unwrap().is_empty());
        assert!(token_privileges(&[0; 4]).unwrap().is_empty());
    }

    #[test]
    fn boot_identity_is_stable_in_independent_process() {
        let boot = os_boot_id().unwrap();
        assert!(!boot.is_nil());
        assert_eq!(boot, os_boot_id().unwrap());
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "windows::tests::boot_identity_child",
                "--nocapture",
            ])
            .env("AG_BOOT_ID_CHILD", "1")
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            String::from_utf8_lossy(&output.stdout).contains(&format!("OS_BOOT_DERIVED={boot}"))
        );
    }

    #[test]
    fn boot_identity_child() {
        if std::env::var_os("AG_BOOT_ID_CHILD").is_some() {
            println!("OS_BOOT_DERIVED={}", os_boot_id().unwrap());
        }
    }

    #[test]
    fn parent_identity_observes_spawned_child_and_rejects_missing_process() {
        assert!(parent_identity(0).is_err());
        assert!(parent_identity(u32::MAX).is_err());
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "windows::tests::parent_identity_child",
                "--nocapture",
            ])
            .env("AG_PARENT_ID_CHILD", std::process::id().to_string())
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            String::from_utf8_lossy(&output.stdout)
                .contains(&format!("OBSERVED_PARENT={}", std::process::id()))
        );
    }

    #[test]
    fn parent_identity_child() {
        let Some(expected) = std::env::var_os("AG_PARENT_ID_CHILD") else {
            return;
        };
        let parent = parent_identity(std::process::id()).unwrap();
        assert_eq!(parent.pid.to_string(), expected.to_string_lossy());
        parent.revalidate().unwrap();
        println!("OBSERVED_PARENT={}", parent.pid);
    }

    #[test]
    fn actual_handle_access_distinguishes_read_and_write_handles() {
        use std::os::windows::io::AsHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_APPEND_DATA, FILE_READ_DATA, FILE_WRITE_DATA,
        };
        let path = std::env::temp_dir().join(format!(
            "agentguard-handle-access-{}.txt",
            uuid::Uuid::new_v4()
        ));
        let write = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        let write_access = handle_granted_access(write.as_handle()).unwrap();
        assert_ne!(write_access & FILE_WRITE_DATA, 0);
        assert_eq!(write_access & FILE_READ_DATA, 0);
        drop(write);
        let read = File::open(&path).unwrap();
        let read_access = handle_granted_access(read.as_handle()).unwrap();
        assert_ne!(read_access & FILE_READ_DATA, 0);
        assert_eq!(read_access & (FILE_WRITE_DATA | FILE_APPEND_DATA), 0);
        assert_ne!(read_access, write_access);
        drop(read);
        std::fs::remove_file(path).unwrap();
    }
}
