use crate::dsp::{load, Coef, State};
use crate::stems::{self, Stems, PARTS, VOCALS};
use rodio::Source;
use std::collections::VecDeque;
use std::f32::consts::FRAC_PI_2;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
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
    LoopStart,
    Slip,
    Reverse,
    Bend,
    KeyLock,
    Pitch,
    FxKind,
    FxAmount,
    FxPeriod,
    Grid,
    Listen,
    Vocal,
    Snap,
    Bleep,
}

const PARAMS: usize = 28;
const NO_HOLD: u64 = u64::MAX;
const FADE: u32 = 256;
pub const REEL_MINUTES: usize = 25;

#[derive(Clone, Copy, PartialEq)]
pub enum Stop {
    Brake = 1,
    Spinback = 2,
}

pub struct Reel {
    frames: Vec<[i16; 2]>,
    rate: f64,
    stems: OnceLock<Arc<Stems>>,
}

impl Reel {
    pub fn read(src: impl Source + Send + 'static) -> Option<Self> {
        let mut stream = Stream::new(src);
        let rate = stream.rate();
        let most = REEL_MINUTES * 60 * rate as usize;
        let mut frames = Vec::new();
        while let Some(f) = stream.read() {
            if frames.len() >= most {
                return None;
            }
            frames.push(f.map(|s| (s.clamp(-1.0, 1.0) * 32767.0) as i16));
        }
        frames.shrink_to_fit();
        (frames.len() > 8).then_some(Self { frames, rate, stems: OnceLock::new() })
    }

    pub fn cut(&self, from: f32, secs: f32, levels: [f32; PARTS]) -> Option<Self> {
        let at = |t: f32| ((t.max(0.0) as f64 * self.rate) as usize).min(self.frames.len());
        let (from, to) = (at(from), at(from + secs));
        let whole = levels.iter().all(|l| *l == 1.0);
        let frames = match self.stems.get().filter(|_| !whole) {
            Some(stems) => (from..to)
                .map(|i| self.parted(stems, i as f64, &levels, &[1.0; PARTS])[1].map(|s| (s.clamp(-1.0, 1.0) * 32767.0) as i16))
                .collect(),
            None => self.frames[from..to].to_vec(),
        };
        (frames.len() > 64).then_some(Self { frames, rate: self.rate, stems: OnceLock::new() })
    }

    pub fn seconds(&self) -> f32 {
        (self.frames.len() as f64 / self.rate) as f32
    }

    pub fn length(&self, rate: f64) -> usize {
        (self.frames.len() as f64 / self.rate * rate) as usize
    }

    pub fn stems(&self) -> Option<&Arc<Stems>> {
        self.stems.get()
    }

    pub fn adopt(&self, stems: Arc<Stems>) {
        let _ = self.stems.set(stems);
    }

    pub fn at_rate(&self, i: usize, rate: f64) -> [f32; 2] {
        let step = self.rate / rate;
        let n = step.round().max(1.0);
        let sum = (0..n as usize).fold([0.0; 2], |sum: [f32; 2], k| {
            let s = self.sample((i as f64 + k as f64 / n) * step);
            [sum[0] + s[0], sum[1] + s[1]]
        });
        sum.map(|s| s / n as f32)
    }

    fn parted(&self, stems: &Stems, at: f64, levels: &[f32; PARTS], aims: &[f32; PARTS]) -> [[f32; 2]; 2] {
        let at = at * stems::RATE / self.rate;
        if !stems.ready(at) {
            return [[0.0; 2], self.sample(at * self.rate / stems::RATE)];
        }
        let (i, t) = (at.floor() as i64, at.fract() as f32);
        let mut out = [[0.0f32; 2]; 2];
        for p in 0..PARTS {
            if levels[p] < 1e-4 {
                continue;
            }
            let s = if t == 0.0 {
                stems.frame(p, i)
            } else {
                hermite([stems.frame(p, i - 1), stems.frame(p, i), stems.frame(p, i + 1), stems.frame(p, i + 2)], t)
            };
            for (bus, share) in out.iter_mut().zip([1.0 - aims[p], aims[p]]) {
                *bus = std::array::from_fn(|c| bus[c] + s[c] * levels[p] * share);
            }
        }
        out
    }

    pub fn synth(frames: Vec<[f32; 2]>, rate: u32) -> Self {
        Self { frames: frames.into_iter().map(|f| f.map(|s| (s.clamp(-1.0, 1.0) * 32767.0) as i16)).collect(), rate: rate as f64, stems: OnceLock::new() }
    }

