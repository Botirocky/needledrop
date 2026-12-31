use super::*;
use std::ops::Range;

#[derive(Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum By {
    #[default]
    Artist,
    Genre,
    Year,
    Folder,
}

impl By {
    fn label(self, t: &Track) -> String {
        let or = |text: &str, none: &str| if text.is_empty() { none.to_string() } else { text.to_string() };
        match self {
            By::Artist => t.group().into(),
            By::Genre => or(&t.genre, "No genre"),
            By::Year => t.year.map_or("No year".into(), |y| y.to_string()),
            By::Folder => t.path.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        }
    }

    fn key(self, t: &Track) -> String {
        match self {
            By::Folder => t.path.parent().map(|p| p.to_string_lossy().to_lowercase()).unwrap_or_default(),
            _ => self.label(t).to_lowercase(),
        }
    }
}

#[derive(Clone)]
enum Row {
    Artist(Range<usize>),
    Album(Range<usize>),
    Song(usize),
}

#[derive(Default)]
pub struct Shelf {
    pub tracks: Vec<Arc<Track>>,
    pub scanning: bool,
    pub scans: usize,
    pub thumbs: HashMap<String, Option<TextureHandle>>,
    pub by: By,
    pub version: u64,
    filter: String,
    opened: HashSet<String>,
    hits: Vec<Arc<Track>>,
    rows: Vec<Row>,
    stale: bool,
    worker: Option<Sender<(String, PathBuf)>>,
}

pub enum Carry {
    Rows,
    Tracks(Vec<Arc<Track>>),
}

enum Act {
    Toggle(String),
    Add(Range<usize>),
    Play(Range<usize>),
    Next(Range<usize>),
    Replace(Range<usize>),
    Fresh(Range<usize>),
}

fn artist_key(t: &Track) -> String {
    t.group().to_lowercase()
}

pub fn album_key(t: &Track) -> String {
    format!("{}\n{}", artist_key(t), t.album.to_lowercase())
}

pub fn scan(folders: Vec<PathBuf>, known: &HashMap<PathBuf, Arc<Track>>) -> Vec<Arc<Track>> {
    let (there, away): (Vec<_>, Vec<_>) = folders.into_iter().partition(|f| f.is_dir());
    let mut paths = library::collect(there);
    paths.extend(known.keys().filter(|p| away.iter().any(|f| p.starts_with(f))).cloned());
    paths.sort();
    paths.dedup();
    library::read_all(paths, known)
}

pub fn store(tracks: Vec<Arc<Track>>) {
    std::thread::spawn(move || {
        let Some(file) = cache_file() else { return };
        let plain: Vec<&Track> = tracks.iter().map(|t| &**t).collect();
        let Ok(json) = serde_json::to_vec(&plain) else { return };
        let part = file.with_extension("part");
        if std::fs::write(&part, json).is_ok() {
            let _ = std::fs::rename(part, file);
        }
    });
}

impl Shelf {
    pub fn known(&self) -> HashMap<PathBuf, Arc<Track>> {
        self.tracks.iter().map(|t| (t.path.clone(), t.clone())).collect()
    }

    pub fn fill(&mut self, mut tracks: Vec<Arc<Track>>) {
        let by = self.by;
        tracks.sort_by_cached_key(|t| (by.key(t), artist_key(t), t.album.to_lowercase(), t.disc, t.number, t.title.to_lowercase()));
        self.tracks = tracks;
        self.version += 1;
        self.stale = true;
    }

    pub fn group(&mut self, by: By) {
        if self.by != by {
            self.by = by;
            self.opened.clear();
            let tracks = std::mem::take(&mut self.tracks);
            self.fill(tracks);
        }
    }

    fn branch(&self, t: &Track) -> String {
        format!("{}\n{}", self.by.key(t), album_key(t))
    }

    fn refresh(&mut self) {
        if !self.stale {
            return;
        }
        self.stale = false;
        let words = library::words(&self.filter);
        self.hits = self.tracks.iter().filter(|t| t.matches(&words)).cloned().collect();
        self.rows.clear();
        let all = !words.is_empty() && self.hits.len() < 300;
        let run = |from: usize, end: usize, key: &dyn Fn(&Track) -> String| {
            let first = key(&self.hits[from]);
            (from..end).find(|&i| key(&self.hits[i]) != first).unwrap_or(end)
        };
        let mut a = 0;
        while a < self.hits.len() {
            let end = run(a, self.hits.len(), &|t| self.by.key(t));
            self.rows.push(Row::Artist(a..end));
            if all || self.opened.contains(&self.by.key(&self.hits[a])) {
                let mut b = a;
                while b < end {
                    let stop = run(b, end, &|t| self.branch(t));
                    self.rows.push(Row::Album(b..stop));
                    if all || self.opened.contains(&self.branch(&self.hits[b])) {
                        self.rows.extend((b..stop).map(Row::Song));
                    }
                    b = stop;
                }
            }
            a = end;
        }
    }
}

