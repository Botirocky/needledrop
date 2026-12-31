use crate::dsp::Tap;
use rustfft::{num_complex::Complex, Fft, FftPlanner};
use std::sync::Arc;

pub const BARS: usize = 112;
pub const FFT: usize = 4096;
pub const FLOOR: f32 = -78.0;
pub const F_MIN: f32 = 20.0;
pub const F_MAX: f32 = 20000.0;

pub struct Spectrum {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    pub frames: Vec<[f32; 2]>,
    work: Vec<Complex<f32>>,
    pub raw: [f32; BARS],
    pub level: Vec<f32>,
    pub peak: Vec<f32>,
    pub vu: [f32; 2],
}

pub fn freq_to_x(f: f32) -> f32 {
    (f / F_MIN).ln() / (F_MAX / F_MIN).ln()
}

pub fn x_to_freq(x: f32) -> f32 {
    F_MIN * (F_MAX / F_MIN).powf(x)
}

impl Spectrum {
    pub fn new() -> Self {
        let window = (0..FFT)
            .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / FFT as f32).cos())
            .collect();
        Self {
            fft: FftPlanner::new().plan_fft_forward(FFT),
            window,
            frames: vec![[0.0; 2]; FFT],
            work: vec![Complex::default(); FFT],
            raw: [0.0; BARS],
            level: vec![0.0; BARS],
            peak: vec![0.0; BARS],
            vu: [0.0; 2],
        }
    }

    pub fn moving(&self) -> bool {
        self.peak.iter().any(|&p| p > 0.002) || self.vu.iter().any(|&v| v > 0.002)
    }

    pub fn update(&mut self, tap: Option<&Tap>, rate: f32, dt: f32) {
        let mut target = [0.0f32; BARS];
        let mut vu = [0.0f32; 2];
        if let Some(tap) = tap {
            tap.latest(&mut self.frames);
            for (i, w) in self.work.iter_mut().enumerate() {
                *w = Complex::new((self.frames[i][0] + self.frames[i][1]) * 0.5 * self.window[i], 0.0);
            }
            self.fft.process(&mut self.work);
            let scale = 4.0 / FFT as f32;
            let bin = rate / FFT as f32;
            for (i, slot) in target.iter_mut().enumerate() {
                let lo = x_to_freq(i as f32 / BARS as f32) / bin;
                let hi = x_to_freq((i + 1) as f32 / BARS as f32) / bin;
                let at = |k: usize| self.work.get(k).filter(|_| k < FFT / 2).map_or(0.0, |c| c.norm() * scale);
                let mag = if hi - lo < 1.0 {
                    let mid = (lo + hi) * 0.5;
                    let k = mid.floor() as usize;
                    let t = mid.fract();
                    at(k) * (1.0 - t) + at(k + 1) * t
                } else {
                    (lo.ceil() as usize..=hi.floor() as usize).map(at).fold(0.0, f32::max)
                };
                let tilt = 3.0 * (x_to_freq((i as f32 + 0.5) / BARS as f32) / 1000.0).log2();
                let db = 20.0 * mag.max(1e-9).log10() + tilt;
                *slot = ((db - FLOOR) / -FLOOR).clamp(0.0, 1.0);
            }
            let tail = &self.frames[FFT - 2048..];
            for (c, slot) in vu.iter_mut().enumerate() {
                let rms = (tail.iter().map(|s| s[c] * s[c]).sum::<f32>() / tail.len() as f32).sqrt();
                *slot = needle(20.0 * rms.max(1e-9).log10() + 11.0);
            }
        }
        self.raw = target;
        let rise = 1.0 - (-dt / 0.018).exp();
        let fall = 1.0 - (-dt / 0.16).exp();
        for ((level, peak), t) in self.level.iter_mut().zip(&mut self.peak).zip(target) {
            *level += (t - *level) * if t > *level { rise } else { fall };
            *peak = (*peak - dt * 0.22).max(*level).max(0.0);
        }
        let ballistic = 1.0 - (-dt / 0.11).exp();
        for (v, t) in self.vu.iter_mut().zip(vu) {
            *v += (t - *v) * ballistic;
        }
    }
}

pub fn needle(vu: f32) -> f32 {
    let lin = 10f32.powf(vu / 20.0) / 10f32.powf(3.0 / 20.0);
    lin.clamp(0.0, 1.06)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sine_lands_in_its_own_bar() {
        let rate = 48000.0;
        let buf: Vec<[f32; 2]> = (0..8192)
            .map(|i| [(std::f32::consts::TAU * 1000.0 * i as f32 / rate).sin() * 0.5; 2])
            .collect();
        let tap = Tap { buf, pos: 0 };
        let mut s = Spectrum::new();
        for _ in 0..60 {
            s.update(Some(&tap), rate, 0.05);
        }
        let top = (0..BARS).max_by(|&a, &b| s.level[a].total_cmp(&s.level[b])).unwrap();
        let expected = (freq_to_x(1000.0) * BARS as f32) as usize;
        assert!(top.abs_diff(expected) <= 1, "{top} vs {expected}");
    }
}
