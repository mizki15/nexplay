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
