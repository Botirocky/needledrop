use crate::deck::Reel;
use std::f32::consts::TAU;

pub const NAMES: [&str; 8] = ["Air horn", "Siren", "Laser", "Riser", "Boom", "Clap", "Snare roll", "Rewind"];
const RATE: u32 = 48000;

pub struct Noise(pub u32);

impl Noise {
    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

fn saw(phase: f32) -> f32 {
    2.0 * phase.fract() - 1.0
}

fn swell(t: f32, attack: f32, length: f32, release: f32) -> f32 {
    (t / attack).min(1.0) * ((length - t) / release).clamp(0.0, 1.0)
}

pub fn render(secs: f32, mut voice: impl FnMut(f32) -> [f32; 2]) -> Reel {
    let mut frames: Vec<[f32; 2]> = (0..(secs * RATE as f32) as usize).map(|i| voice(i as f32 / RATE as f32)).collect();
    let top = frames.iter().flatten().fold(1e-6f32, |m, s| m.max(s.abs()));
    frames.iter_mut().flatten().for_each(|s| *s *= 0.8 / top);
    Reel::synth(frames, RATE)
}

pub fn builtin(slot: usize) -> Reel {
    let step = 1.0 / RATE as f32;
    let mut noise = Noise(0x9E37_79B9);
    let (mut a, mut b) = (0.0f32, 0.0f32);
    match slot {
        0 => render(1.5, |t| {
            let bursts = [(0.0, 0.13), (0.17, 0.13), (0.34, 1.1)];
            let level: f32 = bursts.iter().map(|(s, d)| if t >= *s { swell(t - s, 0.008, *d, 0.05) } else { 0.0 }).sum();
            a += step * (1.0 - 0.04 * (-t * 18.0).exp());
            let chord: f32 = [466.2, 469.0, 554.4, 698.5, 233.1].iter().map(|f| saw(a * f)).sum();
            b += (chord - b) * 0.45;
            [(b * 0.8).tanh() * level; 2]
        }),
        1 => render(3.0, |t| {
            a += step * (900.0 + 450.0 * (TAU * 1.4 * t).sin());
            let s = ((TAU * a).sin() * 2.0).tanh() * swell(t, 0.03, 3.0, 0.3);
            [s, s]
        }),
        2 => render(0.7, |t| {
            a += step * (180.0 + 3200.0 * (-t * 7.0).exp());
            [saw(a) * swell(t, 0.002, 0.7, 0.4); 2]
        }),
        3 => render(4.0, |t| {
            let k = 0.02 + 0.5 * (t / 4.0).powi(2);
            a += (noise.next() - a) * k;
            b += step * 110.0 * 8f32.powf(t / 4.0);
            let s = (a * 1.4 + saw(b) * 0.25) * (t / 4.0).powf(1.5) * swell(t, 0.05, 4.0, 0.03);
            [s, s]
        }),
        4 => render(2.2, |t| {
            a += step * (38.0 + 95.0 * (-t * 9.0).exp());
            let s = ((TAU * a).sin() * 2.2).tanh() * (-t * 1.7).exp() + noise.next() * 0.5 * (-t * 60.0).exp();
            [s * swell(t, 0.002, 2.2, 0.3); 2]
        }),
        5 => render(0.5, |t| {
            let raw = noise.next();
            a += (raw - a) * 0.55;
            b += (a - b) * 0.10;
            let hits: f32 = [0.0, 0.011, 0.024].iter().map(|s| if t >= *s { (-(t - s) * 190.0).exp() } else { 0.0 }).sum();
            let tail = if t >= 0.024 { 0.6 * (-(t - 0.024) * 16.0).exp() } else { 0.0 };
            [(a - b) * (hits + tail) * swell(t, 0.001, 0.5, 0.1); 2]
        }),
        6 => render(2.0, |t| {
            let beat = if t < 1.0 { 0.125 } else { 0.0625 };
            let local = t % beat;
            let s = noise.next() * (-local * 32.0).exp() + (TAU * 190.0 * local).sin() * 0.7 * (-local * 40.0).exp();
            [s * (0.35 + 0.65 * t / 2.0) * swell(t, 0.001, 2.0, 0.02); 2]
        }),
        _ => render(1.3, |t| {
            let spin = (TAU * 5.5 * t).sin();
            a += step * (300.0 + 2400.0 * spin.abs() * (1.0 - t / 1.6));
            b += (noise.next() - b) * (0.08 + 0.4 * spin.abs());
            [(saw(a) * 0.45 + b * 0.8) * spin.abs() * swell(t, 0.01, 1.3, 0.35); 2]
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_built_in_sound_is_audible_and_ends_quietly() {
        for (slot, name) in NAMES.iter().enumerate() {
            let reel = builtin(slot);
            let level = |from: usize, to: usize| (from..to).map(|i| reel.sample(i as f64)[0].abs()).fold(0.0, f32::max);
            let n = reel.len();
            assert!((0.75..=0.82).contains(&level(0, n)), "{name}");
            assert!(level(n - 8, n) < 0.02, "{name} {}", level(n - 8, n));
        }
    }
}
