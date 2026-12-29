use eframe::egui::{Color32, ColorImage};
use lofty::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

const EXTENSIONS: [&str; 9] = ["mp3", "flac", "ogg", "oga", "wav", "m4a", "aac", "aif", "aiff"];
const COVER_NAMES: [&str; 5] = ["cover", "folder", "front", "album", "albumart"];

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Track {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub genre: String,
    pub year: Option<u16>,
    pub disc: u32,
    pub number: u32,
    pub seconds: Option<f32>,
    pub bitrate: u32,
    pub rate: u32,
    pub channels: u8,
    pub gain: Option<f32>,
    pub modified: u64,
}

fn modified(path: &Path) -> u64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs())
}

fn clean(text: Option<std::borrow::Cow<str>>) -> String {
    text.map(|t| t.trim_matches(|c: char| c.is_whitespace() || c == '\0').to_string()).unwrap_or_default()
}

fn replay_gain(text: &str) -> Option<f32> {
    let number = text.trim().trim_end_matches(|c: char| c.is_alphabetic() || c.is_whitespace());
    number.parse::<f32>().ok().filter(|g| g.abs() < 40.0)
}

impl Track {
    pub fn read(path: PathBuf) -> Self {
        let title = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mut track = Track { modified: modified(&path), path, title, ..Default::default() };
        let Ok(file) = lofty::read_from_path(&track.path) else { return track };
        let p = file.properties();
        let secs = p.duration().as_secs_f32();
        track.seconds = (secs > 0.0).then_some(secs);
        track.bitrate = p.audio_bitrate().or(p.overall_bitrate()).unwrap_or(0);
        track.rate = p.sample_rate().unwrap_or(0);
        track.channels = p.channels().unwrap_or(0);
        if let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) {
            let title = clean(tag.title());
            if !title.is_empty() {
                track.title = title;
            }
            track.artist = clean(tag.artist());
            track.album = clean(tag.album());
            track.genre = clean(tag.genre());
            track.album_artist = clean(tag.get_string(ItemKey::AlbumArtist).map(Into::into));
            track.year = tag.date().map(|d| d.year).filter(|y| *y > 0);
            track.disc = tag.disk().unwrap_or(0);
            track.number = tag.track().unwrap_or(0);
            track.gain = tag.get_string(ItemKey::ReplayGainTrackGain).and_then(replay_gain);
        }
        track
    }

    pub fn group(&self) -> &str {
        match (self.album_artist.is_empty(), self.artist.is_empty()) {
            (false, _) => &self.album_artist,
            (_, false) => &self.artist,
            _ => "Unknown artist",
        }
    }

    pub fn matches(&self, words: &[String]) -> bool {
        words.iter().all(|w| {
            [&self.title, &self.artist, &self.album, &self.album_artist, &self.genre]
                .iter()
                .any(|field| fold(field).contains(w.as_str()))
        })
    }
}

pub fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ő' => 'o',
            'ú' | 'ù' | 'û' | 'ü' | 'ű' => 'u',
            c => c,
        })
        .collect()
}

pub fn words(query: &str) -> Vec<String> {
    fold(query).split_whitespace().map(str::to_string).collect()
}

pub fn read_all(paths: Vec<PathBuf>, known: &HashMap<PathBuf, Arc<Track>>) -> Vec<Arc<Track>> {
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    let mut found: Vec<(usize, Arc<Track>)> = std::thread::scope(|s| {
        let work = || {
            let mut out = Vec::new();
            loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(path) = paths.get(i) else { return out };
                let track = match known.get(path) {
                    Some(t) if [t.modified, 0].contains(&modified(path)) => t.clone(),
                    _ => Arc::new(Track::read(path.clone())),
                };
                out.push((i, track));
            }
        };
        let handles: Vec<_> = (0..threads).map(|_| s.spawn(work)).collect();
        handles.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
    });
    found.sort_by_key(|f| f.0);
    found.into_iter().map(|f| f.1).collect()
}

fn embedded(path: &Path) -> Option<Vec<u8>> {
    let file = lofty::read_from_path(path).ok()?;
    let tag = file.primary_tag().or_else(|| file.first_tag())?;
    tag.pictures().first().map(|p| p.data().to_vec())
}

fn beside(path: &Path) -> Option<PathBuf> {
    let mut images: Vec<PathBuf> = std::fs::read_dir(path.parent()?)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let ext = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            ["jpg", "jpeg", "png"].contains(&ext.as_str())
        })
        .collect();
    images.sort();
    let rank = |p: &PathBuf| {
        let stem = p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        COVER_NAMES.iter().position(|n| stem.contains(n))
    };
    images.into_iter().filter(|p| rank(p).is_some()).min_by_key(|p| rank(p))
}

