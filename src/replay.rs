use super::*;
use serde_json::json;
use web_time::Instant;

#[cfg_attr(target_arch = "wasm32", wasm_bindgen::prelude::wasm_bindgen)]
pub struct Replay {
    start: Option<Instant>,
    warmup: u32,
    duration: u32,
    samples: Vec<(u32, f64)>,
    unfocused: u32,
    timeouts: u32,
    simulated: u32,
    physics_ms: f64,
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen::prelude::wasm_bindgen)]
impl Replay {
    pub fn begin(warmup: u32, duration: u32) -> Self {
        assert!((1..=120000).contains(&duration));
        Self {
            start: None,
            warmup,
            duration,
            samples: Vec::with_capacity(40000),
            unfocused: 0,
            timeouts: 0,
            simulated: 0,
            physics_ms: 0.,
        }
    }
    #[cfg(target_arch = "wasm32")]
    pub fn step(&mut self, viewer: &mut crate::web::Viewer, active: bool) -> Option<String> {
        self.frame(&mut viewer.0, &viewer.1, active)
    }
}

impl Replay {
    pub fn frame(
        &mut self,
        scene: &mut Scene,
        surface: &Surface<'_>,
        active: bool,
    ) -> Option<String> {
        let start = *self.start.get_or_insert_with(Instant::now);
        let elapsed = || start.elapsed().as_secs_f64() * 1000. - self.warmup as f64;
        let t = elapsed();
        if t < 0. {
            scene.present(surface, 0);
            return None;
        }
        if !active {
            self.unfocused += 1;
        }
        let tick = (t * 0.06) as u32;
        if scene.world.as_ref().is_some_and(|w| w.player.is_some()) && self.simulated <= tick {
            let before = elapsed();
            while self.simulated <= tick {
                scene.player_tick(self.simulated);
                self.simulated += 1;
            }
            self.physics_ms += elapsed() - before;
        }
        if !scene.present(surface, tick) {
            self.timeouts += 1;
            return None;
        }
        let end = elapsed();
        self.samples.push((tick, end));
        if end - self.samples[0].1 < self.duration as f64 {
            return None;
        }
        let out = resolution(scene.output_height);
        Some(
            json!({"player_ticks":self.simulated,"physics_ms":self.physics_ms,"samples":self.samples,"gpu":scene.info,"height":scene.size.height,
      "width":scene.size.width,"lod":scene.world.as_ref().map(|w|w.mode),"surface":[out.width,out.height],"unfocused":self.unfocused,"timeouts":self.timeouts,
      "duration_ms":self.duration,"warmup_ms":self.warmup})
            .to_string(),
        )
    }
}
