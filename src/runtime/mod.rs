#[cfg(windows)]
mod container;
mod delivery;
mod guest;
mod library;
mod media;
mod package;
mod probe;
mod secure;
mod trust;
mod worker;
use anyhow::{ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::path::Path;
pub use worker::serve;

pub struct Session {
    pub title: String,
    guest: worker::Worker,
    materials: Vec<[f32; 3]>,
    media: media::Media,
    next: u32,
    credit: f64,
}
impl Session {
    pub fn advance(&mut self, dt: f64, keys: u32, scene: &mut nexplay::Scene) -> Result<()> {
        self.credit += dt.min(0.1) * 60.;
        if self.credit < 1. {
            return Ok(());
        }
        while self.credit >= 1. {
            self.guest
                .step(self.next, keys)
                .with_context(|| format!("tick {}", self.next))?;
            if self.guest.world.audio_requested {
                self.media.play();
            }
            self.next = self.next.wrapping_add(1);
            self.credit -= 1.;
        }
        scene.package_frame(
            &self.guest.world,
            &self.materials,
            self.media.model.as_ref(),
        );
        Ok(())
    }
}
pub fn cli(args: &[String], height: u32) -> Result<Option<Session>> {
    let args = args.iter().map(String::as_str).collect::<Vec<_>>();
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
            println!("valid {}", package::local(Path::new(path))?.title);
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
    let (ticks, capture) = match opts {
        [] => (None, None),
        ["--ticks", n] => (Some(n.parse::<u32>()?), None),
        ["--ticks", n, "--capture", path] => (Some(n.parse::<u32>()?), Some(path)),
        _ => anyhow::bail!("expected --ticks N [--capture FILE]"),
    };
    let mut guest = package.worker;
    guest.start()?;
    if let Some(n) = ticks {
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
        return Ok(None);
    }
    Ok(Some(Session {
        title: format!("[{trust}] {}", package.title),
        materials: package.materials,
        media: package.media,
        guest,
        next: 0,
        credit: 1.,
    }))
}
