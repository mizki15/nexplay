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
        model: Option<&TexturedMesh>,
        capacity: usize,
        reuse: Option<RenderPipeline>,
    ) -> (Self, Option<(Buffer, Texture)>) {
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
        let (view, sampler);
        let mut targets = None;
        if let Some(mesh) = model {
            let b = d.create_buffer(&BufferDescriptor {
                label: Some("Mesh corners"),
                size: mesh.vertices.len() as u64 * 32,
                mapped_at_creation: false,
                usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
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
            let (corners, tex) = targets.insert((b, tex));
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
        (
            Self {
                pipeline,
                buffer,
                group,
                count: 0,
                vertices: model.map_or(0, |m| m.vertices.len() as u32),
                data: vec![],
            },
            targets,
        )
    }
}
impl TexturedMesh {
    pub fn stream_bytes(&self) -> usize {
        self.vertices.len() * 32 + self.rgba.len() + protocol::STREAM_ENTITIES * 80
    }
}
pub struct Upload {
    batch: Batch,
    targets: (Buffer, Texture),
    mesh: TexturedMesh,
    cursor: usize,
}

// Write whole vertices and scanlines, never exposing a partially filled batch.
fn transfer(
    q: &Queue,
    mut recorder: Option<(&Device, &mut CommandEncoder)>,
    (corners, tex): &(Buffer, Texture),
    mesh: &TexturedMesh,
    cursor: &mut usize,
    limit: usize,
) -> usize {
    let start = *cursor;
    let vertices: &[u8] = bytemuck::cast_slice(&mesh.vertices);
    if start < vertices.len() {
        let n = (vertices.len() - start).min(limit / 32 * 32);
        if n > 0 {
            let data = &vertices[start..start + n];
            if let Some((d, enc)) = &mut recorder {
                let src = d.create_buffer_init(&util::BufferInitDescriptor {
                    label: Some("stream vertices"),
                    contents: data,
                    usage: BufferUsages::MAP_WRITE | BufferUsages::COPY_SRC,
                });
                enc.copy_buffer_to_buffer(&src, 0, corners, start as u64, n as u64);
            } else {
                q.write_buffer(corners, start as u64, data);
            }
            *cursor += n;
        }
    }
    if *cursor >= vertices.len() {
        let pitch = mesh.width as usize * 4;
        let offset = *cursor - vertices.len();
        let rows = (mesh.rgba.len() - offset).min(limit - (*cursor - start)) / pitch;
        if rows > 0 {
            let mut dst = tex.as_image_copy();
            dst.origin.y = (offset / pitch) as u32;
            if let Some((d, enc)) = recorder {
                let stride = pitch.next_multiple_of(COPY_BYTES_PER_ROW_ALIGNMENT as usize);
                let src = d.create_buffer(&BufferDescriptor {
                    label: Some("stream scanlines"),
                    size: (stride * rows) as u64,
                    usage: BufferUsages::MAP_WRITE | BufferUsages::COPY_SRC,
                    mapped_at_creation: true,
                });
                {
                    let mut mapped = src.slice(..).get_mapped_range_mut();
                    let data = &mesh.rgba[offset..offset + rows * pitch];
                    if stride == pitch {
                        mapped.copy_from_slice(data);
                    } else {
                        for (out, row) in mapped
                            .chunks_exact_mut(stride)
                            .zip(data.chunks_exact(pitch))
                        {
                            out[..pitch].copy_from_slice(row);
                        }
                    }
                }
                src.unmap();
                enc.copy_buffer_to_texture(
                    TexelCopyBufferInfo {
                        buffer: &src,
                        layout: TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(stride as u32),
                            rows_per_image: None,
                        },
                    },
                    dst,
                    Extent3d {
                        width: mesh.width,
                        height: rows as u32,
                        depth_or_array_layers: 1,
                    },
                );
            } else {
                q.write_texture(
                    dst,
                    &mesh.rgba[offset..offset + rows * pitch],
                    TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(pitch as u32),
                        rows_per_image: None,
                    },
                    Extent3d {
                        width: mesh.width,
                        height: rows as u32,
                        depth_or_array_layers: 1,
                    },
                );
            }
            *cursor += rows * pitch;
        }
    }
    *cursor - start
}
impl Scene {
    fn allocate_stream(&self, mesh: &TexturedMesh) -> (Batch, (Buffer, Texture)) {
        let (batch, targets) = Batch::new(
            &self.device,
            Some(mesh),
            protocol::STREAM_ENTITIES,
            self.streamed.values().next().map(|v| v.pipeline.clone()),
        );
        (batch, targets.unwrap())
    }
    pub fn begin_upload(&self, mesh: TexturedMesh) -> Upload {
        let (batch, targets) = self.allocate_stream(&mesh);
        Upload {
            batch,
            targets,
            mesh,
            cursor: 0,
        }
    }
    pub fn step_upload(&self, u: &mut Upload, limit: usize) -> (usize, bool) {
        self.record_upload(u, limit, None)
    }
    pub(super) fn record_upload(
        &self,
        u: &mut Upload,
        limit: usize,
        enc: Option<&mut CommandEncoder>,
    ) -> (usize, bool) {
        let n = transfer(
            &self.queue,
            enc.map(|e| (&self.device, e)),
            &u.targets,
            &u.mesh,
            &mut u.cursor,
            limit,
        );
        (
            n,
            u.cursor == u.mesh.vertices.len() * 32 + u.mesh.rgba.len(),
        )
    }
    pub fn finish_upload(&mut self, id: u32, u: Upload) {
        assert_eq!(u.cursor, u.mesh.vertices.len() * 32 + u.mesh.rgba.len());
        self.streamed.insert(id, u.batch);
    }
    pub fn release_mesh(&mut self, id: u32) {
        self.streamed.remove(&id);
    }
    pub fn upload_mesh(&mut self, id: u32, model: &TexturedMesh) {
        let (batch, targets) = self.allocate_stream(model);
        transfer(&self.queue, None, &targets, model, &mut 0, usize::MAX);
        self.streamed.insert(id, batch);
    }
    pub fn package_frame(
        &mut self,
        world: &protocol::World,
        palette: &[[f32; 3]],
        model: Option<&TexturedMesh>,
    ) {
        let p = self.package.get_or_insert_with(|| {
            let (batch, targets) = Batch::new(
                &self.device,
                model,
                if world.mesh_mask == 0 {
                    protocol::MAX_ENTITIES
                } else {
                    protocol::STREAM_ENTITIES
                },
                None,
            );
            if let (Some(t), Some(m)) = (targets, model) {
                transfer(&self.queue, None, &t, m, &mut 0, usize::MAX);
            }
            batch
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
