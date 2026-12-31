use crate::deck::Reel;
use crate::sampler::{render, Noise};
use std::f32::consts::TAU;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};

pub const ROWS: usize = 6;
pub const STEPS: usize = 16;
pub const DEGREES: usize = 20;
pub const DRUMS: [&str; ROWS] = ["Kick", "Snare", "Clap", "Closed hat", "Open hat", "Perc"];
pub const KITS: [&str; 4] = ["Club", "Deep", "Electro", "Lo-fi"];
const LEVELS: [f32; ROWS] = [0.95, 0.6, 0.55, 0.3, 0.3, 0.4];
const CLOSED: usize = 3;
const OPEN: usize = 4;

pub const PATTERNS: [(&str, [&str; ROWS]); 9] = [
    ("House", ["x...x...x...x...", "................", "....x.......x...", "x.x.x.x.x.x.x.x.", "..x...x...x...x.", "................"]),
    ("Techno", ["x...x...x...x...", "................", "....x.......x...", "xxxxxxxxxxxxxxxx", "..x...x...x...x.", "...x..x....x..x."]),
    ("Disco", ["x...x...x...x...", "....x.......x...", "................", "xx.xxx.xxx.xxx.x", "..x...x...x...x.", "................"]),
    ("Breakbeat", ["x.x.......xx....", "....x..x.x..x..x", "................", "x.x.x.x.x.x.x.x.", "................", "................"]),
    ("Hip-hop", ["x......x..x.....", "....x.......x...", "................", "x.x.x.x.x.x.x.x.", "..............x.", "................"]),
    ("Trap", ["x......x..x.....", "................", "........x.......", "x.x.x.xxx.x.xxxx", "................", "......x.......x."]),
    ("Reggaeton", ["x...x...x...x...", "...x..x....x..x.", "................", "x.x.x.x.x.x.x.x.", "................", "................"]),
    ("Drum and bass", ["x.........x.....", "....x.......x...", "................", "x.x.x.x.x.x.x.x.", "................", ".......x.x......"]),
    ("Only hats", ["................", "................", "................", "x.xxx.xxx.xxx.xx", "..x...x...x...x.", "................"]),
];

pub fn pattern(rows: &[&str; ROWS]) -> [u16; ROWS] {
    rows.map(|r| r.bytes().enumerate().fold(0, |m, (i, b)| m | (((b == b'x') as u16) << i)))
}

struct Patch {
    name: &'static str,
    attack: f32,
    decay: f32,
    sustain: f32,
    release: f32,
    ratios: [f32; 3],
    sweep: f32,
    gain: f32,
}

const PATCHES: [Patch; 6] = [
    Patch { name: "Bass", attack: 0.004, decay: 0.25, sustain: 0.6, release: 0.06, ratios: [0.5, 0.5, 0.503], sweep: 0.8, gain: 0.34 },
    Patch { name: "Pluck", attack: 0.002, decay: 0.16, sustain: 0.0, release: 0.12, ratios: [1.0, 1.004, 0.5], sweep: 0.95, gain: 0.3 },
    Patch { name: "Organ", attack: 0.006, decay: 0.2, sustain: 0.85, release: 0.05, ratios: [1.0, 2.0, 3.0], sweep: 0.0, gain: 0.2 },
    Patch { name: "Strings", attack: 0.3, decay: 0.8, sustain: 0.8, release: 0.45, ratios: [1.0, 1.006, 0.994], sweep: 0.4, gain: 0.17 },
    Patch { name: "Lead", attack: 0.008, decay: 0.3, sustain: 0.7, release: 0.1, ratios: [1.0, 1.003, 0.5], sweep: 0.5, gain: 0.22 },
    Patch { name: "Bells", attack: 0.002, decay: 0.7, sustain: 0.0, release: 0.6, ratios: [1.0, 3.5, 2.0], sweep: 0.0, gain: 0.24 },
];

pub fn sounds() -> impl Iterator<Item = &'static str> {
    PATCHES.iter().map(|p| p.name)
}

