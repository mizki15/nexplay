//! GPU copy and render durations, read back without blocking the display thread.
use super::*;
use futures_channel::oneshot;
use web_time::Instant;

#[derive(Clone, Copy, Default, Debug)]
pub struct StreamCost {
    pub frame: u64,
    pub bytes: usize,
    pub cpu_copy: f64,
    pub cpu_draw: f64,
    pub gpu_copy: f64,
    pub gpu_draw: f64,
}

struct Slot {
    buffer: Buffer,
    pending: Option<(StreamCost, oneshot::Receiver<bool>)>,
}

// Each outstanding mapping owns its buffer. Never wait for a busy slot.
// Bound retained upload memory independently of the GLB residency pool.
#[derive(Default)]
pub(super) struct Scanlines {
    current: Option<Buffer>,
    waiting: Vec<(Buffer, oneshot::Receiver<bool>)>,
    free: Vec<Buffer>,
}
impl Scanlines {
    pub fn acquire(&mut self, d: &Device, size: u64) -> &Buffer {
        let mut i = 0;
        while i < self.waiting.len() {
            match self.waiting[i].1.try_recv() {
                Ok(None) => i += 1,
                result => {
                    let (b, _) = self.waiting.swap_remove(i);
                    if matches!(result, Ok(Some(true))) {
                        self.free.push(b);
                    }
                }
            }
        }
        let b = if let Some(i) = self.free.iter().position(|b| b.size() >= size) {
            self.free.swap_remove(i)
        } else {
            self.free.pop();
            d.create_buffer(&BufferDescriptor {
                label: Some("stream scanlines"),
                size: size.next_multiple_of(256 << 10),
                usage: BufferUsages::MAP_WRITE | BufferUsages::COPY_SRC,
                mapped_at_creation: true,
            })
        };
        self.current.insert(b)
    }
    fn recycle(&mut self) {
        if let Some(b) = self.current.take() {
            if self.free.len() + self.waiting.len() >= 3 || b.size() > 5 << 20 {
                return;
            }
            let (tx, rx) = oneshot::channel();
            b.slice(..).map_async(MapMode::Write, move |r| {
                let _ = tx.send(r.is_ok());
            });
            self.waiting.push((b, rx));
        }
    }
}

pub struct StreamTimer {
    staging: Scanlines,
    queries: QuerySet,
    resolved: Buffer,
    slots: [Slot; 4],
    commands: Option<CommandBuffer>,
    pub current: StreamCost,
}

impl StreamTimer {
    pub fn new(scene: &Scene) -> Option<Self> {
        let d = &scene.device;
        if !d
            .features()
            .contains(Features::TIMESTAMP_QUERY | Features::TIMESTAMP_QUERY_INSIDE_ENCODERS)
        {
            return None;
        }
        Some(Self {
            queries: d.create_query_set(&QuerySetDescriptor {
                label: Some("stream draw/copy"),
                ty: QueryType::Timestamp,
                count: 4,
            }),
            resolved: d.create_buffer(&BufferDescriptor {
                label: None,
                size: 32,
                usage: BufferUsages::QUERY_RESOLVE | BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            }),
            slots: std::array::from_fn(|_| Slot {
                buffer: scene.staging(32),
                pending: None,
            }),
            commands: None,
            staging: Default::default(),
            current: StreamCost::default(),
        })
    }

    pub fn poll(&mut self, scene: &Scene) -> Vec<StreamCost> {
        scene.device.poll(Maintain::Poll);
        let mut results = Vec::new();
        let scale = scene.queue.get_timestamp_period() as f64 / 1_000_000.;
        for slot in &mut self.slots {
            let Some((mut cost, rx)) = &mut slot.pending else {
                continue;
            };
            let ok = match rx.try_recv() {
                Ok(None) => continue,
                Ok(Some(v)) => v,
                Err(_) => false,
            };
            slot.pending = None;
            if !ok {
                continue;
            }
            let data = slot.buffer.slice(..).get_mapped_range();
            let ticks: &[u64] = bytemuck::cast_slice(&data);
            let draw = ticks[1].checked_sub(ticks[0]);
            let copy = if cost.bytes > 0 {
                ticks[3].checked_sub(ticks[2])
            } else {
                Some(0)
            };
            drop(data);
            slot.buffer.unmap();
            if let (Some(d), Some(c)) = (draw, copy) {
                cost.gpu_draw = d as f64 * scale;
                cost.gpu_copy = c as f64 * scale;
                results.push(cost);
            }
        }
        results.sort_unstable_by_key(|v| v.frame);
        results
    }

