//! NXP guest SDK for the built-in and media profiles.
#![allow(dead_code)]
pub struct Input(pub [u32; 8]);
impl Input {
    pub fn buttons(&self) -> u32 {
        self.0[0]
    }
    pub fn movement(&self) -> [f32; 2] {
        [f32::from_bits(self.0[3]), f32::from_bits(self.0[4])]
    }
    pub fn dt(&self) -> f32 {
        f32::from_bits(self.0[5])
    }
}
pub struct Commands(pub [u32; 2 + 4096 * 16]);
impl Commands {
    pub const fn new() -> Self {
        Self([0; 2 + 4096 * 16])
    }
    pub fn clear(&mut self) {
        self.0[0] = 0;
    }
    pub fn bytes(&self) -> usize {
        8 + 64 * self.0[0] as usize
    }
    fn push(&mut self, op: u32, id: u32) -> &mut [u32] {
        let start = self.bytes() / 4;
        self.0[0] += 1;
        let row = &mut self.0[start..start + 16];
        row.fill(0);
        row[0] = op;
        row[1] = id;
        row
    }
    pub fn despawn(&mut self, id: u32) {
        self.push(3, id);
    }
    pub fn camera(&mut self, pos: [f32; 3], rotation: [f32; 4]) {
        let row = self.push(4, 0);
        row[4..7].copy_from_slice(&pos.map(f32::to_bits));
        row[10..14].copy_from_slice(&rotation.map(f32::to_bits));
    }
    pub fn sound(&mut self, asset: u32) {
        self.push(5, asset);
    }
    pub fn spawn(
        &mut self,
        id: u32,
        mesh: u32,
        material: u32,
        pos: [f32; 3],
        scale: [f32; 3],
        rotation: [f32; 4],
    ) {
        self.model(id, Some(material), pos, scale, rotation);
        let start = self.bytes() / 4 - 16;
        self.0[start + 2] = mesh;
    }
    pub fn play_sound(&mut self) {
        self.push(5, 1);
    }
    pub fn model(
        &mut self,
        id: u32,
        material: Option<u32>,
        pos: [f32; 3],
        scale: [f32; 3],
        rotation: [f32; 4],
    ) {
        self.cube(id, material, pos, scale);
        let start = self.bytes() / 4 - 16;
        self.0[start + 10..start + 14].copy_from_slice(&rotation.map(f32::to_bits));
    }
    pub fn cube(
        &mut self,
        id: u32,
        material_on_spawn: Option<u32>,
        xyz: [f32; 3],
        scale: [f32; 3],
    ) {
        let row = self.push(if material_on_spawn.is_some() { 1 } else { 2 }, id);
        if let Some(m) = material_on_spawn {
            row[2] = 1;
            row[14] = m;
        }
        row[4..7].copy_from_slice(&xyz.map(f32::to_bits));
        row[7..10].copy_from_slice(&scale.map(f32::to_bits));
        row[13] = 1f32.to_bits();
    }
}

/// Include the SDK as a root module named abi. The host calls only these exports.
#[macro_export]
macro_rules! export_nxp {
    ($frame:ident) => {
        #[cfg(target_arch = "wasm32")]
        mod nxp_exports {
            use super::*;
            use $crate::abi::Commands;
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
                unsafe {
                    let out = &mut *(&raw mut OUTPUT);
                    out.clear();
                    $frame(t, $crate::abi::Input(INPUT), out)
                };
                0
            }
        }
    };
}