fn drum(kit: usize, row: usize) -> Reel {
    let mut noise = Noise(0x1234_5678 + (kit * ROWS + row) as u32);
    let (base, punch, boom) = [(48.0, 170.0, 7.0), (42.0, 90.0, 3.2), (52.0, 260.0, 9.0), (55.0, 110.0, 9.0)][kit];
    let (body, snap, ring) = [(190.0, 0.8, 18.0), (170.0, 0.5, 14.0), (230.0, 1.0, 22.0), (160.0, 0.7, 24.0)][kit];
    let (shut, open) = [(60.0, 9.0), (80.0, 7.0), (45.0, 11.0), (70.0, 14.0)][kit];
    let (mut a, mut b, mut old, mut held, mut count) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0u32);
    let secs = [0.8, 0.4, 0.4, 0.12, 0.5, 0.35][row] * if kit == 1 && row == 0 { 1.6 } else { 1.0 };
    let step = 1.0 / 48000.0;
    render(secs, |t| {
        let end = ((secs - t) / 0.03).min(1.0) * (t / 0.0008).min(1.0);
        let raw = noise.next();
        let s = match row {
            0 => {
                a += step * (base + punch * (-t * 38.0).exp());
                ((TAU * a).sin() * 1.6).tanh() * (-t * boom).exp() + raw * 0.25 * (-t * 300.0).exp()
            }
            1 => {
                a += step * body * (1.0 + 0.5 * (-t * 60.0).exp());
                b += (raw - b) * 0.75;
                (TAU * a).sin() * 0.7 * (-t * 26.0).exp() + b * snap * (-t * ring).exp()
            }
            2 => {
                a += (raw - a) * 0.5;
                b += (a - b) * 0.12;
                let taps: f32 = [0.0, 0.01, 0.021].iter().filter(|s| t >= **s).map(|s| (-(t - s) * 210.0).exp()).sum();
                (a - b) * (taps + if t >= 0.021 { 0.7 * (-(t - 0.021) * ring).exp() } else { 0.0 })
            }
            CLOSED | OPEN => {
                let metal: f32 = [317.0, 465.0, 542.0, 811.0, 1047.0, 1481.0].iter().map(|f| (TAU * f * 4.3 * t).sin().signum()).sum();
                let x = metal * 0.12 + raw * 0.8;
                a += (x - a) * 0.6;
                b += (x - a - b) * 0.8;
                b * (-t * if row == CLOSED { shut } else { open }).exp()
            }
            _ => match kit {
                0 => ((TAU * 1720.0 * t).sin() + (TAU * 2480.0 * t).sin() * 0.6) * (-t * 90.0).exp(),
                1 => {
                    a += step * (120.0 + 80.0 * (-t * 20.0).exp());
                    (TAU * a).sin() * (-t * 11.0).exp()
                }
                2 => ((TAU * 562.0 * t).sin().signum() + (TAU * 845.0 * t).sin().signum()) * (0.7 * (-t * 14.0).exp() + (-t * 90.0).exp()),
                _ => (raw - std::mem::replace(&mut a, raw)) * (t / 0.02).min(1.0) * (-t * 32.0).exp(),
            },
        };
        let s = if kit == 3 {
            count += 1;
            if count % 5 == 1 {
                held = (s * 24.0).round() / 24.0;
            }
            old += (held - old) * 0.45;
            old
        } else {
            s
        };
        [s * end; 2]
    })
}

fn kits() -> &'static [[Reel; ROWS]; 4] {
    static ALL: OnceLock<[[Reel; ROWS]; 4]> = OnceLock::new();
    ALL.get_or_init(|| std::array::from_fn(|kit| std::array::from_fn(|row| drum(kit, row))))
}

fn load(v: &AtomicU32) -> f32 {
    f32::from_bits(v.load(Ordering::Relaxed))
}

#[derive(Default)]
pub struct Groove {
    pub drums: AtomicBool,
    pub kit: AtomicU32,
    pub level: AtomicU32,
    pub swing: AtomicU32,
    pub steps: [AtomicU32; ROWS],
    pub hits: AtomicU32,
    pub step: AtomicU32,
    pub lead: AtomicU32,
    pub bpm: AtomicU32,
    pub beat: AtomicU32,
    pub offset: AtomicU32,
    pub sound: AtomicU32,
    pub volume: AtomicU32,
    pub tone: AtomicU32,
    pub echo: AtomicU32,
    pub arp: AtomicU32,
    pub notes: [AtomicU32; DEGREES],
    pub held: AtomicU32,
    pub lit: AtomicU32,
    pub busy: AtomicBool,
}

impl Groove {
    pub fn put(slot: &AtomicU32, value: f32) {
        slot.store(value.to_bits(), Ordering::Relaxed);
    }
}

struct Hit {
    reel: &'static Reel,
    at: f64,
    fade: f32,
    choked: bool,
}

