use crate::alpine_mesh::Mesh;
use glam::{Vec2, Vec3, Vec3Swizzles};

const STEP: f32 = 1. / 120.;
const R: f32 = 0.29;
const WALL: f32 = 0.18;
const JUMP: u32 = 4096;

pub struct Field {
    heights: Vec<f32>,
    obstacles: Vec<Solid>,
}

struct Solid {
    center: Vec2,
    radius: Vec2,
    top: f32,
    trunk: bool,
}

impl Field {
    pub fn new(mesh: &Mesh) -> Self {
        let mut obstacles = Vec::new();
        for &[x, y, z, s] in &mesh.trees {
            obstacles.push(Solid {
                center: Vec2::new(x, z),
                radius: Vec2::splat(0.17 * s),
                top: y + 6.5 * s,
                trunk: true,
            });
        }
        for &[x, y, z, r] in &mesh.rocks {
            obstacles.push(Solid {
                center: Vec2::new(x, z),
                radius: Vec2::new(r, r * 1.25),
                top: y + 0.78 * r,
                trunk: false,
            });
        }
        // The first two quads are sky and water. Use the actual triangle split
        // of Mesh::strip instead of sampling the continuous terrain function.
        Self {
            heights: mesh.vertices[8..8 + 321 * 361]
                .iter()
                .map(|v| v[1])
                .collect(),
            obstacles,
        }
    }
    fn floor(&self, p: Vec2) -> f32 {
        let u = p.x / 0.8 + 160.;
        let v = (30. - p.y) / 0.8;
        let i = (v as usize) * 321 + u as usize;
        let (x, z) = (u.fract(), v.fract());
        let h = &self.heights;
        if x + z <= 1. {
            h[i] * (1. - x - z) + h[i + 1] * x + h[i + 321] * z
        } else {
            h[i + 322] * (x + z - 1.) + h[i + 1] * (1. - z) + h[i + 321] * (1. - x)
        }
    }
    // Rounded player footprint against trunk cylinders and elliptical rock
    // columns. Low steps can be climbed; higher tops require clearance.
    fn contact(&self, p: Vec2, feet: f32) -> (f32, u32) {
        let mut base = self.floor(p);
        let mut blocked = 0;
        for o in &self.obstacles {
            let d = (p - o.center).abs();
            if d.x > 2. || d.y > 2. {
                continue;
            }
            let footprint = o.radius + Vec2::splat(R);
            if (d / footprint).length_squared() >= 1. {
                continue;
            }
            if o.trunk && feet < o.top {
                blocked |= 1;
            } else if o.top > feet + WALL {
                blocked |= 2;
            } else {
                base = base.max(o.top);
            }
        }
        (base, blocked)
    }
}

pub struct Player {
    pub pos: Vec3,
    pub yaw: f32,
    pub facing: f32,
    pub pitch: f32,
    pub speed_y: f32,
    pub grounded: bool,
    pub stride: f32,
    pub hits: u32,
    previous: u32,
    pending: bool,
    remainder: f32,
}

impl Player {
    pub fn spawn(field: &Field, point: u32) -> Self {
        let p = match point {
            2 => Vec2::new(11.41, -2.1),
            3 => Vec2::new(6.7, -2.),
            _ => Vec2::new(9.04, 1.2),
        };
        let (y, hits) = field.contact(p, field.floor(p));
        debug_assert_eq!(hits, 0);
        Self {
            pos: Vec3::new(p.x, y, p.y),
            yaw: 0.,
            facing: 0.,
            pitch: 0.27,
            speed_y: 0.,
            grounded: true,
            stride: 0.,
            hits: 0,
            previous: 0,
            pending: false,
            remainder: 0.,
        }
    }

    pub fn pose(&self, field: &Field) -> (Vec3, Vec3) {
        let target = self.pos + Vec3::Y * 1.13;
        let (s, c) = self.yaw.sin_cos();
        let mut eye = target
            + Vec3::new(
                -s * self.pitch.cos(),
                self.pitch.sin(),
                c * self.pitch.cos(),
            ) * 4.6;
        // Lift the boom over the hillside, including between camera and player.
        for j in 1..=12 {
            let t = j as f32 / 12.;
            let q = target.lerp(eye, t);
            let lift = field.floor(q.xz()) + 0.4 - q.y;
            eye.y += lift.max(0.) / t;
        }
        (eye, target)
    }

    pub fn advance(&mut self, field: &Field, keys: u32, dt: f32) {
        if !dt.is_finite() {
            return;
        }
        self.pending |= keys & !self.previous & JUMP != 0;
        self.previous = keys;
        self.remainder += dt.clamp(0., 0.05);
        while self.remainder + 1e-7 >= STEP {
            self.remainder = (self.remainder - STEP).max(0.);
            self.step(field, keys);
        }
    }

