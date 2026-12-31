use crate::room::{Room, MOODS};
use std::f64::consts::PI;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

pub const BANDS: [f32; 10] = [60.0, 170.0, 310.0, 600.0, 1000.0, 3000.0, 6000.0, 12000.0, 14000.0, 16000.0];
pub const GAIN_MIN: f32 = -24.0;
pub const GAIN_MAX: f32 = 12.0;
pub const TAP_LEN: usize = 8192;
const CEILING: f32 = 0.97;
const BLOCK: usize = 256;

pub fn gain_from_slider(t: f32) -> f32 {
    if t < 0.0 { t * -GAIN_MIN } else { t * GAIN_MAX }
}

pub fn slider_from_gain(db: f32) -> f32 {
    if db < 0.0 { db / -GAIN_MIN } else { db / GAIN_MAX }
}

pub fn load(a: &AtomicU32) -> f32 {
    f32::from_bits(a.load(Ordering::Relaxed))
}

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

    fn normalized(b: [f64; 3], a: [f64; 3]) -> Self {
        Self { b0: b[0] / a[0], b1: b[1] / a[0], b2: b[2] / a[0], a1: a[1] / a[0], a2: a[2] / a[0] }
    }

    pub fn band(index: usize, gain_db: f32, rate: f64) -> Self {
        let below = if index == 0 { 0.0 } else { BANDS[index - 1] };
        let (freq, width) = (BANDS[index] as f64, (BANDS[index] - below) as f64);
        if gain_db.abs() < 0.01 || freq >= rate * 0.49 {
            return Self::identity();
        }
        let a = 10f64.powf(gain_db as f64 / 40.0);
        let cos = (2.0 * PI * freq / rate).cos();
        let alpha = (PI * width / rate).tan();
        Self::normalized(
            [1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a],
            [1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a],
        )
    }

    pub fn peak(freq: f64, q: f64, gain_db: f32, rate: f64) -> Self {
        if gain_db.abs() < 0.01 || freq >= rate * 0.49 {
            return Self::identity();
        }
        let a = 10f64.powf(gain_db as f64 / 40.0);
        let (sin, cos) = (2.0 * PI * freq / rate).sin_cos();
        let alpha = sin / (2.0 * q);
        Self::normalized(
            [1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a],
            [1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a],
        )
    }

    pub fn shelf(freq: f64, gain_db: f32, rate: f64, high: bool) -> Self {
        if gain_db.abs() < 0.01 {
            return Self::identity();
        }
        let a = 10f64.powf(gain_db as f64 / 40.0);
        let (sin, cos) = (2.0 * PI * freq / rate).sin_cos();
        let c = if high { -cos } else { cos };
        let sign = if high { -1.0 } else { 1.0 };
        let k = 2.0 * a.sqrt() * sin / 2.0 * 2f64.sqrt();
        Self::normalized(
            [
                a * ((a + 1.0) - (a - 1.0) * c + k),
                sign * 2.0 * a * ((a - 1.0) - (a + 1.0) * c),
                a * ((a + 1.0) - (a - 1.0) * c - k),
            ],
            [
                (a + 1.0) + (a - 1.0) * c + k,
                sign * -2.0 * ((a - 1.0) + (a + 1.0) * c),
                (a + 1.0) + (a - 1.0) * c - k,
            ],
        )
    }

    pub fn pass(freq: f64, rate: f64, high: bool) -> Self {
        let (sin, cos) = (2.0 * PI * freq.min(rate * 0.45) / rate).sin_cos();
        let alpha = sin / (2.0 * 1.1);
        let edge = if high { 1.0 + cos } else { 1.0 - cos };
        Self::normalized(
            [edge / 2.0, if high { -edge } else { edge }, edge / 2.0],
            [1.0 + alpha, -2.0 * cos, 1.0 - alpha],
        )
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
pub struct State {
    z1: f64,
    z2: f64,
}

impl State {
    #[inline]
    pub fn run(&mut self, c: &Coef, x: f64) -> f64 {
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
    balance: AtomicU32,
    width: AtomicU32,
    comp: AtomicU32,
    volume: AtomicU32,
    mood: [AtomicU32; MOODS],
    limiter: AtomicBool,
    bypass: AtomicBool,
    version: AtomicU64,
    pub rate: AtomicU32,
    pub tap: Mutex<Tap>,
    pub recorder: Mutex<Option<Sender<Vec<[f32; 2]>>>>,
}

impl Shared {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            gains: Default::default(),
            preamp_db: AtomicU32::new(0f32.to_bits()),
            balance: AtomicU32::new(0),
            width: AtomicU32::new(1f32.to_bits()),
            comp: AtomicU32::new(0),
            volume: AtomicU32::new(0),
            mood: Default::default(),
            limiter: AtomicBool::new(true),
            bypass: AtomicBool::new(false),
            version: AtomicU64::new(1),
            rate: AtomicU32::new(44100),
            recorder: Mutex::new(None),
            tap: Mutex::new(Tap { buf: vec![[0.0; 2]; TAP_LEN], pos: 0 }),
        })
    }

    pub fn set_comp(&self, amount: f32) {
        self.comp.store(amount.to_bits(), Ordering::Relaxed);
        self.bump();
    }

    pub fn set_volume(&self, gain: f32) {
        self.volume.store(gain.to_bits(), Ordering::Relaxed);
    }

    fn bump(&self) {
        self.version.fetch_add(1, Ordering::Release);
    }

    pub fn set_gain(&self, band: usize, db: f32) {
        self.gains[band].store(db.clamp(GAIN_MIN, GAIN_MAX).to_bits(), Ordering::Relaxed);
        self.bump();
    }

    pub fn gains(&self) -> [f32; 10] {
        std::array::from_fn(|i| f32::from_bits(self.gains[i].load(Ordering::Relaxed)))
    }

    pub fn set_preamp(&self, db: f32) {
        self.preamp_db.store(db.to_bits(), Ordering::Relaxed);
        self.bump();
    }

    pub fn set_balance(&self, balance: f32) {
        self.balance.store(balance.to_bits(), Ordering::Relaxed);
        self.bump();
    }

    pub fn set_width(&self, w: f32) {
        self.width.store(w.to_bits(), Ordering::Relaxed);
        self.bump();
    }

    pub fn set_mood(&self, mood: [f32; MOODS]) {
        let mut changed = false;
        for (slot, value) in self.mood.iter().zip(mood) {
            changed |= slot.swap(value.to_bits(), Ordering::Relaxed) != value.to_bits();
        }
        if changed {
            self.bump();
        }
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
}

