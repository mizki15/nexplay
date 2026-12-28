mod alpine;
mod alpine_mesh;
mod bench;
mod cull;
use cull::Culling;
pub use cull::Path;
mod display;
mod explore;
mod package_render;
pub use package_render::{TexturedMesh, Upload};
mod player;
pub mod protocol;
mod replay;
mod stream_timing;
mod timing;
pub use stream_timing::{StreamCost, StreamTimer};
mod workload;
pub use bench::TICKS;
use glam::{Mat4, Vec3};
pub use replay::Replay;
use wgpu::{util::DeviceExt, *};
use workload::Workload;
pub use workload::CASES;

pub const W: u32 = 1280;
pub const H: u32 = 720;
pub fn resolution(height: u32) -> Extent3d {
    assert!(
        matches!(height, 720 | 1080 | 2160),
        "expected 720, 1080 or 2160"
    );
    Extent3d {
        width: height * 16 / 9,
        height,
        depth_or_array_layers: 1,
    }
}
const COLOR: TextureFormat = TextureFormat::Bgra8Unorm;
const DEPTH: TextureFormat = TextureFormat::Depth24Plus;
const INDICES: [u16; 36] = [
    0, 1, 3, 0, 3, 2, 4, 6, 7, 4, 7, 5, 0, 2, 6, 0, 6, 4, 1, 5, 7, 1, 7, 3, 0, 4, 5, 0, 5, 1, 2, 3,
    7, 2, 7, 6,
];

pub struct Scene {
    package: Option<package_render::Batch>,
    streamed: std::collections::BTreeMap<u32, package_render::Batch>,
    world: Option<alpine::Alpine>,
    culling: Option<Culling>,
    load: Workload,
    output_height: u32,
    display: Option<display::Display>,
    device: Device,
    queue: Queue,
    pipeline: RenderPipeline,
    indices: Buffer,
    camera: Buffer,
    group: BindGroup,
    depth: TextureView,
    size: Extent3d,
    info: serde_json::Value,
}

pub fn instance() -> Instance {
    Instance::new(&InstanceDescriptor {
        backends: Backends::DX12 | Backends::BROWSER_WEBGPU,
        ..Default::default()
    })
}

