use super::{
    glb, media,
    package::{digest, valid_hash, Asset, CHUNK},
};
use anyhow::{ensure, Context, Result};
use std::sync::{
    mpsc::{self, Receiver, TryRecvError},
    Arc,
};

pub enum Resource {
    Mesh(u32, nexplay::TexturedMesh),
    Clip(u32, Arc<[u8]>),
}
pub fn spec(name: &str) -> Option<(u32, &'static str, usize)> {
    for id in 2..=17 {
        if name == format!("mesh-{id}.glb") {
            return Some((id, "glb", 16 << 20));
        }
        if name == format!("sound-{id}.wav") {
            return Some((id, "audio", 2 << 20));
        }
    }
    None
}
pub fn decode(a: &Asset, data: Vec<u8>) -> Result<Resource> {
    ensure!(
        data.len() == a.size_bytes && digest(&data) == a.sha256,
        "stream integrity failure"
    );
    ensure!(
        a.chunks.is_empty() || data.chunks(CHUNK).map(digest).eq(a.chunks.iter().cloned()),
        "chunk index mismatch"
    );
    let (id, kind, _) = spec(&a.path).context("asset name")?;
    if kind == "glb" {
        Ok(Resource::Mesh(id, glb::decode(&data)?))
    } else {
        Ok(Resource::Clip(id, media::wav(data)?))
    }
}
type Source = Box<dyn Fn(&Asset) -> Result<Vec<u8>> + Send>;
#[derive(Default)]
pub struct Plan {
    items: Vec<Asset>,
    source: Option<Source>,
}
impl Plan {
    pub fn add(&mut self, a: Asset) -> Result<()> {
        let (_, kind, max) = spec(&a.path).context("unknown deferred asset")?;
        ensure!(
            a.kind == kind
                && (1..=max).contains(&a.size_bytes)
                && valid_hash(&a.sha256)
                && (a.chunks.is_empty()
                    || (a.chunks.len() == a.size_bytes.div_ceil(CHUNK)
                        && a.chunks.iter().all(|s| valid_hash(s)))),
            "invalid stream metadata"
        );
        ensure!(
            !self.items.iter().any(|v| v.path == a.path)
                && self.items.iter().map(|i| i.size_bytes).sum::<usize>() + a.size_bytes
                    <= 192 << 20,
            "duplicate asset or package too large"
        );
        self.items.push(a);
        Ok(())
    }
    pub fn configure(&self, w: &mut super::worker::Worker) {
        for a in &self.items {
            let (id, kind, _) = spec(&a.path).unwrap();
            if kind == "glb" {
                w.world.mesh_mask |= 1 << id;
                w.max_entities = w.max_entities.min(nexplay::protocol::STREAM_ENTITIES);
            } else {
                w.world.audio_mask |= 1 << id;
            }
        }
    }
    pub fn attach(&mut self, f: impl Fn(&Asset) -> Result<Vec<u8>> + Send + 'static) {
        if !self.items.is_empty() {
            self.source = Some(Box::new(f));
        }
    }
    pub fn demand(self) -> Result<Demand> {
        let (jobs, requests) = mpsc::sync_channel::<Key>(1);
        let (tx, rx) = mpsc::sync_channel(1);
        if !self.items.is_empty() {
            let get = self.source.context("no asset provider")?;
            std::thread::Builder::new()
                .name("nxp-demand".into())
                .spawn(move || {
                    while let Ok(key) = requests.recv() {
                        let result = self
                            .items
                            .iter()
                            .find(|a| Key::from_asset(a) == key)
                            .context("undeclared asset")
                            .and_then(|a| {
                                get(a)
                                    .and_then(|bytes| decode(a, bytes))
                                    .with_context(|| a.path.clone())
                            });
                        if tx.send(result).is_err() {
                            break;
                        }
                    }
                })?;
        }
        Ok(Demand {
            jobs,
            loader: Loader { rx, left: 0 },
        })
    }
    pub fn start(self) -> Result<Loader> {
        let (tx, rx) = mpsc::sync_channel(1);
        let left = self.items.len();
        if left > 0 {
            let get = self.source.context("no asset provider")?;
            std::thread::Builder::new()
                .name("nxp-assets".into())
                .spawn(move || {
                    for a in self.items {
                        let result = get(&a)
                            .and_then(|bytes| decode(&a, bytes))
                            .with_context(|| a.path);
                        let failed = result.is_err();
                        if tx.send(result).is_err() || failed {
                            break;
                        }
                    }
                })?;
        }
        Ok(Loader { rx, left })
    }
    pub fn check_cached(&self) -> Result<()> {
        if let Some(get) = &self.source {
            for a in &self.items {
                let bytes = get(a)?;
                ensure!(
                    bytes.len() == a.size_bytes && digest(&bytes) == a.sha256,
                    "corrupt cached asset"
                );
            }
        }
        Ok(())
    }
    pub fn verify(&mut self) -> Result<()> {
        let mut loader = std::mem::take(self).start()?;
        while loader.left != 0 {
            loader.receive(true)?;
        }
        Ok(())
    }
}
pub struct Loader {
    rx: Receiver<Result<Resource>>,
    pub left: usize,
}
impl Loader {
    pub fn receive(&mut self, wait: bool) -> Result<Option<Resource>> {
        if self.left == 0 {
            return Ok(None);
        }
        let result = if wait {
            self.rx.recv().context("asset loader stopped")?
        } else {
            match self.rx.try_recv() {
                Ok(v) => v,
                Err(TryRecvError::Empty) => return Ok(None),
                Err(_) => anyhow::bail!("asset loader stopped"),
            }
        };
        self.left -= 1;
        Ok(Some(result?))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Mesh(u32),
    Clip(u32),
}
impl Key {
    fn from_asset(a: &Asset) -> Self {
        let (id, kind, _) = spec(&a.path).unwrap();
        if kind == "glb" {
            Self::Mesh(id)
        } else {
            Self::Clip(id)
        }
    }
}
pub struct Demand {
    jobs: mpsc::SyncSender<Key>,
    loader: Loader,
}
impl Demand {
    pub fn request(&mut self, key: Key) -> Result<()> {
        ensure!(self.loader.left == 0, "busy asset worker");
        self.jobs.try_send(key).context("asset request failed")?;
        self.loader.left = 1;
        Ok(())
    }
    pub fn poll(&mut self) -> Result<Option<Resource>> {
        self.loader.receive(false)
    }
    pub fn busy(&self) -> bool {
        self.loader.left != 0
    }
}
