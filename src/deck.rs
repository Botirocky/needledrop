use crate::dsp::{load, Coef, State};
use rodio::Source;
use std::f32::consts::FRAC_PI_2;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Copy)]
pub enum Param {
    Trim,
    High,
    Mid,
    Low,
    Filter,
    Echo,
    Reverb,
    Pan,
    Fader,
    Cross,
    Speed,
    EchoTime,
    Loop,
    ReplayGain,
}

const PARAMS: usize = 14;
const NO_SEEK: u64 = u64::MAX;

pub struct DeckShared {
    params: [AtomicU32; PARAMS],
    version: AtomicU64,
    seek: AtomicU64,
    pos: AtomicU32,
    pub playing: AtomicBool,
    pub ended: AtomicBool,
    pub seek_failed: AtomicBool,
    pub looping: AtomicBool,
    pub generation: AtomicU32,
    pub meter: [AtomicU32; 2],
}

impl DeckShared {
    pub fn new() -> Arc<Self> {
        let shared = Self {
            params: Default::default(),
            version: AtomicU64::new(1),
            seek: AtomicU64::new(NO_SEEK),
            pos: AtomicU32::new(0),
            playing: AtomicBool::new(false),
            ended: AtomicBool::new(false),
            seek_failed: AtomicBool::new(false),
            looping: AtomicBool::new(false),
            generation: AtomicU32::new(0),
            meter: Default::default(),
        };
        for (p, v) in [(Param::Trim, 1.0), (Param::Fader, 1.0), (Param::Cross, 1.0), (Param::Speed, 1.0), (Param::EchoTime, 0.375)] {
            shared.set(p, v);
        }
        Arc::new(shared)
    }

    pub fn set(&self, param: Param, value: f32) {
        if self.params[param as usize].swap(value.to_bits(), Ordering::Relaxed) != value.to_bits() {
            self.version.fetch_add(1, Ordering::Release);
        }
    }

    pub fn get(&self, param: Param) -> f32 {
        load(&self.params[param as usize])
    }

    pub fn request_seek(&self, secs: f32) {
        self.seek.store((secs.max(0.0) as f64 * 1e6) as u64, Ordering::Release);
    }

    pub fn cancel_seek(&self) {
        self.seek.store(NO_SEEK, Ordering::Release);
    }

    pub fn position(&self) -> f32 {
        match self.seek.load(Ordering::Acquire) {
            NO_SEEK => load(&self.pos),
            us => us as f32 / 1e6,
        }
    }
}

pub struct Stream {
    src: Box<dyn Source + Send>,
    history: [[f32; 2]; 4],
    frac: f64,
    frames: u64,
    done: bool,
    tape: Vec<[f32; 2]>,
    replay: Option<usize>,
    gain: f32,
}

impl Stream {
    pub fn with_gain(mut self, db: f32) -> Self {
        self.gain = 10f32.powf(db / 20.0);
        self
    }

    pub fn new(src: impl Source + Send + 'static) -> Self {
        Self {
            src: Box::new(src),
            history: Default::default(),
            frac: 4.0,
            frames: 0,
            done: false,
            tape: Vec::new(),
            replay: None,
            gain: 1.0,
        }
    }

    fn rate(&self) -> f64 {
        self.src.sample_rate().get() as f64
    }

    pub fn position(&self) -> f32 {
        let rate = self.rate();
        let at = match self.replay {
            Some(i) => self.frames - self.tape.len() as u64 + i as u64,
            None => self.frames,
        };
        (at.saturating_sub(2) as f64 / rate) as f32
    }

    pub fn seek(&mut self, secs: f64) -> bool {
        if self.src.try_seek(Duration::from_secs_f64(secs)).is_err() {
            return false;
        }
        self.frames = (secs * self.rate()) as u64;
        self.frac = 4.0;
        self.history = Default::default();
        self.tape.clear();
        self.replay = None;
        self.done = false;
        true
    }

    fn read(&mut self) -> Option<[f32; 2]> {
        let ch = self.src.channels().get() as usize;
        let l = self.src.next()?;
        let mut frame = [l, l];
        for i in 1..ch {
            let s = self.src.next().unwrap_or(0.0);
            match i {
                1 => frame[1] = s,
                2 => frame = [frame[0] * 0.7 + s * 0.5, frame[1] * 0.7 + s * 0.5],
                _ => {}
            }
        }
        self.frames += 1;
        Some(frame)
    }

