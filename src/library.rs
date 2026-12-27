use lofty::prelude::*;
use std::path::{Path, PathBuf};

const EXTENSIONS: [&str; 9] = ["mp3", "flac", "ogg", "oga", "wav", "m4a", "aac", "aif", "aiff"];

#[derive(Clone)]
pub struct Track {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub seconds: Option<f32>,
}

impl Track {
    pub fn read(path: PathBuf) -> Self {
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mut track = Track { path, title: stem, artist: String::new(), album: String::new(), seconds: None };
        if let Ok(file) = lofty::read_from_path(&track.path) {
            let secs = file.properties().duration().as_secs_f32();
            track.seconds = (secs > 0.0).then_some(secs);
            if let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) {
                if let Some(t) = tag.title().filter(|t| !t.trim().is_empty()) {
                    track.title = t.into_owned();
                }
                track.artist = tag.artist().map(|a| a.into_owned()).unwrap_or_default();
                track.album = tag.album().map(|a| a.into_owned()).unwrap_or_default();
            }
        }
        track
    }
}

pub fn cover(path: &Path) -> Option<Vec<u8>> {
    let file = lofty::read_from_path(path).ok()?;
    let tag = file.primary_tag().or_else(|| file.first_tag())?;
    tag.pictures().first().map(|p| p.data().to_vec())
}

pub fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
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
                .collect();
            children.sort();
            out.extend(collect(children));
        } else if is_audio(&path) {
            out.push(path);
        }
    }
    out
}

pub fn extensions() -> &'static [&'static str] {
    &EXTENSIONS
}
