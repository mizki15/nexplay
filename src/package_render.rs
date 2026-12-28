use super::*;
pub struct TexturedMesh {
    pub vertices: Vec<[f32; 8]>,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}
pub(super) struct Batch {
    pub pipeline: RenderPipeline,
    pub group: BindGroup,
    pub count: u32,
    pub vertices: u32,
    buffer: Buffer,
    data: Vec<[f32; 20]>,
}
impl Batch {
    fn new(
        d: &Device,
        q: &Queue,
        model: Option<&TexturedMesh>,
        capacity: usize,
        reuse: Option<RenderPipeline>,
    ) -> Self {
        let pipeline = reuse.unwrap_or_else(|| {
            let shader = d.create_shader_module(if model.is_some() {
                include_wgsl!("mesh.wgsl")
            } else {
                include_wgsl!("package.wgsl")
            });
            render_pipeline(d, &shader, "vs")
        });
        let buffer = d.create_buffer(&BufferDescriptor {
            label: Some("NXP instances"),
            size: capacity as u64 * 80,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut entries = vec![BindGroupEntry {
            binding: 0,
            resource: buffer.as_entire_binding(),
        }];
        let (corners, view, sampler);
        if let Some(mesh) = model {
            corners = d.create_buffer_init(&util::BufferInitDescriptor {
                label: Some("OBJ corners"),
                contents: bytemuck::cast_slice(&mesh.vertices),
                usage: BufferUsages::STORAGE,
            });
            let size = Extent3d {
                width: mesh.width,
                height: mesh.height,
                depth_or_array_layers: 1,
            };
            let tex = texture(
                d,
                size,
                TextureFormat::Rgba8Unorm,
                TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            );
            q.write_texture(
                tex.as_image_copy(),
                &mesh.rgba,
                TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(mesh.width * 4),
                    rows_per_image: None,
                },
                size,
            );
            view = tex.create_view(&Default::default());
            sampler = d.create_sampler(&SamplerDescriptor {
                mag_filter: FilterMode::Linear,
                min_filter: FilterMode::Linear,
                address_mode_u: AddressMode::Repeat,
                address_mode_v: AddressMode::Repeat,
                ..Default::default()
            });
            entries.extend([
                BindGroupEntry {
                    binding: 1,
                    resource: corners.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::TextureView(&view),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: BindingResource::Sampler(&sampler),
                },
            ]);
        }
        let group = d.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        });
        Self {
            pipeline,
            buffer,
            group,
            count: 0,
            vertices: model.map_or(0, |m| m.vertices.len() as u32),
            data: vec![],
        }
    }
}
impl Scene {
    pub fn upload_mesh(&mut self, id: u32, model: &TexturedMesh) {
        self.streamed.insert(
            id,
            Batch::new(
                &self.device,
                &self.queue,
                Some(model),
                protocol::STREAM_ENTITIES,
                self.streamed.values().next().map(|v| v.pipeline.clone()),
            ),
        );
    }
    pub fn package_frame(
        &mut self,
        world: &protocol::World,
        palette: &[[f32; 3]],
        model: Option<&TexturedMesh>,
    ) {
        let p = self.package.get_or_insert_with(|| {
            Batch::new(
                &self.device,
                &self.queue,
                model,
                if world.mesh_mask == 0 {
                    protocol::MAX_ENTITIES
                } else {
                    protocol::STREAM_ENTITIES
                },
                None,
            )
        });
        let view = world.camera.map_or_else(
            || Mat4::look_at_rh(Vec3::new(9., 8., 12.), Vec3::Y, Vec3::Y),
            |pose| pose.inverse(),
        );
        let vp = Mat4::perspective_rh(40f32.to_radians(), 16. / 9., 0.05, 10000.) * view;
        for batch in self.streamed.values_mut() {
            batch.data.clear();
        }
        p.data.clear();
        for e in world.instances() {
            let mut row = [1.; 20];
            row[..16].copy_from_slice(&(vp * e.transform).to_cols_array());
            row[16..19].copy_from_slice(&palette[e.material as usize - 1]);
            self.streamed.get_mut(&e.mesh).unwrap_or(p).data.push(row);
        }
        for p in std::iter::once(p).chain(self.streamed.values_mut()) {
            p.count = p.data.len() as u32;
            if p.count > 0 {
                self.queue
                    .write_buffer(&p.buffer, 0, bytemuck::cast_slice(&p.data));
            }
        }
    }
}
