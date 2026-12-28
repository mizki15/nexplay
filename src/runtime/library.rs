//! One atomic release journal per trusted link. Cache files are never the activation flag.
use super::{
    delivery,
    package::{digest, read, valid_hash, Manifest, Package},
    secure,
    trust::{self, Binding},
};
use anyhow::{ensure, Context, Result};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
};

#[derive(Clone, Serialize, Deserialize)]
struct Release {
    hash: String,
    game: String,
    title: String,
    version: Version,
    signature: Vec<u8>,
}
#[derive(Serialize, Deserialize)]
struct State {
    current: Release,
    previous: Option<Release>,
    highest: Version,
}
impl Release {
    fn restore(&self, b: &Binding) -> Result<Package> {
        let p = delivery::restore(&self.hash, |raw, _| {
            secure::verify(&b.der, raw, &self.signature)?;
            let m: Manifest = serde_json::from_slice(raw)?;
            ensure!(
                m.game_id == self.game && m.game_version == self.version && m.title == self.title,
                "invalid local release metadata"
            );
            Ok(())
        })?;
        p.plan.check_cached()?;
        Ok(p)
    }
}
fn state(path: &Path) -> Result<Option<State>> {
    if !path.try_exists()? {
        return Ok(None);
    }
    Ok(Some(serde_json::from_slice(&read(path, 16384)?)?))
}
struct Entry {
    b: Binding,
    path: PathBuf,
    _lock: File,
    state: Option<State>,
}
impl Entry {
    fn open(id: &str) -> Result<Self> {
        let b = trust::binding(id)?;
        trust::active(&b.der)?;
        let dir = trust::root()?.join("library");
        fs::create_dir_all(&dir)?;
        let path = dir.join(id);
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path.with_extension("lock"))?;
        file.try_lock().context("library item busy")?;
        Ok(Self {
            b,
            state: state(&path)?,
            path,
            _lock: file,
        })
    }
    fn commit(&mut self, next: State) -> Result<()> {
        trust::active(&self.b.der)?;
        let bytes = serde_json::to_vec(&next)?;
        ensure!(bytes.len() <= 16384, "release journal too large");
        delivery::put(&self.path, &bytes)?;
        self.state = Some(next);
        Ok(())
    }
    fn update(&mut self) -> Result<Package> {
        let mut candidate = None;
        let mut trial = secure::download(
            &self.b.url,
            &self.b.der,
            self.b.ca.as_deref(),
            |raw, sig| {
                let m: Manifest = serde_json::from_slice(raw)?;
                ensure!(m.game_version.to_string().len() <= 96, "version too long");
                let hash = digest(raw);
                if let Some(old) = &self.state {
                    ensure!(old.current.game == m.game_id, "unexpected game id");
                    ensure!(
                        old.current.hash == hash
                            || m.game_version.cmp_precedence(&old.highest).is_gt(),
                        "older or conflicting release"
                    );
                }
                candidate = Some(Release {
                    hash,
                    version: m.game_version,
                    title: m.title,
                    game: m.game_id,
                    signature: sig.to_vec(),
                });
                Ok(())
            },
        )?;
        let next = candidate.context("missing signed release")?;
        if self
            .state
            .as_ref()
            .is_some_and(|s| s.current.hash == next.hash)
        {
            println!("current={}", next.version);
            return Ok(trial);
        }
        // Only a fresh worker gets to run the user's actual session.
        trial.plan.verify()?;
        trial.worker.initialize()?;
        for tick in 0..60 {
            trial
                .worker
                .step(tick, 0)
                .with_context(|| format!("trial tick {tick}"))?;
        }
        drop(trial);
        let ready = next.restore(&self.b)?;
        let previous = self.state.as_ref().map(|s| s.current.clone());
        let version = next.version.clone();
        self.commit(State {
            highest: version.clone(),
            current: next,
            previous,
        })?;
        println!("activated={version}");
        Ok(ready)
    }
    fn rollback(&mut self) -> Result<Package> {
        let s = self.state.as_ref().context("not installed")?;
        let old = s.previous.as_ref().context("no previous release")?.clone();
        let ready = old.restore(&self.b)?;
        let version = old.version.clone();
        self.commit(State {
            current: old,
            previous: None,
            highest: s.highest.clone(),
        })?;
        println!("rollback={version}");
        Ok(ready)
    }
    fn installed(&mut self) -> Result<Package> {
        let s = self.state.as_ref().context("not installed")?;
        match s.current.restore(&self.b) {
            Ok(p) => {
                println!("installed={}", s.current.version);
                Ok(p)
            }
            Err(e) if s.previous.is_some() => {
                eprintln!("invalid current release: {e:#}");
                self.rollback()
            }
            Err(e) => Err(e),
        }
    }
}
pub fn launch(id: &str) -> Result<Package> {
    let mut entry = Entry::open(id)?;
    match entry.update() {
        Ok(p) => Ok(p),
        Err(e) if entry.state.is_some() => {
            eprintln!("update failed; reverting to verified local release: {e:#}");
            println!("fallback=true");
            entry.installed().context("rollback failed")
        }
        Err(e) => Err(e),
    }
}
pub fn installed(id: &str) -> Result<Package> {
    Entry::open(id)?.installed()
}
pub(super) fn pins() -> Result<Vec<String>> {
    let dir = trust::root()?.join("library");
    let mut hashes = vec![];
    if dir.try_exists()? {
        for item in fs::read_dir(dir)? {
            let item = item?;
            if !valid_hash(&item.file_name().to_string_lossy()) {
                continue;
            }
            if let Some(s) = state(&item.path())? {
                hashes.push(s.current.hash);
                if let Some(old) = s.previous {
                    hashes.push(old.hash);
                }
            }
        }
    }
    Ok(hashes)
}
fn list() -> Result<()> {
    let root = trust::root()?;
    let dir = root.join("links");
    let mut items = vec![];
    if dir.try_exists()? {
        for item in fs::read_dir(dir)? {
            let id = item?.file_name().to_string_lossy().into_owned();
            if !valid_hash(&id) {
                continue;
            }
            let b = trust::binding(&id)?;
            let s = state(&root.join("library").join(&id))?;
            let current = s.as_ref().map(|s| &s.current);
            let key = digest(&b.der);
            items.push(
                serde_json::json!({"id":id,"url":b.url,"key":key,"revoked":trust::revoked(&key)?,
 "title":current.map(|r|&r.title),"version":current.map(|r|&r.version),
 "previous":s.as_ref().and_then(|s|s.previous.as_ref()).map(|r|&r.version)}),
            );
        }
    }
    println!("{}", serde_json::to_string(&items)?);
    Ok(())
}
pub fn manage(args: &[&str]) -> Result<()> {
    match args {
        ["list"] => list(),
        ["update", id] => Entry::open(id)?.update()?.plan.verify(),
        ["rollback", id] => Entry::open(id)?.rollback().map(drop),
        _ => anyhow::bail!("library list | library update ID | library rollback ID"),
    }
}
