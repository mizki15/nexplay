//! Only the subprocess parses, compiles and executes WebAssembly.
//! Parent and worker exchange length-prefixed messages over anonymous pipes.
use super::guest;
use anyhow::{ensure, Context, Result};
use nexplay::protocol::{World, MAX_BYTES};
use std::{
    io::{Read, Write},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, SyncSender},
    time::Duration,
};

#[cfg(windows)]
mod job {
    use anyhow::Result;
    use std::{
        os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::Child,
    };
    use windows_sys::Win32::System::JobObjects::*;

    pub fn lower_integrity() -> Result<()> {
        use std::ptr::{null, null_mut};
        use windows_sys::Win32::{
            Security::*,
            System::{
                SystemServices::SE_GROUP_INTEGRITY,
                Threading::{GetCurrentProcess, OpenProcessToken},
            },
        };
        // SAFETY: the pseudo handle belongs to this worker. The token is closed
        // by OwnedHandle. The aligned SID buffer lives through SetTokenInformation.
        unsafe {
            let mut raw = null_mut();
            if OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_ADJUST_DEFAULT | TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
                &mut raw,
            ) == 0
            {
                return Err(std::io::Error::last_os_error().into());
            }
            let token = OwnedHandle::from_raw_handle(raw);
            let mut sid = [0u32; SECURITY_MAX_SID_SIZE as usize / 4];
            let mut size = SECURITY_MAX_SID_SIZE;
            if CreateWellKnownSid(
                WinLowLabelSid,
                null_mut(),
                sid.as_mut_ptr().cast(),
                &mut size,
            ) == 0
            {
                return Err(std::io::Error::last_os_error().into());
            }
            let label = TOKEN_MANDATORY_LABEL {
                Label: SID_AND_ATTRIBUTES {
                    Sid: sid.as_mut_ptr().cast(),
                    Attributes: SE_GROUP_INTEGRITY as u32,
                },
            };
            if AdjustTokenPrivileges(token.as_raw_handle(), 1, null(), 0, null_mut(), null_mut())
                == 0
                || SetTokenInformation(
                    token.as_raw_handle(),
                    TokenIntegrityLevel,
                    (&label as *const TOKEN_MANDATORY_LABEL).cast(),
                    std::mem::size_of_val(&label) as u32 + size,
                ) == 0
            {
                return Err(std::io::Error::last_os_error().into());
            }
        }
        Ok(())
    }

    pub fn confine(child: &Child) -> Result<OwnedHandle> {
        // SAFETY: the job is uniquely owned, the process handle is borrowed from
        // a live Child and the OS copies the correctly sized structure synchronously.
        unsafe {
            let raw = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if raw.is_null() {
                return Err(std::io::Error::last_os_error().into());
            }
            let job = OwnedHandle::from_raw_handle(raw);
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
                | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
                | JOB_OBJECT_LIMIT_PROCESS_MEMORY;
            limits.BasicLimitInformation.ActiveProcessLimit = 1;
            limits.ProcessMemoryLimit = 512 * 1024 * 1024;
            if SetInformationJobObject(
                raw,
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of_val(&limits) as u32,
            ) == 0
                || AssignProcessToJobObject(raw, child.as_raw_handle()) == 0
            {
                return Err(std::io::Error::last_os_error().into());
            }
            Ok(job)
        }
    }
}

fn write_frame(out: &mut impl Write, bytes: &[u8]) -> Result<()> {
    out.write_all(&u32::try_from(bytes.len())?.to_le_bytes())?;
    out.write_all(bytes)?;
    out.flush()?;
    Ok(())
}
fn read_frame(input: &mut impl Read, max: usize) -> Result<Vec<u8>> {
    let mut len = [0; 4];
    input.read_exact(&mut len)?;
    let n = u32::from_le_bytes(len) as usize;
    ensure!(n <= max, "worker frame exceeds limit");
    let mut data = vec![0; n];
    input.read_exact(&mut data)?;
    Ok(data)
}

