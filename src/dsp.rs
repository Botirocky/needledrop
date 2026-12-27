use rodio::source::SeekError;
use rodio::{ChannelCount, SampleRate, Source};
use std::f64::consts::PI;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const BANDS: [f32; 10] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];
pub const GAIN_RANGE: f32 = 12.0;
pub const TAP_LEN: usize = 8192;
const Q: f64 = 1.41;
const Q_EDGE: f64 = 0.9;
const CEILING: f32 = 0.97;

#[derive(Clone, Copy, Default, Debug)]
pub struct Coef {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

impl Coef {
    pub fn identity() -> Self {
        Self { b0: 1.0, ..Default::default() }
    }

    pub fn band(index: usize, gain_db: f32, rate: f64) -> Self {
        let f = BANDS[index] as f64;
        if gain_db.abs() < 0.01 || f >= rate * 0.49 {
            return Self::identity();
        }
        let a = 10f64.powf(gain_db as f64 / 40.0);
        let w0 = 2.0 * PI * f / rate;
        let (sin, cos) = w0.sin_cos();
        let q = if index == 0 || index == BANDS.len() - 1 { Q_EDGE } else { Q };
        let alpha = sin / (2.0 * q);
        let (b0, b1, b2) = (1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a);
        let (a0, a1, a2) = (1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a);
        Self { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0 }
    }

    pub fn magnitude_db(&self, freq: f64, rate: f64) -> f64 {
        let w = 2.0 * PI * freq / rate;
        let (s1, c1) = w.sin_cos();
        let (s2, c2) = (2.0 * w).sin_cos();
        let nr = self.b0 + self.b1 * c1 + self.b2 * c2;
        let ni = -(self.b1 * s1 + self.b2 * s2);
        let dr = 1.0 + self.a1 * c1 + self.a2 * c2;
        let di = -(self.a1 * s1 + self.a2 * s2);
        10.0 * ((nr * nr + ni * ni) / (dr * dr + di * di)).log10()
    }
}

#[derive(Clone, Copy, Default)]
struct State {
    z1: f64,
    z2: f64,
}

impl State {
    #[inline]
    fn run(&mut self, c: &Coef, x: f64) -> f64 {
        let y = c.b0 * x + self.z1;
        self.z1 = c.b1 * x - c.a1 * y + self.z2;
        self.z2 = c.b2 * x - c.a2 * y;
        y
    }
}

pub fn curve_db(gains: &[f32; 10], freq: f64) -> f64 {
    let rate = 48000.0;
    (0..BANDS.len())
        .map(|i| Coef::band(i, gains[i], rate).magnitude_db(freq, rate))
        .sum()
}

pub struct Tap {
    pub buf: Vec<[f32; 2]>,
    pub pos: usize,
}

impl Tap {
    pub fn latest(&self, out: &mut [[f32; 2]]) {
        let n = out.len().min(self.buf.len());
        let start = (self.pos + self.buf.len() - n) % self.buf.len();
        for (i, slot) in out.iter_mut().take(n).enumerate() {
            *slot = self.buf[(start + i) % self.buf.len()];
        }
    }
}

pub struct Shared {
    gains: [AtomicU32; 10],
    preamp_db: AtomicU32,
    width: AtomicU32,
    limiter: AtomicBool,
    bypass: AtomicBool,
    version: AtomicU64,
    pub rate: AtomicU32,
    pub tap: Mutex<Tap>,
}

impl Shared {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            gains: Default::default(),
            preamp_db: AtomicU32::new(0f32.to_bits()),
            width: AtomicU32::new(1f32.to_bits()),
            limiter: AtomicBool::new(true),
            bypass: AtomicBool::new(false),
            version: AtomicU64::new(1),
            rate: AtomicU32::new(44100),
            tap: Mutex::new(Tap { buf: vec![[0.0; 2]; TAP_LEN], pos: 0 }),
        })
    }

    fn bump(&self) {
        self.version.fetch_add(1, Ordering::Release);
    }

    pub fn set_gain(&self, band: usize, db: f32) {
        self.gains[band].store(db.clamp(-GAIN_RANGE, GAIN_RANGE).to_bits(), Ordering::Relaxed);
        self.bump();
    }

    pub fn gains(&self) -> [f32; 10] {
        std::array::from_fn(|i| f32::from_bits(self.gains[i].load(Ordering::Relaxed)))
    }

    pub fn set_preamp(&self, db: f32) {
        self.preamp_db.store(db.to_bits(), Ordering::Relaxed);
        self.bump();
    }

    pub fn set_width(&self, w: f32) {
        self.width.store(w.to_bits(), Ordering::Relaxed);
        self.bump();
    }

    pub fn set_limiter(&self, on: bool) {
        self.limiter.store(on, Ordering::Relaxed);
        self.bump();
    }

    pub fn set_bypass_if_changed(&self, on: bool) {
        if self.bypass.swap(on, Ordering::Relaxed) != on {
            self.bump();
        }
    }

    pub fn clear_tap(&self) {
        if let Ok(mut tap) = self.tap.lock() {
            tap.buf.iter_mut().for_each(|s| *s = [0.0; 2]);
        }
    }
}

