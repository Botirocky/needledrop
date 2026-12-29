use crate::ledger::Note;
use crate::library::{words, Track};
use std::cmp::Ordering;
use std::collections::HashSet;
use std::sync::Arc;

#[derive(Clone)]
pub struct Entry {
    pub id: u64,
    pub track: Arc<Track>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Column {
    Order,
    Title,
    Artist,
    Album,
    Genre,
    Year,
    Rating,
    Plays,
    Tempo,
    Key,
    Length,
}

#[derive(Default)]
pub struct Playlist {
    pub id: u64,
    pub name: String,
    pub entries: Vec<Entry>,
    pub selected: HashSet<u64>,
    pub anchor: Option<u64>,
    pub cursor: Option<u64>,
    pub sorted: Option<(Column, bool)>,
    pub filter: String,
    shown: Vec<usize>,
    stale: bool,
}

pub fn album_order(a: &Track, b: &Track) -> Ordering {
    let key = |t: &Track| (t.group().to_lowercase(), t.year, t.album.to_lowercase(), t.disc, t.number);
    key(a).cmp(&key(b)).then_with(|| a.path.cmp(&b.path))
}

impl Playlist {
    pub fn new(id: u64, name: String) -> Self {
        Self { id, name, stale: true, ..Default::default() }
    }

    pub fn touch(&mut self) {
        self.stale = true;
    }

    pub fn insert(&mut self, at: Option<usize>, entries: Vec<Entry>) {
        let at = at.unwrap_or(self.entries.len()).min(self.entries.len());
        self.entries.splice(at..at, entries);
        self.sorted = None;
        self.stale = true;
    }

    pub fn shown(&mut self) -> &[usize] {
        if self.stale {
            let words = words(&self.filter);
            self.shown = (0..self.entries.len()).filter(|&i| self.entries[i].track.matches(&words)).collect();
            self.stale = false;
        }
        &self.shown
    }

    pub fn index(&self, id: u64) -> Option<usize> {
        self.entries.iter().position(|e| e.id == id)
    }

    pub fn seconds(&self) -> f32 {
        self.entries.iter().filter_map(|e| e.track.seconds).sum()
    }

    pub fn picked(&self) -> Vec<u64> {
        self.entries.iter().map(|e| e.id).filter(|id| self.selected.contains(id)).collect()
    }

    pub fn click(&mut self, id: u64, extend: bool, toggle: bool) {
        self.shown();
        if extend && let Some(anchor) = self.anchor {
            let row = |id| self.shown.iter().position(|&i| self.entries[i].id == id);
            if let (Some(a), Some(b)) = (row(anchor), row(id)) {
                if !toggle {
                    self.selected.clear();
                }
                self.selected.extend(self.shown[a.min(b)..=a.max(b)].iter().map(|&i| self.entries[i].id));
            }
        } else {
            if !toggle {
                self.selected.clear();
            }
            if !toggle || !self.selected.remove(&id) {
                self.selected.insert(id);
            }
            self.anchor = Some(id);
        }
        self.cursor = Some(id);
    }

    pub fn step(&mut self, by: isize, extend: bool) {
        self.shown();
        if self.shown.is_empty() {
            return;
        }
        let row = self.cursor.and_then(|id| self.shown.iter().position(|&i| self.entries[i].id == id));
        let last = self.shown.len() as isize - 1;
        let to = row.map_or(if by < 0 { last } else { 0 }, |r| (r as isize + by).clamp(0, last));
        self.click(self.entries[self.shown[to as usize]].id, extend, false);
    }

    pub fn select_all(&mut self) {
        self.shown();
        self.selected = self.shown.iter().map(|&i| self.entries[i].id).collect();
    }

    pub fn remove(&mut self, ids: &HashSet<u64>) {
        let next = self.entries.iter().position(|e| ids.contains(&e.id));
        self.entries.retain(|e| !ids.contains(&e.id));
        self.selected.retain(|id| !ids.contains(id));
        self.stale = true;
        if self.cursor.is_some_and(|c| ids.contains(&c)) {
            self.cursor = None;
            self.anchor = None;
            if let Some(e) = next.and_then(|i| self.entries.get(i).or(self.entries.last())) {
                self.click(e.id, false, false);
            }
        }
    }