    pub fn upload(&mut self, scene: &Scene, u: &mut Upload, limit: usize) -> (usize, bool) {
        let start = Instant::now();
        let mut enc = scene.device.create_command_encoder(&Default::default());
        enc.write_timestamp(&self.queries, 2);
        let result = scene.record_upload(u, limit, Some((&mut enc, &mut self.staging)));
        enc.write_timestamp(&self.queries, 3);
        self.commands = Some(enc.finish());
        self.current.cpu_copy = start.elapsed().as_secs_f64() * 1000.;
        self.current.bytes = result.0;
        result
    }

    fn submit(
        &mut self,
        scene: &Scene,
        view: &TextureView,
        output: Option<&TextureView>,
        tick: u32,
    ) {
        let start = Instant::now();
        let (mut enc, _) = scene.encode_timed(tick, view, Some(&self.queries), None);
        if let Some(dst) = output {
            scene.display.as_ref().unwrap().blit(&mut enc, dst);
        }
        self.current.cpu_draw += start.elapsed().as_secs_f64() * 1000.;
        let free = self.slots.iter_mut().find(|s| s.pending.is_none());
        if let Some(slot) = &free {
            let n = if self.current.bytes > 0 { 4 } else { 2 };
            enc.resolve_query_set(&self.queries, 0..n, &self.resolved, 0);
            enc.copy_buffer_to_buffer(&self.resolved, 0, &slot.buffer, 0, n as u64 * 8);
        }
        scene
            .queue
            .submit(self.commands.take().into_iter().chain([enc.finish()]));
        self.staging.recycle();
        if let Some(slot) = free {
            let (tx, rx) = oneshot::channel();
            slot.pending = Some((self.current, rx));
            slot.buffer.slice(..).map_async(MapMode::Read, move |r| {
                let _ = tx.send(r.is_ok());
            });
        }
        self.current = StreamCost {
            frame: self.current.frame + 1,
            ..Default::default()
        };
    }

    pub fn present(&mut self, scene: &Scene, s: &Surface<'_>, tick: u32) -> bool {
        let frame = match s.get_current_texture() {
            Ok(f) => f,
            Err(SurfaceError::Timeout) => {
                // The mesh cursor has advanced. Preserve the copy even if presentation failed.
                if let Some(cmd) = self.commands.take() {
                    scene.queue.submit([cmd]);
                    self.staging.recycle();
                }
                self.current = StreamCost {
                    frame: self.current.frame,
                    ..Default::default()
                };
                return false;
            }
            Err(e) => panic!("{e}"),
        };
        let dst = frame.texture.create_view(&Default::default());
        self.submit(
            scene,
            &scene.display.as_ref().unwrap().view,
            Some(&dst),
            tick,
        );
        frame.present();
        true
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires a DX12 timestamp adapter"]
    fn timed_copy_matches_direct() {
        pollster::block_on(async {
            let mut scene = Scene::create(&instance(), None, H, true, H).await;
            let mut world = crate::protocol::World::default();
            world.mesh_mask = 1 << 2;
            let one = 1f32.to_bits();
            let spawn = [
                1u32, 0, 1, 1, 2, 0, 0, 0, 0, one, one, one, 0, 0, 0, one, 1, 0,
            ];
            world.apply(bytemuck::cast_slice(&spawn), 1).unwrap();
            let model = crate::TexturedMesh {
                vertices: vec![
                    [-2., -2., 0., 1., 0., 0., 0., 0.],
                    [2., -2., 0., 1., 1., 0., 0., 0.],
                    [0., 2., 0., 1., 0.5, 1., 0., 0.],
                ],
                width: 13,
                height: 11,
                rgba: (0..143u8).flat_map(|x| [x, 255 - x, 60, 255]).collect(),
            };
            let refresh = |scene: &mut Scene| scene.package_frame(&world, &[[1.; 3]], None);
            scene.upload_mesh(2, &model);
            refresh(&mut scene);
            let reference = scene.capture(0).await;
            scene.release_mesh(2);
            refresh(&mut scene);
            let placeholder = scene.capture(0).await;
            assert!(reference != placeholder);
            let mut pending = scene.begin_upload(model);
            let mut timer = StreamTimer::new(&scene).expect("encoder timestamps required");
            let target = texture(
                &scene.device,
                scene.size,
                COLOR,
                TextureUsages::RENDER_ATTACHMENT,
            );
            let view = target.create_view(&Default::default());
            let mut total = 0;
            loop {
                let (n, done) = timer.upload(&scene, &mut pending, 64);
                assert!((1..=64).contains(&n));
                timer.submit(&scene, &view, None, 0);
                scene.device.poll(Maintain::Wait);
                let costs = timer.poll(&scene);
                assert_eq!(costs.len(), 1);
                assert_eq!(costs[0].bytes, n);
                total += n;
                if done {
                    break;
                }
                refresh(&mut scene);
                assert!(scene.capture(0).await == placeholder);
            }
            assert_eq!(total, 96 + 13 * 11 * 4);
            scene.finish_upload(2, pending);
            refresh(&mut scene);
            assert!(scene.capture(0).await == reference);
        });
    }
}
