//! Manual flight is opt-in. Replay and benchmark cameras remain deterministic.
use crate::alpine_mesh::{ground, river};
use glam::{Vec2, Vec3};

#[derive(Clone, Copy)]
pub(crate) struct Flight {
    eye: Vec3,
    yaw: f32,
    pitch: f32,
}

impl Flight {
    pub fn viewpoint(index: u32) -> Self {
        let (z, y, pitch) = match index {
            2 => (-43., 19., -0.53),
            3 => (-95., 2.4, -0.04),
            _ => (4., 4.3, -0.12),
        };
        let x = river(z);
        Self {
            eye: Vec3::new(x, y, z),
            yaw: (river(z - 18.) - x).atan2(18.),
            pitch,
        }
    }

    pub fn pose(&self) -> (Vec3, Vec3) {
        let (s, c) = self.yaw.sin_cos();
        let (up, h) = self.pitch.sin_cos();
        (self.eye, self.eye + Vec3::new(s * h, up, -c * h) * 10.)
    }

    pub fn step(&mut self, keys: u32, seconds: f32) {
        if !seconds.is_finite() {
            return;
        }
        let dt = seconds.clamp(0., 0.05);
        // W S D A E Q Right Left Up Down Shift, shared with both input layers.
        let axis = |n: u32| ((keys >> n) & 1) as f32 - ((keys >> (n + 1)) & 1) as f32;
        self.yaw += axis(6) * dt * 1.65;
        self.pitch = (self.pitch + axis(8) * dt * 1.25).clamp(-1.35, 1.35);
        let (s, c) = self.yaw.sin_cos();
        let planar = Vec2::new(s, -c) * axis(0) + Vec2::new(c, s) * axis(2);
        let movement = Vec3::new(planar.x, axis(4), planar.y).normalize_or_zero();
        let speed = if keys & 3072 != 0 { 20. } else { 6. };
        self.eye += movement * speed * dt;
        self.eye.x = self.eye.x.clamp(-38., 38.);
        self.eye.z = self.eye.z.clamp(-145., 12.);
        let floor = ground(self.eye.x, self.eye.z).max(0.) + 1.8;
        self.eye.y = self.eye.y.clamp(floor, 55.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flight_clamps_time_pitch_and_terrain() {
        let mut f = Flight::viewpoint(1);
        let start = f.eye;
        f.step(1 | 4, 2.);
        assert!((f.eye.distance(start) - 0.3).abs() < 0.001);
        for _ in 0..600 {
            f.step(32 | 4 | 256 | 1024, 0.05);
            assert!(f.eye.y >= ground(f.eye.x, f.eye.z).max(0.) + 1.8);
            assert!(f.eye.x.abs() <= 38. && (-145.0..=12.).contains(&f.eye.z));
            assert!(f.pose().1.is_finite());
        }
        assert_eq!(f.pitch, 1.35);
    }
}
