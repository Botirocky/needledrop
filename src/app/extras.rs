use super::*;
use crate::ledger::{self, Note};
use crate::library::Edit;
use std::sync::atomic::AtomicUsize;
use std::time::Duration;

const FADE_OUT: f32 = 12.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Smart {
    Top,
    Often,
    Recent,
    Fresh,
    Unheard,
    Random,
}

pub const SMART: [(Smart, &str); 6] = [
    (Smart::Top, "Top rated"),
    (Smart::Often, "Most played"),
    (Smart::Recent, "Recently played"),
    (Smart::Fresh, "Recently added"),
    (Smart::Unheard, "Never played"),
    (Smart::Random, "Surprise me"),
];

pub struct Editor {
    tracks: Vec<Arc<Track>>,
    fields: [(&'static str, String, String); 7],
    saving: bool,
}

fn code(note: &Note) -> String {
    let bpm = note.bpm.map(|b| format!("{b:.0}"));
    [bpm, note.key.map(|k| k.code())].into_iter().flatten().collect::<Vec<_>>().join("  ")
}

impl Needledrop {
    pub fn note(&self, track: &Track) -> Note {
        self.ledger.get(&track.path)
    }

    pub fn facts(&self, track: &Track) -> (String, bool) {
        let note = self.note(track);
        let playing = self.decks[self.live].track.as_ref();
        let fits = playing.is_some_and(|t| t.path != track.path && self.note(t).blends(&note));
        (code(&note), fits)
    }

    pub fn smart(&mut self, kind: Smart) -> Vec<Arc<Track>> {
        let mut all: Vec<(Arc<Track>, Note)> = self.shelf.tracks.iter().map(|t| (t.clone(), self.note(t))).collect();
        match kind {
            Smart::Top => {
                all.retain(|t| t.1.stars > 0);
                all.sort_by_key(|t| std::cmp::Reverse((t.1.stars, t.1.plays)));
            }
            Smart::Often => {
                all.retain(|t| t.1.plays > 0);
                all.sort_by_key(|t| std::cmp::Reverse((t.1.plays, t.1.last)));
            }
            Smart::Recent => {
                all.retain(|t| t.1.last > 0);
                all.sort_by_key(|t| std::cmp::Reverse(t.1.last));
            }
            Smart::Fresh => all.sort_by_key(|t| std::cmp::Reverse(t.0.modified)),
            Smart::Unheard => all.retain(|t| t.1.plays == 0),
            Smart::Random => self.scramble(&mut all),
        }
        all.truncate(if kind == Smart::Unheard { 1000 } else { 100 });
        all.into_iter().map(|t| t.0).collect()
    }

    pub fn scramble<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            items.swap(i, self.random(i + 1));
        }
    }

    pub fn show_list(&mut self, name: &str, tracks: Vec<Arc<Track>>) {
        if tracks.is_empty() {
            self.notice = Some(format!("{name} is empty so far"));
            return;
        }
        match self.lists.iter().position(|l| l.name == name) {
            Some(at) => {
                self.active = at;
                self.clear();
            }
            None => {
                let at = self.new_list();
                self.lists[at].name = name.into();
            }
        }
        self.insert(self.active, None, tracks);
    }

    pub fn blend_list(&mut self, track: &Track) {
        let own = self.note(track);
        if own.bpm.is_none() || own.key.is_none() {
            self.notice = Some("Measure tempo and key first. It is in the playlist menu".into());
            return;
        }
        let mut fits: Vec<(Arc<Track>, f32)> = self
            .shelf
            .tracks
            .iter()
            .filter(|t| t.path != track.path)
            .map(|t| (t.clone(), self.note(t)))
            .filter(|(_, n)| own.blends(n))
            .map(|(t, n)| (t, (n.bpm.unwrap_or(0.0) - own.bpm.unwrap_or(0.0)).abs()))
            .collect();
        fits.sort_by(|a, b| a.1.total_cmp(&b.1));
        self.show_list(&format!("Mixes with {}", track.title), fits.into_iter().map(|f| f.0).collect());
    }