impl Scene {
    pub async fn new(instance: &Instance, surface: Option<&Surface<'_>>) -> Self {
        Self::at(instance, surface, H).await
    }
    pub async fn at(instance: &Instance, surface: Option<&Surface<'_>>, height: u32) -> Self {
        Self::create(instance, surface, height, false, H).await
    }
    pub async fn create(
        instance: &Instance,
        surface: Option<&Surface<'_>>,
        height: u32,
        timing: bool,
        output_height: u32,
    ) -> Self {
        Self::with_memory(
            instance,
            surface,
            height,
            timing,
            output_height,
            MemoryHints::default(),
        )
        .await
    }
    pub async fn with_memory(
        instance: &Instance,
        surface: Option<&Surface<'_>>,
        height: u32,
        timing: bool,
        output_height: u32,
        memory_hints: MemoryHints,
    ) -> Self {
        let size = resolution(height);
        let adapter = instance
            .request_adapter(&RequestAdapterOptions {
                power_preference: PowerPreference::HighPerformance,
                compatible_surface: surface,
                force_fallback_adapter: false,
            })
            .await
            .expect("DX12 / WebGPU unavailable");
        let a = adapter.get_info();
        let info = serde_json::json!({"backend":format!("{:?}",a.backend),"adapter":a.name,
 "driver":a.driver,"timestamp_supported":adapter.features().contains(Features::TIMESTAMP_QUERY)});
        let required_features = if timing {
            adapter.features()
                & (Features::TIMESTAMP_QUERY | Features::TIMESTAMP_QUERY_INSIDE_ENCODERS)
        } else {
            Features::empty()
        };
        let (device, queue) = adapter
            .request_device(
                &DeviceDescriptor {
                    required_features,
                    memory_hints,
                    ..Default::default()
                },
                None,
            )
            .await
            .unwrap();
        if let Some(s) = surface {
            let out = resolution(output_height);
            let mut cfg = s
                .get_default_config(&adapter, out.width, out.height)
                .unwrap();
            cfg.format = COLOR;
            cfg.present_mode = PresentMode::Fifo;
            s.configure(&device, &cfg);
        }
        let shader = device.create_shader_module(include_wgsl!("scene.wgsl"));
        let pipeline = render_pipeline(&device, &shader, "vs");
        let indices = device.create_buffer_init(&util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(&INDICES),
            usage: BufferUsages::INDEX,
        });
        let camera = device.create_buffer(&BufferDescriptor {
            label: None,
            size: 80,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[BindGroupEntry {
                binding: 0,
                resource: camera.as_entire_binding(),
            }],
        });
        let depth = texture(&device, size, DEPTH, TextureUsages::RENDER_ATTACHMENT)
            .create_view(&Default::default());
        Self {
            package: None,
            streamed: Default::default(),
            world: None,
            culling: None,
            load: Workload::new(100, 100),
            output_height,
            display: surface.map(|_| display::Display::new(&device, size)),
            device,
            queue,
            pipeline,
            indices,
            camera,
            group,
            depth,
            size,
            info,
        }
    }

    pub fn configure_draws(&mut self, objects: u32, draws: u32) {
        self.world = None;
        self.culling = None;
        self.load = Workload::new(objects, draws);
    }
    fn encode(&self, tick: u32, view: &TextureView) -> CommandEncoder {
        self.encode_timed(tick, view, None, None).0
    }
    fn encode_timed(
        &self,
        tick: u32,
        view: &TextureView,
        query: Option<&QuerySet>,
        compute_query: Option<&QuerySet>,
    ) -> (CommandEncoder, f64) {
        if let Some(w) = &self.world {
            return (w.encode(self, tick, view, query, compute_query), 0.);
        }
        let angle = 0.62 + (tick % 3600) as f32 * std::f32::consts::TAU / 3600.;
        let eye = Vec3::new(14. * angle.sin(), 11., 14. * angle.cos());
        let vp = Mat4::perspective_rh(45f32.to_radians(), W as f32 / H as f32, 0.1, 60.)
            * Mat4::look_at_rh(eye, Vec3::Y, Vec3::Y);
        let mut camera = [0f32; 20];
        camera[..16].copy_from_slice(&vp.to_cols_array());
        camera[16] = self.load.side as f32;
        self.queue
            .write_buffer(&self.camera, 0, bytemuck::bytes_of(&camera));
        let issue_ms;
        let mut encoder = self.device.create_command_encoder(&Default::default());
        if let Some(c) = &self.culling {
            c.dispatch(&mut encoder, compute_query);
        }
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                timestamp_writes: query.map(|query_set| RenderPassTimestampWrites {
                    query_set,
                    beginning_of_pass_write_index: Some(0),
                    end_of_pass_write_index: Some(1),
                }),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Clear(Color {
                            r: 0.018,
                            g: 0.035,
                            b: 0.085,
                            a: 1.,
                        }),
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: &self.depth,
                    depth_ops: Some(Operations {
                        load: LoadOp::Clear(1.),
                        store: StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            let (pipeline, group) = if let Some(p) = &self.package {
                (&p.pipeline, &p.group)
            } else {
                self.culling
                    .as_ref()
                    .map_or((&self.pipeline, &self.group), |c| (&c.pipeline, &c.group))
            };
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, group, &[]);
            pass.set_index_buffer(self.indices.slice(..), IndexFormat::Uint16);
            let start = (self.load.objects > 100).then(web_time::Instant::now);
            if let Some(p) = &self.package {
                if p.vertices == 0 {
                    pass.draw_indexed(0..36, 0, 0..p.count);
                } else {
                    pass.draw(0..p.vertices, 0..p.count);
                }
                for extra in self.streamed.values() {
                    if extra.count == 0 {
                        continue;
                    }
                    pass.set_pipeline(&extra.pipeline);
                    pass.set_bind_group(0, &extra.group, &[]);
                    pass.draw(0..extra.vertices, 0..extra.count);
                }
            } else if let Some(c) = &self.culling {
                c.draw(&mut pass)
            } else {
                for range in &self.load.batches {
                    pass.draw_indexed(0..36, 0, range.clone());
                }
            }
            issue_ms = start.map_or(0., |t| t.elapsed().as_secs_f64() * 1000.);
        }
        (encoder, issue_ms)
    }

    pub fn present(&self, s: &Surface<'_>, tick: u32) -> bool {
        let frame = match s.get_current_texture() {
            Ok(f) => f,
            Err(SurfaceError::Timeout) => return false,
            Err(e) => panic!("{e}"),
        };
        let view = frame.texture.create_view(&Default::default());
        let display = self.display.as_ref().unwrap();
        let mut enc = self.encode(tick, &display.view);
        display.blit(&mut enc, &view);
        self.queue.submit([enc.finish()]);
        frame.present();
        true
    }
    pub fn info(&self) -> &serde_json::Value {
        &self.info
    }
}

