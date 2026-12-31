use std::f32::consts::{FRAC_PI_4, TAU};

pub const MOODS: usize = 5;
pub const CROSSFEED: usize = 0;
pub const ORBIT: usize = 1;
pub const WARMTH: usize = 2;
pub const CRACKLE: usize = 3;
pub const RAIN: usize = 4;

const LAP: f32 = 10.0;

pub struct Room {
    rate: f32,
    past: Vec<[f32; 2]>,
    at: usize,
    far: [f32; 2],
    shade: [f32; 2],
    dull: [f32; 2],
    turn: f32,
    seed: u32,
    here: f32,
    pops: [(f32, f32); 2],
    drops: [(f32, f32, f32); 6],
    mist: [[f32; 2]; 2],
}

impl Room {
    pub fn new(rate: f32) -> Self {
        Self {
            rate,
            past: vec![[0.0; 2]; ((rate * 0.0003) as usize).max(1)],
            at: 0,
            far: [0.0; 2],
            shade: [0.0; 2],
            dull: [0.0; 2],
            turn: 0.0,
            seed: 0x9E37_79B9,
            here: 0.0,
            pops: [(0.0, 0.0); 2],
            drops: [(0.0, 0.0, 0.0); 6],
            mist: [[0.0; 2]; 2],
        }
    }

    fn chance(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.seed as f32 / u32::MAX as f32
    }

    fn slope(&self, hz: f32) -> f32 {
        1.0 - (-TAU * hz / self.rate).exp()
    }

