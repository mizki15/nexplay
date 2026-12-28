use anyhow::{ensure, Context, Result};
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fs, io::Read, path::Path};

pub const MANIFEST: usize = 256 * 1024;
pub const CHUNK: usize = 256 * 1024;
const ASSETS: [(&str, &str, usize); 5] = [
    ("game.wasm", "wasm", 16 << 20),
    ("scene.json", "scene", 256 << 10),
    ("model.obj", "model", 8 << 20),
    ("texture.png", "texture", 8 << 20),
    ("sound.wav", "audio", 2 << 20),
];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Project {
    #[serde(default)]
    assets: Vec<String>,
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
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Asset {
    pub path: String,
    pub kind: String,
    pub size_bytes: usize,
    pub sha256: String,
    startup: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chunks: Vec<String>,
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
    pub files: Vec<Asset>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Scene {
    materials: Vec<[f32; 3]>,
}

pub struct Package {
    pub plan: super::stream::Plan,
    pub media: super::media::Media,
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
        matches!(m.schema_version, 1..=3) && m.abi_version == 1 && m.min_runtime <= version(),
        "unsupported runtime or ABI"
    );
    ensure!(
        ((m.schema_version == 1 && m.render_profile == "builtin_cube_v1" && m.files.len() == 2)
            || (m.schema_version == 2
                && m.render_profile == "media_v1"
                && (3..=5).contains(&m.files.len()))
            || (m.schema_version == 3
                && m.render_profile == "stream_v1"
                && (3..=37).contains(&m.files.len())))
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
    let names = m.files.iter().map(|a| a.path.as_str()).collect::<Vec<_>>();
    ensure!(
        names.contains(&"game.wasm")
            && names.contains(&"scene.json")
            && names.contains(&"model.obj") == names.contains(&"texture.png"),
        "missing required file"
    );
    let mut data: [Vec<u8>; 5] = Default::default();
    let mut plan = super::stream::Plan::default();
    for a in &m.files {
        if !a.startup && m.schema_version == 3 {
            plan.add(a.clone())?;
            continue;
        }
        let i = ASSETS
            .iter()
            .position(|v| v.0 == a.path)
            .context("unknown asset")?;
        let (path, kind, max) = ASSETS[i];
        let slot = &mut data[i];
        ensure!(slot.is_empty(), "duplicate asset");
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
    let model = (!data[2].is_empty())
        .then(|| super::media::mesh(&data[2], &data[3]))
        .transpose()?;
    let sound = (!data[4].is_empty())
        .then(|| super::media::wav(std::mem::take(&mut data[4])))
        .transpose()?;
    let mut worker =
        super::worker::Worker::compile(std::mem::take(&mut data[0]), scene.materials.len())?;
    if let Some(mesh) = &model {
        worker.max_entities = worker.max_entities.min(3_600_000 / mesh.vertices.len());
    }
    worker.sound = sound.is_some();
    plan.configure(&mut worker);
    Ok(Package {
        plan,
        title: m.title,
        media: super::media::Media::new(model, sound),
        worker,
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
    let mut p = load(&raw, |name, n, _, _| read(&path.with_file_name(name), n))?;
    let base = path.to_path_buf();
    p.plan
        .attach(move |a| read(&base.with_file_name(&a.path), a.size_bytes));
    println!("manifest_sha256={}", digest(&raw));
    Ok(p)
}
pub fn pack(src: &Path, out: &Path, chunked: bool) -> Result<()> {
    let project: Project = serde_json::from_slice(&read(&src.join("project.json"), MANIFEST)?)?;
    let mut data: [Vec<u8>; 5] = Default::default();
    let media = !project.assets.is_empty();
    let mut files = vec![];
    for (i, (path, _, max)) in ASSETS.into_iter().enumerate() {
        if i >= 2 && !project.assets.iter().any(|s| s == path) {
            continue;
        }
        data[i] = read(&src.join(path), max)?;
        files.push(Asset {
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
    }
    let mut extra = Vec::new();
    for name in &project.assets {
        if let Some((_, kind, max)) = super::stream::spec(name) {
            let bytes = read(&src.join(name), max)?;
            ensure!(
                extra.len() < 32
                    && extra
                        .iter()
                        .map(|(_, b): &(String, Vec<u8>)| b.len())
                        .sum::<usize>()
                        + bytes.len()
                        <= 192 << 20,
                "stream budget exceeded"
            );
            let a = Asset {
                path: name.clone(),
                kind: kind.into(),
                size_bytes: bytes.len(),
                sha256: digest(&bytes),
                startup: false,
                chunks: if chunked && bytes.len() > CHUNK {
                    bytes.chunks(CHUNK).map(digest).collect()
                } else {
                    vec![]
                },
            };
            super::stream::decode(&a, bytes.clone())?;
            files.push(a);
            extra.push((name.clone(), bytes));
        }
    }
    ensure!(
        files.len() == 2 + project.assets.len(),
        "unexpected or duplicate project asset"
    );
    let raw = serde_json::to_vec_pretty(&Manifest {
        schema_version: if !extra.is_empty() {
            3
        } else if media {
            2
        } else {
            1
        },
        game_id: project.game_id,
        game_version: project.game_version,
        title: project.title,
        min_runtime: version(),
        abi_version: 1,
        entry: Entry {
            wasm: ASSETS[0].0.into(),
            scene: ASSETS[1].0.into(),
        },
        render_profile: if !extra.is_empty() {
            "stream_v1"
        } else if media {
            "media_v1"
        } else {
            "builtin_cube_v1"
        }
        .into(),
        required_gpu_features: vec![],
        permissions: vec![],
        files,
    })?;
    load(&raw, |name, _, _, _| {
        Ok(data[ASSETS.iter().position(|v| v.0 == name).unwrap()].clone())
    })?;
    fs::create_dir(out).context("choose a new output directory under an existing parent")?;
    for (path, bytes) in ASSETS
        .into_iter()
        .map(|v| v.0.to_owned())
        .zip(data)
        .chain(extra)
    {
        if bytes.is_empty() {
            continue;
        }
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
