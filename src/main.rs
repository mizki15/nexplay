mod runtime;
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
    runtime: Option<runtime::Session>,
    state: Option<(Arc<Window>, wgpu::Surface<'static>, Scene)>,
    tick: u32,
    alpine_start: Option<std::time::Instant>,
    play: bool,
    explore: bool,
    keys: u32,
    last: Option<std::time::Instant>,
    height: u32,
    full_size: bool,
    lod: Option<u32>,
    replay: Option<(Replay, std::path::PathBuf)>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        let out = resolution(if self.lod.is_some() {
            1080
        } else if self.full_size {
            self.height
        } else {
            H
        });
        let window = Arc::new(
            events
                .create_window(
                    Window::default_attributes()
                        .with_title("NEXPLAY  /  S1   •   Native")
                        .with_decorations(!self.full_size && self.lod.is_none())
                        .with_resizable(false)
                        .with_inner_size(PhysicalSize::new(out.width, out.height)),
                )
                .unwrap(),
        );
        if self.lod.is_some() {
            window.set_outer_position(winit::dpi::PhysicalPosition::new(0, 0));
        }
        let i = instance();
        let surface = i.create_surface(window.clone()).unwrap();
        let mut scene = pollster::block_on(Scene::with_memory(
            &i,
            Some(&surface),
            self.height,
            self.runtime.as_ref().is_some_and(|r| r.wants_timing()),
            out.height,
            if self.runtime.is_some() {
                wgpu::MemoryHints::MemoryUsage
            } else {
                Default::default()
            },
        ));
        if let Some(r) = &mut self.runtime {
            r.init_timing(&scene);
            window.set_title(&format!("NEXPLAY / {}", r.title));
        } else if let Some(m) = self.lod {
            scene.alpine(m);
            if self.play {
                scene.spawn_player(1);
            }
            window.set_title("NEXPLAY / Alpine Run");
        } else if self.replay.is_none() {
            if self.play {
                scene.alpine(4);
                scene.spawn_player(1);
                self.alpine_start = Some(std::time::Instant::now());
                window.set_title("NEXPLAY / 徒歩   WASD 移動   矢印 視点   Space ジャンプ   Shift 走る   1–3 地点   Esc 終了");
            } else if self.explore {
                scene.alpine(4);
                scene.viewpoint(1);
                self.alpine_start = Some(std::time::Instant::now());
                window.set_title("NEXPLAY / 探索   WASD 移動   矢印 視点   E/Q 上下   Shift 加速   1–3 地点   Esc 終了");
            } else if let Ok(m) = std::env::var("NEXPLAY_ALPINE") {
                scene.alpine(m.parse().unwrap());
                window.set_title("NEXPLAY / Alpine Run");
                self.alpine_start = Some(std::time::Instant::now());
            } else if let Ok(p) = std::env::var("NEXPLAY_VISIBLE") {
                let n = std::env::var("NEXPLAY_OBJECTS").map_or(10000, |v| v.parse().unwrap());
                let path = std::env::var("NEXPLAY_DRAW_MODE").map_or(2, |v| v.parse().unwrap());
                let mode = Path::variant(path);
                scene.visibility(n, p.parse().unwrap(), mode);
                window.set_title(&format!("NEXPLAY / {mode:?} / {n} cubes / {p}%"));
            }
        }
        println!("{}", scene.info());
        window.focus_window();
        window.request_redraw();
        self.state = Some((window, surface, scene));
    }
    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::KeyboardInput { event, .. }
                if event.logical_key
                    == winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape) =>
            {
                events.exit()
            }
            WindowEvent::Focused(false) => self.keys = 0,
            WindowEvent::KeyboardInput { event, .. }
                if self.explore || self.play || self.runtime.is_some() =>
            {
                use winit::keyboard::{KeyCode::*, PhysicalKey};
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                let keys = [
                    KeyW, KeyS, KeyD, KeyA, KeyE, KeyQ, ArrowRight, ArrowLeft, ArrowUp, ArrowDown,
                    ShiftLeft, ShiftRight, Space,
                ];
                if let Some(i) = keys.iter().position(|k| *k == code) {
                    if event.state.is_pressed() {
                        self.keys |= 1 << i;
                    } else {
                        self.keys &= !(1 << i);
                    }
                }
                if self.runtime.is_none() && event.state.is_pressed() && !event.repeat {
                    if let Some(i) = [Digit1, Digit2, Digit3].iter().position(|k| *k == code) {
                        let scene = &mut self.state.as_mut().unwrap().2;
                        if self.play {
                            scene.spawn_player(i as u32 + 1);
                        } else {
                            scene.viewpoint(i as u32 + 1);
                        }
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                let (w, s, scene) = self.state.as_mut().unwrap();
                if let Some(r) = &mut self.runtime {
                    let now = std::time::Instant::now();
                    let dt = self
                        .last
                        .replace(now)
                        .map_or(0., |last| (now - last).as_secs_f64());
                    if let Err(e) = r.advance(dt, self.keys, scene) {
                        eprintln!("NEXPLAY {e:#}");
                        std::process::exit(4);
                    }
                } else if self.explore || (self.play && self.replay.is_none()) {
                    let now = std::time::Instant::now();
                    if let Some(last) = self.last.replace(now) {
                        let dt = (now - last).as_secs_f32();
                        if self.play {
                            scene.walk(self.keys, dt);
                        } else {
                            scene.fly(self.keys, dt);
                        }
                    }
                }
                if let Some((replay, out)) = &mut self.replay {
                    if let Some(result) =
                        replay.frame(scene, s, w.has_focus() && w.is_minimized() != Some(true))
                    {
                        std::fs::write(out, result).unwrap();
                        events.exit();
                        return;
                    }
                } else {
                    let tick = self.alpine_start.map_or(self.tick, |start| {
                        (start.elapsed().as_secs_f64() * 60.) as u32
                    });
                    let presented = match self.runtime.as_mut().and_then(|r| r.timer()) {
                        Some(t) => t.present(scene, s, tick),
                        None => scene.present(s, tick),
                    };
                    if presented {
                        if let Some(r) = &mut self.runtime {
                            match r.presented() {
                                Ok(true) => {
                                    events.exit();
                                    return;
                                }
                                Ok(false) => {}
                                Err(e) => {
                                    eprintln!("{e:#}");
                                    std::process::exit(4);
                                }
                            }
                        }
                    }
                }
                self.tick = self.tick.wrapping_add(1);
                w.request_redraw();
            }
            _ => {}
        }
    }
}
fn main() {
    if std::env::args().nth(1).as_deref() == Some("--nxp-worker") {
        if let Err(e) = runtime::serve() {
            let msg: String = format!("{e:#}")
                .chars()
                .filter(|c| !c.is_control())
                .take(512)
                .collect();
            eprintln!("NEXPLAY worker {msg}");
            std::process::exit(3);
        }
        return;
    }
    let mut args = std::env::args().skip(1);
    let height = std::env::var("NEXPLAY_HEIGHT").map_or(H, |v| v.parse().unwrap());
    let mode = args.next();
    if mode.as_deref() == Some("launcher") {
        let result = std::env::current_exe().and_then(|exe| {
            std::process::Command::new(exe.with_file_name("Nexplay.Launcher.exe")).spawn()
        });
        if let Err(error) = result {
            eprintln!("Launcher unavailable. Run scripts/build-launcher.ps1. {error}");
            std::process::exit(2);
        }
        return;
    }
    let runtime = if matches!(
        mode.as_deref(),
        Some("pack" | "validate" | "run" | "cache" | "library" | "open" | "keys" | "sandbox-check")
    ) {
        match runtime::cli(&std::env::args().skip(1).collect::<Vec<_>>(), height) {
            Ok(None) => return,
            Ok(r) => r,
            Err(e) => {
                eprintln!("NEXPLAY {e:#}");
                std::process::exit(2);
            }
        }
    } else {
        None
    };
    if mode.as_deref() == Some("--alpine") {
        let dir = std::path::PathBuf::from(args.next().unwrap());
        let frames = args.next().unwrap().parse().unwrap();
        let warm = args.next().unwrap().parse().unwrap();
        let plan = serde_json::from_slice(&std::fs::read(dir.join("plan.json")).unwrap()).unwrap();
        pollster::block_on(async {
            let mut scene = Scene::create(&instance(), None, height, true, H).await;
            let result = scene.alpine_scan(frames, warm, plan).await;
            std::fs::write(dir.join("run.json"), result.to_string()).unwrap();
        });
        return;
    }
    if mode.as_deref() == Some("--player-check") {
        let dir = std::path::PathBuf::from(args.next().unwrap());
        pollster::block_on(async {
            let mut scene = Scene::at(&instance(), None, height).await;
            scene.alpine(4);
            let mut states = Vec::new();
            for tick in 0..720 {
                scene.player_tick(tick);
                states.push(scene.player_state());
                if [0, 105, 144, 210, 298, 333, 600].contains(&tick) {
                    std::fs::write(dir.join(format!("{tick}.bgra")), scene.capture(tick).await)
                        .unwrap();
                }
            }
            std::fs::write(dir.join("run.json"), serde_json::to_vec(&states).unwrap()).unwrap();
        });
        return;
    }
    if mode.as_deref() == Some("--flight-check") {
        let dir = std::path::PathBuf::from(args.next().unwrap());
        pollster::block_on(async {
            let mut scene = Scene::at(&instance(), None, height).await;
            scene.alpine(4);
            for (point, tick) in [(1, 0), (2, 600), (3, 1800)] {
                scene.viewpoint(point);
                for _ in 0..30 {
                    scene.fly(1 | 4 | 16 | 64, 1. / 60.);
                }
                std::fs::write(dir.join(format!("{tick}.bgra")), scene.capture(tick).await)
                    .unwrap();
            }
        });
        return;
    }
    if mode.as_deref() == Some("--lod-probe") {
        let dir = std::path::PathBuf::from(args.next().unwrap());
        let plan: Vec<(u32, u32, u32, f32)> =
            serde_json::from_slice(&std::fs::read(dir.join("plan.json")).unwrap()).unwrap();
        pollster::block_on(async {
            let mut scene = Scene::at(&instance(), None, height).await;
            let mut previous = None;
            for (i, (mode, tick, pose, scale)) in plan.into_iter().enumerate() {
                if previous != Some(mode) {
                    scene.alpine(mode);
                    previous = Some(mode);
                }
                scene.lod_probe(pose, scale);
                std::fs::write(dir.join(format!("{i}.bgra")), scene.capture(tick).await).unwrap();
            }
        });
        return;
    }
    if mode.as_deref() == Some("--alpine-images") {
        let dir = std::path::PathBuf::from(args.next().unwrap());
        std::fs::create_dir_all(&dir).unwrap();
        pollster::block_on(async {
            let mut scene = Scene::at(&instance(), None, height).await;
            for m in 0..3 {
                scene.alpine(m);
                for t in [
                    0, 100, 300, 450, 600, 750, 900, 1050, 1200, 1350, 1500, 1650, 1800, 1999,
                ] {
                    let pixels = scene.capture(t).await;
                    std::fs::write(dir.join(format!("{m}-{t}.bgra")), pixels).unwrap();
                    let ids = scene.tree_ids().await;
                    std::fs::write(
                        dir.join(format!("{m}-{t}.json")),
                        serde_json::to_string(&ids).unwrap(),
                    )
                    .unwrap();
                }
            }
        });
        return;
    }
    if mode.as_deref() == Some("--cull") {
        let dir = std::path::PathBuf::from(args.next().unwrap());
        let frames = args.next().unwrap().parse().unwrap();
        let warm = args.next().unwrap().parse().unwrap();
        let plan: Vec<[u32; 3]> =
            serde_json::from_slice(&std::fs::read(dir.join("plan.json")).unwrap()).unwrap();
        pollster::block_on(async {
            let mut scene = Scene::create(&instance(), None, height, true, H).await;
            if frames == 0 {
                for [n, p, _] in plan {
                    for t in TICKS {
                        std::fs::write(
                            dir.join(format!("{n}-{p}-{t}.bgra")),
                            scene.cull_capture(n, p, t).await,
                        )
                        .unwrap();
                    }
                }
            } else {
                let data = scene.cull_scan(frames, warm, &plan).await;
                std::fs::write(dir.join("run.json"), data.to_string()).unwrap();
            }
        });
        return;
    }
    if mode.as_deref() == Some("--batches") {
        let dir = std::path::PathBuf::from(args.next().unwrap());
        let frames = args.next().unwrap().parse().unwrap();
        let warm = args.next().unwrap().parse().unwrap();
        let plan: Vec<[u32; 2]> =
            serde_json::from_slice(&std::fs::read(dir.join("plan.json")).unwrap()).unwrap();
        pollster::block_on(async {
            let mut scene = Scene::create(&instance(), None, height, true, H).await;
            if frames == 0 {
                let draws: Vec<_> = plan.iter().map(|p| p[0]).collect();
                for t in TICKS {
                    std::fs::write(
                        dir.join(format!("{t}.bgra")),
                        scene.fixed_capture(&draws, t).await,
                    )
                    .unwrap();
                }
            } else {
                let data = scene.batch_scan(frames, warm, &plan).await;
                std::fs::write(dir.join("run.json"), data.to_string()).unwrap();
            }
        });
        return;
    }
    if mode.as_deref() == Some("--sweep") {
        let dir = std::path::PathBuf::from(args.next().unwrap());
        let frames = args.next().unwrap().parse().unwrap();
        let warm = args.next().unwrap().parse().unwrap();
        let round = args.next().unwrap().parse().unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        pollster::block_on(async {
            let mut scene = Scene::create(&instance(), None, height, true, H).await;
            if frames == 0 {
                for n in [1000, 4000, 10000] {
                    for t in TICKS {
                        std::fs::write(
                            dir.join(format!("{n}-{t}.bgra")),
                            scene.checked_capture(n, t).await,
                        )
                        .unwrap();
                    }
                }
            } else {
                let data = scene.sweep(frames, warm, round).await;
                std::fs::write(dir.join("run.json"), data.to_string()).unwrap();
            }
        });
        return;
    }
    if mode.as_deref() == Some("--diagnose") {
        let file = args.next().unwrap();
        let frames = args.next().unwrap().parse().unwrap();
        let warm = args.next().unwrap().parse().unwrap();
        let rounds = args.next().unwrap().parse().unwrap();
        pollster::block_on(async {
            let scene = Scene::create(&instance(), None, height, true, H).await;
            let result = scene.diagnose(frames, warm, rounds).await;
            std::fs::write(file, result.to_string()).unwrap();
        });
        return;
    }
    if mode.as_deref() == Some("--bench") {
        let dir = std::path::PathBuf::from(args.next().expect("output directory"));
        let frames = args.next().unwrap().parse().unwrap();
        let warmup = args.next().unwrap().parse().unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        pollster::block_on(async {
            let scene = Scene::at(&instance(), None, height).await;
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
    let mut lod = None;
    let replay = if mode.as_deref() == Some("--display") {
        let out = args.next().unwrap().into();
        let warm = args.next().unwrap().parse().unwrap();
        let duration = args.next().unwrap().parse().unwrap();
        lod = args.next().map(|v| v.parse().unwrap());
        Some((Replay::begin(warm, duration), out))
    } else {
        None
    };
    EventLoop::new()
        .unwrap()
        .run_app(&mut App {
            runtime,
            height,
            play: mode.as_deref() == Some("--play")
                || (lod.is_some() && args.next().as_deref() == Some("play")),
            explore: mode.as_deref() == Some("--explore"),
            full_size: mode.as_deref() == Some("--full-size"),
            replay,
            lod,
            ..Default::default()
        })
        .unwrap();
}
