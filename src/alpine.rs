use super::*;
use crate::alpine_mesh::{river, Mesh, COUNT};

pub struct Alpine {
    pub mode: u32,
    pub(crate) player: Option<crate::player::Player>,
    pub(crate) field: crate::player::Field,
    avatar: std::ops::Range<u32>,
    flight: Option<crate::explore::Flight>,
    probe: Option<(u32, f32)>,
    pub triangles: [u32; 4],
    pipeline: RenderPipeline,
    compute: ComputePipeline,
    camera: Buffer,
    index: Buffer,
    pub args: Buffer,
    ids: Buffer,
    groups: Vec<BindGroup>,
    inputs: BindGroup,
}

impl Alpine {
    pub fn new(device: &Device, mode: u32) -> Self {
        let mut mesh = Mesh::build();
        let field = crate::player::Field::new(&mesh);
        let avatar = mesh.hiker();
        let init = |data: &[u8], usage| {
            device.create_buffer_init(&util::BufferInitDescriptor {
                label: None,
                contents: data,
                usage,
            })
        };
        let vertices = init(bytemuck::cast_slice(&mesh.vertices), BufferUsages::STORAGE);
        let index = init(bytemuck::cast_slice(&mesh.indices), BufferUsages::INDEX);
        let trees = init(bytemuck::cast_slice(&mesh.trees), BufferUsages::STORAGE);
        let camera = init(&[0; 144], BufferUsages::UNIFORM | BufferUsages::COPY_DST);
        let ids = init(
            bytemuck::cast_slice(
                &(0..COUNT)
                    .cycle()
                    .take(COUNT as usize * 3)
                    // Three additional words per tree: tick, target LOD, fade position.
                    .chain(std::iter::repeat_n(0, COUNT as usize * 3))
                    .collect::<Vec<_>>(),
            ),
            BufferUsages::STORAGE | BufferUsages::COPY_SRC,
        );
        let args_data: Vec<_> = mesh.ranges[1..]
            .iter()
            .flat_map(|r| [r.end - r.start, 0, r.start, 0, 0])
            .collect();
        let args = init(
            bytemuck::cast_slice(&args_data),
            BufferUsages::STORAGE
                | BufferUsages::INDIRECT
                | BufferUsages::COPY_DST
                | BufferUsages::COPY_SRC,
        );
        let pipeline = render_pipeline(
            device,
            &device.create_shader_module(include_wgsl!("alpine.wgsl")),
            "vs",
        );
        let compute = device.create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("Pine LOD selection"),
            layout: None,
            module: &device.create_shader_module(include_wgsl!("alpine_cull.wgsl")),
            entry_point: Some("select_lod"),
            compilation_options: Default::default(),
            cache: None,
        });
        let bind = |layout: BindGroupLayout, bindings: [BindingResource; 4]| {
            let entries = bindings
                .into_iter()
                .enumerate()
                .map(|(i, resource)| BindGroupEntry {
                    binding: i as u32,
                    resource,
                })
                .collect::<Vec<_>>();
            device.create_bind_group(&BindGroupDescriptor {
                label: None,
                layout: &layout,
                entries: &entries,
            })
        };
        let groups = (0..3)
            .map(|level| {
                let bytes = u64::from(COUNT) * 4;
                bind(
                    pipeline.get_bind_group_layout(0),
                    [
                        camera.as_entire_binding(),
                        vertices.as_entire_binding(),
                        trees.as_entire_binding(),
                        BindingResource::Buffer(BufferBinding {
                            buffer: &ids,
                            offset: level * bytes,
                            size: BufferSize::new(bytes),
                        }),
                    ],
                )
            })
            .collect();
        let inputs = bind(
            compute.get_bind_group_layout(0),
            [
                camera.as_entire_binding(),
                trees.as_entire_binding(),
                ids.as_entire_binding(),
                args.as_entire_binding(),
            ],
        );
        let triangles = mesh.ranges.map(|r| (r.end - r.start) / 3);
        Self {
            mode,
            flight: None,
            field,
            avatar,
            player: None,
            probe: None,
            triangles,
            pipeline,
            compute,
            camera,
            index,
            args,
            ids,
            groups,
            inputs,
        }
    }

    pub fn encode(
        &self,
        scene: &Scene,
        tick: u32,
        view: &TextureView,
        render: Option<&QuerySet>,
        compute: Option<&QuerySet>,
    ) -> CommandEncoder {
        let (pose, scale) = self.probe.unwrap_or((tick, 1.));
        let t = (pose % 2000) as f32 / 2000.;
        let z = 5. - 105. * t;
        let eye = Vec3::new(
            river(z) + 1.2 * (t * 17.).sin(),
            4.1 + 2.7 * (t * 10.).sin().abs(),
            z,
        );
        let target = Vec3::new(river(z - 17.), 2.6, z - 17.);
        let (eye, target) = self.flight.map_or((eye, target), |f| f.pose());
        let (eye, target) = self
            .player
            .as_ref()
            .map_or((eye, target), |p| p.pose(&self.field));
        let forward = (target - eye).normalize();
        let fov = 57f32.to_radians();
        let vp = Mat4::perspective_rh(fov, 16. / 9., 0.15, 240.)
            * Mat4::look_at_rh(eye, target, Vec3::Y);
        let mut data = [0f32; 36];
        if let Some(p) = &self.player {
            data[28..32].copy_from_slice(&p.pos.extend(p.facing).to_array());
            data[32..].copy_from_slice(&[
                1.,
                p.stride.sin(),
                if p.grounded { 0. } else { 1. },
                p.speed_y,
            ]);
        }
        data[..16].copy_from_slice(&vp.to_cols_array());
        data[16..20].copy_from_slice(
            &eye.extend((fov * 0.5).tan() * if self.mode >= 2 { 1. } else { -1. })
                .to_array(),
        );
        data[24..28].copy_from_slice(&[self.mode as f32, (tick % 2000) as f32, scale, 0.]);
        data[20..24].copy_from_slice(&forward.extend(t * 30.).to_array());
        scene
            .queue
            .write_buffer(&self.camera, 0, bytemuck::cast_slice(&data));
        let mut enc = scene.device.create_command_encoder(&Default::default());
        if self.mode != 0 {
            for offset in [4, 24, 44] {
                enc.clear_buffer(&self.args, offset, Some(4));
            }
            let mut pass = enc.begin_compute_pass(&ComputePassDescriptor {
                label: Some("Select visible trees"),
                timestamp_writes: compute.map(|query_set| ComputePassTimestampWrites {
                    query_set,
                    beginning_of_pass_write_index: Some(0),
                    end_of_pass_write_index: Some(1),
                }),
            });
            pass.set_pipeline(&self.compute);
            pass.set_bind_group(0, &self.inputs, &[]);
            pass.dispatch_workgroups(COUNT.div_ceil(64), 1, 1);
        }
        {
            let mut pass = enc.begin_render_pass(&RenderPassDescriptor {
                timestamp_writes: render.map(|query_set| RenderPassTimestampWrites {
                    query_set,
                    beginning_of_pass_write_index: Some(0),
                    end_of_pass_write_index: Some(1),
                }),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Clear(Color::BLACK),
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: &scene.depth,
                    depth_ops: Some(Operations {
                        load: LoadOp::Clear(1.),
                        store: StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.groups[0], &[]);
            pass.set_index_buffer(self.index.slice(..), IndexFormat::Uint32);
            let start = self.triangles[0] * 3;
            pass.draw_indexed(0..start, 0, 0..1);
            if self.player.is_some() {
                pass.draw_indexed(self.avatar.clone(), 0, 0..1);
            }
            if self.mode == 0 {
                pass.draw_indexed(start..start + self.triangles[1] * 3, 0, 0..COUNT);
            } else {
                for i in 0..if self.mode >= 2 { 3 } else { 1 } {
                    pass.set_bind_group(0, &self.groups[i], &[]);
                    pass.draw_indexed_indirect(&self.args, i as u64 * 20);
                }
            }
        }
        enc
    }
}

impl Scene {
    pub fn alpine(&mut self, mode: u32) {
        assert!(mode <= 4);
        self.culling = None;
        self.world = Some(Alpine::new(&self.device, mode));
    }

    pub fn spawn_player(&mut self, point: u32) {
        let w = self.world.as_mut().unwrap();
        w.player = Some(crate::player::Player::spawn(&w.field, point));
    }
    pub fn walk(&mut self, keys: u32, dt: f32) {
        let w = self.world.as_mut().unwrap();
        w.player.as_mut().unwrap().advance(&w.field, keys, dt);
    }
    pub fn viewpoint(&mut self, index: u32) {
        if let Some(world) = self.world.as_mut() {
            world.flight = (index != 0).then(|| crate::explore::Flight::viewpoint(index));
        }
    }
    pub fn fly(&mut self, keys: u32, dt: f32) {
        if let Some(f) = self.world.as_mut().and_then(|w| w.flight.as_mut()) {
            f.step(keys, dt);
        }
    }

    pub fn lod_probe(&mut self, pose: u32, scale: f32) {
        assert!(scale.is_finite() && scale > 0.);
        self.world.as_mut().unwrap().probe = Some((pose, scale));
    }

    pub async fn tree_ids(&self) -> Vec<u32> {
        let w = self.world.as_ref().unwrap();
        if w.mode == 0 {
            return (0..COUNT).collect();
        }
        let size = u64::from(COUNT) * 12;
        let read = self.staging(size + 60);
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_buffer_to_buffer(&w.args, 0, &read, 0, 60);
        enc.copy_buffer_to_buffer(&w.ids, 0, &read, 60, size);
        self.queue.submit([enc.finish()]);
        self.mapped(&read).await;
        let bytes = read.slice(..).get_mapped_range();
        let words: Vec<_> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|x| u32::from_le_bytes(*x))
            .collect();
        let mut ids = Vec::new();
        for level in 0..3 {
            let count = words[level * 5 + 1];
            assert!(count <= COUNT);
            let start = 15 + level * COUNT as usize;
            ids.extend(
                words[start..start + count as usize]
                    .iter()
                    .map(|x| x & 65535),
            );
        }
        ids.sort_unstable();
        if w.mode == 4 {
            ids.dedup();
        }
        assert!(ids.iter().all(|&i| i < COUNT) && ids.windows(2).all(|p| p[0] != p[1]));
        ids
    }
}
