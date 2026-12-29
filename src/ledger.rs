use crate::analysis::{Analysis, Tone};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Default, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Note {
    pub stars: u8,
    pub plays: u32,
    pub last: u64,
    pub bpm: Option<f32>,
    pub key: Option<Tone>,
    pub loud: Option<f32>,
    pub at: f32,
}

impl Note {
    pub fn learn(&mut self, a: &Analysis) {
        self.bpm = a.grid.map(|g| g.bpm);
        self.key = a.key;
        self.loud = Some(a.loud);
    }

    pub fn blends(&self, other: &Note) -> bool {
        let (Some(a), Some(b)) = (self.bpm, other.bpm) else { return false };
        let close = [0.5, 1.0, 2.0].iter().any(|k| (a * k / b - 1.0).abs() < 0.06);
        close && self.key.zip(other.key).is_some_and(|(a, b)| a.fits(b))
    }
}

#[derive(Default)]
pub struct Ledger {
    notes: HashMap<PathBuf, Note>,
    file: Option<PathBuf>,
    changed: bool,
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Ledger {
    pub fn open(file: PathBuf) -> Self {
        let notes = match std::fs::read(&file) {
            Ok(bytes) => serde_json::from_slice::<Vec<(PathBuf, Note)>>(&bytes).unwrap_or_else(|_| {
                let _ = std::fs::rename(&file, file.with_extension("broken"));
                Vec::new()
            }),
            Err(_) => Vec::new(),
        };
        Self { notes: notes.into_iter().collect(), file: Some(file), changed: false }
    }

    pub fn get(&self, path: &Path) -> Note {
        self.notes.get(path).copied().unwrap_or_default()
    }

    pub fn all(&self) -> impl Iterator<Item = (&PathBuf, &Note)> {
        self.notes.iter()
    }

    pub fn edit(&mut self, path: &Path, change: impl FnOnce(&mut Note)) {
        let note = self.notes.entry(path.to_path_buf()).or_default();
        let before = *note;
        change(note);
        self.changed |= *note != before;
    }

    pub fn save(&mut self) {
        let Some(file) = self.file.as_ref().filter(|_| self.changed) else { return };
        let plain: Vec<_> = self.notes.iter().filter(|n| n.0.to_str().is_some()).collect();
        let Ok(json) = serde_json::to_vec(&plain) else { return };
        let part = file.with_extension("part");
        self.changed = std::fs::write(&part, json).and_then(|()| std::fs::rename(&part, file)).is_err();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_survive_a_restart_and_a_damaged_file_is_kept_aside() {
        let dir = std::env::temp_dir().join(format!("needledrop-ledger-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("notes.json");
        let mut ledger = Ledger::open(file.clone());
        ledger.edit(Path::new("/a.mp3"), |n| n.stars = 4);
        ledger.edit(Path::new("/a.mp3"), |n| n.plays += 1);
        ledger.save();
        let again = Ledger::open(file.clone());
        assert_eq!((again.get(Path::new("/a.mp3")).stars, again.get(Path::new("/a.mp3")).plays), (4, 1));
        assert_eq!(again.get(Path::new("/b.mp3")), Note::default());
        std::fs::write(&file, "{oops").unwrap();
        assert_eq!(Ledger::open(file.clone()).get(Path::new("/a.mp3")), Note::default());
        assert!(file.with_extension("broken").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn blending_needs_a_near_tempo_and_a_related_key() {
        let note = |bpm, root| Note { bpm: Some(bpm), key: Some(Tone { root, minor: true }), ..Default::default() };
        assert!(note(120.0, 9).blends(&note(124.0, 4)));
        assert!(note(70.0, 9).blends(&note(140.0, 9)));
        assert!(!note(120.0, 9).blends(&note(135.0, 9)));
        assert!(!note(120.0, 9).blends(&note(120.0, 10)));
        assert!(!note(120.0, 9).blends(&Note::default()));
    }
}