    pub fn relocate(&mut self, ids: &HashSet<u64>, before: usize) {
        let at = self.entries[..before.min(self.entries.len())].iter().filter(|e| !ids.contains(&e.id)).count();
        let (moved, rest): (Vec<_>, Vec<_>) = self.entries.drain(..).partition(|e| ids.contains(&e.id));
        self.entries = rest;
        self.insert(Some(at), moved);
    }

    pub fn sort(&mut self, column: Column, notes: &dyn Fn(&Track) -> Note) {
        let high_first = matches!(column, Column::Rating | Column::Plays);
        let down = self.sorted.filter(|s| s.0 == column).map_or(high_first, |s| !s.1);
        self.entries.sort_by(|a, b| {
            let (a, b) = (&*a.track, &*b.track);
            let text = |x: &str, y: &str| {
                (x.is_empty(), crate::library::fold(x)).cmp(&(y.is_empty(), crate::library::fold(y)))
            };
            let order = match column {
                Column::Order => album_order(a, b),
                Column::Title => text(&a.title, &b.title),
                Column::Artist => text(&a.artist, &b.artist),
                Column::Album => text(&a.album, &b.album).then((a.disc, a.number).cmp(&(b.disc, b.number))),
                Column::Genre => text(&a.genre, &b.genre),
                Column::Year => a.year.cmp(&b.year),
                Column::Rating => notes(a).stars.cmp(&notes(b).stars),
                Column::Plays => notes(a).plays.cmp(&notes(b).plays),
                Column::Tempo => notes(a).bpm.unwrap_or(999.0).total_cmp(&notes(b).bpm.unwrap_or(999.0)),
                Column::Key => {
                    let place = |t: &Track| notes(t).key.map_or((99, false), |k| (k.number(), !k.minor));
                    place(a).cmp(&place(b))
                }
                Column::Length => a.seconds.unwrap_or(0.0).total_cmp(&b.seconds.unwrap_or(0.0)),
            };
            if down { order.reverse() } else { order }
        });
        self.sorted = Some((column, down));
        self.stale = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(titles: &[&str]) -> Playlist {
        let mut p = Playlist::new(1, "Test".into());
        let entry = |(i, t): (usize, &&str)| Entry {
            id: i as u64,
            track: Arc::new(Track { title: t.to_string(), ..Default::default() }),
        };
        p.insert(None, titles.iter().enumerate().map(entry).collect());
        p
    }

    fn ids(p: &Playlist) -> Vec<u64> {
        p.entries.iter().map(|e| e.id).collect()
    }

    #[test]
    fn dragging_keeps_order_and_lands_where_dropped() {
        let mut p = list(&["a", "b", "c", "d", "e"]);
        p.relocate(&HashSet::from([0, 1]), 4);
        assert_eq!(ids(&p), [2, 3, 0, 1, 4]);
        p.relocate(&HashSet::from([4]), 0);
        assert_eq!(ids(&p), [4, 2, 3, 0, 1]);
    }

    #[test]
    fn range_selection_follows_the_filtered_rows() {
        let mut p = list(&["red one", "blue", "red two", "red three"]);
        p.filter = "red".into();
        p.touch();
        p.click(0, false, false);
        p.click(3, true, false);
        assert_eq!(p.picked(), [0, 2, 3]);
        p.click(2, false, true);
        assert_eq!(p.picked(), [0, 3]);
    }

    #[test]
    fn sorting_twice_reverses_and_ids_stay() {
        let mut p = list(&["b", "Á", "c"]);
        p.sort(Column::Title, &|_| Note::default());
        assert_eq!(ids(&p), [1, 0, 2]);
        p.sort(Column::Title, &|_| Note::default());
        assert_eq!(ids(&p), [2, 0, 1]);
    }

    #[test]
    fn removing_moves_the_cursor_to_the_next_row() {
        let mut p = list(&["a", "b", "c"]);
        p.click(1, false, false);
        p.remove(&HashSet::from([1]));
        assert_eq!((p.picked(), p.cursor), (vec![2], Some(2)));
    }
}