pub fn serve() -> Result<()> {
    #[cfg(windows)]
    job::lower_integrity().context("worker token setup")?;
    let mut input = std::io::stdin().lock();
    let mut out = std::io::stdout().lock();
    let module = guest::compile(&read_frame(&mut input, 16 << 20)?)?;
    write_frame(&mut out, &[])?;
    read_frame(&mut input, 0)?;
    let mut g = guest::Guest::new(&module)?;
    write_frame(&mut out, &[])?;
    loop {
        let cmd = read_frame(&mut input, 8)?;
        ensure!(cmd.len() == 8, "invalid tick request");
        let tick = u32::from_le_bytes(cmd[..4].try_into()?);
        let keys = u32::from_le_bytes(cmd[4..].try_into()?);
        write_frame(&mut out, g.step(tick, keys)?)?;
    }
}
pub struct Worker {
    child: Child,
    #[cfg(windows)]
    _job: std::os::windows::io::OwnedHandle,
    send: SyncSender<Vec<u8>>,
    recv: Receiver<Result<Vec<u8>>>,
    pub world: World,
    materials: usize,
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Worker {
    pub fn compile(wasm: Vec<u8>, materials: usize) -> Result<Self> {
        let mut cmd = Command::new(std::env::current_exe()?);
        cmd.arg("--nxp-worker")
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
            cmd.env(
                "SystemRoot",
                std::env::var_os("SystemRoot").context("SystemRoot")?,
            );
        }
        let mut child = cmd.spawn()?;
        // Never send package bytes until the OS limits have been applied.
        #[cfg(windows)]
        let job = match job::confine(&child) {
            Ok(job) => job,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e.context("worker job setup"));
            }
        };
        let mut input = child.stdin.take().unwrap();
        let mut output = child.stdout.take().unwrap();
        let (send, requests) = mpsc::sync_channel::<Vec<u8>>(1);
        let (reply, recv) = mpsc::sync_channel(1);
        let mut worker = Self {
            child,
            send,
            recv,
            world: World::default(),
            materials,
            #[cfg(windows)]
            _job: job,
        };
        std::thread::Builder::new()
            .name("nxp-pipes".into())
            .spawn(move || {
                while let Ok(bytes) = requests.recv() {
                    let response = write_frame(&mut input, &bytes)
                        .and_then(|()| read_frame(&mut output, MAX_BYTES));
                    let stop = response.is_err();
                    if reply.send(response).is_err() || stop {
                        break;
                    }
                }
            })?;
        ensure!(
            worker.exchange(wasm, 15)?.is_empty(),
            "unexpected compile response"
        );
        Ok(worker)
    }
    fn exchange(&mut self, data: Vec<u8>, seconds: u64) -> Result<Vec<u8>> {
        self.send
            .try_send(data)
            .map_err(|_| anyhow::anyhow!("worker unavailable"))?;
        match self.recv.recv_timeout(Duration::from_secs(seconds)) {
            Ok(result) => result.context("worker stopped"),
            Err(e) => {
                let _ = self.child.kill();
                anyhow::bail!("worker deadline or disconnect: {e}");
            }
        }
    }
    pub fn start(&mut self) -> Result<()> {
        ensure!(
            self.exchange(vec![], 2)?.is_empty(),
            "unexpected init response"
        );
        println!("worker_pid={}", self.child.id());
        Ok(())
    }
    pub fn step(&mut self, t: u32, buttons: u32) -> Result<Vec<u8>> {
        let data = self.exchange([t.to_le_bytes(), buttons.to_le_bytes()].concat(), 2)?;
        self.world
            .apply(&data, self.materials)
            .map_err(anyhow::Error::msg)?;
        Ok(data)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_ipc() {
        assert!(read_frame(&mut &u32::MAX.to_le_bytes()[..], MAX_BYTES).is_err());
        assert!(read_frame(&mut &[8, 0, 0, 0, 0][..], MAX_BYTES).is_err());
    }
}
