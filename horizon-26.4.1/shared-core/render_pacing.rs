use std::time::Duration;
use crate::graphics::FrameGeneration as Mode;

/// Real frames plus the fraction that actually produce an intermediate frame.
pub fn real_limit(hz: u32, share: Option<f32>) -> u32 {
    let ratio = share.filter(|v| v.is_finite()).unwrap_or(0.0).clamp(0.0, 1.0);
    (hz as f32 / (1.0 + ratio)).floor() as u32
}

pub fn smooth_interval(previous: Duration, sample: Duration) -> Duration {
    // A loading stall must not make the presenter sleep through later refreshes.
    if sample > Duration::from_millis(100) {
        return previous;
    }
    let sample = sample.clamp(previous / 2, previous * 2);
    previous.mul_f32(0.8) + sample.mul_f32(0.2)
}

#[derive(Default)]
pub struct Tuning {
    pub mode: Mode,
    level: u8,
    trend: Trend,
    streak: u32,
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Trend {
    #[default]
    Hold,
    Reduce,
    Improve,
    Native,
}

impl Tuning {
    pub fn set(&mut self, mode: Mode) {
        if self.mode != mode {
            self.mode = mode;
            self.level = match mode {
                Mode::Performance => 2,
                Mode::Balanced | Mode::Auto => 1,
                _ => 0,
            };
            self.trend = Trend::Hold;
            self.streak = 0;
        }
    }

    pub fn extent(&self, display: [u32; 2]) -> [u32; 2] {
        display.map(|n| (n * (4 - u32::from(self.level))).div_ceil(4).max(128).min(n))
    }

    // Use sustained pressure, not one slow chunk upload. Recover quality more
    // slowly than we shed work. Native presentation needs reliable GPU timing.
    pub fn observe(&mut self, active: bool, hz: u32, gpu: Option<f32>, cpu: f32, frame: f32) -> bool {
        if self.mode != Mode::Auto || hz == 0 {
            return active;
        }
        let budget = 1000.0 / hz as f32;
        let gpu = gpu.filter(|v| v.is_finite() && *v > 0.0);
        let work = cpu.max(gpu.unwrap_or(0.0));
        let trend = if !active {
            if work > budget * 1.12 || (gpu.is_none() && frame > budget * 1.25) {
                Trend::Reduce
            } else {
                Trend::Hold
            }
        } else if work > budget * 1.75 || frame > budget * 2.25 {
            Trend::Reduce
        } else if gpu.is_some() && work < budget * 0.80 && frame < budget * 2.15 {
            Trend::Native
        } else if self.level > 0 && work < budget * 1.35 && frame < budget * 2.10 {
            Trend::Improve
        } else {
            Trend::Hold
        };
        if self.trend != trend {
            self.trend = trend;
            self.streak = 0;
        }
        self.streak = self.streak.saturating_add(1);
        match trend {
            Trend::Reduce if self.streak >= 30 => {
                self.streak = 0;
                if active {
                    self.level = (self.level + 1).min(2);
                }
                true
            }
            Trend::Native if self.streak >= 120 => {
                self.streak = 0;
                false
            }
            Trend::Improve if self.streak >= 180 => {
                self.streak = 0;
                self.level = self.level.saturating_sub(1);
                active
            }
            _ => active,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_budget_counts_the_generated_fraction() {
        assert_eq!(real_limit(60, None), 60);
        assert_eq!(real_limit(60, Some(1.0)), 30);
        assert_eq!(real_limit(120, Some(0.5)), 80);
        assert_eq!(real_limit(120, Some(1.0)), 60);
        assert_eq!(real_limit(120, Some(f32::NAN)), 120);
    }

    #[test]
    fn sustained_load_changes_flow_quality_and_restores_generation() {
        let mut t = Tuning::default();
        t.set(Mode::Auto);
        let screen = [1921, 1081];
        for _ in 0..29 {
            assert!(t.observe(true, 120, Some(19.0), 4.0, 21.0));
        }
        assert_eq!(t.extent(screen), [1441, 811]);
        assert!(t.observe(true, 120, Some(19.0), 4.0, 21.0));
        assert_eq!(t.extent(screen), [961, 541]);
        for _ in 0..180 {
            assert!(t.observe(true, 120, Some(9.0), 4.0, 16.7));
        }
        assert_eq!(t.extent(screen), [1441, 811]);
        let mut active = true;
        for _ in 0..120 {
            active = t.observe(active, 120, Some(5.0), 4.0, 16.7);
        }
        assert!(!active);
        for _ in 0..30 {
            active = t.observe(active, 120, Some(11.0), 4.0, 12.0);
        }
        assert!(active);
        t.set(Mode::Fsr31);
        assert_eq!(t.extent(screen), screen);
        t.set(Mode::Performance);
        assert_eq!(t.extent(screen), [961, 541]);
    }

    #[test]
    fn long_pause_does_not_delay_future_pairs() {
        let dt = Duration::from_millis(16);
        assert_eq!(smooth_interval(dt, Duration::from_secs(1)), dt);
        assert!(smooth_interval(dt, dt * 5) < Duration::from_millis(20));
    }
}
