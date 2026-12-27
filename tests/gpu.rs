//! Run explicitly on a Windows machine with a DX12 adapter.
#![cfg(target_os = "windows")]

use nexplay::{instance, Scene, H, W};

#[test]
#[ignore = "requires a DX12 adapter"]
fn replay_and_partial_batch() {
    pollster::block_on(async {
        let scene = Scene::new(&instance(), None).await;
        let start = scene.capture(0).await;
        assert_eq!(start.len(), (W * H * 4) as usize);
        let (pixels, _) = start.as_chunks::<4>();
        assert!(pixels.iter().any(|p| p != &pixels[0]));
        assert_ne!(start, scene.capture(600).await);
        assert_eq!(start, scene.capture(3600).await);
        let run = scene.bench(3, 0).await;
        let rows = run["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0][2], 0.0);
        assert!(rows[1][2].as_f64().unwrap() > 0.);
        assert!(rows[2][2].as_f64().unwrap() > 0.);
    });
}

#[test]
#[ignore = "requires a DX12 adapter"]
fn timestamp_readback_and_resolution() {
    pollster::block_on(async {
        let scene = Scene::create(&instance(), None, 1080, true, H).await;
        let data = scene.diagnose(33, 0, 1).await;
        for run in data["trials"].as_array().unwrap() {
            assert_eq!(run["width"], 1920);
            assert_eq!(run["rows"].as_array().unwrap().len(), 33);
            if run["timestamp_enabled"] == true {
                let gpu = run["gpu_ms"].as_array().unwrap();
                assert_eq!(gpu.len(), 33);
                assert!(gpu.iter().any(|t| t.as_f64().unwrap() > 0.0));
            }
        }
        let large = Scene::at(&instance(), None, 2160).await;
        assert_eq!(large.capture(600).await.len(), 3840 * 2160 * 4);
    });
}

#[test]
#[ignore = "requires a DX12 adapter"]
fn visibility_and_indirect_args() {
    use nexplay::Path::*;
    pollster::block_on(async {
        let mut scene = Scene::new(&instance(), None).await;
        for total in [10000, 100000] {
            for ratio in [0, 1, 10, 25, 50, 75, 100] {
                scene.visibility(total, ratio, Direct);
                let reference = scene.capture(0).await;
                for mode in [Indirect, Culled] {
                    scene.visibility(total, ratio, mode);
                    let pixels = scene.capture(0).await;
                    scene.check_visible().await;
                    assert!(pixels == reference, "{total}/{ratio}/{mode:?}");
                    scene.capture(1234).await;
                    scene.check_visible().await;
                }
            }
        }
    });
}