struct Note {
    patch: usize,
    hz: f32,
    phase: [f32; 3],
    env: f32,
    gate: bool,
    rising: bool,
    age: f32,
    low: [[f32; 2]; 2],
    cut: f32,
    bend: f32,
}

fn saw(p: f32, dp: f32) -> f32 {
    let p = p.fract();
    let edge = if p < dp {
        let t = p / dp;
        t + t - t * t - 1.0
    } else if p > 1.0 - dp {
        let t = (p - 1.0) / dp;
        t * t + t + t + 1.0
    } else {
        0.0
    };
    2.0 * p - 1.0 - edge
}

impl Note {
    fn new(patch: usize, hz: f32) -> Self {
        let low = Default::default();
        Self { patch, hz, phase: [0.0; 3], env: 0.0, gate: true, rising: true, age: 0.0, low, cut: 0.1, bend: 1.0 }
    }

    fn tune(&mut self, tone: f32, rate: f32) {
        let patch = &PATCHES[self.patch];
        let open = 150.0 * 100f32.powf(tone) * (1.0 - patch.sweep + patch.sweep * self.env);
        self.cut = 1.0 - (-TAU * open.clamp(60.0, rate * 0.4) / rate).exp();
        self.bend = if self.patch == 4 { 1.0 + 0.005 * (TAU * 5.5 * self.age).sin() * (self.age * 3.0).min(1.0) } else { 1.0 };
        self.age += 64.0 / rate;
    }

    fn run(&mut self, rate: f32) -> [f32; 2] {
        let patch = &PATCHES[self.patch];
        if !self.gate {
            self.env -= self.env / (patch.release * rate);
        } else if self.rising {
            self.env += 1.0 / (patch.attack * rate);
            if self.env >= 1.0 {
                (self.env, self.rising) = (1.0, false);
            }
        } else {
            self.env += (patch.sustain - self.env) / (patch.decay * rate);
        }
        let dp = patch.ratios.map(|r| self.hz * self.bend * r / rate);
        for (p, d) in self.phase.iter_mut().zip(dp) {
            *p = (*p + d).fract();
        }
        let [p, q, r] = self.phase;
        let sine = |x: f32| (TAU * x).sin();
        let raw = match self.patch {
            0 => [saw(p, dp[0]) * 0.6 + sine(q) * 0.8 + saw(r, dp[2]) * 0.3; 2],
            1 => {
                let (a, b, sub) = (saw(p, dp[0]), saw(q, dp[1]), saw(r, dp[2]) * 0.4);
                [a + b * 0.5 + sub, a * 0.5 + b + sub]
            }
            2 => [sine(p) + sine(q) * 0.6 + sine(r) * 0.35; 2],
            3 => {
                let (a, b, c) = (saw(p, dp[0]), saw(q, dp[1]), saw(r, dp[2]));
                [a * 0.6 + b, a * 0.6 + c]
            }
            4 => {
                let pulse = saw(p, dp[0]) - saw(p + 0.35, dp[0]);
                [pulse * 0.8 + saw(q, dp[1]) * 0.4; 2]
            }
            _ => [sine(p + 0.28 * self.env * sine(q)) + sine(r) * 0.2 * self.env; 2],
        };
        std::array::from_fn(|c| {
            self.low[0][c] += (raw[c] - self.low[0][c]) * self.cut;
            self.low[1][c] += (self.low[0][c] - self.low[1][c]) * self.cut;
            self.low[1][c] * self.env * patch.gain
        })
    }
}

pub struct Band {
    groove: Arc<Groove>,
    rate: f32,
    beat: f64,
    advance: f64,
    step: i64,
    was_on: bool,
    led: bool,
    pat: [u16; ROWS],
    kit: usize,
    swing: f64,
    levels: [f32; 2],
    hits: [Option<Hit>; ROWS],
    notes: [Option<Note>; DEGREES],
    gates: u32,
    held: u32,
    arp: u32,
    turn: i64,
    last: usize,
    lit: u32,
    tail: Vec<[f32; 2]>,
    at: usize,
    quiet: usize,
    back: usize,
    wet: f32,
}

impl Band {
    pub fn new(groove: Arc<Groove>, rate: u32) -> Self {
        kits();
        Self {
            groove,
            rate: rate as f32,
            beat: 0.0,
            advance: 0.0,
            step: -1,
            was_on: false,
            led: false,
            pat: [0; ROWS],
            kit: 0,
            swing: 0.5,
            levels: [0.0; 2],
            hits: Default::default(),
            notes: Default::default(),
            gates: 0,
            held: 0,
            arp: 0,
            turn: i64::MIN,
            last: DEGREES - 1,
            lit: 0,
            tail: vec![[0.0; 2]; rate as usize * 2],
            at: 0,
            quiet: 0,
            back: 1,
            wet: 0.0,
        }
    }