pub struct Master {
    shared: Arc<Shared>,
    version: u64,
    rate: f32,
    coefs: [Coef; 10],
    active: Vec<usize>,
    states: [[State; 10]; 2],
    preamp: f64,
    balance: f32,
    width: f32,
    comp: f32,
    room: Room,
    mood: [f32; MOODS],
    limiter: bool,
    bypass: bool,
    detector: f32,
    squeeze: f32,
    env: f32,
    volume: f32,
    local: Vec<[f32; 2]>,
}

impl Master {
    pub fn new(shared: Arc<Shared>, rate: u32) -> Self {
        shared.rate.store(rate, Ordering::Relaxed);
        let mut master = Self {
            shared,
            version: 0,
            rate: rate as f32,
            coefs: [Coef::identity(); 10],
            active: Vec::with_capacity(10),
            states: Default::default(),
            preamp: 1.0,
            balance: 0.0,
            width: 1.0,
            comp: 0.0,
            room: Room::new(rate as f32),
            mood: [0.0; MOODS],
            limiter: true,
            bypass: false,
            detector: 0.0,
            squeeze: 1.0,
            env: 0.0,
            volume: 0.0,
            local: Vec::with_capacity(BLOCK),
        };
        master.refresh();
        master
    }

    fn refresh(&mut self) {
        let version = self.shared.version.load(Ordering::Acquire);
        if version == self.version {
            return;
        }
        self.version = version;
        let gains = self.shared.gains();
        self.active.clear();
        for (i, gain) in gains.into_iter().enumerate() {
            self.coefs[i] = Coef::band(i, gain, self.rate as f64);
            if gain.abs() >= 0.01 {
                self.active.push(i);
            }
        }
        self.preamp = 10f64.powf(load(&self.shared.preamp_db) as f64 / 20.0);
        self.balance = load(&self.shared.balance);
        self.width = load(&self.shared.width);
        self.comp = load(&self.shared.comp);
        self.mood = std::array::from_fn(|i| load(&self.shared.mood[i]));
        self.limiter = self.shared.limiter.load(Ordering::Relaxed);
        self.bypass = self.shared.bypass.load(Ordering::Relaxed);
    }

