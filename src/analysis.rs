use rodio::{Decoder, Source};
use std::fs::File;
use std::path::Path;

pub const COLUMNS: usize = 640;
const HOP: usize = 512;

pub struct Analysis {
    pub wave: Vec<[f32; 2]>,
    pub grid: Option<Grid>,
    pub key: Option<Tone>,
    pub detail: Vec<[u8; 3]>,
    pub hop: f32,
    pub loud: f32,
    pub sound: [f32; 2],
}

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Grid {
    pub bpm: f32,
    pub offset: f32,
}

impl Grid {
    pub fn beat(&self) -> f32 {
        60.0 / self.bpm
    }

    pub fn snap(&self, at: f32, unit: f32) -> f32 {
        let step = self.beat() * unit;
        (((at - self.offset) / step).round() * step + self.offset).max(0.0)
    }

    pub fn floor(&self, at: f32, unit: f32) -> f32 {
        let step = self.beat() * unit;
        (((at - self.offset) / step + 0.02).floor() * step + self.offset).max(0.0)
    }
}

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Tone {
    pub root: u8,
    pub minor: bool,
}

pub const NOTES: [&str; 12] = ["C", "D♭", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B"];

impl Tone {
    pub fn shifted(self, by: i32) -> Self {
        Self { root: (self.root as i32 + by).rem_euclid(12) as u8, ..self }
    }

    pub fn number(self) -> u8 {
        let major = if self.minor { self.root + 3 } else { self.root } % 12;
        (major * 7 + 7) % 12 + 1
    }

    pub fn code(self) -> String {
        format!("{}{}", self.number(), if self.minor { "A" } else { "B" })
    }

    pub fn name(self) -> String {
        format!("{}{}", NOTES[self.root as usize], if self.minor { " minor" } else { " major" })
    }

    pub fn fits(self, other: Self) -> bool {
        let gap = (self.number() as i32 - other.number() as i32).rem_euclid(12);
        gap == 0 || (self.minor == other.minor && (gap == 1 || gap == 11))
    }
}

pub fn analyze(path: &Path) -> Option<Analysis> {
    let mut src = Decoder::try_from(File::open(path).ok()?).ok()?;
    let ch = src.channels().get() as usize;
    let rate = src.sample_rate().get() as f32;
    let k = 1.0 - (-std::f32::consts::TAU * 160.0 / rate).exp();
    let brisk = 1.0 - (-std::f32::consts::TAU * 2500.0 / rate).exp();
    let (mut hops, mut low, mut soft) = (Vec::new(), 0.0f32, 0.0f32);
    let (mut thin, mut sum4, mut count4) = (Vec::new(), 0.0f32, 0);
    let mut done = false;
    while !done {
        let (mut peak, mut deep, mut energy, mut bass, mut sharp) = (0f32, 0f32, 0f32, 0f32, 0f32);
        for _ in 0..HOP {
            let mut sum = 0.0;
            for c in 0..ch {
                match src.next() {
                    Some(s) => sum += s,
                    None => {
                        done = c == 0 || done;
                        break;
                    }
                }
            }
            if done {
                break;
            }
            let x = sum / ch as f32;
            low += (x - low) * k;
            soft += (x - soft) * brisk;
            sharp = sharp.max((x - soft).abs());
            sum4 += x;
            count4 += 1;
            if count4 == 4 {
                thin.push(sum4 / 4.0);
                (sum4, count4) = (0.0, 0);
            }
            peak = peak.max(x.abs());
            deep = deep.max(low.abs());
            energy += x * x;
            bass += low * low;
        }
        hops.push([peak, deep, energy, bass, sharp]);
    }
    let columns = COLUMNS.min(hops.len());
    let mut wave: Vec<[f32; 2]> = (0..columns)
        .map(|i| {
            let part = &hops[i * hops.len() / columns..((i + 1) * hops.len() / columns).max(i * hops.len() / columns + 1)];
            part.iter().fold([0f32; 2], |m, h| [m[0].max(h[0]), m[1].max(h[1])])
        })
        .collect();
    let top = wave.iter().map(|w| w[0]).fold(1e-6, f32::max);
    wave.iter_mut().for_each(|w| *w = [w[0] / top, w[1] / top]);
    let onsets: Vec<f32> = hops
        .windows(2)
        .map(|w| {
            let rise = |i: usize| ((w[1][i] + 1e-3).ln() - (w[0][i] + 1e-3).ln()).max(0.0);
            rise(2) + rise(3)
        })
        .collect();
    let hop = HOP as f32 / rate;
    let detail = hops.iter().map(|h| [h[0], h[1], h[4]].map(|v| (v / top * 255.0).min(255.0) as u8)).collect();
    let grid = tempo(&onsets, hop).map(|bpm| align(&onsets, hop, bpm));
    let mut power: Vec<f32> = hops.iter().map(|h| h[2] / HOP as f32).collect();
    power.sort_by(f32::total_cmp);
    let upper = &power[power.len() / 2..];
    let loud = 10.0 * (upper.iter().sum::<f32>() / upper.len().max(1) as f32).max(1e-9).log10();
    let first = hops.iter().position(|h| h[0] > 0.003).unwrap_or(0);
    let last = hops.iter().rposition(|h| h[0] > 0.003).map_or(hops.len(), |i| i + 1);
    let sound = [first as f32 * hop, last as f32 * hop];
    Some(Analysis { sound, wave, grid, key: tone(&thin, rate / 4.0), detail, hop, loud })
}

pub fn landmarks(a: &Analysis, grid: Grid) -> Vec<f32> {
    let bar = grid.beat() * 4.0;
    let end = a.detail.len() as f32 * a.hop;
    let pick = |phase: usize| -> (f32, Vec<f32>) {
        let first = grid.offset + phase as f32 * grid.beat();
        let bars: Vec<[f32; 3]> = (0..((end - first) / bar).max(0.0) as usize)
            .map(|b| {
                let at = |t: f32| ((t / a.hop) as usize).min(a.detail.len());
                let part = &a.detail[at(first + b as f32 * bar)..at(first + (b + 1) as f32 * bar)];
                std::array::from_fn(|c| part.iter().map(|d| d[c] as f32).sum::<f32>() / part.len().max(1) as f32)
            })
            .collect();
        let mean = |part: &[[f32; 3]], c: usize| part.iter().map(|b| b[c]).sum::<f32>() / part.len().max(1) as f32;
        let mut steps: Vec<(f32, usize)> = (4..bars.len().saturating_sub(3))
            .map(|b| {
                let (before, after) = (&bars[b.saturating_sub(8)..b], &bars[b..(b + 8).min(bars.len())]);
                let sharp = (0..3).map(|c| (bars[b][c] - bars[b - 1][c]).abs()).sum::<f32>();
                ((0..3).map(|c| (mean(after, c) - mean(before, c)).abs()).sum::<f32>() + sharp * 0.3, b)
            })
            .filter(|s| s.0 > 18.0)
            .collect();
        steps.sort_by(|x, y| y.0.total_cmp(&x.0));
        let start = bars.iter().position(|b| b[0] > 20.0).unwrap_or(0);
        let (mut chosen, mut total) = (vec![start], 0.0);
        for (score, b) in steps {
            if chosen.len() < 8 && chosen.iter().all(|c| c.abs_diff(b) >= 8) {
                chosen.push(b);
                total += score;
            }
        }
        chosen.sort();
        (total, chosen.into_iter().map(|b| first + b as f32 * bar).collect())
    };
    (0..4).map(pick).max_by(|x, y| x.0.total_cmp(&y.0)).map(|p| p.1).unwrap_or_default()
}

fn align(onsets: &[f32], hop: f32, bpm: f32) -> Grid {
    let rough = |beat: f32, bins: usize| {
        let mut sums = vec![0.0f32; bins];
        for (i, v) in onsets.iter().enumerate() {
            let at = (i as f32 / beat).fract() * bins as f32;
            let k = at as usize % bins;
            sums[k] += v * (1.0 - at.fract());
            sums[(k + 1) % bins] += v * at.fract();
        }
        let smooth = |i: usize| sums[i] + 0.5 * (sums[(i + 1) % bins] + sums[(i + bins - 1) % bins]);
        (0..bins).map(|i| (smooth(i), i)).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap()
    };
    let bins = 48;
    let (_, best, slot) = (-60..=60i32)
        .map(|i| {
            let bpm = bpm * (1.0 + i as f32 * 0.00002);
            let (score, slot) = rough(60.0 / bpm / hop, bins);
            (score - i.abs() as f32 * score * 1e-5, bpm, slot)
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .unwrap();
    let nearest = (best * 2.0).round() / 2.0;
    let whole = rough(60.0 / nearest / hop, bins);
    let (bpm, slot) = if (nearest - best).abs() < 0.12 && whole.0 > rough(60.0 / best / hop, bins).0 * 0.97 {
        (nearest, whole.1)
    } else {
        (best, slot)
    };
    let beat = 60.0 / bpm;
    Grid { bpm, offset: (slot as f32 / bins as f32 * beat + hop).rem_euclid(beat) }
}

fn tone(mono: &[f32], rate: f32) -> Option<Tone> {
    const SIZE: usize = 8192;
    let fft = rustfft::FftPlanner::<f32>::new().plan_fft_forward(SIZE);
    let mut chroma = [0.0f32; 12];
    let mut buf = vec![rustfft::num_complex::Complex::default(); SIZE];
    for block in mono.chunks_exact(SIZE) {
        for (i, (b, x)) in buf.iter_mut().zip(block).enumerate() {
            let w = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / SIZE as f32).cos();
            *b = rustfft::num_complex::Complex::new(x * w, 0.0);
        }
        fft.process(&mut buf);
        let size: Vec<f32> = buf[..SIZE / 2].iter().map(|c| c.norm()).collect();
        let mut part = [0.0f32; 12];
        for i in 2..size.len() - 1 {
            let hz = i as f32 * rate / SIZE as f32;
            if !(80.0..2000.0).contains(&hz) || size[i] < size[i - 1] || size[i] < size[i + 1] {
                continue;
            }
            let note = 12.0 * (hz / 440.0).log2() + 9.0;
            if (note - note.round()).abs() < 0.35 {
                part[note.round().rem_euclid(12.0) as usize % 12] += size[i].sqrt();
            }
        }
        let total: f32 = part.iter().sum();
        if total > 0.5 {
            chroma.iter_mut().zip(part).for_each(|(c, p)| *c += p / total);
        }
    }
    const MAJOR: [f32; 12] = [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88];
    const MINOR: [f32; 12] = [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17];
    let mean = chroma.iter().sum::<f32>() / 12.0;
    let spread = chroma.iter().map(|c| (c - mean).powi(2)).sum::<f32>().sqrt();
    if spread < 1e-6 {
        return None;
    }
    let score = |t: Tone| {
        let shape = if t.minor { &MINOR } else { &MAJOR };
        let middle = shape.iter().sum::<f32>() / 12.0;
        let norm = shape.iter().map(|v| (v - middle).powi(2)).sum::<f32>().sqrt();
        let dot: f32 = (0..12).map(|i| (chroma[(i + t.root as usize) % 12] - mean) * (shape[i] - middle)).sum();
        dot / norm / spread
    };
    let all = (0..24).map(|i| Tone { root: i % 12, minor: i >= 12 });
    all.map(|t| (score(t), t)).max_by(|a, b| a.0.total_cmp(&b.0)).filter(|b| b.0 > 0.45).map(|b| b.1)
}

fn tempo(onsets: &[f32], hop: f32) -> Option<f32> {
    let keep = onsets.len().min((150.0 / hop) as usize);
    let start = (onsets.len() - keep) / 2;
    let part = &onsets[start..start + keep];
    let mean = part.iter().sum::<f32>() / keep.max(1) as f32;
    let x: Vec<f32> = part.iter().map(|v| v - mean).collect();
    let longest = (60.0 / 70.0 * 8.0 / hop) as usize + 2;
    if x.len() < longest * 2 {
        return None;
    }
    let auto: Vec<f32> =
        (0..longest).map(|lag| x.iter().zip(&x[lag..]).map(|(a, b)| a * b).sum::<f32>() / (x.len() - lag) as f32).collect();
    if auto[0] < 1e-6 {
        return None;
    }
    let score = |bpm: f32| {
        let beat = 60.0 / bpm / hop;
        let sum: f32 = (1..=8)
            .map(|k| {
                let at = beat * k as f32;
                let i = at as usize;
                auto[i] + (auto[i + 1] - auto[i]) * at.fract()
            })
            .sum();
        sum / 8.0 / auto[0] * (-0.5 * ((bpm / 122.0).log2() / 0.9).powi(2)).exp()
    };
    let best = (0..=2200).map(|i| 70.0 + i as f32 * 0.05).max_by(|a, b| score(*a).total_cmp(&score(*b)))?;
    (score(best) > 0.06).then_some(best)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_tempo_of_a_steady_beat() {
        let hop = 512.0 / 44100.0;
        for bpm in [84.0f32, 100.0, 128.0, 140.0] {
            let mut onsets = vec![0.05; 8000];
            let mut t = 0.3;
            while ((t / hop) as usize) < onsets.len() {
                onsets[(t / hop) as usize] = 4.0;
                t += 60.0 / bpm;
            }
            let found = tempo(&onsets, hop).unwrap();
            assert!((found - bpm).abs() < 0.5, "{bpm} -> {found}");
        }
    }

    #[test]
    fn landmarks_sit_where_the_music_changes() {
        let grid = Grid { bpm: 120.0, offset: 0.5 };
        let loud = |t: f32| if (32.5..64.5).contains(&t) || t > 96.5 { [220, 200, 120] } else { [90, 20, 60] };
        let detail = (0..12800).map(|i| loud(i as f32 * 0.01)).collect();
        let a = Analysis { wave: vec![], grid: Some(grid), key: None, detail, hop: 0.01, loud: 0.0, sound: [0.0; 2] };
        let found = landmarks(&a, grid);
        assert_eq!(found.len(), 4, "{found:?}");
        assert!(found.iter().zip([0.5, 32.5, 64.5, 96.5]).all(|(a, b)| (a - b).abs() < 0.1), "{found:?}");
    }

    #[test]
    fn silence_has_no_tempo() {
        assert!(tempo(&vec![0.0; 8000], 0.0116).is_none());
    }

    #[test]
    fn the_grid_lands_on_the_beats_for_the_whole_track() {
        let hop = 512.0 / 44100.0;
        for (bpm, first) in [(128.0f32, 0.31f32), (97.3, 0.12), (174.0, 0.2)] {
            let mut onsets = vec![0.05; 26000];
            let mut n = 0;
            loop {
                let at = (first + n as f32 * 60.0 / bpm) / hop - 1.0;
                if at as usize + 1 >= onsets.len() {
                    break;
                }
                onsets[at as usize] += 4.0 * (1.0 - at.fract());
                onsets[at as usize + 1] += 4.0 * at.fract();
                n += 1;
            }
            let grid = align(&onsets, hop, bpm + 0.03);
            for k in [0, n / 2, n - 1] {
                let at = first + k as f32 * 60.0 / bpm;
                assert!((grid.snap(at, 1.0) - at).abs() < 0.025, "{bpm} beat {k}: {grid:?}");
            }
        }
    }

    #[test]
    fn keys_are_recognized_and_named_on_the_wheel() {
        let rate = 11025.0;
        let play = |notes: &[f32]| -> Vec<f32> {
            (0..rate as usize * 12)
                .map(|i| {
                    let t = i as f32 / rate;
                    notes.iter().map(|n| (t * 440.0 * 2f32.powf((n - 9.0) / 12.0) * std::f32::consts::TAU).sin()).sum::<f32>() * 0.2
                })
                .collect()
        };
        let a_minor = tone(&play(&[-3.0, 0.0, 4.0, 9.0]), rate).unwrap();
        assert_eq!((a_minor.code().as_str(), a_minor.name().as_str()), ("8A", "A minor"));
        let g_major = tone(&play(&[-5.0, -1.0, 2.0, 7.0]), rate).unwrap();
        assert_eq!(g_major.code(), "9B");
        assert_eq!(Tone { root: 0, minor: false }.code(), "8B");
        assert!(a_minor.fits(Tone { root: 0, minor: false }) && !a_minor.fits(g_major));
        assert!(tone(&vec![0.0; 40000], rate).is_none());
    }
}