pub struct Dsp<S: Source> {
    input: S,
    shared: Arc<Shared>,
    version: u64,
    rate: u32,
    coefs: [Coef; 10],
    active: Vec<usize>,
    states: Vec<[State; 10]>,
    preamp: f64,
    width: f32,
    limiter: bool,
    bypass: bool,
    env: f32,
    release: f32,
    frame: Vec<f32>,
    out_idx: usize,
    local: Vec<[f32; 2]>,
}

impl<S: Source> Dsp<S> {
    pub fn new(input: S, shared: Arc<Shared>) -> Self {
        let mut dsp = Self {
            input,
            shared,
            version: 0,
            rate: 0,
            coefs: [Coef::identity(); 10],
            active: Vec::new(),
            states: Vec::new(),
            preamp: 1.0,
            width: 1.0,
            limiter: true,
            bypass: false,
            env: 0.0,
            release: 0.0,
            frame: Vec::with_capacity(8),
            out_idx: 0,
            local: Vec::with_capacity(512),
        };
        dsp.refresh();
        dsp
    }

    fn refresh(&mut self) {
        let rate = self.input.sample_rate().get();
        let version = self.shared.version.load(Ordering::Acquire);
        if version == self.version && rate == self.rate {
            return;
        }
        self.version = version;
        self.rate = rate;
        let gains = self.shared.gains();
        for (i, c) in self.coefs.iter_mut().enumerate() {
            *c = Coef::band(i, gains[i], rate as f64);
        }
        self.active = (0..10).filter(|&i| gains[i].abs() >= 0.01).collect();
        self.preamp = 10f64.powf(f32::from_bits(self.shared.preamp_db.load(Ordering::Relaxed)) as f64 / 20.0);
        self.width = f32::from_bits(self.shared.width.load(Ordering::Relaxed));
        self.limiter = self.shared.limiter.load(Ordering::Relaxed);
        self.bypass = self.shared.bypass.load(Ordering::Relaxed);
        self.release = (-1.0 / (0.12 * rate as f32)).exp();
        self.shared.rate.store(rate, Ordering::Relaxed);
    }

    fn flush_tap(&mut self) {
        if let Ok(mut tap) = self.shared.tap.try_lock() {
            let len = tap.buf.len();
            for s in self.local.drain(..) {
                let p = tap.pos;
                tap.buf[p] = s;
                tap.pos = (p + 1) % len;
            }
        } else if self.local.len() > 4096 {
            self.local.clear();
        }
    }