    pub fn step(&self, out_rate: f64) -> f64 {
        self.rate / out_rate
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    fn mono(&self, i: i64) -> f32 {
        usize::try_from(i).ok().and_then(|i| self.frames.get(i)).map_or(0.0, |f| f[0] as f32 + f[1] as f32)
    }

    pub fn sample(&self, at: f64) -> [f32; 2] {
        let i = at.floor() as i64;
        let t = (at - i as f64) as f32;
        let get = |i: i64| {
            let f = usize::try_from(i).ok().and_then(|i| self.frames.get(i)).copied().unwrap_or_default();
            f.map(|s| s as f32 / 32767.0)
        };
        hermite([get(i - 1), get(i), get(i + 1), get(i + 2)], t)
    }
}

fn hermite([a, b, c, d]: [[f32; 2]; 4], t: f32) -> [f32; 2] {
    std::array::from_fn(|i| {
        let (a, b, c, d) = (a[i], b[i], c[i], d[i]);
        b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
    })
}

#[derive(Clone, Copy)]
struct Drive {
    speed: f64,
    bend: f64,
    reverse: bool,
    hold: Option<f64>,
    stop: u32,
    slip: bool,
    loop_start: f64,
    loop_len: f64,
    lock: bool,
    pitch: f64,
    playing: bool,
    snap: bool,
    levels: [f32; PARTS],
    aims: [f32; PARTS],
}

impl Default for Drive {
    fn default() -> Self {
        Self {
            speed: 1.0,
            bend: 0.0,
            reverse: false,
            hold: None,
            stop: 0,
            slip: false,
            loop_start: 0.0,
            loop_len: 0.0,
            lock: false,
            pitch: 1.0,
            playing: true,
            snap: false,
            levels: [1.0; PARTS],
            aims: [1.0; PARTS],
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Grain {
    at: f64,
    t: usize,
}

struct Head {
    reel: Arc<Reel>,
    at: f64,
    v: f64,
    slip: Option<f64>,
    fade: Option<(f64, f64, u32)>,
    grains: [Grain; 2],
    fresh: bool,
    blend: f32,
    motor: f64,
    rest: Option<f64>,
    levels: [f32; PARTS],
    aims: [f32; PARTS],
    split: f32,
}

type Buses = [[f32; 2]; 2];

fn blend(a: Buses, b: Buses, t: f32) -> Buses {
    std::array::from_fn(|k| std::array::from_fn(|c| a[k][c] + (b[k][c] - a[k][c]) * t))
}

impl Head {
    fn new(reel: Arc<Reel>, at: f64) -> Self {
        Self {
            reel,
            at,
            v: 1.0,
            slip: None,
            fade: None,
            grains: Default::default(),
            fresh: true,
            blend: 0.0,
            motor: 0.0,
            rest: None,
            levels: [1.0; PARTS],
            aims: [1.0; PARTS],
            split: 0.0,
        }
    }

    fn hear(&self, at: f64) -> Buses {
        match self.reel.stems.get().filter(|_| self.split > 0.0) {
            Some(stems) if self.split >= 1.0 => self.reel.parted(stems, at, &self.levels, &self.aims),
            Some(stems) => {
                let whole = [[0.0; 2], self.reel.sample(at)];
                blend(whole, self.reel.parted(stems, at, &self.levels, &self.aims), self.split)
            }
            None => [[0.0; 2], self.reel.sample(at)],
        }
    }

    fn part(&mut self, drive: &Drive) {
        let ready = self.reel.stems.get().is_some_and(|s| s.ready(self.at * stems::RATE / self.reel.rate));
        let mut plain = true;
        for (now, want) in self.levels.iter_mut().zip(drive.levels).chain(self.aims.iter_mut().zip(drive.aims)) {
            *now += (want - *now) * 0.002;
            if (*now - want).abs() < 1e-3 {
                *now = want;
            }
            plain &= *now == 1.0;
        }
        self.split = if ready && !plain { (self.split + 0.004).min(1.0) } else { (self.split - 0.004).max(0.0) };
    }

    fn park(&mut self, moved: bool, silent: bool) {
        match self.rest {
            None if !moved && !silent => self.rest = Some(self.at),
            Some(at) if moved || silent => self.jump(at),
            _ => {}
        }
    }

    fn jump(&mut self, to: f64) {
        self.rest = None;
        self.fade = Some((self.at, self.v, FADE));
        self.at = to.clamp(0.0, self.reel.frames.len() as f64 - 1.0);
        self.fresh = true;
    }

    fn align(&self, from: f64, other: f64) -> f64 {
        let reel = &self.reel;
        let reach = (reel.rate * 0.01) as i64;
        let (from_i, other_i) = (from as i64, other as i64);
        let score = |shift: i64| {
            let (mut dot, mut energy) = (0.0f32, 1.0f32);
            for k in (0..1024).step_by(4) {
                let x = reel.mono(from_i + shift + k);
                dot += x * reel.mono(other_i + k);
                energy += x * x;
            }
            dot / energy.sqrt()
        };
        let best = |range: &mut dyn Iterator<Item = i64>| range.max_by(|a, b| score(*a).total_cmp(&score(*b))).unwrap_or(0);
        let rough = best(&mut (-reach..=reach).step_by(8));
        from + best(&mut (rough - 7..=rough + 7)) as f64
    }

    fn stretched(&mut self, tempo: f64, ratio: f64, step: f64, out_rate: f64) -> Buses {
        let size = (out_rate * 0.04) as usize * 2;
        let half = size / 2;
        if self.fresh {
            self.fresh = false;
            self.grains = [Grain { at: self.at - half as f64 * ratio * step, t: half }, Grain { at: 0.0, t: size }];
        }
        for i in 0..2 {
            if self.grains[i].t >= size {
                let other = self.grains[1 - i];
                let ideal = self.at + (tempo - ratio) * half as f64 * step;
                let at = self.align(ideal, other.at + other.t as f64 * ratio * step);
                self.grains[i] = Grain { at, t: 0 };
            }
        }
        let mut out = [[0.0; 2]; 2];
        for i in 0..2 {
            let g = self.grains[i];
            let w = 0.5 - 0.5 * (std::f32::consts::TAU * g.t as f32 / size as f32).cos();
            let s = self.hear(g.at + g.t as f64 * ratio * step);
            out = std::array::from_fn(|k| std::array::from_fn(|c| out[k][c] + s[k][c] * w));
            self.grains[i].t += 1;
        }
        out
    }

    fn next(&mut self, drive: &Drive, out_rate: f64) -> Option<Buses> {
        self.part(drive);
        let rate = self.reel.rate;
        let step = rate / out_rate;
        let last = self.reel.frames.len() as f64 - 1.0;
        if self.at >= last && drive.hold.is_none() && !drive.reverse {
            return None;
        }
        let tempo = drive.speed * (1.0 + drive.bend);
        let mut free = drive.reverse;
        if let Some(target) = drive.hold {
            let want = ((target * rate - self.at) / (rate * 0.015)).clamp(-12.0, 12.0);
            self.v += (want - self.v) * (600.0 / out_rate);
            free = true;
        } else if drive.stop > 0 {
            self.motor += 1.0 / out_rate;
            self.v = if drive.stop == Stop::Brake as u32 {
                tempo * (1.0 - self.motor / 0.8).max(0.0)
            } else {
                -7.0 * (-self.motor / 0.28).exp()
            };
            free = true;
        } else {
            let want = if drive.reverse { -tempo } else { tempo };
            self.v += (want - self.v) * (300.0 / out_rate);
            free |= (self.v - want).abs() > 0.02;
        }
        if drive.stop == 0 {
            self.motor = 0.0;
        }

        let looped = drive.loop_len > 0.0;
        if drive.hold.is_some() || drive.reverse || looped {
            if drive.slip {
                let from = *self.slip.get_or_insert(self.at);
                if drive.playing {
                    self.slip = Some((from + tempo * step).min(last));
                }
            } else {
                self.slip = None;
            }
        } else if let Some(to) = self.slip.take() {
            self.jump(to);
        }

        let mut out = if self.blend < 1.0 { self.hear(self.at) } else { [[0.0; 2]; 2] };
        let shaped = ((drive.lock && (drive.speed - 1.0).abs() > 1e-4) || (drive.pitch - 1.0).abs() > 1e-4) && !free;
        self.blend = if shaped { (self.blend + 0.004).min(1.0) } else { (self.blend - 0.004).max(0.0) };
        if self.blend > 0.0 {
            let ratio = if drive.lock { drive.pitch } else { tempo * drive.pitch };
            let wet = self.stretched(tempo, ratio, step, out_rate);
            out = blend(out, wet, self.blend);
        } else {
            self.fresh = true;
        }
        if let Some((at, v, left)) = self.fade {
            out = blend(out, self.hear(at), left as f32 / FADE as f32);
            self.fade = (left > 1).then_some((at + v * step, v, left - 1));
        }

        let before = self.at;
        self.at = (self.at + self.v * step).clamp(0.0, last);
        if looped {
            let (start, len) = (drive.loop_start * rate, (drive.loop_len * rate).max(64.0));
            let outside = drive.snap && !(start..start + len).contains(&self.at);
            if outside || self.at >= start + len || (self.at >= last && start < last) {
                let to = start + (self.at - start).rem_euclid(len);
                self.jump(if to >= last { start } else { to });
            } else if self.v < 0.0 && self.at < start && before >= start {
                self.jump(self.at + len);
            }
        }
        Some(out)
    }
}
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
    pub ready: AtomicBool,
    hold: AtomicU64,
    stop: AtomicU32,
    levels: [AtomicU32; PARTS],
    aims: [AtomicU32; PARTS],
    pub meter: [AtomicU32; 2],
    covers: Mutex<Vec<[f32; 2]>>,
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
            ready: AtomicBool::new(false),
            hold: AtomicU64::new(NO_HOLD),
            stop: AtomicU32::new(0),
            levels: std::array::from_fn(|_| AtomicU32::new(1f32.to_bits())),
            aims: std::array::from_fn(|_| AtomicU32::new(1f32.to_bits())),
            meter: Default::default(),
            covers: Default::default(),
        };
        for (p, v) in [(Param::Trim, 1.0), (Param::Fader, 1.0), (Param::Cross, 1.0), (Param::Speed, 1.0), (Param::EchoTime, 0.375), (Param::Pitch, 1.0), (Param::FxPeriod, 0.5)] {
            shared.set(p, v);
        }
        Arc::new(shared)
    }

