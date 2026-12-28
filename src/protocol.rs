//! NXP ABI v1. The host owns all entity state. No Rust layout crosses the ABI.
use glam::{Mat4, Quat, Vec3};
use std::collections::BTreeMap;

pub const MAX_BYTES: usize = 8 + 4096 * 64;
pub const STREAM_ENTITIES: usize = 24;
pub const MAX_ENTITIES: usize = 100_000;

#[derive(Clone, Copy)]
pub struct Entity {
    pub transform: Mat4,
    pub material: u32,
    pub mesh: u32,
}

#[derive(Default)]
pub struct World {
    entities: BTreeMap<u32, Entity>,
    pub mesh_mask: u32,
    pub audio_mask: u32,
    pub audio_id: u32,
    pub audio_requested: bool,
    pub camera: Option<Mat4>,
}

pub fn input(buttons: u32) -> [u8; 32] {
    let mut bytes = [0; 32];
    bytes[..4].copy_from_slice(&buttons.to_le_bytes());
    let axis =
        |plus: u32, minus: u32| ((buttons >> plus) & 1) as f32 - ((buttons >> minus) & 1) as f32;
    bytes[12..16].copy_from_slice(&axis(2, 3).to_le_bytes());
    bytes[16..20].copy_from_slice(&axis(0, 1).to_le_bytes());
    bytes[20..24].copy_from_slice(&(1f32 / 60.).to_le_bytes());
    bytes
}

impl World {
    pub fn instances(&self) -> impl ExactSizeIterator<Item = &Entity> {
        self.entities.values()
    }

