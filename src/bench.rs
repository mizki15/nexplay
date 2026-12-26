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
    fn staging(&self, size: u64) -> Buffer {
        self.device.create_buffer(&BufferDescriptor {
            label: None,
            size,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        })
    }
    async fn mapped(&self, b: &Buffer) {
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
        assert!(frames > 0 && frames <= 100_000 && warmup_ms <= 120_000);
        let target = self.target();
        let view = target.create_view(&Default::default());
        let fence = self.staging(4);
        let mut rows = Vec::with_capacity(frames as usize);
        let warm = Instant::now();
        let mut warm_frames = 0;
        let elapsed = loop {
            let measuring = warm_frames > 0 && ms(warm) >= warmup_ms as f64;
            let start = Instant::now();
            let count = if measuring { frames } else { 2 };
            for tick in 0..count {
                let end_pair = tick % 2 == 1 || tick + 1 == count;
                let t = Instant::now();
                let mut enc = self.encode(tick, &view);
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
                let wait = if end_pair {
                    let t = Instant::now();
                    self.mapped(&fence).await;
                    fence.unmap();
                    ms(t)
                } else {
                    0.
                };
                if measuring {
                    rows.push([encode, submit, wait]);
                }
            }
            if measuring {
                break ms(start);
            }
            warm_frames += count;
        };
        json!({"gpu":self.info,"frames":frames,"elapsed_ms":elapsed,"fps":1000.*frames as f64/elapsed,
 "warmup_ms":warmup_ms,"warmup_frames":warm_frames,"frames_per_batch":2,"submits":frames,
 "timestamp_enabled":false,"width":self.size.width,"height":self.size.height,"draws":100,"triangles":1200,"rows":rows})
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
