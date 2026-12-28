//! Static calibration fixture. No gameplay, input logic or guest file access.
#[path = "../../sdk/abi.rs"]
mod abi;

#[cfg(target_arch = "wasm32")]
fn frame(tick: u32, _: abi::Input, out: &mut abi::Commands) {
    if tick == 0 {
        out.camera([0., 0., 8.], [0., 0., 0., 1.]);
        out.model(1, Some(1), [0.; 3], [1.; 3], [0., 0., 0., 1.]);
        out.play_sound();
    }
}
export_nxp!(frame);