    fn compress(&mut self, frame: &mut [f32; 2]) {
        let peak = frame[0].abs().max(frame[1].abs());
        let k = if peak > self.detector { 0.008 } else { 0.18 };
        self.detector += (peak - self.detector) * (1.0 / (k * self.rate));
        let over = 20.0 * self.detector.max(1e-6).log10() + 6.0 + 18.0 * self.comp;
        let cut = if over > 0.0 { over * (1.0 - 1.0 / (1.0 + 3.0 * self.comp)) } else { 0.0 };
        let target = 10f32.powf((self.comp * 6.0 - cut) / 20.0);
        self.squeeze += (target - self.squeeze) * 0.02;
        frame.iter_mut().for_each(|s| *s *= self.squeeze);
    }

    pub fn run(&mut self, mut frame: [f32; 2]) -> [f32; 2] {
        if !self.bypass {
            for (s, states) in frame.iter_mut().zip(&mut self.states) {
                let mut x = *s as f64 * self.preamp;
                for &b in &self.active {
                    x = states[b].run(&self.coefs[b], x);
                }
                *s = x as f32;
            }
            if self.comp > 0.005 {
                self.compress(&mut frame);
            }
            if (self.width - 1.0).abs() > 0.001 {
                let mid = (frame[0] + frame[1]) * 0.5;
                let side = (frame[0] - frame[1]) * 0.5 * self.width;
                frame = [mid + side, mid - side];
            }
            if self.balance > 0.001 {
                frame = [frame[0] * (1.0 - self.balance), frame[1] + frame[0] * self.balance];
            } else if self.balance < -0.001 {
                frame = [frame[0] - frame[1] * self.balance, frame[1] * (1.0 + self.balance)];
            }
            if self.mood != [0.0; MOODS] {
                frame = self.room.run(frame, &self.mood);
            }
        }
        if self.limiter || self.bypass {
            let release = 1.0 - 1.0 / (0.12 * self.rate);
            self.env = frame[0].abs().max(frame[1].abs()).max(self.env * release);
            if self.env > CEILING {
                let g = CEILING / self.env;
                frame.iter_mut().for_each(|s| *s *= g);
            }
        }
        self.local.push(frame);
        if self.local.len() >= BLOCK {
            self.publish();
        }
        self.volume += (load(&self.shared.volume) - self.volume) * 0.002;
        frame.map(|s| s * self.volume)
    }