    pub fn follow(&mut self, place: impl Fn(usize) -> Option<f32>) {
        let g = self.groove.clone();
        let bpm = load(&g.bpm).clamp(20.0, 400.0) as f64;
        self.advance = bpm / 60.0 / self.rate as f64;
        let beat = load(&g.beat) as f64;
        let lead = (g.lead.load(Ordering::Relaxed) as usize).checked_sub(1).filter(|_| beat > 0.0).and_then(place);
        if let Some(at) = lead {
            let miss = (at as f64 - load(&g.offset) as f64) / beat - self.beat;
            if miss.abs() > 0.1 {
                self.beat += miss;
            } else {
                let most = self.advance * 32.0;
                self.beat += (miss * 0.05).clamp(-most, most);
            }
        }
        self.led = lead.is_some();
        let on = g.drums.load(Ordering::Relaxed);
        if on && !self.was_on {
            if !self.led {
                self.beat = 0.0;
            }
            self.step = if self.led { self.place().0 } else { -1 };
        }
        self.was_on = on;
        self.pat = std::array::from_fn(|r| g.steps[r].load(Ordering::Relaxed) as u16);
        self.kit = (g.kit.load(Ordering::Relaxed) as usize).min(KITS.len() - 1);
        self.swing = 0.5 + load(&g.swing).clamp(0.0, 1.0) as f64 / 6.0;
        let hits = g.hits.swap(0, Ordering::Relaxed);
        (0..ROWS).filter(|r| hits & (1 << r) != 0).for_each(|r| self.hit(r));

        self.held = g.held.load(Ordering::Relaxed);
        self.arp = g.arp.load(Ordering::Relaxed);
        self.wet = load(&g.echo).clamp(0.0, 1.0) * 0.7;
        self.back = ((45.0 / bpm * self.rate as f64) as usize).clamp(1, self.tail.len() - 1);
        let tone = load(&g.tone).clamp(0.0, 1.0);
        for slot in &mut self.notes {
            if let Some(n) = slot {
                if !n.gate && n.env < 0.0004 {
                    *slot = None;
                } else {
                    n.tune(tone, self.rate);
                }
            }
        }
        g.lit.store(self.lit, Ordering::Relaxed);
        g.step.store(if on { self.step.rem_euclid(STEPS as i64) as u32 } else { u32::MAX }, Ordering::Relaxed);
        g.busy.store(self.sounding() || self.hits.iter().any(|h| h.is_some()), Ordering::Relaxed);
    }

    fn sounding(&self) -> bool {
        self.quiet > 0 || self.notes.iter().any(|n| n.is_some())
    }

    fn hit(&mut self, row: usize) {
        if row == CLOSED
            && let Some(open) = &mut self.hits[OPEN]
        {
            open.choked = true;
        }
        self.hits[row] = Some(Hit { reel: &kits()[self.kit][row], at: 0.0, fade: 1.0, choked: false });
    }

    fn place(&self) -> (i64, f64) {
        let pair = (self.beat * 2.0).floor();
        let p = self.beat * 2.0 - pair;
        let (late, start, len) = if p < self.swing { (0, 0.0, self.swing) } else { (1, self.swing, 1.0 - self.swing) };
        (pair as i64 * 2 + late, (p - start) / len)
    }

    fn play_gates(&mut self) {
        let gates = if self.arp == 0 || self.held == 0 {
            self.turn = i64::MIN;
            self.last = DEGREES - 1;
            self.held
        } else {
            let turns = self.beat * if self.arp == 1 { 2.0 } else { 4.0 };
            let (turn, part) = (turns.floor(), turns.fract());
            if turn as i64 != self.turn && (part < 0.3 || self.held & (1 << self.last) == 0) {
                self.last = (1..=DEGREES).map(|i| (self.last + i) % DEGREES).find(|i| self.held & (1 << i) != 0).unwrap_or(0);
                self.gates &= !(1 << self.last);
                self.turn = turn as i64;
            }
            if part < 0.6 && self.turn == turn as i64 { 1 << self.last } else { 0 }
        };
        if gates == self.gates {
            return;
        }
        for i in 0..DEGREES {
            let bit = 1 << i;
            if gates & bit != 0 && self.gates & bit == 0 {
                let patch = (self.groove.sound.load(Ordering::Relaxed) as usize).min(PATCHES.len() - 1);
                let hz = load(&self.groove.notes[i]);
                match &mut self.notes[i] {
                    Some(n) if n.patch == patch => (n.hz, n.gate, n.rising, n.age) = (hz, true, true, 0.0),
                    slot => *slot = Some(Note::new(patch, hz)),
                }
            } else if gates & bit == 0
                && let Some(n) = &mut self.notes[i]
            {
                n.gate = false;
            }
        }
        self.gates = gates;
        self.lit = gates;
    }

