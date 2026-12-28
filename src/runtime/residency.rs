//! Render-thread policy. Only the worker reads and decodes package data.
use super::{
    media::Media,
    stream::{Demand, Key, Resource},
};
use anyhow::Result;
use nexplay::{protocol::World, Scene, Upload};

fn setting(name: &str, default: usize, min: usize, max: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(default)
        .clamp(min, max)
}

#[derive(Default, Clone, Copy)]
struct Slot {
    bytes: usize,
    resident: bool,
    idle: usize,
}

fn ranked(world: &World) -> Vec<usize> {
    let eye = world
        .camera
        .map_or(glam::Vec3::new(9., 8., 12.), |m| m.w_axis.truncate());
    let mut distance = [f32::INFINITY; 18];
    for e in world.instances().filter(|e| e.mesh > 1) {
        let d = eye.distance_squared(e.transform.w_axis.truncate());
        let v = &mut distance[e.mesh as usize];
        *v = v.min(d);
    }
    let mut ids: Vec<_> = (2..18).filter(|&i| distance[i].is_finite()).collect();
    ids.sort_unstable_by(|&a, &b| distance[a].total_cmp(&distance[b]).then(a.cmp(&b)));
    ids
}

// Unknown sizes get one decode. Remember rejected sizes to avoid retry loops.
fn select(ids: &[usize], slots: &[Slot; 18], mut free: usize) -> Vec<usize> {
    ids.iter()
        .copied()
        .filter(|&i| {
            if slots[i].bytes > free {
                return false;
            }
            free -= slots[i].bytes;
            true
        })
        .collect()
}

pub struct Pool {
    demand: Demand,
    slots: [Slot; 18],
    pending: Option<(usize, Upload)>,
    budget: usize,
    pub pacing: super::pacing::Pacing,
    pub timer: Option<nexplay::StreamTimer>,
    ttl: usize,
    clip_idle: [usize; 18],
    pub ready: bool,
    pub stats: [usize; 5],
}

impl Pool {
    pub fn new(demand: Demand) -> Self {
        Self {
            demand,
            slots: Default::default(),
            pending: None,
            budget: setting("NEXPLAY_VRAM_MIB", 128, 1, 1024) << 20,
            pacing: super::pacing::Pacing::configured(),
            timer: None,
            ttl: setting("NEXPLAY_IDLE_FRAMES", 30, 0, 3600),
            clip_idle: [0; 18],
            ready: false,
            stats: [0; 5],
        }
    }
    pub fn frame(
        &mut self,
        scene: &mut Scene,
        world: &World,
        media: &mut Media,
        sound: &mut Option<u32>,
    ) -> Result<bool> {
        let ids = ranked(world);
        let mut changed = false;
        for (i, s) in self.slots.iter_mut().enumerate() {
            s.idle = if ids.contains(&i) {
                0
            } else {
                s.idle.saturating_add(1)
            };
        }
        media.clips.retain(|&id, _| {
            let idle = &mut self.clip_idle[id as usize];
            *idle = if world.audio_requested && world.audio_id == id {
                0
            } else {
                idle.saturating_add(1)
            };
            *idle <= self.ttl
        });
        let mut decoded = None;
        if self.pending.is_none() {
            match self.demand.poll()? {
                Some(Resource::Mesh(id, mesh)) => {
                    self.slots[id as usize].bytes = mesh.stream_bytes();
                    decoded = Some((id as usize, mesh));
                }
                Some(Resource::Clip(id, clip)) => {
                    media.clips.insert(id, clip);
                    self.clip_idle[id as usize] = 0;
                    if *sound == Some(id) {
                        media.play(id);
                        *sound = None;
                    }
                }
                None => {}
            }
        }
        let wanted = select(&ids, &self.slots, self.budget);
        if self
            .pending
            .as_ref()
            .is_some_and(|(i, _)| !wanted.contains(i))
        {
            self.pending = None;
        }
        // Reserve the complete target set including in-flight allocations first.
        let mut used: usize = wanted.iter().map(|&i| self.slots[i].bytes).sum();
        let mut idle: Vec<_> = (2..18)
            .filter(|&i| self.slots[i].resident && !wanted.contains(&i))
            .collect();
        idle.sort_unstable_by_key(|&i| self.slots[i].idle);
        for i in idle {
            let slot = &mut self.slots[i];
            if slot.idle > 0 && slot.idle <= self.ttl && used + slot.bytes <= self.budget {
                used += slot.bytes;
            } else {
                scene.release_mesh(i as u32);
                slot.resident = false;
                changed = true;
            }
        }
        if let Some((i, mesh)) = decoded {
            if wanted.contains(&i) {
                self.pending = Some((i, scene.begin_upload(mesh)));
            }
        }
        let mut sent = 0;
        if let Some((_, upload)) = &mut self.pending {
            let (bytes, done) = if let Some(timer) = &mut self.timer {
                timer.upload(scene, upload, self.pacing.limit)
            } else {
                scene.step_upload(upload, self.pacing.limit)
            };
            sent = bytes;
            if done {
                let (i, u) = self.pending.take().unwrap();
                scene.finish_upload(i as u32, u);
                self.slots[i].resident = true;
                changed = true;
            }
        }
        let next = wanted
            .iter()
            .copied()
            .find(|&i| !self.slots[i].resident && self.pending.as_ref().is_none_or(|p| p.0 != i));
        if !self.demand.busy() {
            if let Some(id) = *sound {
                self.demand.request(Key::Clip(id))?;
            } else if let Some(i) = next {
                self.demand.request(Key::Mesh(i as u32))?;
            }
        }
        self.ready = !self.demand.busy() && self.pending.is_none();
        let mut bytes = 0;
        let mut mask = 0;
        for (i, s) in self.slots.iter().enumerate() {
            if s.resident {
                mask |= 1 << i;
            }
            if s.resident || self.pending.as_ref().is_some_and(|p| p.0 == i) {
                bytes += s.bytes;
            }
        }
        debug_assert!(bytes <= self.budget);
        self.stats = [
            sent,
            bytes,
            mask,
            ids.len() - wanted.len(),
            ids.iter().fold(0, |m, i| m | (1 << i)),
        ];
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn priority_and_rejection() {
        let mut slots = [Slot::default(); 18];
        slots[2].bytes = 10;
        slots[3].bytes = 8;
        slots[4].bytes = 2;
        assert_eq!(select(&[3, 2, 4], &slots, 10), [3, 4]);
        assert_eq!(select(&[2, 3, 4], &slots, 10), [2]);
        assert_eq!(select(&[2, 3, 4, 5], &slots, 1), [5]);
    }
}
