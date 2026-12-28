//! Host-owned decoding. No file names from OBJ or guest memory are resolved.
use anyhow::{ensure, Context, Result};
use nexplay::TexturedMesh;
use std::{io::Cursor, sync::Arc};

fn coords<const N: usize>(parts: &mut std::str::SplitWhitespace<'_>) -> Result<[f32; N]> {
    let mut v = [0f32; N];
    for n in &mut v {
        *n = parts.next().context("missing coordinate")?.parse()?;
        ensure!(n.is_finite() && n.abs() <= 10000., "invalid coordinate");
    }
    ensure!(parts.next().is_none(), "extra coordinate");
    Ok(v)
}
fn index<T: Copy>(s: &str, list: &[T]) -> Result<T> {
    let i = s
        .parse::<usize>()?
        .checked_sub(1)
        .context("OBJ index starts at one")?;
    list.get(i).copied().context("OBJ index out of range")
}

fn geometry(obj: &[u8]) -> Result<Vec<[f32; 8]>> {
    let mut pos = vec![];
    let mut uv = vec![];
    let mut out = vec![];
    for line in std::str::from_utf8(obj)?.lines() {
        let mut parts = line.split('#').next().unwrap().split_whitespace();
        match parts.next() {
            None => continue,
            Some("v") => pos.push(coords::<3>(&mut parts)?),
            Some("vt") => uv.push(coords::<2>(&mut parts)?),
            Some("o" | "s" | "g") => continue,
            Some("f") => {
                for _ in 0..3 {
                    let (p, t) = parts
                        .next()
                        .context("short face")?
                        .split_once('/')
                        .context("missing UV")?;
                    let [x, y, z] = index(p, &pos)?;
                    let [u, v] = index(t, &uv)?;
                    out.push([x, y, z, 1., u, 1. - v, 0., 0.]);
                }
                ensure!(parts.next().is_none(), "triangulate OBJ first");
            }
            _ => anyhow::bail!("unsupported OBJ directive"),
        }
        ensure!(
            pos.len() <= 100000 && uv.len() <= 100000 && out.len() <= 300000,
            "mesh budget exceeded"
        );
    }
    ensure!(!out.is_empty(), "empty mesh");
    Ok(out)
}

pub fn mesh(obj: &[u8], png: &[u8]) -> Result<TexturedMesh> {
    let vertices = geometry(obj).context("model.obj")?;
    textured(vertices, png)
}
pub(super) fn textured(vertices: Vec<[f32; 8]>, png: &[u8]) -> Result<TexturedMesh> {
    let decoder = png::Decoder::new(Cursor::new(png));
    let mut reader = decoder.read_info().context("texture.png")?;
    let info = reader.info();
    let (width, height) = (info.width, info.height);
    ensure!(
        (1..=2048).contains(&width)
            && (1..=2048).contains(&height)
            && info.animation_control.is_none()
            && info.bit_depth == png::BitDepth::Eight
            && matches!(info.color_type, png::ColorType::Rgb | png::ColorType::Rgba),
        "expected RGB8 or RGBA8 PNG up to 2048x2048"
    );
    let mut rgba = vec![0; reader.output_buffer_size().context("PNG too large")?];
    let frame = reader.next_frame(&mut rgba)?;
    if frame.color_type == png::ColorType::Rgb {
        rgba = rgba
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|[r, g, b]| [*r, *g, *b, 255])
            .collect();
    }
    ensure!(
        rgba.len() == width as usize * height as usize * 4,
        "invalid pixel count"
    );
    Ok(TexturedMesh {
        vertices,
        width,
        height,
        rgba,
    })
}

pub fn wav(bytes: Vec<u8>) -> Result<Arc<[u8]>> {
    ensure!(
        bytes.len() > 44
            && &bytes[..4] == b"RIFF"
            && &bytes[8..16] == b"WAVEfmt "
            && &bytes[36..40] == b"data",
        "expected canonical WAV"
    );
    let word = |i| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
    let half = |i| u16::from_le_bytes(bytes[i..i + 2].try_into().unwrap()) as u32;
    let align = half(22) * 2;
    let rate = word(24);
    ensure!(
        word(4) as usize == bytes.len() - 8
            && word(16) == 16
            && half(20) == 1
            && matches!(align, 2 | 4)
            && (8000..=48000).contains(&rate)
            && word(28) == rate * align
            && half(32) == align
            && half(34) == 16
            && word(40) as usize == bytes.len() - 44
            && word(40).is_multiple_of(align)
            && word(40) <= 10 * rate * align,
        "invalid PCM WAV"
    );
    Ok(bytes.into())
}

#[derive(Default)]
pub struct Media {
    pub model: Option<TexturedMesh>,
    pub sound: Option<Arc<[u8]>>,
    pub clips: std::collections::BTreeMap<u32, Arc<[u8]>>,
    playback: Option<std::thread::JoinHandle<()>>,
}
impl Media {
    pub fn new(model: Option<TexturedMesh>, sound: Option<Arc<[u8]>>) -> Self {
        Self {
            model,
            sound,
            clips: Default::default(),
            playback: None,
        }
    }
    pub fn play(&mut self, id: u32) {
        let Some(sound) = (if id == 1 {
            self.sound.clone()
        } else {
            self.clips.get(&id).cloned()
        }) else {
            return;
        };
        if self.playback.as_ref().is_some_and(|h| !h.is_finished()) {
            return;
        }
        self.playback = Some(std::thread::spawn(move || {
            #[cfg(windows)]
            {
                #[link(name = "winmm")]
                extern "system" {
                    fn PlaySoundW(data: *const u8, module: usize, flags: u32) -> i32;
                }
                // SND_MEMORY | SND_NODEFAULT, synchronous. The Arc lives through the call.
                let ok = unsafe { PlaySoundW(sound.as_ptr(), 0, 0x0004 | 0x0002) };
                if ok == 0 {
                    eprintln!("audio unavailable");
                } else {
                    println!("audio_played=true");
                }
            }
            #[cfg(not(windows))]
            drop(sound);
        }));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_mesh() {
        for obj in [
            "mtllib bad",
            "v NaN 0 0",
            "f 0/1 1/1 1/1",
            "v 0 0 0\nvt 1 0\nf 1/1 1/1 1/2",
        ] {
            assert!(geometry(obj.as_bytes()).is_err());
        }
    }
    #[test]
    fn invalid_audio() {
        for n in [0, 43, 44, 120] {
            assert!(wav(vec![0; n]).is_err());
        }
    }
}