    pub fn list_menu(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let r = icon_button(ui, Icon::Menu, "Smart playlists and tools", false);
        egui::Popup::menu(&r).show(|ui| {
            for (kind, name) in SMART {
                if ui.button(name).clicked() {
                    let tracks = self.smart(kind);
                    self.show_list(name, tracks);
                }
            }
            for rule in self.saved.rules.clone() {
                let r = ui.button(&rule.name).on_hover_text("Right-click to change the rules");
                if r.secondary_clicked() {
                    self.rule = Some(rule);
                    ui.close();
                } else if r.clicked() {
                    self.build_list(&rule);
                }
            }
            if ui.button("Build your own").clicked() {
                self.rule = Some(tools::Rule::default());
            }
            ui.separator();
            if ui.button("Listening statistics").clicked() {
                self.stats_open = true;
            }
            if ui.button("Shuffle the order").clicked() {
                self.shuffle_order();
            }
            if ui.button("Put in mixing order").on_hover_text("By tempo and key").clicked() {
                self.mixing_order();
            }
            if ui.button("Remove duplicates").clicked() {
                self.drop_duplicates();
            }
            if ui.button("Remove missing files").clicked() {
                self.look_for_missing(&ctx);
            }
            if ui.button("Copy files to a folder").clicked() {
                self.copy_files(&ctx, false);
            }
            if ui.button("Measure tempo and key").clicked() {
                self.measure(&ctx);
            }
        });
    }

    pub fn shuffle_order(&mut self) {
        self.snapshot(self.active);
        let mut entries = std::mem::take(&mut self.lists[self.active].entries);
        self.scramble(&mut entries);
        self.lists[self.active].insert(None, entries);
        self.replan();
    }

    pub fn drop_duplicates(&mut self) {
        let mut seen = HashSet::new();
        let name = |t: &Track| (library::fold(&t.artist), library::fold(&t.title), t.seconds.map(|s| (s / 4.0).round() as u32));
        let twice: HashSet<u64> = self.lists[self.active]
            .entries
            .iter()
            .filter(|e| !(seen.insert(name(&e.track))))
            .map(|e| e.id)
            .collect();
        self.notice = Some(match twice.len() {
            0 => "No duplicates here".into(),
            1 => "1 duplicate removed. Press Ctrl+Z to bring it back".into(),
            n => format!("{n} duplicates removed. Press Ctrl+Z to bring them back"),
        });
        self.remove(&twice);
    }