    pub fn run(&mut self) -> [f32; 2] {
        self.beat += self.advance;
        if self.was_on {
            let (step, part) = self.place();
            if step != self.step {
                self.step = step;
                if part < 0.3 {
                    let bit = 1 << step.rem_euclid(STEPS as i64);
                    let pat = self.pat;
                    (0..ROWS).filter(|r| pat[*r] & bit != 0).for_each(|r| self.hit(r));
                }
            }
        }
        self.play_gates();
        let goals = [load(&self.groove.level), load(&self.groove.volume)];
        for (level, goal) in self.levels.iter_mut().zip(goals) {
            *level += (goal * goal - *level) * 0.002;
        }
        let mut out = [0.0; 2];
        for (row, slot) in self.hits.iter_mut().enumerate() {
            let Some(hit) = slot else { continue };
            let s = hit.reel.sample(hit.at);
            out = std::array::from_fn(|c| out[c] + s[c] * LEVELS[row] * hit.fade * self.levels[0]);
            hit.at += hit.reel.step(self.rate as f64);
            if hit.choked {
                hit.fade -= 200.0 / self.rate;
            }
            if hit.fade <= 0.0 || hit.at >= hit.reel.len() as f64 {
                *slot = None;
            }
        }
        if self.sounding() {
            let mut dry = [0.0; 2];
            for n in self.notes.iter_mut().flatten() {
                let s = n.run(self.rate);
                dry = std::array::from_fn(|c| dry[c] + s[c]);
            }
            let len = self.tail.len();
            let echo = self.tail[(self.at + len - self.back) % len];
            self.tail[self.at] = std::array::from_fn(|c| dry[c] * 0.8 + echo[1 - c] * 0.55);
            let loud = self.tail[self.at].iter().any(|s| s.abs() > 1e-4);
            self.at = (self.at + 1) % len;
            self.quiet = if loud { len } else { self.quiet.saturating_sub(1) };
            out = std::array::from_fn(|c| out[c] + (dry[c] + echo[c] * self.wet) * self.levels[1]);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: usize = 48000;

    fn band() -> (Arc<Groove>, Band) {
        let g = Arc::new(Groove::default());
        for slot in [&g.level, &g.volume, &g.tone] {
            Groove::put(slot, 1.0);
        }
        Groove::put(&g.bpm, 120.0);
        (g.clone(), Band::new(g, RATE as u32))
    }

    fn play(band: &mut Band, frames: usize, place: impl Fn(usize) -> Option<f32>) -> Vec<f32> {
        (0..frames)
            .map(|i| {
                if i % 64 == 0 {
                    band.follow(|_| place(i));
                }
                band.run()[0]
            })
            .collect()
    }

    fn strikes(sound: &[f32]) -> Vec<usize> {
        let mut out: Vec<usize> = Vec::new();
        for (i, s) in sound.iter().enumerate() {
            if s.abs() > 0.02 && out.last().is_none_or(|l| i > l + 5500) {
                out.push(i);
            }
        }
        out
    }

    fn strength(sound: &[f32], hz: f32) -> f32 {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, s) in sound.iter().enumerate() {
            let a = TAU * hz * i as f32 / RATE as f32;
            (re, im) = (re + s * a.cos(), im + s * a.sin());
        }
        re.hypot(im) * 2.0 / sound.len() as f32
    }

    #[test]
    fn every_drum_is_audible_and_ends_quietly() {
        for (kit, name) in kits().iter().zip(KITS) {
            for (reel, drum) in kit.iter().zip(DRUMS) {
                let level = |from: usize, to: usize| (from..to).map(|i| reel.sample(i as f64)[0].abs()).fold(0.0, f32::max);
                let n = reel.len();
                assert!((0.75..=0.82).contains(&level(0, n)), "{name} {drum}");
                assert!(level(n - 8, n) < 0.02, "{name} {drum}");
            }
        }
        assert!(PATTERNS.iter().all(|(_, rows)| rows.iter().all(|r| r.len() == STEPS)));
        assert_eq!(pattern(&PATTERNS[0].1)[0], 0b0001_0001_0001_0001);
    }

    #[test]
    fn drums_keep_their_own_time_when_no_deck_plays() {
        let (g, mut band) = band();
        g.steps[3].store(0x1111, Ordering::Relaxed);
        play(&mut band, 10_000, |_| None);
        g.drums.store(true, Ordering::Relaxed);
        let hits = strikes(&play(&mut band, 96_000, |_| None));
        assert_eq!(hits.len(), 4, "{hits:?}");
        assert!(hits.windows(2).all(|w| (w[1] - w[0]).abs_diff(24_000) < 40), "{hits:?}");
        assert!(hits[0] < 200, "{hits:?}");
    }

    #[test]
    fn drums_lock_to_the_beat_grid_of_the_deck() {
        let (g, mut band) = band();
        g.steps[3].store(0x1111, Ordering::Relaxed);
        g.lead.store(1, Ordering::Relaxed);
        Groove::put(&g.bpm, 125.0);
        Groove::put(&g.beat, 0.48);
        Groove::put(&g.offset, 0.1);
        g.drums.store(true, Ordering::Relaxed);
        let place = |i: usize| Some(3.0 + i as f32 / RATE as f32);
        let hits = strikes(&play(&mut band, 144_000, place));
        assert!(hits.len() >= 6, "{hits:?}");
        for h in hits {
            let beats = (3.0 + h as f64 / RATE as f64 - 0.1) / 0.48;
            assert!((beats - beats.round()).abs() < 0.01, "{beats}");
        }
        play(&mut band, 20_000, |i| Some(10.1 + i as f32 / RATE as f32));
        assert!((band.beat - (10.0 + 20_000.0 / RATE as f64) / 0.48).abs() < 0.02);
    }

    #[test]
    fn swing_delays_every_second_step() {
        let (g, mut band) = band();
        g.steps[3].store(0b11, Ordering::Relaxed);
        Groove::put(&g.swing, 1.0);
        g.drums.store(true, Ordering::Relaxed);
        let hits = strikes(&play(&mut band, 20_000, |_| None));
        assert_eq!(hits.len(), 2, "{hits:?}");
        assert!((hits[1] - hits[0]).abs_diff(8_000) < 60, "{hits:?}");
    }

    #[test]
    fn every_synth_sound_plays_the_right_note_and_stops() {
        for (i, name) in sounds().enumerate() {
            let (g, mut band) = band();
            g.sound.store(i as u32, Ordering::Relaxed);
            Groove::put(&g.notes[2], 440.0);
            g.held.store(1 << 2, Ordering::Relaxed);
            let on = play(&mut band, 24_000, |_| None);
            let hz = 440.0 * PATCHES[i].ratios[0];
            let (right, wrong) = (strength(&on, hz), strength(&on, hz * 1.12));
            assert!(right > 0.02 && right > wrong * 5.0, "{name}: {right} {wrong}");
            assert!(on.iter().all(|s| s.abs() < 1.0), "{name}");
            g.held.store(0, Ordering::Relaxed);
            play(&mut band, RATE * 10, |_| None);
            assert!(play(&mut band, 4_800, |_| None).iter().all(|s| *s == 0.0), "{name}");
            assert!(!g.busy.load(Ordering::Relaxed), "{name}");
        }
    }

    #[test]
    fn the_arpeggio_walks_through_the_held_notes_in_time() {
        let (g, mut band) = band();
        g.held.store(0b1000_0101, Ordering::Relaxed);
        g.arp.store(2, Ordering::Relaxed);
        for n in &g.notes {
            Groove::put(n, 440.0);
        }
        let mut seen: Vec<(usize, u32)> = Vec::new();
        for i in 0..47_000 {
            if i % 64 == 0 {
                band.follow(|_| None);
            }
            let before = band.gates;
            band.run();
            if band.gates != before && band.gates != 0 {
                seen.push((i, band.gates.trailing_zeros()));
            }
        }
        assert_eq!(seen.iter().map(|s| s.1).collect::<Vec<_>>(), [0, 2, 7, 0, 2, 7, 0, 2]);
        assert!(seen.windows(2).all(|w| (w[1].0 - w[0].0).abs_diff(6_000) < 4), "{seen:?}");
    }
}
