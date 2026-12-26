use nexplay::*;
use std::sync::Arc;
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    window::{Window, WindowId},
};

#[derive(Default)]
struct App {
    state: Option<(Arc<Window>, wgpu::Surface<'static>, Scene)>,
    tick: u32,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        let window = Arc::new(
            events
                .create_window(
                    Window::default_attributes()
                        .with_title("NEXPLAY  /  S1   •   Native")
                        .with_resizable(false)
                        .with_inner_size(PhysicalSize::new(W, H)),
                )
                .unwrap(),
        );
        let i = instance();
        let surface = i.create_surface(window.clone()).unwrap();
        let scene = pollster::block_on(Scene::new(&i, Some(&surface)));
        println!("{}", scene.info());
        window.request_redraw();
        self.state = Some((window, surface, scene));
    }
    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::RedrawRequested => {
                let (w, s, scene) = self.state.as_ref().unwrap();
                scene.present(s, self.tick);
                self.tick = self.tick.wrapping_add(1);
                w.request_redraw();
            }
            _ => {}
        }
    }
}
fn main() {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() == Some("--bench") {
        let dir = std::path::PathBuf::from(args.next().expect("output directory"));
        let frames = args.next().unwrap().parse().unwrap();
        let warmup = args.next().unwrap().parse().unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        pollster::block_on(async {
            let scene = Scene::new(&instance(), None).await;
            for tick in TICKS {
                std::fs::write(dir.join(format!("{tick}.bgra")), scene.capture(tick).await)
                    .unwrap();
            }
            let result = scene.bench(frames, warmup).await;
            println!("{} fps, {}", result["fps"], scene.info());
            std::fs::write(dir.join("run.json"), result.to_string()).unwrap();
        });
        return;
    }
    EventLoop::new()
        .unwrap()
        .run_app(&mut App::default())
        .unwrap();
}