    pub fn run(&mut self, mut f: [f32; 2], mood: &[f32; MOODS]) -> [f32; 2] {
        let loud = f[0].abs().max(f[1].abs()) > 1e-4;
        let goal = if loud { 1.0 } else { 0.0 };
        self.here += (goal - self.here) * if loud { 8.0 } else { 0.7 } / self.rate;
        if mood[WARMTH] > 0.0 {
            let (drive, k) = (1.0 + mood[WARMTH] * 2.0, self.slope(16000.0 - 9000.0 * mood[WARMTH]));
            for (s, dull) in f.iter_mut().zip(&mut self.dull) {
                let bias = 0.08 * mood[WARMTH];
                let bent = ((*s * drive + bias).tanh() - bias.tanh()) / drive.sqrt();
                *dull += (bent - *dull) * k;
                *s = *dull;
            }
        }
        if mood[ORBIT] > 0.0 {
            self.turn = (self.turn + 1.0 / (LAP * self.rate)).fract();
            let (sin, cos) = (self.turn * TAU).sin_cos();
            let angle = FRAC_PI_4 * (1.0 + sin * 0.92);
            let mid = (f[0] + f[1]) * 0.5;
            let k = self.slope(1800.0);
            let gains = [angle.cos(), angle.sin()].map(|g| g * 1.414);
            for c in 0..2 {
                let near = mid * gains[c] + (f[c] - mid) * 0.35;
                self.shade[c] += (near - self.shade[c]) * k;
                let hidden = (1.0 - gains[c]).max(0.0).max(-cos * 0.35);
                let there = near + (self.shade[c] - near) * hidden;
                f[c] += (there - f[c]) * mood[ORBIT];
            }
        }
        if mood[CROSSFEED] > 0.0 {
            let old = std::mem::replace(&mut self.past[self.at], f);
            self.at = (self.at + 1) % self.past.len();
            let (k, amount) = (self.slope(700.0), mood[CROSSFEED] * 0.6);
            for c in 0..2 {
                self.far[c] += (old[1 - c] - self.far[c]) * k;
            }
            f = std::array::from_fn(|c| (f[c] + self.far[c] * amount) / (1.0 + amount * 0.5));
        }
        if self.here > 0.001 && mood[CRACKLE] > 0.0 {
            for c in 0..2 {
                if self.chance() < 9.0 * mood[CRACKLE] / self.rate {
                    let size = self.chance();
                    self.pops[c] = (0.02 + 0.22 * size * size * size, if self.chance() < 0.5 { -1.0 } else { 1.0 });
                }
                let hiss = (self.chance() - 0.5) * 0.004;
                let (level, sign) = self.pops[c];
                f[c] += (level * sign + hiss) * mood[CRACKLE] * self.here;
                self.pops[c] = (level * (1.0 - 2600.0 / self.rate), if self.chance() < 0.3 { -sign } else { sign });
            }
        }
        if self.here > 0.001 && mood[RAIN] > 0.0 {
            let (soft, deep) = (self.slope(2600.0), self.slope(500.0));
            let mut wet = [0.0; 2];
            for (c, out) in wet.iter_mut().enumerate() {
                let noise = self.chance() * 2.0 - 1.0;
                let mist = &mut self.mist[c];
                mist[0] += (noise - mist[0]) * soft;
                mist[1] += (mist[0] - mist[1]) * deep;
                *out = (mist[0] - mist[1]) * 0.16 + mist[1] * 0.12;
            }
            for i in 0..self.drops.len() {
                if self.drops[i].0 < 0.0005 && self.chance() < 5.0 / self.rate {
                    self.drops[i] = (0.01 + 0.05 * self.chance(), 0.0, 900.0 + 2600.0 * self.chance());
                }
                let (level, phase, hz) = self.drops[i];
                let side = i as f32 / (self.drops.len() - 1) as f32;
                let s = (phase * TAU).sin() * level;
                wet[0] += s * (1.0 - side);
                wet[1] += s * side;
                self.drops[i] = (level * (1.0 - 110.0 / self.rate), (phase + hz / self.rate).fract(), hz);
            }
            f = std::array::from_fn(|c| f[c] + wet[c] * mood[RAIN] * 1.6 * self.here);
        }
        f
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(mood: [f32; MOODS], secs: f32, input: impl Fn(f32) -> [f32; 2]) -> Vec<[f32; 2]> {
        let mut room = Room::new(48000.0);
        (0..(48000.0 * secs) as usize).map(|i| room.run(input(i as f32 / 48000.0), &mood)).collect()
    }

    fn power(out: &[[f32; 2]], c: usize) -> f32 {
        (out.iter().map(|f| f[c] * f[c]).sum::<f32>() / out.len() as f32).sqrt()
    }

    fn only(which: usize) -> [f32; MOODS] {
        std::array::from_fn(|i| if i == which { 1.0 } else { 0.0 })
    }

    #[test]
    fn everything_off_changes_nothing() {
        assert!(play([0.0; MOODS], 0.1, |t| [t, -t]).iter().enumerate().all(|(i, f)| *f == [i as f32 / 48000.0, -(i as f32) / 48000.0]));
    }

    #[test]
    fn crossfeed_brings_bass_to_the_other_ear_but_not_treble() {
        let leak = |hz: f32| {
            let out = play(only(CROSSFEED), 0.5, |t| [(t * hz * TAU).sin() * 0.5, 0.0]);
            power(&out, 1) / power(&out, 0)
        };
        assert!(leak(150.0) > 0.4 && leak(8000.0) < 0.1, "{} {}", leak(150.0), leak(8000.0));
    }

    #[test]
    fn orbit_moves_from_one_side_to_the_other() {
        let out = play(only(ORBIT), LAP, |t| [(t * 440.0 * TAU).sin() * 0.5; 2]);
        let at = |lap: f32| {
            let from = (LAP * lap * 48000.0) as usize;
            power(&out[from..from + 4800], 0) / power(&out[from..from + 4800], 1)
        };
        assert!(at(0.24) < 0.3 && at(0.74) > 3.0, "{} {}", at(0.24), at(0.74));
        assert!(out.iter().flatten().all(|s| s.abs() < 1.0));
    }

    #[test]
    fn crackle_and_rain_only_sound_with_music() {
        for which in [CRACKLE, RAIN] {
            let quiet = play(only(which), 2.0, |_| [0.0; 2]);
            assert!(quiet.iter().flatten().all(|s| *s == 0.0));
            let out = play(only(which), 14.0, |t| if t < 2.0 { [0.0002; 2] } else { [0.0; 2] });
            assert!(power(&out[48000..96000], 0) > 0.0008, "{which}");
            assert!(power(&out[13 * 48000..], 0) < 0.0002, "{which}");
            assert!(out.iter().flatten().all(|s| s.abs() < 0.6));
        }
    }

    #[test]
    fn warmth_stays_in_bounds_and_keeps_the_level() {
        let out = play(only(WARMTH), 0.5, |t| [(t * 300.0 * TAU).sin() * 0.5; 2]);
        let level = power(&out, 0) / (0.5 / 2f32.sqrt());
        assert!((0.7..1.5).contains(&level), "{level}");
    }
}
