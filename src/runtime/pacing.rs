//! Feedback from successful presents. Keep the residency budget independent.
const MIB: usize = 1 << 20;
const WINDOW: usize = 24;

#[derive(PartialEq, Eq, Clone, Copy)]
pub enum Feedback {
    Present,
    Observe,
    Cost,
}

pub struct Pacing {
    pub feedback: Feedback,
    target_ms: f64,
    last_sample: Option<u64>,
    frame: u64,
    pub limit: usize,
    ceiling: usize,
    adaptive: bool,
    previous: Option<f64>,
    history: [f64; WINDOW],
    count: usize,
    index: usize,
    good: u8,
}

impl Pacing {
    pub fn configured() -> Self {
        let fixed = std::env::var("NEXPLAY_UPLOAD_KIB")
            .ok()
            .and_then(|s| s.parse::<usize>().ok());
        // Existing explicit limits remain fixed unless the caller opts in.
        let adaptive = match std::env::var("NEXPLAY_ADAPTIVE").as_deref() {
            Ok("1") => true,
            Ok("0") => false,
            _ => fixed.is_none(),
        };
        let ceiling = fixed
            .unwrap_or(if adaptive { 5120 } else { 2048 })
            .clamp(64, 65536)
            << 10;
        let mut p = Self::new(ceiling, adaptive);
        if adaptive {
            p.feedback = match std::env::var("NEXPLAY_FEEDBACK").as_deref() {
                Ok("present") => Feedback::Present,
                Ok("observe") => Feedback::Observe,
                _ => Feedback::Cost,
            };
        }
        p
    }

    fn new(ceiling: usize, adaptive: bool) -> Self {
        Self {
            feedback: Feedback::Present,
            target_ms: 1000. / 60.,
            last_sample: None,
            frame: 0,
            limit: if adaptive {
                ceiling.min(2 * MIB)
            } else {
                ceiling
            },
            ceiling,
            adaptive,
            previous: None,
            history: [0.; WINDOW],
            count: 0,
            index: 0,
            good: 0,
        }
    }

    // Keep independent headroom on the two timelines. CPU and GPU can overlap.
    pub fn observe(&mut self, c: nexplay::StreamCost) {
        if self.feedback != Feedback::Cost
            || self.frame.saturating_sub(c.frame) > 4
            || self.last_sample.is_some_and(|last| c.frame <= last)
        {
            return;
        }
        self.last_sample = Some(c.frame);
        if c.bytes == 0 {
            return;
        }
        let frame = self.target_ms;
        let pressure = |draw: f64, copy: f64| {
            let headroom = (0.75 * frame - draw).clamp(0.04 * frame, 0.28 * frame);
            (copy / headroom).max(draw / (0.72 * frame))
        };
        let load = pressure(c.cpu_draw, c.cpu_copy).max(pressure(c.gpu_draw, c.gpu_copy));
        if load > 1.0 {
            self.limit = (self.limit / 2).max(self.ceiling.min(MIB / 2));
        } else if load < 0.75 && c.bytes >= self.limit / 2 {
            self.limit = (self.limit + MIB).min(self.ceiling);
        }
    }