    pub fn set(&self, param: Param, value: f32) {
        if self.params[param as usize].swap(value.to_bits(), Ordering::Relaxed) != value.to_bits() {
            self.version.fetch_add(1, Ordering::Release);
        }
    }

    pub fn part(&self, levels: [f32; PARTS], aims: [f32; PARTS]) {
        for (slot, v) in self.levels.iter().zip(levels).chain(self.aims.iter().zip(aims)) {
            slot.store(v.to_bits(), Ordering::Relaxed);
        }
    }

    pub fn cover(&self, spans: Vec<[f32; 2]>) {
        let old = std::mem::replace(&mut *self.covers.lock().unwrap(), spans);
        drop(old);
    }

    pub fn levels(&self) -> [f32; PARTS] {
        std::array::from_fn(|p| load(&self.levels[p]))
    }

    pub fn get(&self, param: Param) -> f32 {
        load(&self.params[param as usize])
    }

    pub fn request_seek(&self, secs: f32) {
        self.seek.store((secs.max(0.0) as f64 * 1e6) as u64, Ordering::Release);
    }

    pub fn hold(&self, at: Option<f64>) {
        self.hold.store(at.map_or(NO_HOLD, |a| a.max(0.0).to_bits()), Ordering::Release);
    }

    pub fn stop(&self, how: Option<Stop>) {
        self.stop.store(how.map_or(0, |h| h as u32), Ordering::Release);
    }

    pub fn stopping(&self) -> bool {
        self.stop.load(Ordering::Acquire) != 0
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
    head: Option<Head>,
    pool: Vec<[f32; 2]>,
    read_to: usize,
    drift: f64,
    ready: VecDeque<[f32; 2]>,
    lock: bool,
    tempo: f64,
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
            head: None,
            pool: Vec::new(),
            read_to: 0,
            drift: 0.0,
            ready: VecDeque::new(),
            lock: false,
            tempo: 1.0,
        }
    }

    fn drain(&mut self) {
        self.pool.clear();
        self.ready.clear();
        self.read_to = 0;
        self.drift = 0.0;
    }

    pub fn give(&mut self, reel: Arc<Reel>) {
        let at = self.frame() as f64 - 3.0 + self.frac;
        self.drain();
        self.tape.clear();
        self.replay = None;
        self.head = Some(Head::new(reel, at.max(0.0)));
    }

    fn frame(&self) -> u64 {
        let waiting = (self.pool.len() - self.read_to) as u64 + (self.ready.len() as f64 * self.tempo) as u64;
        match self.replay {
            Some(i) => self.frames.saturating_sub(waiting + self.tape.len() as u64) + i as u64,
            None => self.frames.saturating_sub(waiting),
        }
    }

    fn rate(&self) -> f64 {
        self.src.sample_rate().get() as f64
    }

    pub fn position(&self) -> f32 {
        match &self.head {
            Some(h) => (h.rest.unwrap_or(h.at) / h.reel.rate) as f32,
            None => (self.frame().saturating_sub(2) as f64 / self.rate()) as f32,
        }
    }