    fn fetch(&mut self, loop_secs: f32) -> Option<[f32; 2]> {
        if let Some(i) = self.replay {
            if i < self.tape.len() {
                self.replay = Some(i + 1);
                return Some(self.tape[i]);
            }
            if loop_secs > 0.0 {
                self.replay = Some(1);
                return Some(self.tape[0]);
            }
            self.replay = None;
            self.tape.clear();
        }
        if loop_secs <= 0.0 {
            self.tape.clear();
            return self.read();
        }
        let frame = self.read();
        if let Some(f) = frame {
            self.tape.push(f);
        }
        let full = self.tape.len() >= (loop_secs as f64 * self.rate()).max(2.0) as usize;
        if (full || frame.is_none()) && self.tape.len() > 1 {
            self.replay = Some(if frame.is_none() { 1 } else { self.tape.len() });
            return frame.or(Some(self.tape[0]));
        }
        frame
    }

    pub fn next(&mut self, speed: f32, loop_secs: f32, out_rate: f64) -> Option<[f32; 2]> {
        while self.frac >= 1.0 {
            self.frac -= 1.0;
            self.history.rotate_left(1);
            self.history[3] = match (self.done, self.fetch(loop_secs)) {
                (false, Some(f)) => f,
                (false, None) => {
                    self.done = true;
                    [0.0; 2]
                }
                _ => return None,
            };
        }
        let t = self.frac as f32;
        let [a, b, c, d] = self.history;
        self.frac += speed as f64 * self.rate() / out_rate;
        Some(std::array::from_fn(|i| {
            let (a, b, c, d) = (a[i], b[i], c[i], d[i]);
            b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
        }))
    }
}

struct Line {
    buf: Vec<f32>,
    pos: usize,
    damp: f32,
}

impl Line {
    fn new(len: usize) -> Self {
        Self { buf: vec![0.0; len.max(1)], pos: 0, damp: 0.0 }
    }

    fn push(&mut self, x: f32) {
        self.buf[self.pos] = if x.abs() < 1e-12 { 0.0 } else { x };
        self.pos = (self.pos + 1) % self.buf.len();
    }

    fn back(&self, n: usize) -> f32 {
        let len = self.buf.len();
        self.buf[(self.pos + len - n.clamp(1, len)) % len]
    }

    fn comb(&mut self, x: f32) -> f32 {
        let y = self.buf[self.pos];
        self.damp = y * 0.75 + self.damp * 0.25;
        self.push(x + self.damp * 0.83);
        y
    }

    fn allpass(&mut self, x: f32) -> f32 {
        let y = self.buf[self.pos];
        self.push(x + y * 0.5);
        y - x
    }
}

struct Reverb {
    combs: Vec<Line>,
    passes: Vec<Line>,
}

impl Reverb {
    fn new(rate: f32, spread: usize) -> Self {
        let lines = |sizes: &[usize]| {
            sizes.iter().map(|n| Line::new(((n + spread) as f32 * rate / 44100.0) as usize)).collect()
        };
        Self { combs: lines(&[1116, 1188, 1277, 1356, 1422, 1491]), passes: lines(&[556, 441, 341]) }
    }

    fn run(&mut self, x: f32) -> f32 {
        let wet = self.combs.iter_mut().map(|c| c.comb(x)).sum::<f32>() * 0.16;
        self.passes.iter_mut().fold(wet, |x, p| p.allpass(x))
    }
}

pub struct Strip {
    pub shared: Arc<DeckShared>,
    rate: f32,
    version: u64,
    tick: u32,
    pub stream: Option<Stream>,
    queued: Option<(Stream, u32)>,
    pub spent: Option<Stream>,
    eq: [Coef; 3],
    eq_state: [[State; 3]; 2],
    filter: f32,
    filter_coef: Option<Coef>,
    filter_state: [State; 2],
    echo: [Line; 2],
    reverb: [Reverb; 2],
    trim: f32,
    gain: [f32; 2],
    goal: [f32; 2],
    gate: f32,
}

impl Strip {
    pub fn new(shared: Arc<DeckShared>, rate: u32) -> Self {
        let r = rate as f32;
        Self {
            shared,
            rate: r,
            version: 0,
            tick: 0,
            stream: None,
            queued: None,
            spent: None,
            eq: [Coef::identity(); 3],
            eq_state: Default::default(),
            filter: 0.0,
            filter_coef: None,
            filter_state: Default::default(),
            echo: [Line::new(rate as usize * 2), Line::new(rate as usize * 2)],
            reverb: [Reverb::new(r, 0), Reverb::new(r, 23)],
            trim: 1.0,
            gain: [0.0; 2],
            goal: [0.0; 2],
            gate: 0.0,
        }
    }