    fn next_frame(&mut self) -> bool {
        let ch = self.input.channels().get() as usize;
        self.frame.clear();
        for i in 0..ch {
            match self.input.next() {
                Some(s) => self.frame.push(s),
                None if i == 0 => return false,
                None => self.frame.push(0.0),
            }
        }
        self.out_idx = 0;
        self.refresh();
        if self.states.len() != ch {
            self.states = vec![[State::default(); 10]; ch];
        }
        if !self.bypass {
            for (c, s) in self.frame.iter_mut().enumerate() {
                let mut x = *s as f64 * self.preamp;
                for &b in &self.active {
                    x = self.states[c][b].run(&self.coefs[b], x);
                }
                *s = x as f32;
            }
            if ch == 2 && (self.width - 1.0).abs() > 0.001 {
                let m = (self.frame[0] + self.frame[1]) * 0.5;
                let side = (self.frame[0] - self.frame[1]) * 0.5 * self.width;
                self.frame[0] = m + side;
                self.frame[1] = m - side;
            }
            let peak = self.frame.iter().fold(0f32, |p, s| p.max(s.abs()));
            if self.limiter {
                self.env = peak.max(self.env * self.release);
                if self.env > CEILING {
                    let g = CEILING / self.env;
                    self.frame.iter_mut().for_each(|s| *s *= g);
                }
            }
        }
        let l = self.frame[0];
        let r = self.frame[ch.min(2) - 1];
        self.local.push([l, r]);
        if self.local.len() >= 512 {
            self.flush_tap();
        }
        true
    }
}

impl<S: Source> Iterator for Dsp<S> {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.out_idx >= self.frame.len() && !self.next_frame() {
            return None;
        }
        let s = self.frame[self.out_idx];
        self.out_idx += 1;
        Some(s)
    }
}

impl<S: Source> Source for Dsp<S> {
    fn current_span_len(&self) -> Option<usize> {
        let pending = self.frame.len().saturating_sub(self.out_idx);
        self.input.current_span_len().map(|n| n + pending)
    }

    fn channels(&self) -> ChannelCount {
        self.input.channels()
    }

    fn sample_rate(&self) -> SampleRate {
        self.input.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.input.total_duration()
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        self.input.try_seek(pos)?;
        self.frame.clear();
        self.out_idx = 0;
        self.states.iter_mut().for_each(|s| *s = [State::default(); 10]);
        self.env = 0.0;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_eq_is_transparent() {
        let gains = [0.0; 10];
        for f in [40.0, 1000.0, 15000.0] {
            assert!(curve_db(&gains, f).abs() < 1e-6);
        }
    }

    #[test]
    fn peaking_band_hits_its_gain_at_center() {
        for (i, f) in BANDS.iter().enumerate() {
            let c = Coef::band(i, 6.0, 48000.0);
            assert!((c.magnitude_db(*f as f64, 48000.0) - 6.0).abs() < 0.05, "band {i}");
        }
    }

    #[test]
    fn dsp_boosts_a_real_tone_by_the_band_gain() {
        let rms = |gain: f32| {
            let shared = Shared::new();
            shared.set_gain(5, gain);
            let src = rodio::buffer::SamplesBuffer::new(
                ChannelCount::new(1).unwrap(),
                SampleRate::new(48000).unwrap(),
                (0..48000).map(|i| (i as f64 * 2.0 * PI * 1000.0 / 48000.0).sin() as f32 * 0.1).collect::<Vec<_>>(),
            );
            let out: Vec<f32> = Dsp::new(src, shared).skip(24000).collect();
            (out.iter().map(|s| s * s).sum::<f32>() / out.len() as f32).sqrt()
        };
        let db = 20.0 * (rms(6.0) / rms(0.0)).log10();
        assert!((db - 6.0).abs() < 0.05, "{db}");
    }

    #[test]
    fn limiter_keeps_output_under_ceiling() {
        let shared = Shared::new();
        shared.set_preamp(12.0);
        let src = rodio::buffer::SamplesBuffer::new(
            ChannelCount::new(2).unwrap(),
            SampleRate::new(48000).unwrap(),
            (0..9600).map(|i| (i as f32 * 0.05).sin() * 0.9).collect::<Vec<_>>(),
        );
        let out: Vec<f32> = Dsp::new(src, shared).collect();
        assert_eq!(out.len(), 9600);
        assert!(out.iter().all(|s| s.abs() <= CEILING + 1e-4));
    }
}
