use anyhow::{ensure, Context, Result};
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fs, io::Read, path::Path};

pub const MANIFEST: usize = 256 * 1024;
pub const CHUNK: usize = 256 * 1024;
const ASSETS: [(&str, &str, usize); 2] = [
    ("game.wasm", "wasm", 16 << 20),
    ("scene.json", "scene", 256 << 10),
];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Project {
    pub game_id: String,
    pub game_version: Version,
    pub title: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    wasm: String,
    scene: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Asset {
    path: String,
    kind: String,
    size_bytes: usize,
    sha256: String,
    startup: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    chunks: Vec<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Manifest {
    schema_version: u32,
    pub game_id: String,
    pub game_version: Version,
    pub title: String,
    min_runtime: Version,
    abi_version: u32,
    entry: Entry,
    render_profile: String,
    required_gpu_features: Vec<String>,
    permissions: Vec<String>,
    files: [Asset; 2],
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Scene {
    materials: Vec<[f32; 3]>,
}

pub struct Package {
    pub title: String,
    pub materials: Vec<[f32; 3]>,
    pub worker: super::worker::Worker,
}
pub fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
pub fn read(path: &Path, max: usize) -> Result<Vec<u8>> {
    let mut data = vec![];
    let file = fs::File::open(path).with_context(|| path.display().to_string())?;
    ensure!(file.metadata()?.is_file(), "expected regular file");
    file.take(max as u64 + 1).read_to_end(&mut data)?;
    ensure!(data.len() <= max, "{} exceeds size limit", path.display());
    Ok(data)
}
fn version() -> Version {
    env!("CARGO_PKG_VERSION").parse().unwrap()
}
pub fn load(
    manifest: &[u8],
    mut fetch: impl FnMut(&str, usize, &str, &[String]) -> Result<Vec<u8>>,
) -> Result<Package> {
    ensure!(manifest.len() <= MANIFEST, "manifest too large");
    let m: Manifest = serde_json::from_slice(manifest).context("manifest.json")?;
    ensure!(
        m.schema_version == 1 && m.abi_version == 1 && m.min_runtime <= version(),
        "unsupported runtime or ABI"
    );
    ensure!(
        m.render_profile == "builtin_cube_v1"
            && m.required_gpu_features.is_empty()
            && m.permissions.is_empty(),
        "unsupported profile, features or permissions"
    );
    ensure!(
        m.entry.wasm == ASSETS[0].0 && m.entry.scene == ASSETS[1].0,
        "unsupported entry"
    );
    ensure!(
        !m.title.trim().is_empty()
            && m.title.len() <= 128
            && !m.title.chars().any(char::is_control),
        "invalid title"
    );
    ensure!(
        m.game_id.len() <= 96
            && m.game_id.contains('.')
            && m.game_id.split('.').all(|part| !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')),
        "invalid game_id"
    );
    let mut data = [vec![], vec![]];
    for (slot, (path, kind, max)) in data.iter_mut().zip(ASSETS) {
        let a = m
            .files
            .iter()
            .find(|a| a.path == path)
            .context("missing required file")?;
        ensure!(
            a.kind == kind
                && a.startup
                && (1..=max).contains(&a.size_bytes)
                && valid_hash(&a.sha256),
            "invalid metadata for {path}"
        );
        ensure!(
            a.chunks.is_empty()
                || (a.chunks.len() == a.size_bytes.div_ceil(CHUNK)
                    && a.chunks.iter().all(|s| valid_hash(s))),
            "invalid chunk index"
        );
        *slot = fetch(path, a.size_bytes, &a.sha256, &a.chunks)?;
        ensure!(
            a.chunks.is_empty() || slot.chunks(CHUNK).map(digest).eq(a.chunks.iter().cloned()),
            "chunk index mismatch"
        );
        ensure!(
            slot.len() == a.size_bytes && digest(slot) == a.sha256,
            "size or SHA-256 mismatch for {path}"
        );
    }
    let scene: Scene = serde_json::from_slice(&data[1]).context("scene.json")?;
    ensure!(
        (1..=256).contains(&scene.materials.len())
            && scene
                .materials
                .iter()
                .flatten()
                .all(|v| (0.0..=1.0).contains(v)),
        "invalid palette"
    );
    Ok(Package {
        title: m.title,
        worker: super::worker::Worker::compile(
            std::mem::take(&mut data[0]),
            scene.materials.len(),
        )?,
        materials: scene.materials,
    })
}
pub fn valid_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
pub fn local(path: &Path) -> Result<Package> {
    let raw = read(path, MANIFEST)?;
    let p = load(&raw, |name, n, _, _| read(&path.with_file_name(name), n))?;
    println!("manifest_sha256={}", digest(&raw));
    Ok(p)
}
pub fn pack(src: &Path, out: &Path, chunked: bool) -> Result<()> {
    let project: Project = serde_json::from_slice(&read(&src.join("project.json"), MANIFEST)?)?;
    let mut data = [vec![], vec![]];
    for (slot, (path, _, max)) in data.iter_mut().zip(ASSETS) {
        *slot = read(&src.join(path), max)?;
    }
    let files = std::array::from_fn(|i| Asset {
        path: ASSETS[i].0.into(),
        kind: ASSETS[i].1.into(),
        size_bytes: data[i].len(),
        sha256: digest(&data[i]),
        startup: true,
        chunks: if chunked && data[i].len() > CHUNK {
            data[i].chunks(CHUNK).map(digest).collect()
        } else {
            vec![]
        },
    });
    let raw = serde_json::to_vec_pretty(&Manifest {
        schema_version: 1,
        game_id: project.game_id,
        game_version: project.game_version,
        title: project.title,
        min_runtime: version(),
        abi_version: 1,
        entry: Entry {
            wasm: ASSETS[0].0.into(),
            scene: ASSETS[1].0.into(),
        },
        render_profile: "builtin_cube_v1".into(),
        required_gpu_features: vec![],
        permissions: vec![],
        files,
    })?;
    load(&raw, |name, _, _, _| {
        Ok(data[usize::from(name == ASSETS[1].0)].clone())
    })?;
    fs::create_dir(out).context("choose a new output directory under an existing parent")?;
    for ((path, _, _), bytes) in ASSETS.into_iter().zip(data) {
        if chunked && bytes.len() > CHUNK {
            let dir = out.join("chunks");
            fs::create_dir_all(&dir)?;
            for chunk in bytes.chunks(CHUNK) {
                fs::write(dir.join(digest(chunk)), chunk)?;
            }
        }
        fs::write(out.join(path), bytes)?;
    }
    fs::write(out.join("manifest.json"), &raw)?;
    println!("manifest_sha256={}", digest(&raw));
    Ok(())
}