pub fn cover(path: &Path) -> Option<image::DynamicImage> {
    embedded(path)
        .and_then(|bytes| image::load_from_memory(&bytes).ok())
        .or_else(|| image::load_from_memory(&std::fs::read(beside(path)?).ok()?).ok())
}

pub fn thumbnail(img: &image::DynamicImage, size: u32) -> ColorImage {
    let img = img.resize_to_fill(size, size, image::imageops::FilterType::Triangle).into_rgba8();
    ColorImage::from_rgba_unmultiplied([size as usize; 2], img.as_raw())
}

pub fn tint(img: &ColorImage) -> Option<Color32> {
    let mut bins = [(0.0f32, 0.0f32); 24];
    for p in img.pixels().iter().step_by(7) {
        let (h, s, v) = hsv(*p);
        let weight = s * s * v;
        if s > 0.25 && v > 0.2 {
            let bin = &mut bins[(h * 24.0) as usize % 24];
            bin.0 += weight;
            bin.1 += weight * s;
        }
    }
    let (at, best) = bins.iter().enumerate().max_by(|a, b| a.1.0.total_cmp(&b.1.0))?;
    let samples = img.pixels().len() as f32 / 7.0;
    if best.0 / samples < 0.02 {
        return None;
    }
    let saturation = (best.1 / best.0).clamp(0.35, 0.68);
    let hue = (at as f32 + 0.5) / 24.0;
    let color = |s: f32, v: f32| Color32::from(eframe::egui::ecolor::Hsva::new(hue, s, v, 1.0));
    let mut value = 0.75;
    let mut out = color(saturation, value);
    while luminance(out) < 0.32 && value < 1.0 {
        value += 0.05;
        out = color(saturation * (1.5 - value * 0.6), value);
    }
    Some(if luminance(out) < 0.3 { crate::theme::mix(out, Color32::WHITE, 0.35) } else { out })
}

fn hsv(c: Color32) -> (f32, f32, f32) {
    let [r, g, b] = [c.r(), c.g(), c.b()].map(|v| v as f32 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    let h = if d < 1e-4 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, if max > 0.0 { d / max } else { 0.0 }, max)
}

pub fn luminance(c: Color32) -> f32 {
    let lin = |v: u8| (v as f32 / 255.0).powf(2.2);
    0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Lyrics {
    pub lines: Vec<(Option<f32>, String)>,
    pub synced: bool,
}

pub fn lyrics(path: &Path) -> Lyrics {
    let text = std::fs::read(path.with_extension("lrc"))
        .ok()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .or_else(|| {
            let file = lofty::read_from_path(path).ok()?;
            let tag = file.primary_tag().or_else(|| file.first_tag())?;
            let text = tag.get_string(ItemKey::Lyrics).or_else(|| tag.get_string(ItemKey::UnsyncLyrics))?;
            Some(text.to_string())
        });
    text.map(|t| parse_lyrics(&t)).unwrap_or_default()
}

fn stamp(text: &str) -> Option<f32> {
    let (m, s) = text.split_once(':')?;
    Some(m.parse::<u32>().ok()? as f32 * 60.0 + s.replace(':', ".").parse::<f32>().ok()?)
}

fn parse_lyrics(text: &str) -> Lyrics {
    let mut lines = Vec::new();
    for line in text.trim_matches(['\u{feff}', '\n', '\r', ' ']).lines() {
        let (mut rest, mut times, mut meta) = (line.trim(), Vec::new(), false);
        while let Some((head, tail)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            match stamp(head) {
                Some(t) => times.push(t),
                None if times.is_empty() && head.contains(':') && tail.is_empty() => meta = true,
                None => break,
            }
            rest = tail.trim_start();
            if meta {
                break;
            }
        }
        if meta {
            continue;
        }
        if times.is_empty() {
            lines.push((None, rest.to_string()));
        }
        lines.extend(times.into_iter().map(|t| (Some(t), rest.to_string())));
    }
    let synced = lines.iter().any(|l| l.0.is_some());
    if synced {
        lines.retain(|l| l.0.is_some());
        lines.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    }
    Lyrics { lines, synced }
}

fn extension(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

pub fn is_audio(path: &Path) -> bool {
    EXTENSIONS.contains(&extension(path).as_str())
}

pub fn read_m3u(path: &Path) -> Vec<PathBuf> {
    let Ok(bytes) = std::fs::read(path) else { return Vec::new() };
    let base = path.parent().unwrap_or(Path::new(""));
    String::from_utf8_lossy(&bytes)
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| base.join(l.strip_prefix("file://").unwrap_or(l)))
        .filter(|p| is_audio(p) && p.exists())
        .collect()
}

pub fn write_m3u(path: &Path, tracks: &[Arc<Track>]) -> std::io::Result<()> {
    let mut out = String::from("#EXTM3U\n");
    for t in tracks {
        let name = if t.artist.is_empty() { t.title.clone() } else { format!("{} - {}", t.artist, t.title) };
        let name = name.replace(['\n', '\r'], " ");
        out += &format!("#EXTINF:{},{name}\n{}\n", t.seconds.unwrap_or(-1.0).round() as i64, t.path.display());
    }
    std::fs::write(path, out)
}

pub fn collect(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for path in paths {
        if path.is_dir() {
            let Ok(entries) = std::fs::read_dir(&path) else { continue };
            let mut children: Vec<PathBuf> = entries
                .flatten()
                .filter(|e| !e.file_type().is_ok_and(|t| t.is_symlink()))
                .map(|e| e.path())
                .filter(|p| p.is_dir() || is_audio(p))
                .collect();
            children.sort();
            out.extend(collect(children));
        } else if ["m3u", "m3u8"].contains(&extension(&path).as_str()) {
            out.extend(read_m3u(&path));
        } else if is_audio(&path) {
            out.push(path);
        }
    }
    out
}

pub fn extensions() -> Vec<&'static str> {
    EXTENSIONS.into_iter().chain(["m3u", "m3u8"]).collect()
}