fn texture(
    device: &Device,
    size: Extent3d,
    format: TextureFormat,
    usage: TextureUsages,
) -> Texture {
    device.create_texture(&TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

#[cfg(target_arch = "wasm32")]
mod web {
    use super::*;
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen]
    pub struct Viewer(pub(crate) Scene, pub(crate) Surface<'static>);
    #[wasm_bindgen]
    impl Viewer {
        pub fn alpine(&mut self, mode: u32) {
            self.0.alpine(mode)
        }
        pub fn player_tick(&mut self, tick: u32) {
            self.0.player_tick(tick);
        }
        pub fn player_state(&self) -> Vec<f32> {
            self.0.player_state().to_vec()
        }
        pub fn spawn_player(&mut self, point: u32) {
            self.0.spawn_player(point);
        }
        pub fn walk(&mut self, keys: u32, dt: f32) {
            self.0.walk(keys, dt);
        }
        pub fn viewpoint(&mut self, index: u32) {
            self.0.viewpoint(index);
        }
        pub fn fly(&mut self, keys: u32, dt: f32) {
            self.0.fly(keys, dt);
        }
        pub fn lod_probe(&mut self, pose: u32, scale: f32) {
            self.0.lod_probe(pose, scale)
        }
        pub async fn tree_ids(&self) -> Vec<u32> {
            self.0.tree_ids().await
        }
        pub async fn alpine_scan(&mut self, frames: u32, warm: u32, plan: String) -> String {
            self.0
                .alpine_scan(frames, warm, serde_json::from_str(&plan).unwrap())
                .await
                .to_string()
        }
        pub async fn cull_capture(&mut self, n: u32, p: u32, t: u32) -> Vec<u8> {
            self.0.cull_capture(n, p, t).await
        }
        pub async fn cull_scan(&mut self, frames: u32, warmup: u32, plan: String) -> String {
            self.0
                .cull_scan(
                    frames,
                    warmup,
                    &serde_json::from_str::<Vec<[u32; 3]>>(&plan).unwrap(),
                )
                .await
                .to_string()
        }
        pub fn visibility(&mut self, n: u32, p: u32, mode: u32) {
            self.0.visibility(n, p, Path::variant(mode))
        }
        pub async fn fixed_capture(&mut self, draws: Vec<u32>, tick: u32) -> Vec<u8> {
            self.0.fixed_capture(&draws, tick).await
        }
        pub async fn batch_scan(&mut self, frames: u32, warmup: u32, plan: String) -> String {
            let plan: Vec<[u32; 2]> = serde_json::from_str(&plan).unwrap();
            self.0.batch_scan(frames, warmup, &plan).await.to_string()
        }
        pub async fn sweep(&mut self, frames: u32, warmup: u32, round: u32) -> String {
            self.0.sweep(frames, warmup, round).await.to_string()
        }
        pub async fn checked_capture(&mut self, n: u32, tick: u32) -> Vec<u8> {
            self.0.checked_capture(n, tick).await
        }
        pub async fn diagnose(&self, frames: u32, warmup: u32, rounds: u32) -> String {
            self.0.diagnose(frames, warmup, rounds).await.to_string()
        }
        pub async fn capture(&self, tick: u32) -> Vec<u8> {
            self.0.capture(tick).await
        }
        pub async fn bench(&self, frames: u32, warmup_ms: u32) -> String {
            self.0.bench(frames, warmup_ms).await.to_string()
        }
        #[wasm_bindgen]
        pub async fn open_worker(canvas: web_sys::OffscreenCanvas, height: u32) -> Viewer {
            console_error_panic_hook::set_once();
            let i = instance();
            let out = canvas.height();
            let s = i
                .create_surface(SurfaceTarget::OffscreenCanvas(canvas))
                .unwrap();
            Viewer(Scene::create(&i, Some(&s), height, false, out).await, s)
        }
        pub async fn open(canvas: web_sys::HtmlCanvasElement, height: u32, timing: bool) -> Viewer {
            console_error_panic_hook::set_once();
            let i = instance();
            let output_height = canvas.height();
            let surface = i.create_surface(SurfaceTarget::Canvas(canvas)).unwrap();
            Viewer(
                Scene::create(&i, Some(&surface), height, timing, output_height).await,
                surface,
            )
        }
        pub fn draw(&self, tick: u32) {
            self.0.present(&self.1, tick);
        }
    }
}

fn render_pipeline(device: &Device, shader: &ShaderModule, entry: &str) -> RenderPipeline {
    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: None,
        layout: None,
        vertex: VertexState {
            module: shader,
            entry_point: Some(entry),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(FragmentState {
            module: shader,
            entry_point: Some("fs"),
            targets: &[Some(COLOR.into())],
            compilation_options: Default::default(),
        }),
        depth_stencil: Some(DepthStencilState {
            format: DEPTH,
            depth_write_enabled: true,
            depth_compare: CompareFunction::Less,
            stencil: Default::default(),
            bias: Default::default(),
        }),
        primitive: Default::default(),
        multisample: Default::default(),
        multiview: None,
        cache: None,
    })
}