impl Needledrop {
    pub fn thumb(&mut self, ctx: &egui::Context, track: &Track) -> Option<egui::TextureId> {
        let key = album_key(track);
        if let Some(found) = self.shelf.thumbs.get(&key) {
            return found.as_ref().map(|t| t.id());
        }
        self.shelf.thumbs.insert(key.clone(), None);
        let (results, repaint) = (&self.tx, ctx);
        let worker = self.shelf.worker.get_or_insert_with(|| {
            let (tx, rx) = channel::<(String, PathBuf)>();
            let (results, repaint) = (results.clone(), repaint.clone());
            std::thread::spawn(move || {
                for (key, path) in rx {
                    let image = library::cover(&path).map(|i| library::thumbnail(&i, 256));
                    if results.send(Msg::Thumb(key, image)).is_err() {
                        return;
                    }
                    repaint.request_repaint();
                }
            });
            tx
        });
        let _ = worker.send((key, track.path.clone()));
        None
    }

    pub fn collection(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let old = self.shelf.filter.clone();
        let width = ui.available_width();
        search(ui, Id::unique("collection filter"), &mut self.shelf.filter, "Search collection", width);
        self.shelf.stale |= old != self.shelf.filter;
        let (row, _) = ui.allocate_exact_size(vec2(width, 26.0), Sense::hover());
        for (i, (by, name)) in [(By::Artist, "Artist"), (By::Genre, "Genre"), (By::Year, "Year"), (By::Folder, "Folder")].into_iter().enumerate() {
            let w = (width - 12.0) / 4.0;
            let at = Rect::from_min_size(row.min + vec2((w + 4.0) * i as f32, 0.0), vec2(w, 26.0));
            let hint = format!("Group by {}", name.to_lowercase());
            if pad(ui, at, Id::unique(("group", i)), name, false, self.saved.by == by, &hint).clicked() {
                self.saved.by = by;
            }
        }
        self.shelf.group(self.saved.by);
        self.shelf.refresh();
        if self.shelf.rows.is_empty() {
            let (title, text) = if self.shelf.scanning {
                ("Reading your music", "New albums appear here when the scan ends.")
            } else if !self.shelf.filter.is_empty() {
                ("No match", "Try fewer words, or part of a title.")
            } else {
                ("No music here yet", "Add the folder that holds your music.")
            };
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(title).font(medium(18.0)));
                ui.label(RichText::new(text).font(body(14.0)).color(SECOND));
                ui.add_space(8.0);
                if !self.shelf.scanning
                    && self.shelf.filter.is_empty()
                    && text_button(ui, Some(Icon::Folder), "Add folder", false).clicked()
                {
                    self.pick_library(&ctx);
                }
            });
            return;
        }
        let mut act = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        let total = self.shelf.rows.len();
        let height = ui.available_height() - 32.0;
        ScrollArea::vertical().auto_shrink([false, false]).max_height(height).show_rows(ui, 44.0, total, |ui, range| {
            for i in range {
                let row = self.shelf.rows[i].clone();
                if let Some(a) = self.shelf_row(ui, row) {
                    act = Some(a);
                }
            }
        });
        let foot = Rect::from_min_size(pos2(ui.min_rect().left(), ui.max_rect().bottom() - 30.0), vec2(width, 30.0));
        let text = if self.shelf.scanning { "Scanning".into() } else { count(self.shelf.hits.len()) };
        line(ui.painter(), foot, &text, body(13.0), MUTED, Align::Min);
        let again = Rect::from_min_max(pos2(foot.right() - 36.0, foot.top() - 3.0), pos2(foot.right(), foot.bottom() + 3.0));
        inside(ui, again, "rescan", |ui| {
            if icon_button(ui, Icon::Refresh, "Rescan the collection", self.shelf.scanning).clicked() && !self.shelf.scanning {
                self.rescan(&ctx);
            }
        });
        if let Some(act) = act {
            self.shelf_act(&ctx, act);
        }
    }

    fn shelf_row(&mut self, ui: &mut Ui, row: Row) -> Option<Act> {
        let ctx = ui.ctx().clone();
        let (range, indent) = match &row {
            Row::Artist(r) => (r.clone(), 0.0),
            Row::Album(r) => (r.clone(), 14.0),
            Row::Song(i) => (*i..*i + 1, 62.0),
        };
        let first = self.shelf.hits[range.start].clone();
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
        let key = match &row {
            Row::Artist(_) => self.shelf.by.key(&first),
            Row::Album(_) => self.shelf.branch(&first),
            Row::Song(_) => first.path.to_string_lossy().into_owned(),
        };
        let r = ui.interact(rect, Id::unique(("shelf", &key)), Sense::click_and_drag());
        let over = ui.rect_contains_pointer(rect) && !DragAndDrop::has_any_payload(&ctx);
        let hot = ctx.animate_bool(r.id, over || r.has_focus());
        let p = ui.painter_at(rect);
        p.rect_filled(rect.shrink2(vec2(0.0, 1.0)), 6.0, RAISED.gamma_multiply(hot));
        let mut left = rect.left() + 6.0 + indent;
        let open = self.shelf.opened.contains(&key);
        if !matches!(row, Row::Song(_)) {
            let icon = if open { Icon::ChevronDown } else { Icon::Chevron };
            paint_icon(&p, pos2(left + 6.0, rect.center().y), icon, MUTED);
            left += 20.0;
        }
        let mut right = rect.right() - 8.0;
        let mut act = None;
        if over {
            for (icon, hint, play) in [(Icon::Plus, "Add to playlist", false), (Icon::Play, "Play now", true)] {
                let b = Rect::from_center_size(pos2(right - 12.0, rect.center().y), vec2(28.0, 28.0));
                let hit = ui.interact(b, r.id.with(hint), Sense::click());
                hit.widget_info(|| WidgetInfo::labeled(Role::Button, true, hint));
                p.rect_filled(b, 6.0, if hit.hovered() { HOVER } else { Color32::TRANSPARENT });
                paint_icon(&p, b.center(), icon, if hit.hovered() { TEXT } else { SECOND });
                if hit.on_hover_text(hint).clicked() {
                    act = Some(if play { Act::Play(range.clone()) } else { Act::Add(range.clone()) });
                }
                right -= 30.0;
            }
        }
        let area = |x: f32, right: f32| Rect::from_min_max(pos2(x, rect.top()), pos2(right, rect.bottom()));
        let two = |x: f32, right: f32, title: &str, under: &str| {
            let a = area(x, right);
            line(&p, Rect::from_min_max(a.min + vec2(0.0, 4.0), pos2(right, a.center().y + 2.0)), title, body(15.0), TEXT, Align::Min);
            line(&p, Rect::from_min_max(pos2(x, a.center().y + 2.0), a.max - vec2(0.0, 4.0)), under, body(12.0), MUTED, Align::Min);
        };
        let label = match &row {
            Row::Artist(_) => {
                if !over {
                    let n = p.layout_no_wrap(range.len().to_string(), mono(11.0), MUTED);
                    let w = n.size().x;
                    p.galley(pos2(right - w, rect.center().y - n.size().y / 2.0), n, MUTED);
                    right -= w + 8.0;
                }
                let name = self.shelf.by.label(&first);
                line(&p, area(left, right), &name, medium(15.0), TEXT, Align::Min);
                name
            }
            Row::Album(_) => {
                let art = Rect::from_center_size(pos2(left + 18.0, rect.center().y), vec2(36.0, 36.0));
                match self.thumb(&ctx, &first) {
                    Some(id) => {
                        egui::Image::new((id, art.size())).corner_radius(4.0).paint_at(ui, art);
                    }
                    None => record(&p, art),
                }
                let name = if first.album.is_empty() { "No album" } else { &first.album };
                let songs = count(range.len());
                let lead = if self.shelf.by == By::Artist { first.year.map(|y| y.to_string()) } else { Some(first.group().to_string()) };
                let under = lead.map_or(songs.clone(), |l| format!("{l}, {songs}"));
                two(left + 46.0, right, name, &under);
                name.to_string()
            }
            Row::Song(_) => {
                if !over {
                    let time = first.seconds.map(clock).unwrap_or_default();
                    line(&p, area(right - 44.0, right), &time, mono(11.0), MUTED, Align::Max);
                    right -= 50.0;
                }
                if first.number > 0 {
                    line(&p, area(left - 26.0, left - 6.0), &first.number.to_string(), mono(11.0), MUTED, Align::Max);
                }
                if first.artist.is_empty() || first.artist == first.group() {
                    line(&p, area(left, right), &first.title, body(14.0), TEXT, Align::Min);
                } else {
                    two(left, right, &first.title, &first.artist);
                }
                first.title.clone()
            }
        };
        r.widget_info(|| WidgetInfo::selected(Role::Button, true, open, &label));
        if r.has_focus() {
            p.rect_stroke(rect.shrink(1.0), 6.0, Stroke::new(1.5, accent()), StrokeKind::Inside);
        }
        if r.drag_started() {
            r.dnd_set_drag_payload(Carry::Tracks(self.shelf.hits[range.clone()].to_vec()));
        }
        if act.is_none() {
            if r.double_clicked() && matches!(row, Row::Song(_)) {
                act = Some(Act::Add(range.clone()));
            } else if r.clicked() && !matches!(row, Row::Song(_)) {
                act = Some(Act::Toggle(key));
            }
        }
        r.on_hover_cursor(CursorIcon::PointingHand).context_menu(|ui| {
            for (text, make) in [
                ("Add to playlist", Act::Add as fn(Range<usize>) -> Act),
                ("Play now", Act::Play),
                ("Play next", Act::Next),
                ("Replace playlist", Act::Replace),
                ("Open in new playlist", Act::Fresh),
            ] {
                if ui.button(text).clicked() {
                    act = Some(make(range.clone()));
                    ui.close();
                }
            }
        });
        act
    }

    fn shelf_act(&mut self, ctx: &egui::Context, act: Act) {
        let idle = !self.playing(0) && !self.playing(1);
        let (range, play) = match act {
            Act::Toggle(key) => {
                if !self.shelf.opened.remove(&key) {
                    self.shelf.opened.insert(key);
                }
                self.shelf.stale = true;
                return;
            }
            Act::Next(range) => {
                let tracks = self.shelf.hits[range].to_vec();
                let from = self.lists[self.active].entries.len();
                self.insert(self.active, None, tracks);
                let ids: Vec<u64> = self.lists[self.active].entries[from..].iter().map(|e| e.id).collect();
                self.queue.splice(0..0, ids);
                self.replan();
                return;
            }
            Act::Add(range) => (range, idle),
            Act::Play(range) => (range, true),
            Act::Replace(range) => {
                self.clear();
                (range, true)
            }
            Act::Fresh(range) => {
                let name = match &self.shelf.hits[range.start] {
                    t if range.len() == 1 => t.title.clone(),
                    t if t.album.is_empty() || self.shelf.branch(t) != self.shelf.branch(&self.shelf.hits[range.end - 1]) => self.shelf.by.label(t),
                    t => t.album.clone(),
                };
                let at = self.new_list();
                self.lists[at].name = name;
                (range, idle)
            }
        };
        let tracks = self.shelf.hits[range].to_vec();
        let first = self.insert(self.active, None, tracks);
        self.reveal = first;
        if let Some(id) = first.filter(|_| play) {
            self.play_entry(ctx, id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shelf_groups_and_filters() {
        let song = |artist: &str, album: &str, title: &str, number| {
            Arc::new(Track {
                path: PathBuf::from(format!("/{artist}/{album}/{title}")),
                artist: artist.into(),
                album: album.into(),
                title: title.into(),
                number,
                ..Default::default()
            })
        };
        let mut s = Shelf::default();
        s.fill(vec![song("B", "Two", "x", 2), song("a", "One", "y", 1), song("B", "Two", "z", 1), song("B", "Three", "w", 1)]);
        s.refresh();
        assert_eq!(s.rows.len(), 2);
        s.opened.insert("b".into());
        s.stale = true;
        s.refresh();
        assert_eq!(s.rows.len(), 4);
        s.filter = "two".into();
        s.stale = true;
        s.refresh();
        assert_eq!(s.rows.len(), 4);
        let titles: Vec<_> = s.hits.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, ["z", "x"]);
    }

    #[test]
    fn a_missing_drive_keeps_its_tracks() {
        let path = PathBuf::from("/needledrop-missing/song.mp3");
        let track = Arc::new(Track { path: path.clone(), title: "Kept".into(), modified: 7, ..Default::default() });
        let known = HashMap::from([(path, track)]);
        assert_eq!(scan(vec!["/needledrop-missing".into()], &known)[0].title, "Kept");
        assert!(scan(vec![], &known).is_empty());
    }
}