    fn refresh(&mut self) {
        let version = self.shared.version.load(Ordering::Acquire);
        if version != self.version {
            self.version = version;
            let get = |p| self.shared.get(p);
            let rate = self.rate as f64;
            self.eq = [
                Coef::shelf(200.0, get(Param::Low), rate, false),
                Coef::peak(1000.0, 0.6, get(Param::Mid), rate),
                Coef::shelf(3500.0, get(Param::High), rate, true),
            ];
            let level = get(Param::Fader) * get(Param::Cross);
            let pan = get(Param::Pan);
            self.goal = [level * (1.0 - pan.max(0.0)), level * (1.0 + pan.min(0.0))];
        }
        let target = self.shared.get(Param::Filter);
        self.filter += (target - self.filter) * 0.08;
        self.filter_coef = (self.filter.abs() > 0.02).then(|| {
            let v = self.filter as f64;
            let rate = self.rate as f64;
            if v < 0.0 {
                Coef::pass(20000.0 * (90.0f64 / 20000.0).powf(-v), rate, false)
            } else {
                Coef::pass(20.0 * (7000.0f64 / 20.0).powf(v), rate, true)
            }
        });
        if self.filter_coef.is_none() {
            self.filter_state = Default::default();
        }
        let seek = self.shared.seek.load(Ordering::Acquire);
        if let Some(stream) = &mut self.stream {
            if seek != NO_SEEK {
                if !stream.seek(seek as f64 / 1e6) {
                    self.shared.seek_failed.store(true, Ordering::Relaxed);
                }
                self.gate = 0.0;
            }
            self.shared.pos.store(stream.position().to_bits(), Ordering::Relaxed);
            self.shared.looping.store(stream.replay.is_some(), Ordering::Relaxed);
        }
        if seek != NO_SEEK {
            let _ = self.shared.seek.compare_exchange(seek, NO_SEEK, Ordering::AcqRel, Ordering::Relaxed);
        }
    }

    pub fn queue(&mut self, stream: Option<Stream>, generation: u32) -> Option<Stream> {
        std::mem::replace(&mut self.queued, stream.map(|s| (s, generation))).map(|q| q.0)
    }

    pub fn swap(&mut self, stream: Option<Stream>, play: bool, generation: u32) -> Option<Stream> {
        self.gate = 0.0;
        self.shared.pos.store(0, Ordering::Relaxed);
        self.shared.ended.store(false, Ordering::Relaxed);
        self.shared.playing.store(play, Ordering::Relaxed);
        self.shared.generation.store(generation, Ordering::Release);
        std::mem::replace(&mut self.stream, stream)
    }

    pub fn run(&mut self) -> [f32; 2] {
        if self.tick == 0 {
            self.refresh();
        }
        self.tick = (self.tick + 1) % 32;
        let playing = self.shared.playing.load(Ordering::Relaxed);
        self.gate += ((playing as u8 as f32) - self.gate) * 0.004;
        let mut frame = [0.0; 2];
        if (playing || self.gate > 0.001)
            && let Some(stream) = &mut self.stream
        {
            let (speed, length, rate) = (self.shared.get(Param::Speed), self.shared.get(Param::Loop), self.rate as f64);
            let mut next = stream.next(speed, length, rate);
            if next.is_none() && playing && self.shared.seek.load(Ordering::Acquire) == NO_SEEK {
                if let Some((fresh, generation)) = self.queued.take() {
                    self.spent = Some(std::mem::replace(stream, fresh));
                    next = stream.next(speed, length, rate);
                    self.shared.pos.store(0, Ordering::Relaxed);
                    self.shared.generation.store(generation, Ordering::Release);
                } else {
                    self.shared.playing.store(false, Ordering::Relaxed);
                    self.shared.ended.store(true, Ordering::Release);
                }
            }
            if let Some(f) = next {
                let level = if self.shared.get(Param::ReplayGain) > 0.5 { stream.gain } else { 1.0 };
                frame = f.map(|s| s * self.gate * level);
            }
        }
        self.trim += (self.shared.get(Param::Trim) - self.trim) * 0.002;
        let (echo, reverb) = (self.shared.get(Param::Echo), self.shared.get(Param::Reverb));
        let delay = (self.shared.get(Param::EchoTime) * self.rate) as usize;
        for (c, s) in frame.iter_mut().enumerate() {
            let mut x = (*s * self.trim) as f64;
            for (state, coef) in self.eq_state[c].iter_mut().zip(&self.eq) {
                x = state.run(coef, x);
            }
            if let Some(coef) = &self.filter_coef {
                x = self.filter_state[c].run(coef, x);
            }
            let dry = x as f32;
            let wet = self.echo[c].back(delay);
            self.echo[c].push(dry * echo * 0.8 + wet * 0.5);
            let space = self.reverb[c].run(dry * reverb);
            self.gain[c] += (self.goal[c] - self.gain[c]) * 0.002;
            *s = (dry + wet + space) * self.gain[c];
            self.shared.meter[c].fetch_max(s.abs().to_bits(), Ordering::Relaxed);
        }
        frame
    }
}

