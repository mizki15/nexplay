use glam::Vec3;
use std::f32::consts::TAU;

pub const COUNT: u32 = 1024;
pub struct Mesh {
    pub vertices: Vec<[f32; 8]>,
    pub indices: Vec<u32>,
    pub rocks: Vec<[f32; 4]>,
    pub trees: Vec<[f32; 4]>,
    pub ranges: [std::ops::Range<u32>; 4],
}

pub fn river(z: f32) -> f32 {
    6. * (z * 0.074).sin() + 2.5 * (z * 0.143).cos()
}

pub(crate) fn ground(x: f32, z: f32) -> f32 {
    let bank = (x - river(z)).abs() - 4.5;
    let waves = (x * 0.29 + z * 0.12).sin() + (z * 0.39 - x * 0.08).cos() * 0.5;
    let slope = bank.max(0.);
    let hills = slope * 0.19 + (slope * 0.24).min(2.4) * waves + 0.2 * (x * 1.7 + z * 0.7).cos();
    let ridge = ((x.abs() - 39.).max(-z - 154.) * 0.022).clamp(0., 1.);
    let crags = 16.
        + 10. * (x * 0.052 + z * 0.043).cos()
        + 8. * (z * 0.051 - x * 0.079).sin()
        + 3. * (x * 0.25 + z * 0.19).sin()
        + 1.5 * (x * 0.93 - z * 0.7).cos();
    -0.05 + bank.clamp(-2., 1.) * 0.62 + hills.max(0.) + ridge * crags
}

struct Random(u32);
impl Random {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.0 >> 8) as f32 / 16777216.
    }
}

