//! Four live slots, three groups, then revisit the first group.
#[path = "../../sdk/abi.rs"]
mod abi;

fn frame(t: u32, _: abi::Input, out: &mut abi::Commands) {
    if !matches!(t, 0 | 60 | 120 | 180) {
        return;
    }
    out.camera([0., 0., 8.], [0., 0., 0., 1.]);
    for i in 0..4 {
        if t > 0 {
            out.despawn(i + 1);
        }
        let mesh = 2 + (t / 60 % 3) * 4 + i;
        let x = i as f32 * 2.1 - 3.15;
        out.spawn(i + 1, mesh, 1, [x, 0., 0.], [0.78; 3], [0., 0., 0., 1.]);
    }
}
export_nxp!(frame);
