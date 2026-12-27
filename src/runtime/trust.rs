//! The launcher resolves an immutable local binding, never remote key material.
use super::{
    package::{digest, read, valid_hash, Package},
    secure,
};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    url: String,
    der: Vec<u8>,
    ca: Option<Vec<u8>>,
}
fn root() -> Result<PathBuf> {
    let path = PathBuf::from(std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA")?);
    ensure!(path.is_absolute(), "absolute account directory required");
    Ok(path.join("NEXPLAY/trust-v1"))
}
fn revoked(id: &str) -> Result<bool> {
    Ok(root()?.join("revoked").join(id).try_exists()?)
}
pub fn active(der: &[u8]) -> Result<()> {
    secure::public_key(der)?;
    ensure!(!revoked(&digest(der))?, "publisher key revoked");
    Ok(())
}
fn binding(id: &str) -> Result<Binding> {
    ensure!(valid_hash(id), "invalid launch identifier");
    let raw = read(&root()?.join("links").join(id), 300_000).context("unregistered launch link")?;
    ensure!(digest(&raw) == id, "altered launch binding");
    Ok(serde_json::from_slice(&raw)?)
}
pub fn launch(id: &str) -> Result<Package> {
    let b = binding(id)?;
    secure::download(&b.url, &b.der, b.ca.as_deref())
}
fn describe(id: &str, b: &Binding) -> Result<()> {
    let key = digest(&b.der);
    let status = if revoked(&key)? { "revoked" } else { "active" };
    println!(
        "key={key} status={status} url={}\nnexplay://launch/{id}",
        b.url
    );
    Ok(())
}
fn register(key: &str, url: &str, ca: Option<&str>) -> Result<()> {
    let der = read(Path::new(key), 44)?;
    active(&der)?;
    let ca = ca.map(|p| read(Path::new(p), 65536)).transpose()?;
    if let Some(pem) = &ca {
        reqwest::Certificate::from_pem(pem)?;
    }
    let b = Binding {
        url: secure::endpoint(url)?.to_string(),
        der,
        ca,
    };
    let raw = serde_json::to_vec(&b)?;
    let id = digest(&raw);
    let dir = root()?.join("links");
    fs::create_dir_all(&dir)?;
    let path = dir.join(&id);
    if !path.try_exists()? {
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        let mut file = fs::File::create_new(&tmp)?;
        file.write_all(&raw)?;
        file.sync_all()?;
        drop(file);
        fs::rename(tmp, path)?;
    }
    describe(&id, &binding(&id)?)
}
pub fn manage(args: &[&str]) -> Result<()> {
    match args {
        ["add", key, url] => register(key, url, None),
        ["add", key, url, "--ca", ca] => register(key, url, Some(ca)),
        ["list"] => {
            let dir = root()?.join("links");
            if dir.try_exists()? {
                for item in fs::read_dir(dir)? {
                    let id = item?.file_name().to_string_lossy().into_owned();
                    if valid_hash(&id) {
                        describe(&id, &binding(&id)?)?;
                    }
                }
            }
            Ok(())
        }
        ["revoke", hash] => {
            let id = hash.to_ascii_lowercase();
            ensure!(valid_hash(&id), "expected public key SHA-256");
            fs::create_dir_all(root()?.join("revoked").join(&id))?;
            println!("revoked={id}");
            Ok(())
        }
        _ => {
            anyhow::bail!("keys add DER HTTPS_URL [--ca PEM] | keys list | keys revoke KEY_SHA256")
        }
    }
}
