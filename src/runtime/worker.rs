//! Only the subprocess parses, compiles and executes WebAssembly.
//! Parent and worker exchange length-prefixed messages over anonymous pipes.
use super::guest;
use anyhow::{ensure, Context, Result};
use nexplay::protocol::{World, MAX_BYTES};
use std::{
    io::{Read, Write},
    sync::mpsc::{self, Receiver, SyncSender},
    time::Duration,
};

#[cfg(windows)]
use super::container::Child;
#[cfg(not(windows))]
use std::process::{Child, Command, Stdio};
#[cfg(windows)]
mod job {
    use super::Child;
    use anyhow::Result;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::JobObjects::*;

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
    super::container::require_container().context("worker token setup")?;
    let mut input = std::io::stdin().lock();
    let mut out = std::io::stdout().lock();
    let bytes = read_frame(&mut input, 16 << 20)?;
    if bytes.is_empty() {
        write_frame(&mut out, &[])?;
        return write_frame(
            &mut out,
            &super::probe::sample(&read_frame(&mut input, 8192)?)?,
        );
    }
    let module = guest::compile(&bytes)?;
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
    pub sound: bool,
    pub max_entities: usize,
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Worker {
    pub(super) fn spawn(materials: usize) -> Result<Self> {
        #[cfg(windows)]
        let mut child = super::container::spawn()?;
        #[cfg(not(windows))]
        let mut child = Command::new(std::env::current_exe()?)
            .arg("--nxp-worker")
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()?;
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
        let worker = Self {
            child,
            send,
            recv,
            world: World::default(),
            materials,
            sound: false,
            max_entities: nexplay::protocol::MAX_ENTITIES,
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
        Ok(worker)
    }
    pub fn compile(wasm: Vec<u8>, materials: usize) -> Result<Self> {
        ensure!(!wasm.is_empty(), "empty module");
        let mut worker = Self::spawn(materials)?;
        ensure!(
            worker.exchange(wasm, 15)?.is_empty(),
            "unexpected compile response"
        );
        Ok(worker)
    }
    pub(super) fn exchange(&mut self, data: Vec<u8>, seconds: u64) -> Result<Vec<u8>> {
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
    pub fn initialize(&mut self) -> Result<()> {
        ensure!(
            self.exchange(vec![], 2)?.is_empty(),
            "unexpected init response"
        );
        Ok(())
    }
    pub fn start(&mut self) -> Result<()> {
        self.initialize()?;
        println!("worker_pid={}", self.child.id());
        Ok(())
    }
    pub fn step(&mut self, t: u32, buttons: u32) -> Result<Vec<u8>> {
        let data = self.exchange([t.to_le_bytes(), buttons.to_le_bytes()].concat(), 2)?;
        self.world
            .apply_with_assets(&data, self.materials, self.sound, self.max_entities)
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