pub fn music_folder() -> Option<PathBuf> {
    let home = std::env::home_dir()?;
    let config = std::env::var_os("XDG_CONFIG_HOME").map_or(home.join(".config"), PathBuf::from);
    let named = std::fs::read_to_string(config.join("user-dirs.dirs")).ok().and_then(|text| {
        let line = text.lines().find_map(|l| l.trim().strip_prefix("XDG_MUSIC_DIR="))?;
        let value = line.trim().trim_matches('"');
        Some(match value.strip_prefix("$HOME") {
            Some(rest) => home.join(rest.trim_start_matches('/')),
            None => PathBuf::from(value),
        })
    });
    named.filter(|p| *p != home).or(Some(home.join("Music"))).filter(|p| p.is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synced_lyrics_are_ordered_and_metadata_is_dropped() {
        let l = parse_lyrics("[ar:Someone]\n[00:12.50]second\n[00:01.00][00:20.00]first\n");
        assert!(l.synced);
        let got: Vec<_> = l.lines.iter().map(|(t, s)| (t.unwrap(), s.as_str())).collect();
        assert_eq!(got, [(1.0, "first"), (12.5, "second"), (20.0, "first")]);
        let plain = parse_lyrics("[Chorus]\nla la");
        assert!(!plain.synced && plain.lines.len() == 2);
    }

    #[test]
    fn search_ignores_case_and_accents() {
        let t = Track { title: "Hétköznapi Őszi".into(), artist: "Bench Tones".into(), ..Default::default() };
        assert!(t.matches(&words("oszi BENCH")) && !t.matches(&words("oszi missing")));
    }

    #[test]
    fn playlists_survive_a_round_trip() {
        let dir = std::env::temp_dir().join(format!("needledrop-m3u-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let song = dir.join("ő song.mp3");
        std::fs::write(&song, b"").unwrap();
        let track = Arc::new(Track::read(song.clone()));
        write_m3u(&dir.join("list.m3u8"), &[track]).unwrap();
        assert_eq!(collect(vec![dir.join("list.m3u8")]), [song]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn replay_gain_tags_parse() {
        assert_eq!(replay_gain("-7.25 dB"), Some(-7.25));
        assert_eq!(replay_gain("+1.0 dB"), Some(1.0));
        assert_eq!(replay_gain("loud"), None);
    }

    #[test]
    fn cover_tint_follows_the_picture_and_stays_readable() {
        let blue = ColorImage::filled([32, 32], Color32::from_rgb(20, 40, 160));
        let t = tint(&blue).unwrap();
        assert!(t.b() > t.r() && luminance(t) > 0.25, "{t:?}");
        assert!(tint(&ColorImage::filled([32, 32], Color32::from_gray(90))).is_none());
    }
}
