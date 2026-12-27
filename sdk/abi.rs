//! NXP v1 guest-side writer for the built-in cube profile.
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
