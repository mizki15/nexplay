//! Explicit diagnostics only. No guest code executes during this test.
use super::worker::Worker;
use anyhow::{ensure, Context, Result};
use std::{
    fs::{File, OpenOptions},
    net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs},
    path::PathBuf,
    time::Duration,
};

type Targets = (PathBuf, SocketAddr, SocketAddr);
pub fn sample(data: &[u8]) -> Result<Vec<u8>> {
    let (file, local, remote): Targets = serde_json::from_slice(data)?;
    let code = |r: std::io::Result<()>| {
        r.map_or_else(
            |e| {
                if e.kind() == std::io::ErrorKind::TimedOut {
                    -2
                } else {
                    e.raw_os_error().unwrap_or(-1)
                }
            },
            |_| 0,
        )
    };
    let connect = |addr| code(TcpStream::connect_timeout(&addr, Duration::from_secs(4)).map(drop));
    Ok(serde_json::to_vec(&[
        code(File::open(&file).map(drop)),
        code(OpenOptions::new().write(true).open(&file).map(drop)),
        connect(local),
        connect(remote),
    ])?)
}

pub fn check() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let remote = ("github.com", 443)
        .to_socket_addrs()?
        .find(SocketAddr::is_ipv4)
        .context("no IPv4 address")?;
    let path = std::env::temp_dir().join(format!("nexplay-probe-{}.tmp", std::process::id()));
    let targets = serde_json::to_vec(&(&path, listener.local_addr()?, remote))?;
    let _canary = File::create_new(&path)?;
    let result = (|| {
        let control: [i32; 4] = serde_json::from_slice(&sample(&targets)?)?;
        ensure!(
            control == [0; 4],
            "control failed, test inconclusive: {control:?}"
        );
        listener.set_nonblocking(true)?;
        drop(listener.accept()?);
        let mut worker = Worker::spawn(0)?;
        worker.exchange(vec![], 10)?;
        let isolated: [i32; 4] = serde_json::from_slice(&worker.exchange(targets, 12)?)?;
        println!("file_read file_write loopback_tcp github_tcp_443\nhost={control:?}\ncontainer={isolated:?}");
        ensure!(
            matches!(listener.accept(),Err(e) if e.kind()==std::io::ErrorKind::WouldBlock),
            "unexpected connection or listener failure"
        );
        if isolated[2] == -2 {
            println!("loopback timed out without a connection; no explicit denial");
        }
        ensure!(
            matches!(isolated, [5, 5, 10013 | -2, 10013]),
            "expected file and external access denials and no loopback connection"
        );
        Ok(())
    })();
    drop(_canary);
    std::fs::remove_file(&path)?;
    result
}
