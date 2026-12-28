//! Signed distribution. Trust anchors come from the caller, never from the server.
use super::package::{read, Package, MANIFEST};
use anyhow::{ensure, Context, Result};
use reqwest::{blocking::Client, redirect::Policy, Certificate, StatusCode, Url};
use ring::signature::{UnparsedPublicKey, ED25519};
use std::{io::Read, path::Path, time::Duration};

pub fn public_key(der: &[u8]) -> Result<&[u8]> {
    // RFC 8410 SubjectPublicKeyInfo for Ed25519 with absent parameters.

    let public = der
        .strip_prefix(b"\x30\x2a\x30\x05\x06\x03\x2b\x65\x70\x03\x21\x00")
        .filter(|k| k.len() == 32)
        .context("expected Ed25519 public key in DER format")?;
    Ok(public)
}
pub(super) fn verify(der: &[u8], raw: &[u8], sig: &[u8]) -> Result<()> {
    super::trust::active(der)?;
    UnparsedPublicKey::new(&ED25519, public_key(der)?)
        .verify(raw, sig)
        .map_err(|_| anyhow::anyhow!("invalid manifest signature"))
}

pub fn endpoint(value: &str) -> Result<Url> {
    let url = Url::parse(value)?;
    ensure!(
        url.scheme() == "https"
            && url.host().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && url.path().ends_with("/manifest.json"),
        "expected HTTPS manifest URL without credentials, query or fragment"
    );
    Ok(url)
}

pub fn online(url: &str, key: &Path, ca: Option<&Path>) -> Result<Package> {
    let der = read(key, 44)?;
    let pem = ca.map(|p| read(p, 65536)).transpose()?;
    download(url, &der, pem.as_deref(), |_, _| Ok(()))
}
pub fn download(
    url: &str,
    key: &[u8],
    ca: Option<&[u8]>,
    check: impl FnOnce(&[u8], &[u8]) -> Result<()>,
) -> Result<Package> {
    super::trust::active(key)?;
    let url = endpoint(url)?;
    let mut builder = Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(20));
    if let Some(path) = ca {
        let cert = Certificate::from_pem(path)?;
        builder = builder
            .tls_built_in_root_certs(false)
            .add_root_certificate(cert);
    }
    let client = builder.build()?;
    let get = move |name: &str, max: usize| -> Result<Vec<u8>> {
        let target = url.join(name)?;
        ensure!(target.origin() == url.origin(), "origin mismatch");
        let res = client
            .get(target)
            .send()
            .with_context(|| format!("HTTPS GET {name}"))?;
        ensure!(
            res.status() == StatusCode::OK,
            "GET {name} returned {}",
            res.status()
        );
        ensure!(
            !res.headers().contains_key("content-encoding")
                && res.content_length().is_none_or(|n| n <= max as u64),
            "unsupported encoding or oversize response"
        );
        let mut data = vec![];
        res.take(max as u64 + 1).read_to_end(&mut data)?;
        ensure!(data.len() <= max, "oversize response");
        Ok(data)
    };
    let raw = get("manifest.json", MANIFEST)?;
    let sig = get("manifest.sig", 64)?;
    verify(key, &raw, &sig)?;
    check(&raw, &sig)?;
    super::delivery::cache(&raw, Some(&sig), get)
}
pub fn cached(hash: &str, key: &Path) -> Result<Package> {
    let der = read(key, 44)?;
    super::trust::active(&der)?;
    super::delivery::restore(hash, |raw, path| verify(&der, raw, &read(path, 64)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_endpoint() {
        assert!(endpoint("https://example.org/dir/manifest.json").is_ok());
        for url in [
            "http://127.0.0.1:8000/manifest.json",
            "https://a:b@example.org/manifest.json",
            "https://example.org/manifest.json?token",
            "https://example.org/other.json",
        ] {
            assert!(endpoint(url).is_err());
        }
    }
}
