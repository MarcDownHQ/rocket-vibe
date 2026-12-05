//! The rates a call carried as raw PCM meets: this side's 48 kHz mono to the
//! call's 16 kHz, and the far side's 16 kHz back to 48 kHz stereo.

/// Taps of the 48 kHz low-pass ahead of the 16 kHz call.
const TAPS: usize = 95;
/// Where it cuts: below the call's 8 kHz Nyquist with room for the slope.
const CUTOFF_HZ: f64 = 6_800.0;

/// This side's 48 kHz mono as the call's 16 kHz: low-passed, then one sample
/// in three. The filter's history carries over from one 10 ms frame to the
/// next, so the frames join without a click.
pub struct Decimator {
    taps: Vec<f32>,
    history: Vec<f32>,
    phase: usize,
}

impl Default for Decimator {
    fn default() -> Self {
        Self::new()
    }
}

impl Decimator {
    pub fn new() -> Self {
        let centre = (TAPS - 1) as f64 / 2.0;
        let fc = CUTOFF_HZ / 48_000.0;
        let raw: Vec<f64> = (0..TAPS)
            .map(|n| {
                let x = n as f64 - centre;
                let sinc = if x == 0.0 {
                    2.0 * fc
                } else {
                    (2.0 * std::f64::consts::PI * fc * x).sin() / (std::f64::consts::PI * x)
                };
                let t = 2.0 * std::f64::consts::PI * n as f64 / (TAPS - 1) as f64;
                sinc * (0.42 - 0.5 * t.cos() + 0.08 * (2.0 * t).cos())
            })
            .collect();
        let sum: f64 = raw.iter().sum();
        Self { taps: raw.iter().map(|t| (t / sum) as f32).collect(), history: vec![0.0; TAPS], phase: 0 }
    }

    pub fn push(&mut self, frame: &[i16]) -> Vec<i16> {
        let mut out = Vec::with_capacity(frame.len() / 3 + 1);
        for &sample in frame {
            self.history.rotate_left(1);
            self.history[TAPS - 1] = sample as f32;
            self.phase = (self.phase + 1) % 3;
            if self.phase == 0 {
                let y: f32 = self.history.iter().zip(&self.taps).map(|(x, t)| x * t).sum();
                out.push(y.round().clamp(i16::MIN as f32, i16::MAX as f32) as i16);
            }
        }
        out
    }
}

/// 60 ms of the far side's 16 kHz mono as six 10 ms frames of 48 kHz stereo.
pub fn upsampled(frame: &[i16]) -> Vec<Vec<i16>> {
    let mut mono = Vec::with_capacity(frame.len() * 3);
    for (i, &s) in frame.iter().enumerate() {
        let next = frame.get(i + 1).copied().unwrap_or(s) as i32;
        let s = s as i32;
        mono.extend([s, s + (next - s) / 3, s + 2 * (next - s) / 3].map(|v| v as i16));
    }
    mono.chunks(480).map(|c| c.iter().flat_map(|&s| [s, s]).collect()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rates_meet_in_frames_of_the_right_size() {
        let ten_ms = vec![300i16; 480];
        let mut decimator = Decimator::new();
        decimator.push(&ten_ms);
        let settled = decimator.push(&ten_ms);
        assert_eq!(settled.len(), 160);
        assert!(settled.iter().all(|&s| (299..=301).contains(&s)), "a level passes unchanged");
        let sixty_ms: Vec<i16> = (0..960).map(|i| (i % 100) as i16).collect();
        let frames = upsampled(&sixty_ms);
        assert_eq!(frames.len(), 6);
        assert!(frames.iter().all(|f| f.len() == 960), "10 ms of stereo each");
        assert_eq!((frames[0][0], frames[0][1]), (0, 0), "the same sample on both channels");
    }

    fn tone(rate: f64, hz: f64, samples: usize) -> Vec<i16> {
        (0..samples).map(|n| (8000.0 * (2.0 * std::f64::consts::PI * hz * n as f64 / rate).sin()) as i16).collect()
    }

    /// The amplitude of `hz` in `signal` (Goertzel), on the tone's scale.
    fn level(signal: &[i16], rate: f64, hz: f64) -> f64 {
        let w = 2.0 * std::f64::consts::PI * hz / rate;
        let (mut a, mut b) = (0.0f64, 0.0f64);
        for &x in signal {
            let c = x as f64 + 2.0 * w.cos() * a - b;
            b = a;
            a = c;
        }
        (a * a + b * b - 2.0 * w.cos() * a * b).sqrt() * 2.0 / signal.len() as f64
    }

    fn down(signal: &[i16]) -> Vec<i16> {
        let mut decimator = Decimator::new();
        signal.chunks(480).flat_map(|f| decimator.push(f)).collect()
    }

    fn up(signal: &[i16]) -> Vec<i16> {
        signal.chunks(960).flat_map(upsampled).flat_map(|f| f.into_iter().step_by(2).collect::<Vec<_>>()).collect()
    }

    #[test]
    fn this_side_above_8_khz_does_not_fold_back_into_the_call() {
        let alias = level(&down(&tone(48_000.0, 10_000.0, 48_000))[1600..], 16_000.0, 6_000.0);
        assert!(alias < 80.0, "a 10 kHz tone folds back as 6 kHz at {alias:.0} of 8000");
        let speech = level(&down(&tone(48_000.0, 1_000.0, 48_000))[1600..], 16_000.0, 1_000.0);
        assert!(speech > 7_000.0, "1 kHz goes through at {speech:.0} of 8000");
    }

    #[test]
    fn the_far_side_plays_without_images_above_8_khz() {
        let out = up(&tone(16_000.0, 1_000.0, 16_000));
        let image = level(&out[4800..], 48_000.0, 15_000.0);
        assert!(image < 80.0, "1 kHz from the call images at 15 kHz at {image:.0} of 8000");
        let speech = level(&out[4800..], 48_000.0, 1_000.0);
        assert!(speech > 7_000.0, "1 kHz plays at {speech:.0} of 8000");
    }
}
