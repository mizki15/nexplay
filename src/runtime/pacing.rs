//! Feedback from successful presents. Keep the residency budget independent.
const MIB: usize = 1 << 20;
const WINDOW: usize = 24;

pub struct Pacing {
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
        Self::new(ceiling, adaptive)
    }

    fn new(ceiling: usize, adaptive: bool) -> Self {
        Self {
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

    pub fn presented(&mut self, ms: f64, sent: usize) {
        if !self.adaptive {
            return;
        }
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
        if sent == 0 || self.count < 3 {
            self.good = 0;
            return;
        }
        let mut recent = self.history;
        let (_, base, _) =
            recent[..self.count].select_nth_unstable_by(self.count / 4, f64::total_cmp);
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
