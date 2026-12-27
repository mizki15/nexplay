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
mod exports {
    use super::*;
    static mut INPUT: [u32; 8] = [0; 8];
    static mut OUTPUT: Commands = Commands::new();
    #[no_mangle]
    pub extern "C" fn abi_version() -> u32 {
        1
    }
    #[no_mangle]
    pub extern "C" fn init(_: u32, _: u32) -> u32 {
        0
    }
    #[no_mangle]
    pub extern "C" fn input_ptr() -> *mut u32 {
        (&raw mut INPUT).cast()
    }
    #[no_mangle]
    pub extern "C" fn output_ptr() -> *mut u32 {
        unsafe { (&raw mut OUTPUT.0).cast() }
    }
    // No imports or threads. The host accesses the two buffers only between calls.
    #[no_mangle]
    pub extern "C" fn output_len() -> u32 {
        unsafe { (*(&raw const OUTPUT)).bytes() as u32 }
    }
    #[no_mangle]
    pub extern "C" fn tick(t: u32) -> u32 {
        unsafe { frame(t, INPUT[0], &mut *(&raw mut OUTPUT)) };
        0
    }
}