pub fn crossfade(x: f32) -> [f32; 2] {
    let side = |v: f32| (v.clamp(0.0, 1.0) * FRAC_PI_2).sin();
    [side((1.0 - x) * 2.0), side(x * 2.0)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::{buffer::SamplesBuffer, ChannelCount, SampleRate};

    fn ramp(frames: usize, rate: u32) -> Stream {
        let data: Vec<f32> = (0..frames).map(|i| i as f32).collect();
        Stream::new(SamplesBuffer::new(ChannelCount::new(1).unwrap(), SampleRate::new(rate).unwrap(), data))
    }

    #[test]
    fn unity_speed_passes_samples_through() {
        let mut s = ramp(500, 48000);
        let out: Vec<f32> = std::iter::from_fn(|| s.next(1.0, 0.0, 48000.0)).map(|f| f[0]).collect();
        assert!(out[..490].iter().enumerate().all(|(i, v)| (*v - (i as f32 + 1.0)).abs() < 1e-3), "{:?}", &out[..5]);
        assert!(out.len().abs_diff(500) < 4);
    }

    #[test]
    fn speed_and_rate_change_the_length() {
        let count = |speed, rate| {
            let mut s = ramp(44100, 44100);
            std::iter::from_fn(|| s.next(speed, 0.0, rate)).count()
        };
        assert!(count(1.0, 48000.0).abs_diff(48000) < 5);
        assert!(count(1.25, 44100.0).abs_diff(35280) < 5);
    }

    #[test]
    fn loop_repeats_exactly_then_continues() {
        let mut s = ramp(10000, 1000);
        let mut out = Vec::new();
        for i in 0..1000 {
            let len = if i < 350 { 0.1 } else { 0.0 };
            out.push(s.fetch(len).unwrap()[0]);
        }
        assert_eq!(out[99..102], [99.0, 0.0, 1.0]);
        assert_eq!(out[199..202], [99.0, 0.0, 1.0]);
        assert_eq!(out[399..402], [99.0, 100.0, 101.0]);
    }

    #[test]
    fn seeking_moves_the_stream_and_restarts_after_the_end() {
        let mut s = ramp(5000, 1000);
        while s.next(1.0, 0.0, 1000.0).is_some() {}
        assert!(s.seek(2.0));
        assert!((s.position() - 2.0).abs() < 0.01);
        assert!((s.fetch(0.0).unwrap()[0] - 2000.0).abs() < 2.0);
    }

    #[test]
    fn crossfader_center_is_full_on_both_sides() {
        assert_eq!(crossfade(0.0), [1.0, 0.0]);
        assert!(crossfade(0.5).iter().all(|g| *g > 0.999));
        assert!(crossfade(1.0)[0] < 1e-6);
    }

    #[test]
    fn effects_stay_bounded_and_ring_out() {
        let shared = DeckShared::new();
        shared.set(Param::Echo, 1.0);
        shared.set(Param::Reverb, 1.0);
        shared.playing.store(true, Ordering::Relaxed);
        let mut strip = Strip::new(shared.clone(), 48000);
        let data: Vec<f32> = (0..48000).map(|i| (i as f32 * 0.05).sin()).collect();
        strip.stream =
            Some(Stream::new(SamplesBuffer::new(ChannelCount::new(1).unwrap(), SampleRate::new(48000).unwrap(), data)));
        let out: Vec<f32> = (0..48000 * 12).map(|_| strip.run()[0].abs()).collect();
        let peak = |r: std::ops::Range<usize>| out[r].iter().cloned().fold(0.0, f32::max);
        assert!(shared.ended.load(Ordering::Relaxed));
        assert!(peak(0..out.len()) < 6.0, "{}", peak(0..out.len()));
        assert!(peak(52000..62000) > 0.01);
        assert!(peak(500000..out.len()) < 0.01);
    }
}
