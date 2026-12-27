//! Capability-free AppContainer. Only the three anonymous pipe ends are inherited.
use anyhow::{ensure, Context, Result};
use std::{
    io::{pipe, PipeReader, PipeWriter, Read},
    mem::size_of,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Security::{Isolation::*, *},
    System::Threading::*,
};

pub struct Child {
    process: OwnedHandle,
    pub stdin: Option<PipeWriter>,
    pub stdout: Option<PipeReader>,
}
impl AsRawHandle for Child {
    fn as_raw_handle(&self) -> HANDLE {
        self.process.as_raw_handle()
    }
}
impl Child {
    pub fn kill(&self) -> i32 {
        unsafe { TerminateProcess(self.as_raw_handle(), 3) }
    }
    pub fn wait(&self) -> u32 {
        unsafe { WaitForSingleObject(self.as_raw_handle(), 5000) }
    }
    pub fn id(&self) -> u32 {
        unsafe { GetProcessId(self.as_raw_handle()) }
    }
}
struct Sid(PSID);
impl Drop for Sid {
    fn drop(&mut self) {
        unsafe {
            FreeSid(self.0);
        }
    }
}
struct Attributes(Vec<usize>);
impl Drop for Attributes {
    fn drop(&mut self) {
        unsafe {
            DeleteProcThreadAttributeList(self.0.as_mut_ptr().cast());
        }
    }
}
fn check(ok: i32) -> Result<()> {
    if ok == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}
fn inherit(handle: &impl AsRawHandle) -> Result<OwnedHandle> {
    let mut out = null_mut();
    // Duplicate only our pipe endpoint, never make the parent's endpoint inheritable.
    unsafe {
        let p = GetCurrentProcess();
        check(DuplicateHandle(
            p,
            handle.as_raw_handle(),
            p,
            &mut out,
            0,
            1,
            DUPLICATE_SAME_ACCESS,
        ))?;
        Ok(OwnedHandle::from_raw_handle(out))
    }
}
pub fn require_container() -> Result<()> {
    // Query the primary process token before inspecting any guest input.
    unsafe {
        let mut raw = null_mut();
        check(OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut raw))?;
        let token = OwnedHandle::from_raw_handle(raw);
        let mut yes = 0u32;
        let mut len = 0;
        check(GetTokenInformation(
            token.as_raw_handle(),
            TokenIsAppContainer,
            (&mut yes as *mut u32).cast(),
            4,
            &mut len,
        ))?;
        ensure!(yes == 1, "AppContainer required");
    }
    Ok(())
}

pub fn spawn() -> Result<Child> {
    let (r, stdin) = pipe()?;
    let (stdout, w) = pipe()?;
    let (err, e) = pipe()?;
    let ends = [inherit(&r)?, inherit(&w)?, inherit(&e)?];
    let handles = ends.each_ref().map(|v| v.as_raw_handle());
    let exe = std::env::current_exe()?;
    let path: Vec<_> = exe.as_os_str().encode_wide().chain([0]).collect();
    let mut cmd: Vec<_> = "nexplay.exe --nxp-worker\0".encode_utf16().collect();
    let system = std::env::var("SystemRoot")?;
    let mut env = Vec::new();
    for key in [
        "APPDATA",
        "LOCALAPPDATA",
        "SystemDrive",
        "SystemRoot",
        "TEMP",
        "TMP",
        "USERPROFILE",
        "windir",
    ] {
        env.extend(format!("{key}={}\0", std::env::var(key)?).encode_utf16());
    }
    env.push(0);
    let cwd: Vec<_> = format!("{system}\\System32\0").encode_utf16().collect();
    let name: Vec<_> = "Nexplay.Wasm.v1\0".encode_utf16().collect();
    std::thread::Builder::new()
        .name("nxp-errors".into())
        .spawn(move || {
            let mut msg = vec![];
            let _ = err.take(2048).read_to_end(&mut msg);
            if !msg.is_empty() {
                eprintln!("{}", String::from_utf8_lossy(&msg).trim());
            }
        })?;
    // SAFETY: attribute backing memory is word aligned. All attribute values, SID,
    // UTF-16 strings and handles live through CreateProcessW. The OS copies the
    // allowlisted handles. Returned process/thread handles have a single owner.
    unsafe {
        let mut sid = null_mut();
        let mut hr = CreateAppContainerProfile(
            name.as_ptr(),
            name.as_ptr(),
            name.as_ptr(),
            null(),
            0,
            &mut sid,
        );
        if hr == 0x800700b7u32 as i32 {
            hr = DeriveAppContainerSidFromAppContainerName(name.as_ptr(), &mut sid);
        }
        ensure!(hr >= 0, "AppContainer SID error {hr:x}");
        let sid = Sid(sid);
        let caps = SECURITY_CAPABILITIES {
            AppContainerSid: sid.0,
            ..Default::default()
        };
        let mut size = 0;
        InitializeProcThreadAttributeList(null_mut(), 2, 0, &mut size);
        ensure!(size > 0, "missing attribute size");
        let mut buf = vec![0usize; size.div_ceil(size_of::<usize>())];
        let list = buf.as_mut_ptr().cast();
        check(InitializeProcThreadAttributeList(list, 2, 0, &mut size))?;
        let _attrs = Attributes(buf);
        check(UpdateProcThreadAttribute(
            list,
            0,
            PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES as usize,
            (&caps as *const SECURITY_CAPABILITIES).cast(),
            size_of_val(&caps),
            null_mut(),
            null(),
        ))?;
        check(UpdateProcThreadAttribute(
            list,
            0,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
            handles.as_ptr().cast(),
            size_of_val(&handles),
            null_mut(),
            null(),
        ))?;
        let mut si = STARTUPINFOEXW::default();
        si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        [
            si.StartupInfo.hStdInput,
            si.StartupInfo.hStdOutput,
            si.StartupInfo.hStdError,
        ] = handles;
        si.lpAttributeList = list;
        let mut pi = PROCESS_INFORMATION::default();
        check(CreateProcessW(
            path.as_ptr(),
            cmd.as_mut_ptr(),
            null(),
            null(),
            1,
            CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT,
            env.as_ptr().cast(),
            cwd.as_ptr(),
            &si.StartupInfo,
            &mut pi,
        ))
        .context("AppContainer launch")?;
        drop(OwnedHandle::from_raw_handle(pi.hThread));
        Ok(Child {
            process: OwnedHandle::from_raw_handle(pi.hProcess),
            stdin: Some(stdin),
            stdout: Some(stdout),
        })
    }
}
