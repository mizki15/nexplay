use super::*;
use futures_channel::oneshot;
use serde_json::{json, Value};
use web_time::Instant;

pub const TICKS: [u32; 3] = [0, 600, 1800];

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.
}

impl Scene {
    fn target(&self) -> Texture {
        texture(
            &self.device,
            self.size,
            COLOR,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        )
    }
    pub(super) fn staging(&self, size: u64) -> Buffer {
        self.device.create_buffer(&BufferDescriptor {
            label: None,
            size,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        })
    }
    pub(super) async fn mapped(&self, b: &Buffer) {
        let (tx, rx) = oneshot::channel();
        b.slice(..).map_async(MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        #[cfg(not(target_arch = "wasm32"))]
        self.device.poll(Maintain::Wait);
        rx.await.unwrap().unwrap();
    }

    pub async fn capture(&self, tick: u32) -> Vec<u8> {
        let target = self.target();
        let b = self.staging((self.size.width * self.size.height * 4) as u64);
        let mut enc = self.encode(tick, &target.create_view(&Default::default()));
        copy(&mut enc, &target, &b, self.size);
        self.queue.submit([enc.finish()]);
        self.mapped(&b).await;
        let pixels = b.slice(..).get_mapped_range().to_vec();
        b.unmap();
        pixels
    }

    pub async fn bench(&self, frames: u32, warmup_ms: u32) -> Value {
        self.trial(frames, warmup_ms, 2, true, false).await
    }

    pub async fn diagnose(&self, frames: u32, warmup: u32, rounds: u32) -> Value {
        assert!((1..=5).contains(&rounds) && (32..=2000).contains(&frames));
        let supported = self.device.features().contains(Features::TIMESTAMP_QUERY);
        let mut trials = vec![];
        // One full warmup for the suite. Rotate order across rounds.
        self.bench(2, warmup).await;
        let mut cases = vec![
            ("sync2", 2, true, false),
            ("sync32", 32, true, false),
            ("empty2", 2, false, false),
        ];
        if supported {
            cases.extend([("gpu2", 2, true, true), ("gpu32", 32, true, true)]);
        }
        for round in 0..rounds {
            for &(name, batch, draw, timing) in &cases {
                let mut trial = self.trial(frames, 0, batch, draw, timing).await;
                trial["case"] = json!(name);
                trial["round"] = json!(round + 1);
                trials.push(trial);
            }
            cases.rotate_left(1);
        }
        json!({"trials":trials,"suite_warmup_ms":warmup,"timestamp_supported":supported})
    }

    /// Compare all batchings against a single instanced draw on this adapter.
    pub async fn checked_capture(&mut self, objects: u32, tick: u32) -> Vec<u8> {
        self.configure_draws(objects, 1);
        let pixels = self.capture(tick).await;
        for (n, d) in CASES {
            if n == objects && d > 1 {
                self.configure_draws(n, d);
                assert!(
                    pixels == self.capture(tick).await,
                    "batching changed pixels at tick {tick}: {n}/{d}"
                );
            }
        }
        pixels
    }

    pub async fn fixed_capture(&mut self, draws: &[u32], tick: u32) -> Vec<u8> {
        self.configure_draws(10000, 1);
        let reference = self.capture(tick).await;
        for &d in draws {
            self.configure_draws(10000, d);
            assert!(
                reference == self.capture(tick).await,
                "draw partition {d} changed tick {tick}"
            );
        }
        reference
    }

    pub async fn cull_capture(&mut self, n: u32, p: u32, tick: u32) -> Vec<u8> {
        self.visibility(n, p, Path::Direct);
        let reference = self.capture(tick).await;
        for path in [Path::Indirect, Path::Culled] {
            self.visibility(n, p, path);
            let test = self.capture(tick).await;
            self.check_visible().await;
            assert!(
                test == reference,
                "{n} objects, {p}%, tick {tick}, {path:?}: image changed"
            );
        }
        reference
    }

    pub async fn alpine_scan(&mut self, frames: u32, warm: u32, plan: Vec<u32>) -> Value {
        assert!((32..=2000).contains(&frames) && (1..=18).contains(&plan.len()));
        self.alpine(2);
        let triangles = self.world.as_ref().unwrap().triangles;
        self.trial(32, warm, 32, true, false).await;
        let timed = self.device.features().contains(Features::TIMESTAMP_QUERY);
        let mut trials = vec![];
        for mode in plan {
            self.alpine(mode);
            let mut run = self.profile(frames, 32, timed).await;
            run["mode"] = json!(mode);
            trials.push(run);
        }
        json!({"warmup_ms":warm,"mesh_triangles":triangles,"gpu":self.info,"trials":trials})
    }

    pub async fn cull_scan(&mut self, frames: u32, warm: u32, plan: &[[u32; 3]]) -> Value {
        assert!((32..=2000).contains(&frames) && (1..=128).contains(&plan.len()));
        let timed = self.device.features().contains(Features::TIMESTAMP_QUERY);
        self.visibility(plan[0][0], 50, Path::Culled);
        self.trial(32, warm, 32, true, false).await;
        let mut trials = Vec::new();
        for &[n, p, variant] in plan {
            let mode = Path::variant(variant);
            self.visibility(n, p, mode);
            let mut trial = self.profile(frames, 32, timed).await;
            self.check_visible().await;
            trial["scene_objects"] = json!(n);
            trial["percent"] = json!(p);
            trial["path"] = json!(format!("{mode:?}"));
            trials.push(trial);
        }
        json!({"trials":trials,"warmup_ms":warm,"gpu":self.info})
    }

    pub async fn batch_scan(&mut self, frames: u32, warmup: u32, plan: &[[u32; 2]]) -> Value {
        assert!((32..=2000).contains(&frames) && (1..=200).contains(&plan.len()));
        let timed = self.device.features().contains(Features::TIMESTAMP_QUERY);
        self.configure_draws(10000, 100);
        self.trial(32, warmup, 32, true, false).await;
        let mut trials = Vec::new();
        for &[draws, interval] in plan {
            assert!((1..=1000).contains(&draws) && matches!(interval, 2 | 32 | 128));
            self.configure_draws(10000, draws);
            trials.push(self.profile(frames, interval, timed).await);
        }
        json!({"warmup_ms":warmup,"trials":trials,"gpu":self.info})
    }

    async fn profile(&self, frames: u32, interval: u32, timed: bool) -> Value {
        let mut run = self.trial(frames, 0, interval, true, false).await;
        if timed {
            // Keep query overhead out of throughput and CPU measurements.
            let mut profile = self.trial(frames.min(256), 0, interval, true, true).await;
            if self.world.is_some() {
                run["lod_counts"] = profile["lod_counts"].take();
            }
            run["pass_ms"] = profile["gpu_ms"].take();
            run["span_ms"] = profile["span_ms"].take();
            run["compute_ms"] = profile["compute_ms"].take();
        }
        run
    }

    pub async fn sweep(&mut self, frames: u32, warmup: u32, round: u32) -> Value {
        assert!((32..=2000).contains(&frames));
        let timed = self.device.features().contains(Features::TIMESTAMP_QUERY);
        self.configure_draws(4000, 4000);
        self.trial(32, warmup, 32, true, false).await;
        let mut cases = CASES;
        cases.rotate_left((round as usize * 2) % CASES.len());
        let mut trials = vec![];
        for (objects, draws) in cases {
            self.configure_draws(objects, draws);
            trials.push(self.profile(frames, 32, timed).await);
        }
        json!({"round":round,"warmup_ms":warmup,"trials":trials,"gpu":self.info})
    }

    async fn trial(
        &self,
        frames: u32,
        warmup_ms: u32,
        batch: u32,
        draw: bool,
        timing: bool,
    ) -> Value {
        assert!(frames > 0 && frames <= 100_000 && warmup_ms <= 120_000);
        let target = self.target();
        let view = target.create_view(&Default::default());
        let fence = self.staging(4);
        let mut issue_ms = Vec::new();
        if self.load.objects > 100 {
            issue_ms.reserve(frames as usize);
        }
        let mut rows = Vec::with_capacity(frames as usize);
        let timer = timing.then(|| timing::Timings::new(self, frames.max(batch)));
        let world_compute = self.world.as_ref().is_some_and(|w| w.mode != 0);
        let counters =
            (timing && world_compute).then(|| self.staging(u64::from(frames.max(batch)) * 60));
        let compute_timer = (timing
            && (world_compute
                || self
                    .culling
                    .as_ref()
                    .is_some_and(|c| c.mode == Path::Culled)))
        .then(|| timing::Timings::new(self, frames.max(batch)));
        let warm = Instant::now();
        let mut warm_frames = 0;
        let elapsed = loop {
            let measuring = warm_frames > 0 && ms(warm) >= warmup_ms as f64;
            let start = Instant::now();
            let count = if measuring { frames } else { batch };
            for tick in 0..count {
                let end_pair = tick % 2 == 1 || tick + 1 == count;
                let t = Instant::now();
                let (mut enc, issue) = if draw {
                    // Cover the whole camera track in the shorter timestamp run.
                    let camera_tick = if self.world.is_some() {
                        tick * 2000 / count
                    } else {
                        tick
                    };
                    self.encode_timed(
                        camera_tick,
                        &view,
                        timer.as_ref().map(|q| &q.queries),
                        compute_timer.as_ref().map(|q| &q.queries),
                    )
                } else {
                    (self.device.create_command_encoder(&Default::default()), 0.)
                };
                if let (Some(read), Some(w)) = (&counters, &self.world) {
                    enc.copy_buffer_to_buffer(&w.args, 0, read, u64::from(tick) * 60, 60);
                }
                if let Some(q) = &compute_timer {
                    q.resolve(&mut enc, tick);
                }
                if let Some(q) = &timer {
                    q.resolve(&mut enc, tick);
                }
                // Last submission in each pair copies one color sample to a reusable
                // staging buffer. Mapping it waits for completion on both platforms.
                if end_pair {
                    copy(
                        &mut enc,
                        &target,
                        &fence,
                        Extent3d {
                            width: 1,
                            height: 1,
                            depth_or_array_layers: 1,
                        },
                    );
                }
                let command = enc.finish();
                let encode = ms(t);
                let t = Instant::now();
                self.queue.submit([command]);
                let submit = ms(t);
                // Keep the same number of copies and submits at every batch size.
                let wait = if (tick + 1).is_multiple_of(batch) || tick + 1 == count {
                    let t = Instant::now();
                    self.mapped(&fence).await;
                    fence.unmap();
                    ms(t)
                } else {
                    0.
                };
                if measuring {
                    if self.load.objects > 100 {
                        issue_ms.push(issue);
                    }
                    rows.push([encode, submit, wait]);
                }
            }
            if measuring {
                break ms(start);
            }
            warm_frames += count;
        };
        let mut gpu_ms = None;
        let mut compute_ms = None;
        let mut span_ms = None;
        if let Some(q) = timer {
            let render = q.ticks(self).await;
            gpu_ms = Some(q.durations(&render, &render));
            if let Some(c) = compute_timer {
                let compute = c.ticks(self).await;
                compute_ms = Some(c.durations(&compute, &compute));
                span_ms = Some(c.durations(&compute, &render));
            }
        }
        if let Some(world) = &self.world {
            let mut counts = vec![];
            if let Some(read) = counters {
                self.mapped(&read).await;
                let bytes = read.slice(..).get_mapped_range();
                for group in bytes.as_chunks::<60>().0.iter().take(frames as usize) {
                    let values = [4, 24, 44]
                        .map(|i| u32::from_le_bytes(group[i..i + 4].try_into().unwrap()));
                    counts.push(values);
                }
            } else if timing {
                counts = vec![[crate::alpine_mesh::COUNT, 0, 0]; frames as usize];
            }
            return json!({"gpu_ms":gpu_ms,"compute_ms":compute_ms,"span_ms":span_ms,
                "frames":frames,"rows":rows,"elapsed_ms":elapsed,"draws":if world.mode==2{4}else{2},
                "width":self.size.width,"height":self.size.height,"lod_counts":counts,
                "timestamp_enabled":timing,"frames_per_batch":batch,"submits":frames});
        }
        let (objects, draws) = if !draw {
            (0, 0)
        } else if let Some(c) = &self.culling {
            (
                if c.mode == Path::Culled {
                    c.total * c.percent / 100
                } else {
                    c.total
                },
                1,
            )
        } else {
            (self.load.objects, self.load.batches.len())
        };
        json!({"span_ms":span_ms,"compute_ms":compute_ms,"objects":objects,"issue_ms":issue_ms,"gpu_ms":gpu_ms,"gpu":self.info,"frames":frames,"elapsed_ms":elapsed,"fps":1000.*frames as f64/elapsed,
 "warmup_ms":warmup_ms,"warmup_frames":warm_frames,"frames_per_batch":batch,"submits":frames,
 "timestamp_enabled":timing,"width":self.size.width,"height":self.size.height,"draws":draws,"triangles":objects*12,"rows":rows})
    }
}

fn copy(enc: &mut CommandEncoder, target: &Texture, b: &Buffer, size: Extent3d) {
    enc.copy_texture_to_buffer(
        target.as_image_copy(),
        TexelCopyBufferInfo {
            buffer: b,
            layout: TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: (size.height > 1).then_some(size.width * 4),
                rows_per_image: None,
            },
        },
        size,
    );
}
