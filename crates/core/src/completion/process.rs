//! Lifecycle-only Jobs for our approved child binaries. Not a resource sandbox.
use super::{checked, error};
use agentguard_protocol::Result;
use std::{
    mem::{size_of, zeroed},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::Path,
    ptr::null,
};
use windows_sys::Win32::{
    Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::{JobObjects::*, Threading::*},
};

pub struct Process {
    process: OwnedHandle,
    job: OwnedHandle,
    pub pid: u32,
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn own(h: HANDLE) -> Result<OwnedHandle> {
    if h.is_null() {
        return Err(error("process_handle"));
    }
    // SAFETY: returned Win32 handle ownership transfers exactly once.
    Ok(unsafe { OwnedHandle::from_raw_handle(h) })
}
fn quote(s: &str) -> String {
    // All arguments are generated UUIDs, modes, or validated paths, with no user shell text.
    let mut result = String::from("\"");
    let mut slashes = 0;
    for c in s.chars() {
        if c == '\\' {
            slashes += 1;
        } else {
            result.push_str(&"\\".repeat(if c == '"' { slashes * 2 + 1 } else { slashes }));
            result.push(c);
            slashes = 0;
        }
    }
    result.push_str(&"\\".repeat(slashes * 2));
    result.push('"');
    result
}
impl Process {
    pub fn spawn(exe: &Path, args: &[String]) -> Result<Self> {
        let executable = wide(&exe.to_string_lossy());
        let mut command = wide(
            &std::iter::once(exe.to_string_lossy().into_owned())
                .chain(args.iter().cloned())
                .map(|s| quote(&s))
                .collect::<Vec<_>>()
                .join(" "),
        );
        // SAFETY: no inheritance, valid UTF-16 buffers; process remains suspended until assigned.
        unsafe {
            let job = own(CreateJobObjectW(null(), null()))?;
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                job.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                size_of_val(&limits) as u32,
            ) == 0
            {
                return Err(error("job_limits"));
            }
            let mut startup: STARTUPINFOW = zeroed();
            startup.cb = size_of::<STARTUPINFOW>() as u32;
            let mut info: PROCESS_INFORMATION = zeroed();
            if CreateProcessW(
                executable.as_ptr(),
                command.as_mut_ptr(),
                null(),
                null(),
                0,
                CREATE_SUSPENDED | CREATE_NO_WINDOW,
                null(),
                null(),
                &startup,
                &mut info,
            ) == 0
            {
                return Err(error("create_process"));
            }
            let process = own(info.hProcess)?;
            let thread = own(info.hThread)?;
            if AssignProcessToJobObject(job.as_raw_handle(), process.as_raw_handle()) == 0 {
                TerminateProcess(process.as_raw_handle(), 121);
                return Err(error("job_assign"));
            }
            if ResumeThread(thread.as_raw_handle()) == u32::MAX {
                TerminateJobObject(job.as_raw_handle(), 122);
                return Err(error("resume"));
            }
            Ok(Self {
                process,
                job,
                pid: info.dwProcessId,
            })
        }
    }
    pub fn alive(&self) -> bool {
        // SAFETY: owned process handle is held for this object lifetime.
        unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) == WAIT_TIMEOUT }
    }
    pub fn terminate(&self) -> Result<()> {
        // SAFETY: job contains only processes created by spawn; kill is scoped to this handle.
        if unsafe { TerminateJobObject(self.job.as_raw_handle(), 125) } == 0 {
            return Err(error("job_terminate"));
        }
        Ok(())
    }
    pub fn active_processes(&self) -> Result<u32> {
        let mut accounting: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { zeroed() };
        // SAFETY: the owned Job and the exact-sized output buffer remain live.
        if unsafe {
            QueryInformationJobObject(
                self.job.as_raw_handle(),
                JobObjectBasicAccountingInformation,
                (&mut accounting as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(),
                size_of_val(&accounting) as u32,
                std::ptr::null_mut(),
            )
        } == 0
        {
            return Err(error("job_accounting"));
        }
        Ok(accounting.ActiveProcesses)
    }
    pub fn wait_job_empty(&self, millis: u64) -> Result<()> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(millis);
        loop {
            if self.active_processes()? == 0 {
                return Ok(());
            }
            if std::time::Instant::now() >= deadline {
                return Err(error("job_stop_unconfirmed"));
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    pub fn wait(&self, millis: u32) -> Result<u32> {
        // SAFETY: valid owned process handle and output pointer.
        unsafe {
            if WaitForSingleObject(self.process.as_raw_handle(), millis) != WAIT_OBJECT_0 {
                return Err(error("process_timeout"));
            }
            let mut code = 0;
            if GetExitCodeProcess(self.process.as_raw_handle(), &mut code) == 0 {
                return Err(error("process_exit"));
            }
            Ok(code)
        }
    }
}
pub fn current_exe() -> Result<std::path::PathBuf> {
    checked(std::env::current_exe(), "executable")
}