    pub fn presented(&mut self, ms: f64, sent: usize) {
        if !self.adaptive {
            return;
        }
        self.frame += 1;
        let Some(last) = self.previous.replace(ms) else {
            return;
        };
        let elapsed = ms - last;
        // Use a lower quartile so occasional stalls do not raise the target.
        // Exclude pauses and compressed catch-up frames from calibration.
        if (2.0..=50.0).contains(&elapsed) {
            self.history[self.index] = elapsed;
            self.index = (self.index + 1) % WINDOW;
            self.count = (self.count + 1).min(WINDOW);
        }
        if self.count < 3 {
            self.good = 0;
            return;
        }
        let mut recent = self.history;
        let (_, base, _) =
            recent[..self.count].select_nth_unstable_by(self.count / 4, f64::total_cmp);
        self.target_ms = *base;
        if sent == 0
            || self
                .last_sample
                .is_some_and(|f| self.frame.saturating_sub(f) <= 5)
        {
            self.good = 0;
            return;
        }
        if elapsed > *base * 1.25 {
            self.limit = (self.limit / 2).max(self.ceiling.min(MIB / 2));
            self.good = 0;
        } else if elapsed >= 2. && elapsed <= *base * 1.12 {
            self.good += 1;
            if self.good == 2 {
                self.limit = (self.limit + MIB).min(self.ceiling);
                self.good = 0;
            }
        } else {
            self.good = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn measured() -> Pacing {
        let mut p = Pacing::new(5 * MIB, true);
        p.feedback = Feedback::Cost;
        for i in 0..8 {
            p.presented(6. * i as f64, 0);
        }
        p
    }

    #[test]
    fn each_stage_can_limit_uploads() {
        for (cpu_draw, cpu_copy, gpu_draw, gpu_copy) in [
            (5., 0.1, 0., 0.),
            (0., 2., 0., 0.),
            (0., 0., 5., 0.1),
            (0., 0., 0., 2.),
            (3.9, 0.8, 0., 0.),
            (0., 0., 3.9, 0.8),
        ] {
            let mut p = measured();
            let cost = nexplay::StreamCost {
                frame: 6,
                bytes: 2 * MIB,
                cpu_draw,
                cpu_copy,
                gpu_draw,
                gpu_copy,
            };
            p.observe(cost);
            assert_eq!(p.limit, MIB);
            p.observe(cost);
            assert_eq!(p.limit, MIB);
            p.observe(nexplay::StreamCost {
                frame: 7,
                bytes: MIB,
                ..Default::default()
            });
            assert_eq!(p.limit, 2 * MIB);
        }
    }

    #[test]
    fn stale_measurements_and_missing_feedback() {
        let mut p = measured();
        p.observe(nexplay::StreamCost {
            frame: 2,
            bytes: MIB,
            cpu_copy: 10.,
            ..Default::default()
        });
        assert_eq!(p.limit, 2 * MIB);
        p.observe(nexplay::StreamCost {
            frame: 7,
            bytes: 1024,
            ..Default::default()
        });
        p.presented(54., MIB);
        assert_eq!(p.limit, 2 * MIB);
        for ms in [60., 66., 72.] {
            p.presented(ms, 0);
        }
        p.presented(84., MIB);
        assert_eq!(p.limit, MIB);
    }

    #[test]
    fn learns_refresh_rate_backs_off_and_recovers() {
        for frame in [6., 16.67, 33.33] {
            let mut p = Pacing::new(5 * MIB, true);
            let mut now = 0.;
            for _ in 0..12 {
                now += frame;
                p.presented(now, 1);
            }
            assert_eq!(p.limit, 5 * MIB);
            now += frame * 1.17;
            p.presented(now, 1);
            assert_eq!(p.limit, 5 * MIB);
            for _ in 0..5 {
                now += frame * 2.;
                p.presented(now, 1);
            }
            assert_eq!(p.limit, MIB / 2);
            for _ in 0..6 {
                now += frame;
                p.presented(now, 0);
            }
            assert_eq!(p.limit, MIB / 2);
            for _ in 0..2 {
                now += frame;
                p.presented(now, 1);
            }
            assert_eq!(p.limit, MIB + MIB / 2);
        }
    }
    #[test]
    fn respects_small_caps_and_fixed_mode() {
        for (cap, adaptive) in [(64 << 10, true), (4 * MIB, false)] {
            let mut p = Pacing::new(cap, adaptive);
            for ms in [0., 6., 12., 18., 24., 1024., 1030., 1036.] {
                p.presented(ms, 1);
                assert_eq!(p.limit, cap);
            }
        }
    }
}
