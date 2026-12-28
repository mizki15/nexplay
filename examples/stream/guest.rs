//! Twelve independent asset slots in a fixed calibration grid.
#[path = "../../sdk/abi.rs"]
mod abi;
fn frame(t: u32, _: abi::Input, out: &mut abi::Commands) {
    if t != 0 {
        return;
    }
    out.camera([0., 0., 8.], [0., 0., 0., 1.]);
    for i in 0..12 {
        let x = (i % 4) as f32 * 2.1 - 3.15;
        let y = 1.8 - (i / 4) as f32 * 1.8;
        out.spawn(i + 1, i + 2, 1, [x, y, 0.], [0.78; 3], [0., 0., 0., 1.]);
    }
}
export_nxp!(frame);
