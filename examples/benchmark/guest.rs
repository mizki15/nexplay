#[path = "../../sdk/abi.rs"]
mod abi;
pub use abi::Commands;

pub fn frame(t: u32, buttons: u32, out: &mut Commands) {
    out.clear();
    for i in 0..64 {
        let x = i % 8;
        let z = i / 8;
        let phase = (t % 120 + 7 * x + 5 * z) % 120;
        let h = 0.25 + phase.abs_diff(60) as f32 / 20. + (buttons & 1) as f32;
        let material = if (x + z) % 7 == 0 { 3 } else { 1 + (x + z) / 8 };
        out.cube(
            i + 1,
            (t == 0).then_some(material),
            [x as f32 - 3.5, h * 0.5, z as f32 - 3.5],
            [0.84, h, 0.84],
        );
    }
}

#[cfg(target_arch = "wasm32")]
fn dispatch(t: u32, input: abi::Input, out: &mut Commands) {
    frame(t, input.buttons(), out)
}
#[cfg(target_arch = "wasm32")]
export_nxp!(dispatch);
