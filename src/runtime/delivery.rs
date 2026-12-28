//! Development transport for a loopback static file server. No DNS or redirects.
use super::package::{self, digest, read, valid_hash, Package, MANIFEST};
use anyhow::{ensure, Context, Result};
use std::{
    fs,
    io::{Read, Write},
    net::{Ipv4Addr, TcpStream},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

struct Origin<'a> {
    port: u16,
    dir: &'a str,
}
impl<'a> Origin<'a> {
    fn parse(url: &'a str) -> Result<Self> {
        let (port, path) = url
            .strip_prefix("http://127.0.0.1:")
            .and_then(|s| s.split_once('/'))
            .context("expected http://127.0.0.1:PORT/.../manifest.json")?;
        let port = port.parse::<u16>()?;
        ensure!(
            port != 0
                && path.len() < 2048
                && path.split('/').all(|part| !matches!(part, "" | "." | "..")
                    && part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))),
            "invalid local URL"
        );
        let dir = path
            .strip_suffix("manifest.json")
            .filter(|d| d.is_empty() || d.ends_with('/'))
            .context("expected manifest.json")?;
        Ok(Self { port, dir })
    }
    fn get(&self, name: &str, max: usize) -> Result<Vec<u8>> {
        let timeout = Duration::from_secs(5);
        let mut socket =
            TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, self.port).into(), timeout)?;
        socket.set_write_timeout(Some(timeout))?;
        write!(
            socket,
            "GET /{}{name} HTTP/1.0\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n\r\n",
            self.dir, self.port
        )?;
        let start = Instant::now();
        let mut raw = vec![];
        let mut buf = [0; 8192];
        loop {
            socket.set_read_timeout(Some(
                timeout
                    .checked_sub(start.elapsed())
                    .context("download timeout")?,
            ))?;
            let n = socket.read(&mut buf)?;
            if n == 0 {
                break;
            }
            ensure!(raw.len() + n <= max + 16384, "response too large");
            raw.extend_from_slice(&buf[..n]);
        }
        let end = raw
            .windows(4)
            .position(|s| s == b"\r\n\r\n")
            .context("missing headers")?;
        ensure!(end + 4 <= 16384, "oversize headers");
        let mut lines = std::str::from_utf8(&raw[..end])?.lines();
        let mut status = lines
            .next()
            .context("missing status")?
            .split_ascii_whitespace();
        ensure!(
            matches!(status.next(), Some("HTTP/1.0" | "HTTP/1.1")) && status.next() == Some("200"),
            "GET {name} failed"
        );
        let mut length = None;
        for line in lines {
            let (k, v) = line.split_once(':').context("bad header")?;
            ensure!(
                !k.eq_ignore_ascii_case("transfer-encoding")
                    && !k.eq_ignore_ascii_case("content-encoding"),
                "require plain static files"
            );
            if k.eq_ignore_ascii_case("content-length") {
                ensure!(length.is_none(), "duplicate length");
                length = Some(v.trim().parse::<usize>()?);
            }
        }
        let data = raw.split_off(end + 4);
        ensure!(
            length == Some(data.len()) && data.len() <= max,
            "invalid content length"
        );
        Ok(data)
    }
}