    pub fn measure(&mut self, ctx: &egui::Context) {
        if self.measuring > 0 {
            return;
        }
        let mut seen = HashSet::new();
        let paths: Vec<PathBuf> = self.lists[self.active]
            .entries
            .iter()
            .filter(|e| self.note(&e.track).loud.is_none())
            .map(|e| e.track.path.clone())
            .filter(|p| !crate::tube::missing(p) && seen.insert(p.clone()))
            .collect();
        self.saved.columns[2] = true;
        self.saved.columns[3] = true;
        self.measuring = paths.len();
        if paths.is_empty() {
            self.notice = Some("Every track here is measured".into());
            return;
        }
        self.notice = Some(format!("Measuring {}", count(paths.len())));
        let threads = (std::thread::available_parallelism().map_or(2, |n| n.get()) / 2).clamp(1, 4);
        let (paths, next) = (Arc::new(paths), Arc::new(AtomicUsize::new(0)));
        for _ in 0..threads {
            let (paths, next, tx, ctx) = (paths.clone(), next.clone(), self.tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                while let Some(path) = paths.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let mut note = Note::default();
                    if let Some(a) = analyze(path) {
                        note.learn(&a);
                    }
                    if tx.send(Msg::Measured(path.clone(), note)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
        }
    }

    pub fn measured(&mut self, path: &Path, new: Note) {
        self.ledger.edit(path, |n| (n.bpm, n.key, n.loud) = (new.bpm, new.key, new.loud));
        self.measuring = self.measuring.saturating_sub(1);
        self.notice = Some(match self.measuring {
            0 => "Tempo and key measured".into(),
            n => format!("Measuring, {} left", count(n)),
        });
    }

    pub fn count_play(&mut self, d: usize) {
        let deck = &self.decks[d];
        let enough = deck.duration > 0.0 && self.position(d) > (deck.duration * 0.5).min(240.0);
        if deck.counted || !enough || !self.playing(d) {
            return;
        }
        self.decks[d].counted = true;
        if let Some(track) = &self.decks[d].track {
            self.ledger.edit(&track.path, |n| {
                n.plays += 1;
                n.last = ledger::now();
            });
        }
    }

    pub fn rate(&mut self, path: &Path, stars: u8) {
        self.ledger.edit(path, |n| n.stars = if n.stars == stars { 0 } else { stars });
    }

    pub fn doze(&mut self, ctx: &egui::Context) {
        let Some(end) = self.sleep else { return };
        let left = end.saturating_duration_since(Instant::now()).as_secs_f32();
        self.hush = (left / FADE_OUT).min(1.0);
        if left <= 0.0 {
            self.sleep = None;
            self.finish_mix_now();
            (0..2).for_each(|d| self.halt(d));
            self.notice = Some("The sleep timer stopped the music".into());
        } else {
            ctx.request_repaint_after(Duration::from_secs_f32((left - FADE_OUT).clamp(0.05, 60.0)));
        }
    }

    pub fn sleep_button(&mut self, ui: &mut Ui) {
        let set = self.sleep.is_some() || self.stop_after;
        let on = set || self.alarm.is_some();
        let left = self.sleep.map(|s| s.saturating_duration_since(Instant::now()).as_secs_f32());
        let label = match (left, self.stop_after) {
            (Some(s), _) => format!("Sleep timer, {} left", clock(s)),
            (_, true) => "Stops after this track".into(),
            _ if self.alarm.is_some() => "Sleep timer and alarm, the alarm is on".into(),
            _ => "Sleep timer and alarm".into(),
        };
        let r = icon_button(ui, Icon::Moon, &label, on);
        egui::Popup::menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            for minutes in [15u64, 30, 45, 60, 90] {
                if ui.button(format!("Stop in {minutes} minutes")).clicked() {
                    self.sleep = Some(Instant::now() + Duration::from_secs(minutes * 60));
                    self.set_stop_after(false);
                    ui.close();
                }
            }
            if ui.button("Stop after this track").clicked() {
                self.sleep = None;
                self.set_stop_after(true);
                ui.close();
            }
            if set && ui.button("Turn off the sleep timer").clicked() {
                self.sleep = None;
                self.set_stop_after(false);
                ui.close();
            }
            ui.separator();
            self.alarm_row(ui);
        });
    }

    pub fn set_stop_after(&mut self, on: bool) {
        self.stop_after = on;
        self.hush = 1.0;
        self.replan();
    }