    pub fn seek(&mut self, secs: f64) -> bool {
        if let Some(h) = &mut self.head {
            h.slip = None;
            h.jump(secs * h.reel.rate);
            return true;
        }
        if self.src.try_seek(Duration::from_secs_f64(secs)).is_err() {
            return false;
        }
        self.drain();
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

    fn paced(&mut self, tempo: f64) -> Option<[f32; 2]> {
        if let Some(f) = self.ready.pop_front() {
            return Some(f);
        }
        if tempo == 1.0 {
            if let Some(f) = self.pool.get(self.read_to).copied() {
                self.read_to += 1;
                return Some(f);
            }
            self.drain();
            return self.read();
        }
        self.tempo = tempo;
        let hop = (self.rate() * 0.04) as usize;
        let reach = (self.rate() * 0.01) as usize;
        let at = self.read_to;
        let ideal = (at as f64 + self.drift + (tempo - 1.0) * hop as f64).max(0.0);
        let need = (ideal as usize + reach + 8).max(at) + hop * 2;
        while self.pool.len() < need {
            match self.read() {
                Some(f) => self.pool.push(f),
                None => {
                    let rest = self.pool.split_off(at);
                    self.drain();
                    self.ready.extend(rest);
                    return self.ready.pop_front();
                }
            }
        }
        let mono = |i: usize| self.pool[i][0] + self.pool[i][1];
        let score = |start: usize| {
            let (mut dot, mut energy) = (0.0f32, 1e-6f32);
            for k in (0..hop.min(1024)).step_by(4) {
                let x = mono(start + k);
                dot += x * mono(at + k);
                energy += x * x;
            }
            dot / energy.sqrt()
        };
        let best = |range: &mut dyn Iterator<Item = usize>| range.max_by(|a, b| score(*a).total_cmp(&score(*b))).unwrap_or(at);
        let low = (ideal as usize).saturating_sub(reach);
        let rough = best(&mut (low..=ideal as usize + reach).step_by(8));
        let start = best(&mut (rough.saturating_sub(7)..=rough + 7));
        for i in 0..hop {
            let w = 0.5 - 0.5 * (std::f32::consts::PI * (i as f32 + 0.5) / hop as f32).cos();
            let (old, new) = (self.pool[at + i], self.pool[start + i]);
            self.ready.push_back(std::array::from_fn(|c| old[c] + (new[c] - old[c]) * w));
        }
        self.drift = ideal - start as f64;
        self.read_to = start + hop;
        let old = self.read_to.saturating_sub(hop + reach);
        self.pool.drain(..old);
        self.read_to -= old;
        self.ready.pop_front()
    }

    fn fetch(&mut self, loop_secs: f32, tempo: f64) -> Option<[f32; 2]> {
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
            return self.paced(tempo);
        }
        let frame = self.paced(tempo);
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
        let stretched = self.lock && (speed - 1.0).abs() > 1e-4;
        let (tempo, speed) = if stretched { (speed as f64, 1.0) } else { (1.0, speed) };
        while self.frac >= 1.0 {
            self.frac -= 1.0;
            self.history.rotate_left(1);
            self.history[3] = match (self.done, self.fetch(loop_secs, tempo)) {
                (false, Some(f)) => f,
                (false, None) => {
                    self.done = true;
                    [0.0; 2]
                }
                _ => return None,
            };
        }
        let t = self.frac as f32;
        let out = hermite(self.history, t);
        self.frac += speed as f64 * self.rate() / out_rate;
        Some(out)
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

#[derive(Clone, Copy, Default)]
struct Pass {
    last: f32,
    out: f32,
}

struct Effect {
    amount: f32,
    gate: f32,
    delay: [Line; 2],
    passes: [[Pass; 4]; 2],
    held: [f32; 2],
    count: f32,
    bands: [[f32; 2]; 2],
    turn: f32,
    loopback: Vec<[f32; 2]>,
    step: usize,
    last: f32,
    noise: u32,
}

impl Effect {
    fn new(rate: f32) -> Self {
        let line = || Line::new((rate * 0.012) as usize);
        Self {
            amount: 0.0,
            gate: 1.0,
            delay: [line(), line()],
            passes: Default::default(),
            held: [0.0; 2],
            count: 0.0,
            bands: Default::default(),
            turn: 0.0,
            loopback: vec![[0.0; 2]; (rate * 2.0) as usize],
            step: 0,
            last: 0.0,
            noise: 0x9E37_79B9,
        }
    }

    fn run(&mut self, kind: u32, target: f32, phase: f32, period: f32, rate: f32, frame: [f32; 2]) -> [f32; 2] {
        self.amount += (target - self.amount) * 0.002;
        let depth = self.amount;
        self.step = if phase < self.last - 0.5 { 0 } else { self.step + 1 };
        self.last = phase;
        let wave = 0.5 - 0.5 * (std::f32::consts::TAU * phase).cos();
        let mut out = frame;
        match kind {
            1 => {
                let at = rate * (0.0008 + 0.006 * wave);
                for (c, x) in out.iter_mut().enumerate() {
                    let n = at as usize;
                    let late = lerp(self.delay[c].back(n), self.delay[c].back(n + 1), at.fract());
                    self.delay[c].push(*x + late * 0.6 * depth);
                    *x = (*x + late * depth) / (1.0 + 0.5 * depth);
                }
            }
            2 => {
                let w = std::f32::consts::PI * 250.0 * 16f32.powf(wave) / rate;
                let k = (w.tan() - 1.0) / (w.tan() + 1.0);
                for (c, x) in out.iter_mut().enumerate() {
                    let wet = self.passes[c].iter_mut().fold(*x, |x, p| {
                        p.out = k * x + p.last - k * p.out;
                        p.last = x;
                        p.out
                    });
                    *x = (*x + wet * depth) / (1.0 + 0.4 * depth);
                }
            }
            3 => {
                let open = if phase < 0.5 { 1.0 } else { 1.0 - depth };
                self.gate += (open - self.gate) * (400.0 / rate);
                out = out.map(|x| x * self.gate);
            }
            4 => {
                self.count += 1.0;
                if self.count >= 1.0 + depth * 14.0 * rate / 48000.0 {
                    self.count = 0.0;
                    let steps = 2f32.powf(15.0 - 11.0 * depth);
                    self.held = out.map(|x| (x * steps).round() / steps);
                }
                let mix = (depth * 8.0).min(1.0);
                out = std::array::from_fn(|c| out[c] + (self.held[c] - out[c]) * mix);
            }
            5 => out = out.map(|x| x * (1.0 - depth * wave)),
            6 => {
                let f = 2.0 * (std::f32::consts::PI * (250.0 * 16f32.powf(wave)).min(rate / 7.0) / rate).sin();
                for (x, [low, band]) in out.iter_mut().zip(&mut self.bands) {
                    *low += f * *band;
                    let high = *x - *low - 0.35 * *band;
                    *band += f * high;
                    *x += (*band * 0.8 + *low * 0.4 - *x) * depth;
                }
            }
            7 => {
                self.turn = (self.turn + 60.0 * 16f32.powf(wave) / rate).fract();
                let carrier = (std::f32::consts::TAU * self.turn).sin();
                out = out.map(|x| x * (1.0 - depth + depth * carrier));
            }
            8 => {
                let slice = ((period * rate / 4.0) as usize).clamp(64, self.loopback.len());
                if self.step < slice {
                    self.loopback[self.step] = frame;
                } else {
                    let at = self.step % slice;
                    let edge = (at.min(slice - at) as f32 / 64.0).min(1.0);
                    let mix = (depth * 2.0).min(1.0);
                    out = std::array::from_fn(|c| out[c] + (self.loopback[at][c] * edge - out[c]) * mix);
                }
            }
            9 => {
                let push = 1.0 + depth * 12.0;
                out = out.map(|x| x + ((x * push).tanh() / push.sqrt() - x) * (depth * 4.0).min(1.0));
            }
            10 => {
                self.noise ^= self.noise << 13;
                self.noise ^= self.noise >> 17;
                self.noise ^= self.noise << 5;
                let hiss = self.noise as f32 / u32::MAX as f32 - 0.5;
                let f = 2.0 * (std::f32::consts::PI * (300.0 * 24f32.powf(phase)).min(rate / 7.0) / rate).sin();
                let [low, band] = &mut self.bands[0];
                *low += f * *band;
                let high = hiss - *low - 0.5 * *band;
                *band += f * high;
                let swell = *band * phase * phase * depth * 0.8;
                out = out.map(|x| x + swell);
            }
            11 => {
                let dip = (1.0 - phase * 1.6).max(0.0);
                let want = 1.0 - depth * 0.95 * dip * dip;
                self.gate += (want - self.gate) * (600.0 / rate);
                out = out.map(|x| x * self.gate);
            }
            _ => {}
        }
        out
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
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
    eq_state: [[State; 3]; 4],
    filter: f32,
    filter_coef: Option<Coef>,
    filter_state: [State; 4],
    echo: [Line; 2],
    reverb: [Reverb; 2],
    trim: f32,
    gain: [f32; 2],
    goal: [f32; 2],
    gate: f32,
    drive: Drive,
    effect: Effect,
    listen: f32,
    vocal: f32,
    bass: f32,
    covered: bool,
    cover: f32,
    bleep: Bleep,
    pub phones: [f32; 2],
}

#[derive(Default)]
struct Bleep {
    phase: f32,
    age: f32,
    seed: u32,
}

impl Bleep {
    fn run(&mut self, kind: u32, rate: f32) -> f32 {
        self.age += 1.0 / rate;
        let turn = |hz: f32, phase: f32| (phase + hz / rate).fract();
        match kind {
            1 => {
                self.phase = turn(1000.0, self.phase);
                (std::f32::consts::TAU * self.phase).sin() * 0.2
            }
            2 => {
                self.phase = turn(155.0, self.phase);
                if self.phase < 0.5 { 0.14 } else { -0.14 }
            }
            3 => {
                let hand = (std::f32::consts::TAU * 3.5 * self.age).sin().abs();
                self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                self.phase = turn(200.0 + 1900.0 * hand, self.phase);
                let hiss = (self.seed >> 16) as f32 / 32768.0 - 1.0;
                ((self.phase * 2.0 - 1.0) * 0.16 + hiss * 0.08) * hand
            }
            _ => 0.0,
        }
    }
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
            drive: Drive::default(),
            effect: Effect::new(r),
            listen: 0.0,
            vocal: 0.0,
            bass: 0.0,
            covered: false,
            cover: 0.0,
            bleep: Bleep::default(),
            phones: [0.0; 2],
        }
    }

    pub fn give(&mut self, reel: Arc<Reel>, generation: u32) {
        if let Some(stream) = &mut self.stream
            && self.shared.generation.load(Ordering::Relaxed) == generation
        {
            stream.give(reel);
            self.shared.ready.store(true, Ordering::Release);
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
        let get = |p| self.shared.get(p);
        let hold = self.shared.hold.load(Ordering::Acquire);
        self.drive = Drive {
            speed: get(Param::Speed) as f64,
            bend: get(Param::Bend) as f64,
            reverse: get(Param::Reverse) > 0.5,
            hold: (hold != NO_HOLD).then(|| f64::from_bits(hold)),
            stop: self.shared.stop.load(Ordering::Acquire),
            slip: get(Param::Slip) > 0.5,
            loop_start: get(Param::LoopStart) as f64,
            loop_len: get(Param::Loop) as f64,
            lock: get(Param::KeyLock) > 0.5,
            pitch: get(Param::Pitch) as f64,
            playing: self.shared.playing.load(Ordering::Relaxed),
            snap: get(Param::Snap) > 0.5,
            levels: self.shared.levels(),
            aims: std::array::from_fn(|p| load(&self.shared.aims[p])),
        };
        if get(Param::Bleep) < 0.5 || self.drive.levels[VOCALS] <= 0.0 {
            self.covered = false;
        } else if let Ok(covers) = self.shared.covers.try_lock() {
            let at = self.shared.position();
            self.covered = covers.iter().any(|[from, to]| (*from..*to).contains(&at));
        }
        if get(Param::Vocal) > 0.5 || self.covered {
            self.drive.levels[VOCALS] = 0.0;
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
            stream.lock = self.drive.lock;
            if seek != NO_SEEK {
                if !stream.seek(seek as f64 / 1e6) {
                    self.shared.seek_failed.store(true, Ordering::Relaxed);
                }
                if stream.head.is_none() {
                    self.gate = 0.0;
                }
            }
            self.shared.pos.store(stream.position().to_bits(), Ordering::Relaxed);
            let looping = stream.replay.is_some() || (stream.head.is_some() && self.drive.loop_len > 0.0);
            self.shared.looping.store(looping, Ordering::Relaxed);
            if let Some(h) = &stream.head
                && self.drive.stop > 0
                && h.motor > 1.0
            {
                self.shared.playing.store(false, Ordering::Relaxed);
                self.shared.stop.store(0, Ordering::Release);
            }
        }
        if seek != NO_SEEK {
            let _ = self.shared.seek.compare_exchange(seek, NO_SEEK, Ordering::AcqRel, Ordering::Relaxed);
        }
    }

    pub fn position(&self) -> f32 {
        self.shared.position()
    }

    pub fn queue(&mut self, stream: Option<Stream>, generation: u32) -> Option<Stream> {
        std::mem::replace(&mut self.queued, stream.map(|s| (s, generation))).map(|q| q.0)
    }

    pub fn swap(&mut self, stream: Option<Stream>, play: bool, generation: u32) -> Option<Stream> {
        self.gate = 0.0;
        self.shared.pos.store(0, Ordering::Relaxed);
        self.shared.ended.store(false, Ordering::Relaxed);
        self.shared.playing.store(play, Ordering::Relaxed);
        self.shared.ready.store(false, Ordering::Release);
        self.shared.stop(None);
        self.shared.hold(None);
        self.shared.generation.store(generation, Ordering::Release);
        std::mem::replace(&mut self.stream, stream)
    }

    pub fn run(&mut self) -> [f32; 2] {
        if self.tick == 0 {
            self.refresh();
        }
        self.tick = (self.tick + 1) % 32;
        let playing = self.shared.playing.load(Ordering::Relaxed);
        let moved = playing || self.drive.hold.is_some();
        self.gate += ((moved as u8 as f32) - self.gate) * 0.004;
        if let Some(h) = self.stream.as_mut().and_then(|s| s.head.as_mut()) {
            h.park(moved, self.gate <= 0.001);
        }
        let mut buses = [[0.0; 2]; 2];
        let mut split = 0.0;
        if (moved || self.gate > 0.001)
            && let Some(stream) = &mut self.stream
        {
            let (speed, length, rate) = (self.shared.get(Param::Speed), self.shared.get(Param::Loop), self.rate as f64);
            let mut next = match &mut stream.head {
                Some(h) => h.next(&self.drive, rate),
                None => stream.next(speed, length, rate).map(|f| [[0.0; 2], f]),
            };
            split = stream.head.as_ref().map_or(0.0, |h| h.split);
            if next.is_none() && playing && self.shared.seek.load(Ordering::Acquire) == NO_SEEK {
                if let Some((fresh, generation)) = self.queued.take() {
                    self.spent = Some(std::mem::replace(stream, fresh));
                    stream.lock = self.drive.lock;
                    next = stream.next(speed, length, rate).map(|f| [[0.0; 2], f]);
                    self.shared.pos.store(0, Ordering::Relaxed);
                    self.shared.ready.store(false, Ordering::Release);
                    self.shared.generation.store(generation, Ordering::Release);
                } else {
                    self.shared.playing.store(false, Ordering::Relaxed);
                    self.shared.ended.store(true, Ordering::Release);
                }
            }
            if let Some(f) = next {
                let level = if self.shared.get(Param::ReplayGain) > 0.5 { stream.gain } else { 1.0 };
                buses = f.map(|b| b.map(|s| s * self.gate * level));
            }
        }
        self.trim += (self.shared.get(Param::Trim) - self.trim) * 0.002;
        let (echo, reverb) = (self.shared.get(Param::Echo), self.shared.get(Param::Reverb));
        let delay = (self.shared.get(Param::EchoTime) * self.rate) as usize;
        let period = self.shared.get(Param::FxPeriod).max(0.01);
        let at = self.stream.as_ref().map_or(0.0, |s| s.position()) - self.shared.get(Param::Grid);
        let kind = self.shared.get(Param::FxKind) as u32;
        let phase = (at / period).rem_euclid(1.0);
        let amount = self.shared.get(Param::FxAmount);
        self.listen += (self.shared.get(Param::Listen) - self.listen) * 0.002;
        self.vocal += (self.shared.get(Param::Vocal) - self.vocal) * 0.002;
        let mid = (buses[1][0] + buses[1][1]) * 0.5;
        self.bass += (mid - self.bass) * (std::f32::consts::TAU * 180.0 / self.rate).min(1.0);
        self.cover += (self.covered as u8 as f32 - self.cover) * (480.0 / self.rate).min(1.0);
        let cut = self.vocal.max(self.cover);
        if cut > 0.001 {
            buses[1] = buses[1].map(|s| s - (mid - self.bass) * cut * (1.0 - split));
        }
        let mut bleep = 0.0;
        if self.cover > 0.001 {
            let left = 1.0 - self.cover * (1.0 - split) * 0.8;
            buses = buses.map(|b| b.map(|s| s * left));
            bleep = self.bleep.run(self.shared.get(Param::Bleep) as u32, self.rate) * self.cover * self.gate;
        } else {
            self.bleep = Bleep { seed: 1, ..Default::default() };
        }
        let mut shaped = [0.0; 4];
        for (c, s) in buses.as_flattened().iter().enumerate() {
            let mut x = (*s * self.trim) as f64;
            for (state, coef) in self.eq_state[c].iter_mut().zip(&self.eq) {
                x = state.run(coef, x);
            }
            if let Some(coef) = &self.filter_coef {
                x = self.filter_state[c].run(coef, x);
            }
            shaped[c] = x as f32;
        }
        let [l, r, wet_l, wet_r] = shaped;
        let clean = [l + bleep, r + bleep];
        let aimed = self.effect.run(kind, amount, phase, period, self.rate, [wet_l, wet_r]);
        self.phones = std::array::from_fn(|c| (clean[c] + aimed[c]) * self.listen);
        let mut frame = [0.0; 2];
        for (c, s) in frame.iter_mut().enumerate() {
            let dry = aimed[c];
            let wet = self.echo[c].back(delay);
            self.echo[c].push(dry * echo * 0.8 + wet * 0.5);
            let space = self.reverb[c].run(dry * reverb);
            self.gain[c] += (self.goal[c] - self.gain[c]) * 0.002;
            *s = (clean[c] + dry + wet + space) * self.gain[c];
            self.shared.meter[c].fetch_max(s.abs().to_bits(), Ordering::Relaxed);
        }
        frame
    }
}

pub fn crossfade(x: f32, sharp: bool) -> [f32; 2] {
    let side = |v: f32| if sharp { (v * 8.0).clamp(0.0, 1.0) } else { (v.clamp(0.0, 1.0) * FRAC_PI_2).sin() };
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

    fn parted(secs: usize) -> Arc<Reel> {
        let tone = |i: usize, hz: f32| (std::f32::consts::TAU * hz * i as f32 / 44100.0).sin() * 0.3;
        let n = 44100 * secs;
        let reel = Reel::synth((0..n).map(|i| [tone(i, 300.0) + tone(i, 2000.0); 2]).collect(), 44100);
        let stems = Stems::new(n);
        stems.fill(VOCALS, 0, &(0..n).map(|i| [tone(i, 2000.0); 2]).collect::<Vec<_>>());
        stems.fill(stems::BASS, 0, &(0..n).map(|i| [tone(i, 300.0); 2]).collect::<Vec<_>>());
        stems.mark(0, n);
        reel.adopt(Arc::new(stems));
        Arc::new(reel)
    }

    fn strength(out: &[f32], hz: f32) -> f32 {
        let (re, im) = out.iter().enumerate().fold((0.0, 0.0), |(re, im), (i, s)| {
            let (sin, cos) = (std::f32::consts::TAU * hz * i as f32 / 48000.0).sin_cos();
            (re + s * cos, im + s * sin)
        });
        (re * re + im * im).sqrt() * 2.0 / out.len() as f32
    }

    #[test]
    fn a_covered_word_loses_only_the_vocals_when_stems_are_ready() {
        for split in [true, false] {
            let shared = DeckShared::new();
            let mut strip = Strip::new(shared.clone(), 48000);
            strip.swap(Some(ramp(10, 44100)), true, 1);
            let whole = parted(20);
            strip.give(if split { whole } else { Arc::new(Reel::synth((0..44100 * 20).map(|i| [(i as f32 * 0.2849).sin() * 0.3; 2]).collect(), 44100)) }, 1);
            shared.cover(vec![[2.0, 3.0]]);
            shared.set(Param::Bleep, 1.0);
            let mut pull = |n: usize| (0..n).map(|_| strip.run()[0]).collect::<Vec<f32>>();
            pull(48000);
            let before = pull(24000);
            pull(28800);
            let inside = pull(24000);
            pull(48000);
            let after = pull(24000);
            assert!(strength(&before, 2000.0) > 0.25 && strength(&before, 1000.0) < 0.01);
            assert!(strength(&inside, 2000.0) < 0.02 && (strength(&inside, 1000.0) - 0.2).abs() < 0.02, "{split} {}", strength(&inside, 2000.0));
            assert!(!split || strength(&inside, 300.0) > 0.25);
            assert!(strength(&after, 2000.0) > 0.25 && strength(&after, 1000.0) < 0.01);
        }
    }

    #[test]
    fn a_muted_stem_is_gone_and_effects_reach_only_their_target() {
        let shared = DeckShared::new();
        let mut strip = Strip::new(shared.clone(), 48000);
        strip.swap(Some(ramp(10, 44100)), true, 1);
        strip.give(parted(20), 1);
        let mut pull = |n: usize| (0..n).map(|_| strip.run()[0]).collect::<Vec<f32>>();
        pull(24000);
        let whole = pull(48000);
        assert!(strength(&whole, 2000.0) > 0.25 && strength(&whole, 300.0) > 0.25);
        let mut levels = [1.0; PARTS];
        levels[VOCALS] = 0.0;
        shared.part(levels, [1.0; PARTS]);
        pull(24000);
        let music = pull(48000);
        assert!(strength(&music, 2000.0) < 0.002 && strength(&music, 300.0) > 0.25, "{}", strength(&music, 2000.0));
        let mut aims = [0.0; PARTS];
        aims[VOCALS] = 1.0;
        shared.part([1.0; PARTS], aims);
        shared.set(Param::FxKind, 5.0);
        shared.set(Param::FxAmount, 1.0);
        shared.set(Param::FxPeriod, 0.5);
        pull(24000);
        let mixed = pull(48000);
        assert!((strength(&mixed, 300.0) - strength(&whole, 300.0)).abs() < 0.01);
        assert!(strength(&mixed, 2000.0) < 0.2, "{}", strength(&mixed, 2000.0));
    }

    #[test]
    fn a_slice_jumps_in_time_and_slip_brings_the_track_back() {
        let shared = DeckShared::new();
        let mut strip = Strip::new(shared.clone(), 44100);
        strip.swap(Some(ramp(10, 44100)), true, 1);
        strip.give(parted(20), 1);
        let mut pull = |n: usize| (0..n).for_each(|_| { strip.run(); });
        pull(44100 * 3 + 11025);
        for (param, v) in [(Param::LoopStart, 1.0), (Param::Loop, 0.5), (Param::Slip, 1.0), (Param::Snap, 1.0)] {
            shared.set(param, v);
        }
        pull(4410);
        let at = shared.position();
        assert!((1.3..1.4).contains(&at), "{at}");
        pull(44100);
        assert!((1.0..1.5).contains(&shared.position()));
        for param in [Param::Loop, Param::Slip, Param::Snap] {
            shared.set(param, 0.0);
        }
        pull(4410);
        let at = shared.position();
        assert!((4.4..4.5).contains(&at), "{at}");
    }

    #[test]
    fn a_grab_takes_only_the_stems_that_play() {
        let mut levels = [1.0; PARTS];
        levels[stems::BASS] = 0.0;
        let cut = parted(5).cut(1.0, 1.0, levels).unwrap();
        let out: Vec<f32> = (0..48000).map(|i| cut.sample(i as f64 * 44100.0 / 48000.0)[0]).collect();
        assert!(strength(&out, 300.0) < 0.01 && strength(&out, 2000.0) > 0.25);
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
            out.push(s.fetch(len, 1.0).unwrap()[0]);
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
        assert!((s.fetch(0.0, 1.0).unwrap()[0] - 2000.0).abs() < 2.0);
    }

    #[test]
    fn crossfader_center_is_full_on_both_sides() {
        for sharp in [false, true] {
            assert_eq!(crossfade(0.0, sharp), [1.0, 0.0]);
            assert!(crossfade(0.5, sharp).iter().all(|g| *g > 0.999));
            assert!(crossfade(1.0, sharp)[0] < 1e-6);
        }
        assert!(crossfade(0.9, true)[0] > 0.999);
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

    fn tone(hz: f64, secs: f64) -> Head {
        let rate = 48000.0;
        let wave = |i: usize| ((i as f64 / rate * hz * std::f64::consts::TAU).sin() * 20000.0) as i16;
        let frames = (0..(secs * rate) as usize).map(|i| [wave(i); 2]).collect();
        Head::new(Arc::new(Reel { frames, rate, stems: OnceLock::new() }), 0.0)
    }

    fn pitch(out: &[f32]) -> f64 {
        let ups = out.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
        ups as f64 / out.len() as f64 * 48000.0
    }

    fn turn(h: &mut Head, drive: &Drive, n: usize) -> Vec<f32> {
        (0..n).map_while(|_| h.next(drive, 48000.0)).map(|f| f[1][0]).collect()
    }

    #[test]
    fn a_reel_takes_over_without_a_gap() {
        let mut s = ramp(4000, 48000);
        for _ in 0..1000 {
            s.next(1.0, 0.0, 48000.0);
        }
        let frames = (0..4000).map(|i| [i as i16; 2]).collect();
        s.give(Arc::new(Reel { frames, rate: 48000.0, stems: OnceLock::new() }));
        let h = s.head.as_mut().unwrap();
        let first = h.next(&Drive::default(), 48000.0).unwrap()[1][0] * 32767.0;
        assert!((first - 1001.0).abs() < 0.1, "{first}");
    }

    #[test]
    fn key_lock_keeps_the_pitch_and_key_shift_moves_it() {
        for (lock, shift, want) in [(false, 1.0, 528.0), (true, 1.0, 440.0), (true, 1.5, 660.0)] {
            let mut h = tone(440.0, 4.0);
            let drive = Drive { speed: 1.2, lock, pitch: shift, ..Default::default() };
            turn(&mut h, &drive, 9600);
            let from = h.at;
            let out = turn(&mut h, &drive, 48000);
            assert!((pitch(&out) - want).abs() < 6.0, "{lock} {shift}: {}", pitch(&out));
            assert!(((h.at - from) / 57600.0 - 1.0).abs() < 0.01);
            assert!(out.iter().fold(0.0f32, |m, s| m.max(s.abs())) < 0.75);
        }
    }

    #[test]
    fn streams_change_tempo_without_changing_the_pitch() {
        for tempo in [0.5f32, 0.8, 1.5, 2.0] {
            let data: Vec<f32> = (0..192000).map(|i| (i as f32 / 48000.0 * 440.0 * std::f32::consts::TAU).sin() * 0.5).collect();
            let mut s = Stream::new(SamplesBuffer::new(ChannelCount::new(1).unwrap(), SampleRate::new(48000).unwrap(), data));
            s.lock = true;
            let mut out: Vec<f32> = (0..48000).map(|_| s.next(tempo, 0.0, 48000.0).unwrap()[0]).collect();
            assert!((s.position() - tempo).abs() < 0.08, "{tempo}: {}", s.position());
            assert!((pitch(&out[4800..]) - 440.0).abs() < 5.0, "{tempo}: {}", pitch(&out[4800..]));
            assert!(out.chunks(480).skip(1).all(|c| c.iter().fold(0.0f32, |m, v| m.max(v.abs())) > 0.4));
            out.extend(std::iter::from_fn(|| s.next(tempo, 0.0, 48000.0)).map(|f| f[0]));
            assert!((out.len() as f32 / 192000.0 * tempo - 1.0).abs() < 0.03, "{tempo}: {}", out.len());
            assert!(out.windows(2).all(|w| (w[1] - w[0]).abs() < 0.1));
        }
        let mut s = ramp(48000, 48000);
        s.lock = true;
        assert!((0..10000).all(|_| s.next(1.3, 0.0, 48000.0).is_some()));
        let out: Vec<f32> = (0..20000).map(|_| s.next(1.0, 0.0, 48000.0).unwrap()[0]).collect();
        assert!(out[4000..].windows(2).all(|w| (w[1] - w[0] - 1.0).abs() < 0.01));
    }

    #[test]
    fn loops_repeat_and_slip_returns_to_where_the_track_would_be() {
        let mut h = tone(100.0, 10.0);
        turn(&mut h, &Drive::default(), 48000);
        let looped = Drive { loop_start: 1.0, loop_len: 0.25, slip: true, ..Default::default() };
        for _ in 0..96000 {
            h.next(&looped, 48000.0);
            assert!(h.at >= 47990.0 && h.at < 60001.0, "{}", h.at);
        }
        turn(&mut h, &Drive::default(), 480);
        assert!((h.at / 48000.0 - 3.01).abs() < 0.01, "{}", h.at / 48000.0);
    }

    #[test]
    fn the_platter_follows_the_hand_and_reverse_runs_back() {
        let mut h = tone(100.0, 10.0);
        turn(&mut h, &Drive::default(), 96000);
        turn(&mut h, &Drive { hold: Some(1.5), ..Default::default() }, 24000);
        assert!((h.at / 48000.0 - 1.5).abs() < 0.002, "{}", h.at / 48000.0);
        turn(&mut h, &Drive { reverse: true, ..Default::default() }, 24000);
        assert!((h.at / 48000.0 - 1.0).abs() < 0.02, "{}", h.at / 48000.0);
        turn(&mut h, &Drive { stop: Stop::Brake as u32, ..Default::default() }, 48000);
        assert!(h.v.abs() < 1e-6 && h.motor > 0.99);
    }

    #[test]
    fn every_effect_stays_bounded_and_does_something() {
        for kind in 0..=11 {
            let mut fx = Effect::new(48000.0);
            let (mut peak, mut change) = (0.0f32, 0.0f32);
            for i in 0..96000 {
                let x = (i as f32 * 0.03).sin() * 0.8;
                let y = fx.run(kind, 1.0, (i as f32 / 24000.0).fract(), 0.5, 48000.0, [x; 2])[0];
                assert!(y.is_finite());
                peak = peak.max(y.abs());
                change = change.max((y - x).abs());
            }
            assert!(peak < 2.0, "{kind}: {peak}");
            assert_eq!(change > 0.05, kind > 0, "{kind}: {change}");
        }
    }

    #[test]
    fn vocal_cut_removes_the_middle_and_keeps_the_sides_and_the_bass() {
        let level = |hz: f32, sides: [f32; 2], cut: f32| {
            let shared = DeckShared::new();
            shared.set(Param::Vocal, cut);
            shared.playing.store(true, Ordering::Relaxed);
            let mut strip = Strip::new(shared, 48000);
            let data: Vec<f32> = (0..96000)
                .flat_map(|i| sides.map(|s| s * (i as f32 * std::f32::consts::TAU * hz / 48000.0).sin() * 0.5))
                .collect();
            let source = SamplesBuffer::new(ChannelCount::new(2).unwrap(), SampleRate::new(48000).unwrap(), data);
            strip.stream = Some(Stream::new(source));
            (0..72000).map(|_| strip.run()[0].abs()).skip(48000).fold(0.0, f32::max)
        };
        assert!(level(1000.0, [1.0, 1.0], 0.0) > 0.45);
        assert!(level(1000.0, [1.0, 1.0], 1.0) < 0.12);
        assert!(level(1000.0, [1.0, -1.0], 1.0) > 0.45);
        assert!(level(50.0, [1.0, 1.0], 1.0) > 0.4);
    }
}