    fn publish(&mut self) {
        self.refresh();
        if let Ok(rec) = self.shared.recorder.lock()
            && let Some(tx) = &*rec
        {
            let _ = tx.send(self.local.clone());
        }
        if let Ok(mut tap) = self.shared.tap.try_lock() {
            let len = tap.buf.len();
            for s in &self.local {
                let p = tap.pos;
                tap.buf[p] = *s;
                tap.pos = (p + 1) % len;
            }
        }
        self.local.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(shared: Arc<Shared>, input: impl Iterator<Item = f32>) -> Vec<f32> {
        shared.set_volume(1.0);
        let mut master = Master::new(shared, 48000);
        input.map(|s| master.run([s, s])[0]).collect()
    }

    fn sine(hz: f64, amp: f32) -> impl Iterator<Item = f32> {
        (0..48000).map(move |i| (i as f64 * 2.0 * PI * hz / 48000.0).sin() as f32 * amp)
    }

    fn rms(s: &[f32]) -> f32 {
        (s.iter().map(|s| s * s).sum::<f32>() / s.len() as f32).sqrt()
    }

    #[test]
    fn slider_travel_matches_strawberry() {
        assert_eq!([-1.0, -0.5, 0.0, 0.5, 1.0].map(gain_from_slider), [-24.0, -12.0, 0.0, 6.0, 12.0]);
        for t in [-0.8, -0.1, 0.0, 0.3, 0.9] {
            assert!((slider_from_gain(gain_from_slider(t)) - t).abs() < 1e-6);
        }
    }

    #[test]
    fn balance_folds_one_side_into_the_other() {
        let side = |balance: f32| {
            let shared = Shared::new();
            shared.set_volume(1.0);
            shared.set_balance(balance);
            let mut master = Master::new(shared, 48000);
            (0..9000).map(|_| master.run([0.2, 0.1])).last().unwrap()
        };
        assert!((side(1.0)[0]).abs() < 1e-4 && (side(1.0)[1] - 0.3).abs() < 1e-3);
        assert!((side(-1.0)[1]).abs() < 1e-4 && (side(-1.0)[0] - 0.3).abs() < 1e-3);
        assert!((side(0.0)[0] - 0.2).abs() < 1e-3);
    }

    #[test]
    fn flat_eq_is_transparent() {
        for f in [40.0, 1000.0, 15000.0] {
            assert!(curve_db(&[0.0; 10], f).abs() < 1e-6);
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
    fn shelves_and_filters_shape_the_right_side() {
        let low = Coef::shelf(200.0, -24.0, 48000.0, false);
        assert!((low.magnitude_db(20.0, 48000.0) + 24.0).abs() < 1.0);
        assert!(low.magnitude_db(5000.0, 48000.0).abs() < 0.2);
        let high = Coef::shelf(3500.0, 6.0, 48000.0, true);
        assert!((high.magnitude_db(20000.0, 48000.0) - 6.0).abs() < 0.5);
        assert!(high.magnitude_db(100.0, 48000.0).abs() < 0.2);
        assert!(Coef::pass(500.0, 48000.0, false).magnitude_db(5000.0, 48000.0) < -35.0);
        assert!(Coef::pass(5000.0, 48000.0, true).magnitude_db(500.0, 48000.0) < -35.0);
    }

    #[test]
    fn master_boosts_a_real_tone_by_the_band_gain() {
        let level = |gain: f32| {
            let shared = Shared::new();
            shared.set_gain(4, gain);
            rms(&render(shared, sine(1000.0, 0.1))[24000..])
        };
        let db = 20.0 * (level(6.0) / level(0.0)).log10();
        assert!((db - 6.0).abs() < 0.05, "{db}");
    }

    #[test]
    fn limiter_keeps_output_under_ceiling() {
        let shared = Shared::new();
        shared.set_preamp(12.0);
        assert!(render(shared, sine(400.0, 0.9)).iter().all(|s| s.abs() <= CEILING + 1e-4));
    }

    #[test]
    fn compressor_narrows_the_dynamic_range() {
        let range = |comp: f32| {
            let level = |amp| {
                let shared = Shared::new();
                shared.set_comp(comp);
                rms(&render(shared, sine(400.0, amp))[24000..])
            };
            20.0 * (level(0.8) / level(0.05)).log10()
        };
        assert!(range(1.0) < range(0.0) - 6.0, "{} {}", range(1.0), range(0.0));
    }
}
