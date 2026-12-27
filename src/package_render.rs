use super::*;
pub(super) struct Batch {
    pub pipeline: RenderPipeline,
    pub group: BindGroup,
    pub count: u32,
    buffer: Buffer,
    data: Vec<[f32; 20]>,
}
impl Batch {
    fn new(d: &Device) -> Self {
        let shader = d.create_shader_module(include_wgsl!("package.wgsl"));
        let pipeline = render_pipeline(d, &shader, "vs");
        let buffer = d.create_buffer(&BufferDescriptor {
            label: Some("NXP instances"),
            size: protocol::MAX_ENTITIES as u64 * 80,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = d.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });
        Self {
            pipeline,
            buffer,
            group,
            count: 0,
            data: vec![],
        }
    }
}
impl Scene {
    pub fn package_frame(&mut self, world: &protocol::World, palette: &[[f32; 3]]) {
        let p = self.package.get_or_insert_with(|| Batch::new(&self.device));
        let view = world.camera.map_or_else(
            || Mat4::look_at_rh(Vec3::new(9., 8., 12.), Vec3::Y, Vec3::Y),
            |pose| pose.inverse(),
        );
        let vp = Mat4::perspective_rh(40f32.to_radians(), 16. / 9., 0.05, 10000.) * view;
        p.data.clear();
        for e in world.instances() {
            let mut row = [1.; 20];
            row[..16].copy_from_slice(&(vp * e.transform).to_cols_array());
            row[16..19].copy_from_slice(&palette[e.material as usize - 1]);
            p.data.push(row);
        }
        p.count = p.data.len() as u32;
        if p.count > 0 {
            self.queue
                .write_buffer(&p.buffer, 0, bytemuck::cast_slice(&p.data));
        }
    }
}
