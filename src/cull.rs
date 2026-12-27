use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Path {
    Direct,
    Indirect,
    Culled,
}

pub(super) struct Culling {
    pub mode: Path,
    pub total: u32,
    pub percent: u32,
    pub pipeline: RenderPipeline,
    pub group: BindGroup,
    compute: ComputePipeline,
    inputs: BindGroup,
    args: Buffer,
    ids: Buffer,
}

// A reproducible spatial distribution with exactly the requested fraction in view.
// The shader receives only bounds, never the mask or desired count.
fn inside(id: u32, total: u32, percent: u32) -> bool {
    (id * 7919 + 6127) % total < total * percent / 100
}
fn objects(total: u32, percent: u32) -> Vec<[f32; 4]> {
    assert!(matches!(total, 10000 | 100000) && percent <= 100);
    let side = (total as f32).sqrt().ceil() as u32;
    let s = 9. / side as f32;
    let coord = |i: u32| (i as f32 + 0.5) * s - 4.5;
    (0..total)
        .map(|i| {
            let x = coord(i % side);
            let z = coord(i / side);
            let offset = if inside(i, total, percent) { 0. } else { 80. };
            let h = (0.45 + ((i * 137 + 17) % 23) as f32 * 0.09 + 2. / (1. + x * x + z * z)) * s;
            [x + offset, h, z, s * 0.43]
        })
        .collect()
}

impl Culling {
    pub fn new(scene: &Scene, total: u32, percent: u32, mode: Path) -> Self {
        let device = &scene.device;
        let init = |contents: &[u8], usage| {
            device.create_buffer_init(&util::BufferInitDescriptor {
                label: None,
                contents,
                usage,
            })
        };
        let boxes = init(
            bytemuck::cast_slice(&objects(total, percent)),
            BufferUsages::STORAGE,
        );
        let ids = init(
            bytemuck::cast_slice(&(0..total).collect::<Vec<u32>>()),
            BufferUsages::STORAGE | BufferUsages::COPY_SRC,
        );
        let args = init(
            bytemuck::cast_slice(&[36u32, total, 0, 0, 0]),
            BufferUsages::STORAGE
                | BufferUsages::INDIRECT
                | BufferUsages::COPY_DST
                | BufferUsages::COPY_SRC,
        );
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("Indexed boxes"),
            source: ShaderSource::Wgsl(
                concat!(
                    include_str!("scene.wgsl"),
                    "\n",
                    include_str!("objects.wgsl")
                )
                .into(),
            ),
        });
        let pipeline = render_pipeline(device, &shader, "vs_objects");
        let compute = device.create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("AABB frustum culling"),
            layout: None,
            module: &device.create_shader_module(include_wgsl!("cull.wgsl")),
            entry_point: Some("cull"),
            compilation_options: Default::default(),
            cache: None,
        });
        let bind = |layout: BindGroupLayout, buffers: &[&Buffer]| {
            let entries: Vec<_> = buffers
                .iter()
                .enumerate()
                .map(|(i, b)| BindGroupEntry {
                    binding: i as u32,
                    resource: b.as_entire_binding(),
                })
                .collect();
            device.create_bind_group(&BindGroupDescriptor {
                label: None,
                layout: &layout,
                entries: &entries,
            })
        };
        let group = bind(
            pipeline.get_bind_group_layout(0),
            &[&scene.camera, &boxes, &ids],
        );
        let inputs = bind(
            compute.get_bind_group_layout(0),
            &[&scene.camera, &boxes, &ids, &args],
        );
        Self {
            mode,
            total,
            percent,
            pipeline,
            group,
            compute,
            inputs,
            args,
            ids,
        }
    }

    pub fn dispatch(&self, encoder: &mut CommandEncoder, timer: Option<&QuerySet>) {
        if self.mode != Path::Culled {
            return;
        }
        encoder.clear_buffer(&self.args, 4, Some(4));
        let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
            label: Some("Cull and compact"),
            timestamp_writes: timer.map(|query_set| ComputePassTimestampWrites {
                query_set,
                beginning_of_pass_write_index: Some(0),
                end_of_pass_write_index: Some(1),
            }),
        });
        pass.set_pipeline(&self.compute);
        pass.set_bind_group(0, &self.inputs, &[]);
        pass.dispatch_workgroups(self.total.div_ceil(64), 1, 1);
    }

    pub fn draw(&self, pass: &mut RenderPass<'_>) {
        match self.mode {
            Path::Direct => pass.draw_indexed(0..36, 0, 0..self.total),
            _ => pass.draw_indexed_indirect(&self.args, 0),
        }
    }
}

impl Scene {
    pub fn visibility(&mut self, total: u32, percent: u32, mode: Path) {
        self.culling = Some(Culling::new(self, total, percent, mode));
    }

    // Readback is only for validation, outside performance measurements.
    pub async fn check_visible(&self) {
        let c = self.culling.as_ref().unwrap();
        let size = u64::from(c.total) * 4;
        let read = self.staging(size + 20);
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_buffer_to_buffer(&c.args, 0, &read, 0, 20);
        enc.copy_buffer_to_buffer(&c.ids, 0, &read, 20, size);
        self.queue.submit([enc.finish()]);
        self.mapped(&read).await;
        let bytes = read.slice(..).get_mapped_range();
        let words: Vec<u32> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|x| u32::from_le_bytes(*x))
            .collect();
        let expected: Vec<_> = (0..c.total)
            .filter(|&i| c.mode != Path::Culled || inside(i, c.total, c.percent))
            .collect();
        assert_eq!(&words[..5], &[36, expected.len() as u32, 0, 0, 0]);
        let mut ids = words[5..5 + expected.len()].to_vec();
        ids.sort_unstable();
        assert!(ids == expected, "incorrect visible set");
        drop(bytes);
        read.unmap();
    }
}