    pub fn fetch_lyrics(&mut self, ctx: &egui::Context) {
        let Some(track) = self.decks[self.live].track.clone() else { return };
        self.fetching = Some(track.path.clone());
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Lyrics(track.path.clone(), library::find_lyrics(&track)));
            ctx.request_repaint();
        });
    }

    pub fn edit_tags(&mut self, tracks: Vec<Arc<Track>>) {
        let Some(first) = tracks.first() else { return };
        let of = |t: &Track| {
            let number = if t.number > 0 { t.number.to_string() } else { String::new() };
            let year = t.year.map(|y| y.to_string()).unwrap_or_default();
            [t.title.clone(), t.artist.clone(), t.album.clone(), t.album_artist.clone(), t.genre.clone(), year, number]
        };
        let start = of(first);
        let shared: [bool; 7] = std::array::from_fn(|i| tracks.iter().all(|t| of(t)[i] == start[i]));
        let names = ["Title", "Artist", "Album", "Album artist", "Genre", "Year", "Track number"];
        let fields = std::array::from_fn(|i| {
            let hint = if shared[i] { "" } else { "Several values, leave empty to keep them" };
            (names[i], if shared[i] { start[i].clone() } else { String::new() }, hint.to_string())
        });
        self.editor = Some(Editor { tracks, fields, saving: false });
    }

    pub fn save_tags(&mut self, ctx: &egui::Context) {
        let Some(editor) = &mut self.editor else { return };
        let several = |i: usize| !editor.fields[i].2.is_empty();
        let value = |i: usize| Some(editor.fields[i].1.trim().to_string()).filter(|v| !several(i) || !v.is_empty());
        let edit = Edit {
            title: value(0),
            artist: value(1),
            album: value(2),
            album_artist: value(3),
            genre: value(4),
            year: value(5),
            number: value(6),
        };
        let wrong = |text: &Option<String>| text.as_ref().is_some_and(|t| !t.is_empty() && t.parse::<u16>().is_err());
        if wrong(&edit.year) || wrong(&edit.number) {
            self.error = Some("Year and track number must be whole numbers".into());
            return;
        }
        editor.saving = true;
        let (tracks, tx, ctx) = (editor.tracks.clone(), self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let (mut done, mut failed) = (Vec::new(), None);
            for track in &tracks {
                match library::write_tags(&track.path, &edit) {
                    Ok(t) => done.push(Arc::new(t)),
                    Err(e) => failed = Some(e),
                }
            }
            let _ = tx.send(Msg::Tagged(done, failed));
            ctx.request_repaint();
        });
    }

    pub fn tagged(&mut self, tracks: Vec<Arc<Track>>, failed: Option<String>) {
        self.editor = None;
        self.notice = (!tracks.is_empty()).then(|| format!("Tags saved for {}", count(tracks.len())));
        self.error = failed;
        let fresh: HashMap<&Path, &Arc<Track>> = tracks.iter().map(|t| (t.path.as_path(), t)).collect();
        let swap = |old: &mut Arc<Track>| {
            if let Some(new) = fresh.get(old.path.as_path()) {
                *old = (*new).clone();
            }
        };
        for list in &mut self.lists {
            list.entries.iter_mut().for_each(|e| swap(&mut e.track));
            list.sorted = None;
            list.touch();
        }
        self.decks.iter_mut().filter_map(|d| d.track.as_mut()).for_each(swap);
        let mut all = std::mem::take(&mut self.shelf.tracks);
        all.iter_mut().for_each(swap);
        collection::store(all.clone());
        self.shelf.fill(all);
    }

    pub fn tag_window(&mut self, ctx: &egui::Context) {
        let Some(mut editor) = self.editor.take() else { return };
        let (mut open, mut save) = (true, false);
        egui::Window::new("Edit tags")
            .id(Id::unique("tag window"))
            .title_bar(false)
            .resizable(false)
            .default_pos(ctx.content_rect().center() - vec2(230.0, 220.0))
            .fixed_size(vec2(460.0, 420.0))
            .frame(sheet())
            .show(ctx, |ui| {
                ui.set_width(460.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Edit tags").font(medium(20.0)));
                    if editor.tracks.len() > 1 {
                        ui.label(RichText::new(count(editor.tracks.len())).font(body(14.0)).color(MUTED));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        open = !icon_button(ui, Icon::Close, "Close without saving", false).clicked();
                    });
                });
                ui.add_space(4.0);
                for (name, value, hint) in &mut editor.fields {
                    ui.horizontal(|ui| {
                        let label = ui.allocate_ui_with_layout(vec2(104.0, 32.0), Layout::left_to_right(Align::Center), |ui| {
                            ui.set_min_width(104.0);
                            ui.label(RichText::new(*name).font(body(14.0)).color(SECOND))
                        });
                        let edit = egui::TextEdit::singleline(value).hint_text(hint.as_str()).margin(Margin::symmetric(10, 7));
                        ui.add_sized(vec2(348.0, 32.0), edit).labelled_by(label.inner.id);
                    });
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(!editor.saving, |ui| {
                        let label = if editor.saving { "Saving" } else { "Save to the files" };
                        save = text_button(ui, Some(Icon::Save), label, false).clicked();
                    });
                });
            });
        if ctx.input(|i| i.key_pressed(Key::Escape)) && ctx.memory(|m| m.focused().is_none()) {
            open = false;
        }
        self.editor = Some(editor).filter(|_| open);
        if save {
            self.save_tags(ctx);
        }
    }

    pub fn set_stage(&mut self, ctx: &egui::Context, on: bool) {
        self.stage = on;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on));
    }

    pub fn stage(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let rect = ctx.content_rect();
        let live = self.mix.as_ref().map_or(self.live, |m| m.to);
        let p = ui.painter().clone();
        p.rect_filled(rect, 0.0, mix(BG, accent(), 0.05));
        let r = ui.interact(rect, Id::unique("stage"), Sense::click());
        if r.double_clicked() || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.set_stage(&ctx, false);
        }
        let pad = (rect.width() * 0.05).min(96.0);
        let low = rect.height() * 0.3;
        let top = Rect::from_min_max(rect.min + vec2(pad, pad * 0.75), pos2(rect.right() - pad, rect.bottom() - low - 48.0));
        let side = top.height().min(top.width() * 0.42);
        let art = Rect::from_min_size(pos2(top.left(), top.center().y - side / 2.0), vec2(side, side));
        match self.cover(live) {
            Some(c) => egui::Image::new(&c.texture).corner_radius(12.0).paint_at(ui, art),
            None => record(&p, art),
        }
        let left = art.right() + pad * 0.75;
        let area = Rect::from_min_max(pos2(left, art.top()), pos2(top.right(), art.bottom()));
        let k = (rect.height() / 1080.0).clamp(0.6, 1.8);
        let row = |y: f32, h: f32| Rect::from_min_size(pos2(area.left(), area.top() + y * k), vec2(area.width(), h * k));
        let deck = &self.decks[live];
        if let Some(t) = &deck.track {
            line(&p, row(0.0, 60.0), &t.title, medium(46.0 * k), TEXT, Align::Min);
            let under = [&*t.artist, &*t.album].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
            line(&p, row(64.0, 36.0), &under, body(24.0 * k), SECOND, Align::Min);
        } else {
            line(&p, row(0.0, 60.0), "Nothing is playing", medium(46.0 * k), TEXT, Align::Min);
        }
        let at = self.position(live);
        if deck.lyrics.synced {
            let now = deck.lyrics.lines.iter().rposition(|l| l.0.is_some_and(|t| t <= at + 0.2));
            let slot = ctx.animate_value_with_time(Id::unique("stage line"), now.map_or(-1.0, |n| n as f32), 0.25);
            let clip = p.with_clip_rect(Rect::from_min_max(row(130.0, 1.0).min, area.max));
            let mid = (row(130.0, 1.0).top() + area.bottom()) / 2.0;
            for (i, (_, text)) in deck.lyrics.lines.iter().enumerate() {
                let y = mid + (i as f32 - slot) * 52.0 * k;
                if (y - mid).abs() < (area.bottom() - mid - 20.0 * k) {
                    let on = now == Some(i);
                    let place = Rect::from_center_size(pos2(area.center().x, y), vec2(area.width(), 48.0 * k));
                    line(&clip, place, text, if on { medium(32.0 * k) } else { body(26.0 * k) }, if on { accent() } else { MUTED }, Align::Min);
                }
            }
        }
        let done = (at / deck.duration.max(0.1)).clamp(0.0, 1.0);
        let bar = Rect::from_min_size(pos2(rect.left() + pad, rect.bottom() - low - 24.0), vec2(rect.width() - pad * 2.0, 3.0));
        p.rect_filled(bar, 1.5, HOVER);
        p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * done, 3.0)), 1.5, accent());
        let screen = Rect::from_min_max(pos2(bar.left(), bar.bottom() + 16.0), pos2(bar.right(), rect.bottom() - 24.0));
        let kind = if self.saved.analyzer == Kind::Off { Kind::Bars } else { self.saved.analyzer };
        let peak = std::array::from_fn(|c| self.decks[0].meter[c].max(self.decks[1].meter[c]));
        self.analyzer.paint(&p, screen, kind, &self.spectrum, peak, self.dt.min(0.1), accent());
    }
}

pub fn sheet() -> Frame {
    Frame::new().fill(PANEL).corner_radius(14.0).stroke(Stroke::new(1.0, HOVER)).inner_margin(20).shadow(egui::Shadow {
        offset: [0, 12],
        blur: 36,
        spread: 0,
        color: Color32::from_black_alpha(130),
    })
}
