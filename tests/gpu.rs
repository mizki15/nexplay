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

// Keep the viewpoint and water fixed, so only LOD can change the image.
// A few depth ties can vary with atomic compaction order.
#[test]
#[ignore = "requires a DX12 adapter"]
fn lod_transitions() {
    pollster::block_on(async {
        let mut scene = Scene::new(&instance(), None).await;
        let changed = |a: &[u8], b: &[u8]| {
            a.as_chunks::<4>()
                .0
                .iter()
                .zip(b.as_chunks::<4>().0.iter())
                .filter(|(x, y)| x.iter().zip(*y).any(|(s, t)| s.abs_diff(*t) > 8))
                .count()
        };
        let mut endpoints: Vec<Vec<u8>> = Vec::new();
        for mode in 2..=4 {
            scene.alpine(mode);
            scene.lod_probe(300, 1.);
            let base = scene.capture(0).await;
            let ids = scene.tree_ids().await;
            scene.lod_probe(300, 1.02);
            let small = scene.capture(1).await;
            if mode >= 3 {
                assert!(changed(&base, &small) < 12);
            }
            scene.lod_probe(300, 1.);
            scene.capture(2).await;
            scene.lod_probe(300, 1.12);
            let start = scene.capture(3).await;
            assert_eq!(ids, scene.tree_ids().await);
            let repeat = scene.capture(3).await;
            assert!(changed(&start, &repeat) < 12);
            for t in 4..10 {
                scene.capture(t).await;
            }
            let end = scene.capture(10).await;
            if mode == 4 {
                assert!(changed(&base, &start) > 0);
                assert!(changed(&base, &start) < changed(&base, &end));
                assert!(changed(&end, &endpoints[1]) < 12);
                scene.lod_probe(300, 1.);
                assert!(changed(&base, &scene.capture(0).await) < 12);
            }
            endpoints.push(end);
        }
    });
}

#[test]
#[ignore = "requires a DX12 adapter"]
fn sliced_mesh_matches_immediate_after_release() {
    pollster::block_on(async {
        let mut scene = Scene::new(&instance(), None).await;
        let mut world = nexplay::protocol::World::default();
        world.mesh_mask = 1 << 2;
        let one = 1f32.to_bits();
        let spawn = [
            1u32, 0, 1, 1, 2, 0, 0, 0, 0, one, one, one, 0, 0, 0, one, 1, 0,
        ];
        world.apply(bytemuck::cast_slice(&spawn), 1).unwrap();
        let model = nexplay::TexturedMesh {
            vertices: vec![
                [-2., -2., 0., 1., 0., 0., 0., 0.],
                [2., -2., 0., 1., 1., 0., 0., 0.],
                [0., 2., 0., 1., 0.5, 1., 0., 0.],
            ],
            width: 13,
            height: 11,
            rgba: (0..143u8).flat_map(|x| [x, 255 - x, 60, 255]).collect(),
        };
        let refresh = |scene: &mut Scene| scene.package_frame(&world, &[[1.; 3]], None);
        scene.upload_mesh(2, &model);
        refresh(&mut scene);
        let reference = scene.capture(0).await;
        scene.release_mesh(2);
        refresh(&mut scene);
        let placeholder = scene.capture(0).await;
        assert!(reference != placeholder);
        let mut pending = scene.begin_upload(model);
        loop {
            let (n, done) = scene.step_upload(&mut pending, 64);
            assert!((1..=64).contains(&n));
            if done {
                break;
            }
            refresh(&mut scene);
            assert!(scene.capture(0).await == placeholder);
        }
        scene.finish_upload(2, pending);
        refresh(&mut scene);
        assert!(scene.capture(0).await == reference);
    });
}
