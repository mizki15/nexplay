//! Coordinate cleanup with live readers. Only hash-named regular files under
//! objects/ and chunks/ are eligible, never trust data or release metadata.
use super::{
    delivery, library,
    package::{self, digest, read, valid_hash, Manifest},
};
use anyhow::{ensure, Context, Result};
use std::{
    collections::HashSet,
    fs::{self, File},
    path::Path,
};

pub fn guard(exclusive: bool) -> Result<File> {
    let root = delivery::root()?;
    fs::create_dir_all(&root)?;
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join("access.lock"))?;
    if exclusive {
        lock.try_lock().context("cache in use")?;
    } else {
        lock.try_lock_shared()
            .context("cache maintenance in progress")?;
    }
    Ok(lock)
}
fn protected(root: &Path) -> Result<HashSet<String>> {
    let mut objects = HashSet::new();
    for hash in library::pins()? {
        ensure!(valid_hash(&hash), "invalid release pointer");
        let bytes = read(&root.join("manifests").join(&hash), package::MANIFEST)?;
        ensure!(digest(&bytes) == hash, "damaged pinned manifest");
        let manifest: Manifest = serde_json::from_slice(&bytes)?;
        objects.extend(manifest.files.into_iter().map(|a| a.sha256));
    }
    Ok(objects)
}

pub fn manage(args: &[&str]) -> Result<()> {
    let (verify, limit, dry) = match args {
        ["stats"] => (false, None, true),
        ["verify"] => (true, None, true),
        ["prune", "--max-mib", n] | ["prune", "--max-mib", n, "--dry-run"] => {
            let bytes = n
                .parse::<u64>()?
                .checked_mul(1 << 20)
                .context("capacity overflow")?;
            (false, Some(bytes), args.len() == 4)
        }
        _ => anyhow::bail!("cache stats | verify | prune --max-mib N [--dry-run]"),
    };
    let _lock = guard(limit.is_some())?;
    let root = delivery::root()?;
    let pins = protected(&root)?;
    let mut missing = pins.clone();
    let mut total = 0u64;
    let mut pinned = 0u64;
    let mut count = 0;
    let mut candidates = vec![];
    let mut bad = vec![];
    for kind in ["objects", "chunks"] {
        let dir = root.join(kind);
        if !dir.try_exists()? {
            continue;
        }
        ensure!(
            dir.canonicalize()?.parent() == Some(root.canonicalize()?.as_path()),
            "unexpected cache directory"
        );
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let hash = entry.file_name().to_string_lossy().into_owned();
            if !valid_hash(&hash) || !entry.file_type()?.is_file() {
                continue;
            }
            let info = entry.metadata()?;
            total += info.len();
            count += 1;
            if verify && !read(&entry.path(), 16 << 20).is_ok_and(|v| digest(&v) == hash) {
                bad.push(hash.clone());
            }
            if kind == "objects" && pins.contains(&hash) {
                pinned += info.len();
                missing.remove(&hash);
            } else {
                candidates.push((
                    kind == "objects",
                    info.modified()?,
                    entry.path(),
                    info.len(),
                ));
            }
        }
    }
    let mut after = total;
    if let Some(max) = limit {
        ensure!(
            missing.is_empty(),
            "missing installed assets; repair before pruning"
        );
        candidates.sort_unstable();
        for (_, _, path, n) in candidates {
            if after <= max {
                break;
            }
            if !dry {
                fs::remove_file(path)?;
            }
            after -= n;
        }
    }
    println!(
        "{}",
        serde_json::json!({"file_count":count,"bytes":total,"protected_bytes":pinned,
        "after_bytes":after,"dry_run":dry,"target_met":limit.is_none_or(|n|after<=n),"corrupt":bad,"missing":missing})
    );
    ensure!(
        !verify || (bad.is_empty() && missing.is_empty()),
        "cache verification failed"
    );
    Ok(())
}