    // Mesh 1 is the built-in cube. Materials are one-based scene palette indices.
    pub fn apply(&mut self, bytes: &[u8], materials: usize) -> Result<(), &'static str> {
        self.apply_with_assets(bytes, materials, false, MAX_ENTITIES)
    }
    pub fn apply_with_assets(
        &mut self,
        bytes: &[u8],
        materials: usize,
        sound: bool,
        max_entities: usize,
    ) -> Result<(), &'static str> {
        let mut audio = 0;
        if !(8..=MAX_BYTES).contains(&bytes.len()) {
            return Err("invalid command buffer size");
        }
        let n = u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize;
        if n > 4096 || 8 + 64 * n != bytes.len() || bytes[4..8] != [0; 4] {
            return Err("invalid command header");
        }
        let mut pending = BTreeMap::new();
        let mut camera = self.camera;
        let mut count = self.entities.len();
        for record in bytes[8..].as_chunks::<64>().0 {
            let words = std::array::from_fn::<_, 16, _>(|i| {
                u32::from_le_bytes(record[i * 4..i * 4 + 4].try_into().unwrap())
            });
            let [op, id, mesh, flags, ..] = words;
            if op == 5 {
                if !(if id == 1 {
                    sound
                } else {
                    id < 32 && self.audio_mask & (1 << id) != 0
                }) || audio != 0
                    || words[2..].iter().any(|v| *v != 0)
                {
                    return Err("invalid audio request");
                }
                audio = id;
                continue;
            }
            if flags != 0 || words[15] != 0 || (id == 0) != (op == 4) {
                return Err("invalid flags or entity id");
            }
            let prev = pending
                .get(&id)
                .copied()
                .unwrap_or_else(|| self.entities.get(&id).copied());
            if op == 3 {
                if prev.is_none() || words[2..].iter().any(|x| *x != 0) {
                    return Err("invalid despawn");
                }
                pending.insert(id, None);
                count -= 1;
                continue;
            }
            let material = words[14];
            if op != 1 && (mesh != 0 || material != 0) {
                return Err("unexpected asset id");
            }
            let f = words.map(f32::from_bits);
            let pos = Vec3::from_slice(&f[4..7]);
            let scale = Vec3::from_slice(&f[7..10]);
            let rot = Quat::from_slice(&f[10..14]);
            if !pos.is_finite()
                || pos.abs().max_element() > 100_000.
                || !rot.is_finite()
                || (rot.length_squared() - 1.).abs() > 0.001
            {
                return Err("invalid pose");
            }
            if op == 4 {
                if words[7..10] != [0; 3] {
                    return Err("camera scale must be zero");
                }
                camera = Some(Mat4::from_rotation_translation(rot.normalize(), pos));
                continue;
            }
            if !scale.is_finite() || scale.min_element() < 0.0001 || scale.max_element() > 1000. {
                return Err("invalid scale");
            }
            let mat = match op {
                1 if prev.is_none()
                    && (mesh == 1 || (mesh < 32 && self.mesh_mask & (1 << mesh) != 0))
                    && material > 0
                    && material as usize <= materials =>
                {
                    count += 1;
                    if count > max_entities {
                        return Err("entity budget exceeded");
                    }
                    material
                }
                2 => prev.ok_or("unknown transform target")?.material,
                _ => return Err("unknown command, duplicate entity or undeclared asset"),
            };
            pending.insert(
                id,
                Some(Entity {
                    transform: Mat4::from_scale_rotation_translation(scale, rot.normalize(), pos),
                    material: mat,
                    mesh: prev.map_or(mesh, |p| p.mesh),
                }),
            );
        }
        for (id, next) in pending {
            if let Some(e) = next {
                self.entities.insert(id, e);
            } else {
                self.entities.remove(&id);
            }
        }
        self.camera = camera;
        self.audio_requested = audio != 0;
        self.audio_id = audio;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_asset_commands_are_atomic() {
        let mut world = World::default();
        let mut sound = [0; 16];
        sound[0] = 5;
        sound[1] = 1;
        assert!(world.apply(&batch(&[sound]), 1).is_err());
        assert!(world
            .apply_with_assets(&batch(&[sound, sound]), 1, true, 1)
            .is_err());
        assert!(!world.audio_requested);
        assert!(world
            .apply_with_assets(&batch(&[cmd(1, 1), cmd(1, 2)]), 1, true, 1)
            .is_err());
        assert_eq!(world.instances().len(), 0);
        world
            .apply_with_assets(&batch(&[sound]), 1, true, 1)
            .unwrap();
        assert!(world.audio_requested);
        world.apply_with_assets(&batch(&[]), 1, true, 1).unwrap();
        assert!(!world.audio_requested);
    }
    fn cmd(op: u32, id: u32) -> [u32; 16] {
        let mut w = [0; 16];
        w[0] = op;
        w[1] = id;
        if op == 1 {
            w[2] = 1;
            w[14] = 1;
        }
        if op != 3 {
            w[13] = 1f32.to_bits();
        }
        if op == 1 || op == 2 {
            w[7..10].fill(1f32.to_bits());
        }
        w
    }
    fn batch(cmds: &[[u32; 16]]) -> Vec<u8> {
        [cmds.len() as u32, 0]
            .into_iter()
            .chain(cmds.iter().flatten().copied())
            .flat_map(u32::to_le_bytes)
            .collect()
    }
    #[test]
    fn transitions_and_rollback() {
        let mut w = World::default();
        let spawn = cmd(1, 7);
        assert!(w.apply(&batch(&[cmd(4, 0), spawn, spawn]), 1).is_err());
        assert!(w.camera.is_none() && w.entities.is_empty());
        w.apply(&batch(&[spawn, cmd(2, 7), cmd(3, 7), spawn]), 1)
            .unwrap();
        let mut bad = cmd(2, 7);
        bad[4] = f32::NAN.to_bits();
        assert!(w.apply(&batch(&[bad]), 1).is_err());
        assert!(w.apply(&batch(&[cmd(3, 7), cmd(2, 7)]), 1).is_err());
        assert_eq!(w.instances().len(), 1);
        assert!(w.apply(&[0; 7], 1).is_err());
        assert!(w.apply(&[255; 8], 1).is_err());
        assert!(w.apply(&batch(&[cmd(1, 8)]), 0).is_err());
    }
}
