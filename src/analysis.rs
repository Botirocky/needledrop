use rodio::{Decoder, Source};
use std::fs::File;
use std::path::Path;

pub const COLUMNS: usize = 640;
const HOP: usize = 512;

pub struct Analysis {
    pub wave: Vec<[f32; 2]>,
    pub bpm: Option<f32>,
}

pub fn analyze(path: &Path) -> Option<Analysis> {
    let mut src = Decoder::try_from(File::open(path).ok()?).ok()?;
    let ch = src.channels().get() as usize;
    let rate = src.sample_rate().get() as f32;
    let k = 1.0 - (-std::f32::consts::TAU * 160.0 / rate).exp();
    let (mut hops, mut low) = (Vec::new(), 0.0f32);
    let mut done = false;
    while !done {
        let (mut peak, mut deep, mut energy, mut bass) = (0f32, 0f32, 0f32, 0f32);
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
            peak = peak.max(x.abs());
            deep = deep.max(low.abs());
            energy += x * x;
            bass += low * low;
        }
        hops.push([peak, deep, energy, bass]);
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
    Some(Analysis { wave, bpm: tempo(&onsets, HOP as f32 / rate) })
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
    fn silence_has_no_tempo() {
        assert!(tempo(&vec![0.0; 8000], 0.0116).is_none());
    }
}