impl Mesh {
    fn vertex(&mut self, p: Vec3, kind: f32, n: Vec3, tint: f32) {
        self.vertices
            .push([p.x, p.y, p.z, kind, n.x, n.y, n.z, tint]);
    }
    fn strip(&mut self, start: u32, steps: u32) {
        for i in 0..steps {
            let a = start + i;
            let b = a + steps + 1;
            self.indices.extend([a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    fn terrain(&mut self) {
        // Sky and river. Ground coverage extends past the camera's far plane.
        for kind in [0., 1.] {
            let start = self.vertices.len() as u32;
            for z in [-280., 50.] {
                for x in [-150., 150.] {
                    self.vertex(Vec3::new(x, 0., z), kind, Vec3::Y, 1.);
                }
            }
            self.strip(start, 1);
        }
        let start = self.vertices.len() as u32;
        for j in 0..=360 {
            let z = 30. - j as f32 * 0.8;
            for i in 0..=320 {
                let x = (i as f32 - 160.) * 0.8;
                let n = Vec3::new(
                    ground(x - 0.4, z) - ground(x + 0.4, z),
                    0.8,
                    ground(x, z - 0.4) - ground(x, z + 0.4),
                )
                .normalize();
                self.vertex(Vec3::new(x, ground(x, z), z), 2., n, 1.);
            }
            if j > 0 {
                self.strip(start + (j - 1) * 321, 320);
            }
        }
        let mut rng = Random(20261227);
        for i in 0..COUNT {
            let z = 12. - rng.next() * 181.;
            let side = if i % 2 == 0 { 1. } else { -1. };
            let x = river(z) + side * (6.2 + 43. * rng.next());
            let scale = 0.57 + 0.81 * rng.next();
            self.trees.push([x, ground(x, z) - 0.54, z, scale]);
        }
        // Bake soft contact shadows into terrain vertices.
        for &[x, _, z, s] in &self.trees {
            let cx = (x / 0.8 + 160.) as i32;
            let cz = ((30. - z) / 0.8) as i32;
            for j in cz - 4..=cz + 5 {
                for i in cx - 4..=cx + 7 {
                    let v = &mut self.vertices[(start as i32 + j * 321 + i) as usize];
                    let d = ((v[0] - x - 1.3 * s) * 0.5).powi(2) + (v[2] - z + 0.4 * s).powi(2);
                    v[7] = v[7].min(0.52 + 0.48 * (d / (3. * s * s)).min(1.));
                }
            }
        }
        for i in 0..460 {
            let z = 12. - rng.next() * 172.;
            let x = river(z) + (if i % 2 == 0 { 1. } else { -1. }) * (3. + rng.next() * 6.);
            let r = 0.15 + 1.05 * rng.next().powi(3);
            let center = Vec3::new(x, ground(x, z), z);
            self.rocks.push([x, center.y, z, r]);
            let start = self.vertices.len() as u32;
            for j in 0..=5 {
                let (sn, cs) = (TAU * j as f32 / 10.).sin_cos();
                for k in 0..=9 {
                    let (s, c) = (TAU * k as f32 / 9.).sin_cos();
                    let n = Vec3::new(c * sn, cs, s * sn);
                    let p = center
                        + n * Vec3::new(1., 0.76, 1.25)
                            * r
                            * (1. + 0.13 * (5. * s + 3. * cs).sin());
                    self.vertex(p, 3., n, 0.8 + 0.2 * cs);
                }
                if j > 0 {
                    self.strip(start + (j - 1) * 10, 9);
                }
            }
        }
    }
    fn pine(&mut self, sides: u32, layers: u32, rings: u32) {
        // Tapered trunk followed by overlapping, scalloped whorls of branches.
        for layer in 0..=layers {
            let trunk = layer == layers;
            let h = layer as f32 / layers as f32;
            let base = if trunk { 0. } else { 1.55 + h * 5.9 };
            let top = if trunk {
                6.5
            } else {
                (base + 2.25 - 0.8 * h).min(8.3)
            };
            let steps = if trunk { 1 } else { rings };
            let segments = if trunk { sides / 2 } else { sides };
            let start = self.vertices.len() as u32;
            for j in 0..=steps {
                let f = j as f32 / steps as f32;
                for k in 0..=segments {
                    let a = TAU * (k % segments) as f32 / segments as f32 + h * 11.;
                    let (s, c) = a.sin_cos();
                    let lobe = (a * 5. + h * 31.).sin() * 0.5 + 0.5 * (a * 9.).cos();
                    let radius = if trunk {
                        0.17 - 0.1 * f
                    } else {
                        (1.58 - 1.22 * h) * (1. - f) * (1. + 0.085 * lobe - 0.28 * f)
                    };
                    let y =
                        base + (top - base) * f + if trunk { 0. } else { 0.14 * lobe * (1. - f) };
                    let normal =
                        Vec3::new(c, if trunk { 0. } else { 0.4 + 0.28 * f }, s).normalize();
                    self.vertex(
                        Vec3::new(c * radius, y, s * radius),
                        if trunk { 4. } else { 5. },
                        normal,
                        0.79 + 0.3 * h + 0.11 * lobe,
                    );
                }
                if j > 0 {
                    self.strip(start + (j - 1) * (segments + 1), segments);
                }
            }
        }
    }
    // Joint 0 is the torso. Limbs rotate around hip and shoulder pivots in WGSL.
    pub fn hiker(&mut self) -> std::ops::Range<u32> {
        let first = self.indices.len() as u32;
        let mut part = |joint: u32, center: [f32; 3], size: [f32; 3], rgb: u32| {
            let base = self.vertices.len() as u32;
            let scale = Vec3::from(size);
            for j in 0..=8 {
                let (a, b) = (TAU * j as f32 / 16.).sin_cos();
                for i in 0..=12 {
                    let (s, c) = (TAU * i as f32 / 12.).sin_cos();
                    let n = Vec3::new(a * c, b, a * s);
                    self.vertex(
                        Vec3::from(center) + scale * n,
                        (6 + joint) as f32,
                        (n / scale).normalize(),
                        rgb as f32,
                    );
                }
                if j > 0 {
                    self.strip(base + (j - 1) * 13, 12);
                }
            }
        };
        let coat = 0xf64f18;
        let navy = 0x172b42;
        let boot = 0x321f1b;
        let gold = 0xffb624;
        part(0, [0., 0.99, 0.], [0.262, 0.38, 0.18], coat);
        part(0, [0., 1.29, 0.], [0.245, 0.115, 0.22], gold);
        part(0, [0., 1.49, -0.018], [0.172, 0.197, 0.166], 0xe59e69);
        part(0, [0., 1.51, 0.045], [0.183, 0.165, 0.158], boot);
        part(0, [0., 1.62, 0.], [0.248, 0.041, 0.236], 0x6b351d);
        part(0, [0., 1.663, 0.], [0.189, 0.122, 0.18], gold);
        part(0, [0., 1.02, 0.173], [0.215, 0.295, 0.134], 0x155363);
        part(0, [0., 0.964, 0.27], [0.154, 0.121, 0.07], 0x15898b);
        part(0, [0., 1.242, 0.22], [0.275, 0.068, 0.074], 0xa4c9ad);
        for (j, side) in [(1, -1.), (2, 1.)] {
            part(0, [side * 0.112, 1.247, 0.228], [0.026, 0.074, 0.079], navy);
            part(0, [side * 0.064, 1.514, -0.17], [0.016, 0.023, 0.012], navy);
            part(j, [side * 0.119, 0.445, 0.], [0.111, 0.363, 0.117], navy);
            part(j, [side * 0.119, 0.13, 0.], [0.115, 0.12, 0.127], boot);
            part(
                j,
                [side * 0.119, 0.077, -0.052],
                [0.122, 0.077, 0.181],
                boot,
            );
            part(j, [side * 0.119, 0.221, 0.], [0.117, 0.036, 0.12], gold);
            part(
                j + 2,
                [side * 0.276, 1.051, 0.],
                [0.095, 0.244, 0.109],
                coat,
            );
            part(
                j + 2,
                [side * 0.299, 0.835, -0.035],
                [0.081, 0.137, 0.087],
                coat,
            );
            part(
                j + 2,
                [side * 0.302, 0.702, -0.056],
                [0.076, 0.09, 0.075],
                navy,
            );
        }
        first..self.indices.len() as u32
    }

    pub fn build() -> Self {
        let mut m = Self {
            vertices: vec![],
            indices: vec![],
            trees: vec![],
            rocks: vec![],
            ranges: std::array::from_fn(|_| 0..0),
        };
        m.terrain();
        m.ranges[0] = 0..m.indices.len() as u32;
        for (i, (s, l, r)) in [(32, 12, 3), (20, 12, 2), (12, 12, 1)]
            .into_iter()
            .enumerate()
        {
            let begin = m.indices.len() as u32;
            m.pine(s, l, r);
            m.ranges[i + 1] = begin..m.indices.len() as u32;
        }
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ranges_and_cull_bounds() {
        let mesh = Mesh::build();
        assert_eq!(mesh.trees.len(), COUNT as usize);
        assert_eq!(
            mesh.ranges.each_ref().map(|r| r.len() / 3),
            [271804, 2336, 980, 300]
        );
        for &i in &mesh.indices[mesh.ranges[1].start as usize..] {
            let [x, y, z, ..] = mesh.vertices[i as usize];
            assert!(x.abs() <= 1.75 && z.abs() <= 1.75 && (0.0..=8.4).contains(&y));
        }
    }
}