    fn step(&mut self, field: &Field, keys: u32) {
        let axis = |i: u32| ((keys >> i) & 1) as f32 - ((keys >> (i + 1)) & 1) as f32;
        self.yaw += axis(6) * STEP * 2.1;
        self.pitch = (self.pitch - axis(8) * STEP * 1.2).clamp(-0.04, 1.);
        let (s, c) = self.yaw.sin_cos();
        let dir = (Vec2::new(s, -c) * axis(0) + Vec2::new(c, s) * axis(2)).normalize_or_zero();
        let speed = if keys & 3072 == 0 { 3.6 } else { 6.3 };
        if dir != Vec2::ZERO {
            self.facing = dir.x.atan2(-dir.y);
        }
        if std::mem::take(&mut self.pending) && self.grounded {
            self.speed_y = 5.7;
            self.grounded = false;
        }
        let start = self.pos.xz();
        let mut p = start;
        // Each substep is at most 5.25 cm. Axis separation allows wall sliding.
        for i in 0..2 {
            if dir[i] == 0. {
                continue;
            }
            let mut next = p;
            next[i] += dir[i] * speed * STEP;
            next = next.clamp(Vec2::new(-38., -145.), Vec2::new(38., 12.));
            let (h, hit) = field.contact(next, self.pos.y);
            self.hits |= hit;
            if hit == 0 && h - self.pos.y <= if self.grounded { WALL } else { 0. } {
                p = next;
            }
        }
        let floor = field.contact(p, self.pos.y).0;
        self.speed_y -= 9.81 * STEP;
        let y = self.pos.y + self.speed_y * STEP;
        self.grounded = y <= floor || (self.grounded && self.pos.y - floor <= 0.1);
        self.pos = Vec3::new(p.x, if self.grounded { floor } else { y }, p.y);
        if self.grounded {
            self.speed_y = 0.;
            let distance = p.distance(start);
            self.stride = if distance > 0. {
                self.stride + distance * 3.6
            } else {
                0.
            };
        }
    }
}

impl crate::Scene {
    pub fn player_tick(&mut self, tick: u32) {
        let t = tick % 720;
        if t.is_multiple_of(240) {
            self.spawn_player(1 + t / 240);
        }
        let keys = match t {
            0..=29 => 0,
            30..=109 => 1,
            110 => 1 | JUMP,
            111..=209 => 1,
            240..=299 => 1,
            300 => 1 | JUMP,
            301..=379 => 1,
            380..=409 => 4,
            410..=479 => 1,
            480..=529 => 8 | 1024,
            530..=574 => 1 | 128,
            575 => 1 | JUMP,
            576..=679 => 1 | 1024,
            _ => 0,
        };
        self.walk(keys, 1. / 60.);
    }
    pub fn player_state(&self) -> [f32; 6] {
        let p = self.world.as_ref().unwrap().player.as_ref().unwrap();
        [
            p.pos.x,
            p.pos.y,
            p.pos.z,
            p.speed_y,
            u8::from(p.grounded) as f32,
            p.hits as f32,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_air_jump_or_held_repeat() {
        let field = Field::new(&Mesh::build());
        let mut p = Player::spawn(&field, 1);
        let initial = p.pos;
        p.advance(&field, JUMP, STEP / 2.);
        p.advance(&field, 0, STEP / 2.);
        assert!(!p.grounded);
        let speed = p.speed_y;
        p.advance(&field, JUMP, STEP);
        assert!(p.speed_y < speed);
        for _ in 0..240 {
            p.advance(&field, JUMP, STEP);
        }
        assert!(p.grounded && p.pos.distance(initial) < 0.001);
    }
    #[test]
    fn jumps_collisions_and_fixed_step() {
        let f = Field::new(&Mesh::build());
        for (point, hit) in [(1, 2), (2, 1)] {
            let mut a = Player::spawn(&f, point);
            for _ in 0..80 {
                a.advance(&f, 1, 1. / 60.);
            }
            assert_eq!(a.hits, hit);
            let stop = a.pos;
            let mut peak = 0f32;
            for _ in 0..100 {
                a.advance(&f, 1 | JUMP, 1. / 60.);
                peak = peak.max(a.pos.y - stop.y);
                assert!(a.pos.y >= f.floor(a.pos.xz()) - 0.001);
            }
            assert!(
                (1.5..1.8).contains(&peak),
                "{point} {stop} peak {peak} end {}",
                a.pos
            );
            assert!(a.grounded);
            if point == 2 {
                assert!(stop.distance(a.pos) < 0.01);
            } else {
                assert!(a.pos.z < stop.z - 2.);
            }
        }
        let mut a = Player::spawn(&f, 3);
        let mut b = Player::spawn(&f, 3);
        for _ in 0..30 {
            a.advance(&f, 1 | JUMP, 1. / 30.);
        }
        for _ in 0..120 {
            b.advance(&f, 1 | JUMP, STEP);
        }
        assert!(a.pos.distance(b.pos) < 0.001);
    }
}
