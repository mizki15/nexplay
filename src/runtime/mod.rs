mod cache;
#[cfg(windows)]
mod container;
mod delivery;
mod glb;
mod guest;
mod library;
mod media;
mod pacing;
mod package;
mod probe;
mod residency;
mod secure;
mod stream;
mod trust;
mod vram;
mod worker;
use anyhow::{ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::path::Path;
pub use worker::serve;

pub struct Session {
    pub title: String,
    _cache: Option<std::fs::File>,
    guest: worker::Worker,
    materials: Vec<[f32; 3]>,
    media: media::Media,
    next: u32,
    credit: f64,
    loader: Option<stream::Loader>,
    pool: Option<residency::Pool>,
    samples: Vec<[usize; 5]>,
    limits: Vec<usize>,
    costs: Vec<serde_json::Value>,
    profile: Option<std::path::PathBuf>,
    start: std::time::Instant,
    first: Option<f64>,
    ready: Option<f64>,
    frames: Vec<f64>,
    meter: vram::Meter,
    minimum_ms: f64,
    pending_sound: Option<u32>,
}
impl Session {
    pub fn wants_timing(&self) -> bool {
        self.guest.world.mesh_mask != 0
            && self
                .pool
                .as_ref()
                .is_some_and(|p| p.pacing.feedback != pacing::Feedback::Present)
    }
    pub fn init_timing(&mut self, scene: &nexplay::Scene) {
        if self.wants_timing() {
            let timer = nexplay::StreamTimer::new(scene);
            if timer.is_none() {
                eprintln!("Encoder timestamps unavailable, using present intervals");
            }
            self.pool.as_mut().unwrap().timer = timer;
        }
    }
    pub fn timer(&mut self) -> Option<&mut nexplay::StreamTimer> {
        self.pool.as_mut()?.timer.as_mut()
    }
    pub fn presented(&mut self) -> Result<bool> {
        let ms = self.start.elapsed().as_secs_f64() * 1000.;
        self.first.get_or_insert(ms);
        if let Some(pool) = &mut self.pool {
            if self.profile.is_some() {
                self.limits.push(pool.pacing.limit);
            }
            pool.pacing.presented(ms, pool.stats[0]);
        }
        if self.pool.as_ref().is_none_or(|p| p.ready) {
            self.ready.get_or_insert(ms);
        }
        if let Some(path) = &self.profile {
            self.frames.push(ms);
            if let Some(pool) = &self.pool {
                self.samples.push(pool.stats);
            }
            if let Some(v) = self.meter.sample() {
                self.meter.samples.push(v);
            }
            if self.ready.is_some_and(|t| ms >= t + 1200.) && ms >= self.minimum_ms {
                let result = serde_json::json!({"first_ms":self.first,"ready_ms":self.ready,"presents_ms":self.frames,"local_usage_budget":self.meter.samples,"stream":self.samples,"upload_limits":self.limits,"cost_ms":self.costs});
                use std::io::Write;
                std::fs::File::create_new(path)?.write_all(result.to_string().as_bytes())?;
                return Ok(true);
            }
        }
        Ok(false)
    }
    pub fn advance(&mut self, dt: f64, keys: u32, scene: &mut nexplay::Scene) -> Result<()> {
        if self.first.is_none() && self.frames.is_empty() {
            self.meter
                .init(scene.info()["adapter"].as_str().unwrap_or(""));
        }
        if let Some(pool) = &mut self.pool {
            if let Some(timer) = &mut pool.timer {
                for c in timer.poll(scene) {
                    pool.pacing.observe(c);
                    if self.profile.is_some() {
                        self.costs.push(serde_json::json!([
                            c.frame,
                            c.bytes,
                            c.cpu_draw,
                            c.cpu_copy,
                            c.gpu_draw,
                            c.gpu_copy,
                            timer.current.frame
                        ]));
                    }
                }
            }
        }
        let mut uploaded = false;
        if let Some(mut loader) = self.loader.take() {
            while let Some(resource) = loader.receive(true)? {
                match resource {
                    stream::Resource::Mesh(id, mesh) => {
                        scene.upload_mesh(id, &mesh);
                        uploaded = true;
                    }
                    stream::Resource::Clip(id, wav) => {
                        self.media.clips.insert(id, wav);
                        if self.pending_sound == Some(id) {
                            self.media.play(id);
                            self.pending_sound = None;
                        }
                    }
                }
            }
        }
        self.credit += dt.min(0.1) * 60.;
        let stepped = self.credit >= 1.;
        while self.credit >= 1. {
            self.guest
                .step(self.next, keys)
                .with_context(|| format!("tick {}", self.next))?;
            if self.guest.world.audio_requested {
                let id = self.guest.world.audio_id;
                self.pending_sound = None;
                if id > 1 && !self.media.clips.contains_key(&id) {
                    self.pending_sound = Some(id);
                } else {
                    self.media.play(id);
                }
            }
            self.next = self.next.wrapping_add(1);
            self.credit -= 1.;
        }
        if let Some(pool) = &mut self.pool {
            uploaded |= pool.frame(
                scene,
                &self.guest.world,
                &mut self.media,
                &mut self.pending_sound,
            )?;
        }
        if !stepped && !uploaded {
            return Ok(());
        }
        let start = std::time::Instant::now();
        scene.package_frame(
            &self.guest.world,
            &self.materials,
            self.media.model.as_ref(),
        );
        if let Some(t) = self.timer() {
            t.current.cpu_draw = start.elapsed().as_secs_f64() * 1000.;
        }
        Ok(())
    }
}
pub fn cli(args: &[String], height: u32) -> Result<Option<Session>> {
    let start = std::time::Instant::now();
    let args = args.iter().map(String::as_str).collect::<Vec<_>>();
    let lock = matches!(args.first(), Some(&"run" | &"open" | &"library"))
        .then(|| cache::guard(false))
        .transpose()?;
    let (package, opts, trust) = match args.as_slice() {
        ["open", link] => {
            let id = link
                .strip_prefix("nexplay://launch/")
                .context("invalid NEXPLAY link")?;
            (library::launch(id)?, &[][..], "signed")
        }
        ["open", ..] => anyhow::bail!("expected exactly one NEXPLAY link"),
        ["keys", rest @ ..] => {
            trust::manage(rest)?;
            return Ok(None);
        }
        ["run", "--registered", id, opts @ ..] => (library::launch(id)?, opts, "signed"),
        ["cache", rest @ ..] => {
            cache::manage(rest)?;
            return Ok(None);
        }
        ["library", rest @ ..] => {
            library::manage(rest)?;
            return Ok(None);
        }
        ["run", "--installed", id, opts @ ..] => (library::installed(id)?, opts, "signed"),
        ["sandbox-check"] => {
            probe::check()?;
            return Ok(None);
        }
        ["pack", src, "--out", out] | ["pack", src, "--out", out, "--chunks"] => {
            package::pack(Path::new(src), Path::new(out), args.len() == 5)?;
            return Ok(None);
        }
        ["validate", path] => {
            let mut p = package::local(Path::new(path))?;
            p.plan.verify()?;
            println!("valid {}", p.title);
            return Ok(None);
        }
        ["run", "--url", url, "--key", key, "--ca", ca, opts @ ..] => (
            secure::online(url, Path::new(key), Some(Path::new(ca)))?,
            opts,
            "signed",
        ),
        ["run", "--url", url, "--key", key, opts @ ..] => {
            (secure::online(url, Path::new(key), None)?, opts, "signed")
        }
        ["run", "--cached", hash, "--key", key, opts @ ..] => {
            (secure::cached(hash, Path::new(key))?, opts, "signed")
        }
        ["run", "--manifest", path, "--dev", opts @ ..] => {
            (package::local(Path::new(path))?, opts, "dev")
        }
        ["run", "--url", url, "--dev", opts @ ..] => (delivery::online(url)?, opts, "dev"),
        ["run", "--cached", hash, "--dev", opts @ ..] => (delivery::offline(hash)?, opts, "dev"),
        _ => anyhow::bail!(concat!(
            "usage: pack DIR --out NEW_DIR | validate MANIFEST | ",
            "run (--manifest PATH | --url URL | --cached SHA256) ",
            "(--dev | --key DER [--ca PEM]) [--ticks N [--capture FILE]]"
        )),
    };
    let mut profile = None;
    let (ticks, capture) = match opts {
        ["--profile", path] => {
            profile = Some(std::path::PathBuf::from(path));
            (None, None)
        }
        [] => (None, None),
        ["--ticks", n] => (Some(n.parse::<u32>()?), None),
        ["--ticks", n, "--capture", path] => (Some(n.parse::<u32>()?), Some(path)),
        _ => anyhow::bail!("expected --ticks N [--capture FILE]"),
    };

    let mut guest = package.worker;
    guest.start()?;
    if let Some(n) = ticks {
        let mut loader = package.plan.start()?;
        ensure!(n > 0, "ticks must be positive");
        let mut hash = Sha256::new();
        let start = std::time::Instant::now();
        for t in 0..n {
            hash.update(guest.step(t, 0).with_context(|| format!("tick {t}"))?);
        }
        println!(
            "ticks={n} entities={} elapsed_ms={:.3} output_sha256={:x}",
            guest.world.instances().len(),
            start.elapsed().as_secs_f64() * 1000.,
            hash.finalize()
        );
        if let Some(path) = capture {
            let mut scene =
                pollster::block_on(nexplay::Scene::at(&nexplay::instance(), None, height));
            while let Some(asset) = loader.receive(true)? {
                if let stream::Resource::Mesh(id, mesh) = asset {
                    scene.upload_mesh(id, &mesh);
                }
            }
            scene.package_frame(
                &guest.world,
                &package.materials,
                package.media.model.as_ref(),
            );
            let pixels = pollster::block_on(scene.capture(0));
            use std::io::Write;
            std::fs::File::create_new(path)?.write_all(&pixels)?;
            println!("{}", scene.info());
        }
        while loader.left != 0 {
            loader.receive(true)?;
        }
        return Ok(None);
    }
    let (loader, pool) =
        if std::env::var_os("NEXPLAY_EAGER").as_deref() == Some(std::ffi::OsStr::new("1")) {
            (Some(package.plan.start()?), None)
        } else {
            (None, Some(residency::Pool::new(package.plan.demand()?)))
        };
    Ok(Some(Session {
        pool,
        samples: vec![],
        limits: vec![],
        costs: vec![],
        _cache: lock,
        loader,
        profile,
        start,
        first: None,
        ready: None,
        frames: vec![],
        meter: Default::default(),
        minimum_ms: std::env::var("NEXPLAY_PROFILE_MS")
            .ok()
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or_default() as f64,
        pending_sound: None,

        title: format!("[{trust}] {}", package.title),
        materials: package.materials,
        media: package.media,
        guest,
        next: 0,
        credit: 1.,
    }))
}