pub(super) fn root() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("NEXPLAY_CACHE") {
        return Ok(path.into());
    }
    Ok(
        PathBuf::from(std::env::var_os("LOCALAPPDATA").context("set NEXPLAY_CACHE")?)
            .join("NEXPLAY/cache-v1"),
    )
}
pub(super) fn put(path: &Path, bytes: &[u8]) -> Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension(format!("{}.part", std::process::id()));
    let mut f = fs::File::create_new(&tmp)?;
    let result = (|| {
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    Ok(result?)
}
pub fn online(url: &str) -> Result<Package> {
    let origin = Origin::parse(url)?;
    let raw = origin.get("manifest.json", MANIFEST)?;
    let url = url.to_owned();
    cache(&raw, None, move |name, size| {
        Origin::parse(&url)?.get(name, size)
    })
}
pub(super) fn cache(
    raw: &[u8],
    sig: Option<&[u8]>,
    get: impl Fn(&str, usize) -> Result<Vec<u8>> + Send + 'static,
) -> Result<Package> {
    let root = root()?;
    let hash = digest(raw);
    let mut hits = 0;
    let mut total = 0;
    let mut pending = vec![];
    let mut downloaded = 0;
    let mut p = package::load(raw, |name, size, key, chunks| {
        total += 1;
        let path = root.join("objects").join(key);
        if let Ok(data) = read(&path, size) {
            if data.len() == size && digest(&data) == key {
                hits += 1;
                return Ok(data);
            }
        }
        let data = if chunks.is_empty() {
            downloaded += size;
            get(name, size)?
        } else {
            let mut full = Vec::with_capacity(size);
            for hash in chunks {
                let len = (size - full.len()).min(package::CHUNK);
                let part = root.join("chunks").join(hash);
                let bytes = if let Some(cached) = read(&part, len)
                    .ok()
                    .filter(|bytes| bytes.len() == len && digest(bytes) == *hash)
                {
                    cached
                } else {
                    let bytes = get(&format!("chunks/{hash}"), len)?;
                    ensure!(
                        bytes.len() == len && digest(&bytes) == *hash,
                        "corrupt chunk"
                    );
                    downloaded += len;
                    put(&part, &bytes)?;
                    bytes
                };
                full.extend(bytes);
            }
            full
        };
        pending.push((path, data.clone()));
        Ok(data)
    })?;
    for (path, data) in pending {
        put(&path, &data)?;
    }
    if let Some(sig) = sig {
        put(&root.join("signatures").join(&hash), sig)?;
    }
    put(&root.join("manifests").join(&hash), raw)?;
    println!("manifest_sha256={hash} cache_hits={hits}/{total} asset_bytes={downloaded}");
    p.plan.attach(move |a| {
        let path = root.join("objects").join(&a.sha256);
        if let Ok(data) = read(&path, a.size_bytes) {
            if data.len() == a.size_bytes && digest(&data) == a.sha256 {
                if let Ok(f) = fs::File::options().write(true).open(&path) {
                    let _ = f.set_modified(std::time::SystemTime::now());
                }
                return Ok(data);
            }
        }
        let data = if a.chunks.is_empty() {
            get(&a.path, a.size_bytes)?
        } else {
            let mut full = Vec::with_capacity(a.size_bytes);
            for hash in &a.chunks {
                let len = (a.size_bytes - full.len()).min(package::CHUNK);
                let part = root.join("chunks").join(hash);
                let data = if let Some(data) = read(&part, len)
                    .ok()
                    .filter(|v| v.len() == len && digest(v) == *hash)
                {
                    data
                } else {
                    let v = get(&format!("chunks/{hash}"), len)?;
                    ensure!(
                        v.len() == len && digest(&v) == *hash,
                        "corrupt streamed chunk"
                    );
                    put(&part, &v)?;
                    v
                };
                full.extend(data);
            }
            full
        };
        ensure!(
            data.len() == a.size_bytes && digest(&data) == a.sha256,
            "corrupt asset"
        );
        put(&path, &data)?;
        Ok(data)
    });
    Ok(p)
}
pub fn offline(hash: &str) -> Result<Package> {
    restore(hash, |_, signature| {
        ensure!(!signature.try_exists()?, "signed cache requires --key");
        Ok(())
    })
}
pub(super) fn restore(
    hash: &str,
    check: impl FnOnce(&[u8], &Path) -> Result<()>,
) -> Result<Package> {
    ensure!(valid_hash(hash), "expected lowercase manifest SHA-256");
    let root = root()?;
    let raw = read(&root.join("manifests").join(hash), MANIFEST)?;
    ensure!(digest(&raw) == hash, "corrupt cached manifest");
    check(&raw, &root.join("signatures").join(hash))?;
    let mut p = package::load(&raw, |_, size, key, _| {
        read(&root.join("objects").join(key), size)
    })?;
    p.plan
        .attach(move |a| read(&root.join("objects").join(&a.sha256), a.size_bytes));
    Ok(p)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loopback_only() {
        assert!(Origin::parse("http://127.0.0.1:8000/a/manifest.json").is_ok());
        for s in [
            "8080@host",
            "80/..",
            "80/%2e",
            "80/dir?x",
            "80/a\r\n",
            "0",
            "80//",
        ] {
            assert!(Origin::parse(&format!("http://127.0.0.1:{s}/manifest.json")).is_err());
        }
        assert!(Origin::parse("http://example.org:80/manifest.json").is_err());
    }
}
