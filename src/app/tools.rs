use super::air::heading;
use super::collection::album_key;
use super::extras::sheet;
use super::*;
use crate::ledger;
use std::fmt::Write;

pub const LONG: f32 = 1200.0;
const PACES: [f32; 7] = [0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0];
const MINI: egui::Vec2 = vec2(440.0, 132.0);

const KEYS: [(&str, &[(&str, &str)]); 2] = [
    (
        "Everywhere",
        &[
            ("Space", "Play, pause"),
            ("N, P", "Next, previous track"),
            ("← →", "Seek 5 seconds"),
            ("Ctrl+↑ ↓", "Volume"),
            ("F11", "Full-screen view"),
            ("Ctrl+M", "Mini player"),
            ("Ctrl+K", "Find anything: tracks, playlists, commands"),
            ("Ctrl+G", "Album covers"),
            ("R", "Sound effects"),
            ("E", "Equalizer"),
            ("B", "Original sound on, off"),
            ("X", "Bleep explicit words on, off"),
            (", .", "Slower, faster"),
            ("A", "Repeat a part: start, end, off"),
            ("Ctrl+F", "Search the playlist"),
            ("Enter, Delete", "Play, remove the selected tracks"),
            ("Ctrl+J", "Jump to the current track"),
            ("Ctrl+Z", "Undo a playlist change"),
        ],
    ),
    (
        "In the mixer",
        &[
            ("↑ ↓", "Volume"),
            ("M", "Mix into the next track now"),
            ("1 to 8", "Set a hot cue, or jump to it"),
            ("C", "Cue"),
            ("S", "Sync to the other deck"),
            ("L", "Loop on, off"),
            ("I, O", "Loop in, loop out"),
            ("F1 to F8", "Play a sample"),
            ("G", "Drum machine on, off"),
            ("V", "Vocals on, off"),
            ("Ctrl+1 to 6", "Vocals, drums, bass, guitar, piano, other on, off"),
            ("D", "Play the same track on both decks"),
            ("T", "Talkover on, off"),
            ("K", "Key lock on, off"),
            (", .", "Hold to nudge back, forward"),
        ],
    ),
];

#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Blend {
    #[default]
    Fade,
    Bass,
    Filter,
    Echo,
    Cut,
    Stems,
    Roll,
    Spin,
    Random,
}

pub const BLENDS: [(Blend, &str, &str); 9] = [
    (Blend::Fade, "Fade", "One track fades into the other"),
    (Blend::Bass, "Bass swap", "Both play together, and the bass changes over in the middle"),
    (Blend::Filter, "Filter", "The old track thins out while the new one opens up"),
    (Blend::Echo, "Echo out", "The old track ends in an echo"),
    (Blend::Cut, "Cut", "A hard cut in the middle"),
    (Blend::Stems, "Stem swap", "Drums, bass, vocals and melody change over one by one. Needs both tracks split, otherwise it is a bass swap"),
    (Blend::Roll, "Loop roll", "The old track loops shorter and shorter, then the new one drops"),
    (Blend::Spin, "Spinback", "The old record is thrown back and the new one takes over"),
    (Blend::Random, "Random", "A different style every time"),
];

#[derive(Clone, Copy, Debug)]
pub struct Shade {
    pub cross: f32,
    pub dry: f32,
    pub filter: f32,
    pub echo: f32,
    pub bass: bool,
    pub parts: [f32; PARTS],
}

pub fn roll_out(t: f32) -> Option<f32> {
    [(0.2, 4.0), (0.36, 2.0), (0.46, 1.0), (0.54, 0.5), (0.6, 0.25)].into_iter().find(|s| t < s.0).map(|s| s.1)
}

pub fn shades(style: Blend, t: f32) -> [Shade; 2] {
    let fade = crossfade(t, false);
    let plain = |cross| Shade { cross, dry: 1.0, filter: 0.0, echo: 0.0, bass: true, parts: [1.0; PARTS] };
    let (out, new) = (plain(fade[0]), plain(fade[1]));
    let on = |v: bool| if v { 1.0 } else { 0.0 };
    match style {
        Blend::Bass => [
            Shade { cross: ((1.0 - t) * 2.5).min(1.0), bass: t < 0.5, ..out },
            Shade { cross: (t * 2.5).min(1.0), bass: t >= 0.5, ..new },
        ],
        Blend::Filter => [Shade { filter: t * 0.8, ..out }, Shade { filter: -0.6 * (1.0 - t / 0.6).max(0.0), ..new }],
        Blend::Echo => [
            Shade { cross: ((1.0 - t) / 0.3).min(1.0), dry: on(t < 0.5), echo: 0.8 * on(t > 0.25), ..out },
            Shade { cross: (t * 2.0).min(1.0), ..new },
        ],
        Blend::Cut => [Shade { cross: on(t < 0.5), ..out }, Shade { cross: on(t >= 0.5), ..new }],
        Blend::Stems => {
            const TURNS: [f32; PARTS] = [0.5, 0.2, 0.4, 0.75, 0.75, 0.75];
            let share = TURNS.map(|at| ((t - at) / 0.12 + 0.5).clamp(0.0, 1.0));
            [
                Shade { cross: ((1.0 - t) * 10.0).min(1.0), parts: share.map(|s| 1.0 - s), ..out },
                Shade { cross: (t * 10.0).min(1.0), parts: share, ..new },
            ]
        }
        Blend::Roll => [
            Shade { cross: on(t < 0.6), filter: (t / 0.6).min(1.0) * 0.5, ..out },
            Shade { cross: if t < 0.6 { t * 0.7 } else { 1.0 }, bass: t >= 0.6, ..new },
        ],
        Blend::Spin => [Shade { cross: on(t < 0.7), ..out }, Shade { cross: ((t - 0.55) * 10.0).clamp(0.0, 1.0), ..new }],
        Blend::Fade | Blend::Random => [out, new],
    }
}

#[derive(Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub enum Heard {
    #[default]
    Any,
    Never,
    Played,
}

#[derive(Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub enum Order {
    #[default]
    Random,
    Rating,
    Plays,
    Newest,
    Tempo,
}

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Rule {
    pub name: String,
    pub words: String,
    pub genre: String,
    pub years: [String; 2],
    pub tempo: [String; 2],
    pub stars: u8,
    pub heard: Heard,
    pub order: Order,
    pub most: String,
}

impl Default for Rule {
    fn default() -> Self {
        Self {
            name: String::new(),
            words: String::new(),
            genre: String::new(),
            years: Default::default(),
            tempo: Default::default(),
            stars: 0,
            heard: Heard::Any,
            order: Order::Random,
            most: "100".into(),
        }
    }
}

impl Rule {
    fn fits(&self, t: &Track, n: &Note) -> bool {
        let number = |s: &str| s.trim().parse::<f32>().ok();
        let between = |range: &[String; 2], value: Option<f32>| {
            let (low, high) = (number(&range[0]), number(&range[1]));
            (low.is_none() && high.is_none()) || value.is_some_and(|v| low.is_none_or(|l| v >= l) && high.is_none_or(|h| v <= h))
        };
        let genre = library::fold(&t.genre);
        t.matches(&library::words(&self.words))
            && (self.genre.trim().is_empty() || self.genre.split(',').any(|g| !g.trim().is_empty() && genre.contains(library::fold(g).trim())))
            && between(&self.years, t.year.map(f32::from))
            && between(&self.tempo, n.bpm.map(f32::round))
            && n.stars >= self.stars
            && match self.heard {
                Heard::Any => true,
                Heard::Never => n.plays == 0,
                Heard::Played => n.plays > 0,
            }
    }
}

pub struct Tape {
    path: PathBuf,
    since: Instant,
    marks: Vec<(f32, String, String)>,
}

pub fn cue_sheet(file: &str, marks: &[(f32, String, String)]) -> String {
    let safe = |s: &str| s.replace('"', "'").replace(['\n', '\r'], " ");
    let mut out = format!("FILE \"{}\" WAVE\n", safe(file));
    for (i, (at, title, artist)) in marks.iter().enumerate() {
        let frames = (at * 75.0) as u32;
        let _ = write!(out, "  TRACK {:02} AUDIO\n    TITLE \"{}\"\n", i + 1, safe(title));
        if !artist.is_empty() {
            let _ = writeln!(out, "    PERFORMER \"{}\"", safe(artist));
        }
        let _ = writeln!(out, "    INDEX 01 {:02}:{:02}:{:02}", frames / 4500, frames / 75 % 60, frames % 75);
    }
    out
}

#[derive(Default)]
struct Totals {
    plays: u32,
    seconds: f32,
    artists: Vec<(String, f32)>,
    tracks: Vec<(String, u32)>,
}

impl Needledrop {
    pub fn pace(&self, d: usize) -> f32 {
        match self.saved.view {
            _ if self.live(d) => 1.0,
            View::Player => self.pace,
            View::Mixer => self.decks[d].speed,
        }
    }

    pub fn change_pace(&mut self, by: f32) {
        self.pace = (((self.pace + by) * 20.0).round() / 20.0).clamp(0.5, 2.0);
    }

    pub fn mark_part(&mut self) {
        let at = self.position(self.live);
        self.part = match self.part {
            _ if self.decks[self.live].track.is_none() || self.live(self.live) => (None, None),
            (None, _) => (Some(at), None),
            (Some(from), None) if at > from + 0.3 => (Some(from), Some(at)),
            _ => (None, None),
        };
        self.notice = Some(match self.part {
            (Some(_), None) => "Repeat starts here. Press A again where it should end".into(),
            (Some(a), Some(b)) => format!("Repeating {} to {}. Press A to stop", clock(a), clock(b)),
            _ => "Repeat off".into(),
        });
    }

    pub fn repeat_part(&mut self) {
        if let (Some(from), Some(to)) = self.part
            && self.saved.view == View::Player
            && self.mix.is_none()
            && self.playing(self.live)
            && self.position(self.live) >= to
        {
            self.seek(self.live, from);
        }
    }

    pub fn bookmark(&mut self, d: usize) {
        let deck = &self.decks[d];
        let Some(track) = deck.track.as_ref().filter(|t| deck.duration > LONG && !t.live()) else { return };
        let at = self.position(d);
        let at = if (30.0..deck.duration - 60.0).contains(&at) { at } else { 0.0 };
        self.ledger.edit(&track.path, |n| n.at = at);
    }

    pub fn carry_on(&mut self, d: usize) {
        let Some(track) = &self.decks[d].track else { return };
        let at = self.note(track).at;
        if self.saved.view == View::Player && self.saved.carry_on && at > 0.0 {
            self.seek(d, at);
            self.notice = Some(format!("Carried on from {}", clock(at)));
        }
    }

    pub fn log_listening(&mut self, dt: f32) {
        if !self.playing(self.live) {
            return;
        }
        let day = (ledger::now() / 86400) as u32;
        let days = &mut self.saved.days;
        match days.last_mut().filter(|d| d.0 == day) {
            Some(d) => d.1 += dt.min(2.0),
            None => days.push((day, dt.min(2.0))),
        }
        if days.len() > 400 {
            days.remove(0);
        }
    }

    pub fn start_tape(&mut self, path: PathBuf) {
        self.tape = Some(Tape { path, since: Instant::now(), marks: Vec::new() });
    }

    pub fn note_tape(&mut self) {
        let Some(track) = self.decks[self.live].track.as_ref().filter(|_| self.playing(self.live)) else { return };
        if let Some(tape) = &mut self.tape
            && tape.marks.last().is_none_or(|m| (&m.1, &m.2) != (&track.title, &track.artist))
        {
            tape.marks.push((tape.since.elapsed().as_secs_f32(), track.title.clone(), track.artist.clone()));
        }
    }

    pub fn stop_tape(&mut self) -> bool {
        let Some(tape) = self.tape.take().filter(|t| !t.marks.is_empty()) else { return false };
        let name = tape.path.file_name().unwrap_or_default().to_string_lossy();
        let file = tape.path.with_extension("cue");
        !file.exists() && std::fs::write(file, cue_sheet(&name, &tape.marks)).is_ok()
    }

    pub fn fetch_cover(&mut self, ctx: &egui::Context) {
        let Some(track) = self.decks[self.live].track.clone() else { return };
        self.fetching_cover = true;
        let key = album_key(&track);
        let mut paths = vec![track.path.clone()];
        if !track.album.is_empty() {
            paths.extend(self.shelf.tracks.iter().filter(|t| album_key(t) == key).map(|t| t.path.clone()));
        }
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let done = library::find_cover(&track, &paths);
            let _ = tx.send(Msg::Covered(key, track.path.clone(), done));
            ctx.request_repaint();
        });
    }

    pub fn covered(&mut self, ctx: &egui::Context, key: String, path: PathBuf, done: Result<(), String>) {
        self.fetching_cover = false;
        if let Err(e) = done {
            self.error = Some(e);
            return;
        }
        self.shelf.thumbs.remove(&key);
        self.look_inside(ctx, path);
    }

    pub fn build_list(&mut self, rule: &Rule) {
        let mut all: Vec<(Arc<Track>, Note)> =
            self.shelf.tracks.iter().map(|t| (t.clone(), self.note(t))).filter(|(t, n)| rule.fits(t, n)).collect();
        self.scramble(&mut all);
        match rule.order {
            Order::Random => {}
            Order::Rating => all.sort_by_key(|t| std::cmp::Reverse(t.1.stars)),
            Order::Plays => all.sort_by_key(|t| std::cmp::Reverse(t.1.plays)),
            Order::Newest => all.sort_by_key(|t| std::cmp::Reverse(t.0.modified)),
            Order::Tempo => all.sort_by(|a, b| a.1.bpm.unwrap_or(999.0).total_cmp(&b.1.bpm.unwrap_or(999.0))),
        }
        all.truncate(rule.most.trim().parse().unwrap_or(usize::MAX));
        let name = if rule.name.trim().is_empty() { "My mix" } else { rule.name.trim() };
        self.show_list(name, all.into_iter().map(|t| t.0).collect());
    }

    pub fn rule_window(&mut self, ctx: &egui::Context) {
        let Some(mut rule) = self.rule.take() else { return };
        let (mut open, mut make, mut keep, mut drop) = (true, false, false, false);
        let fits = self.shelf.tracks.iter().filter(|t| rule.fits(t, &self.note(t))).count();
        egui::Window::new("Smart playlist")
            .id(Id::unique("rule window"))
            .title_bar(false)
            .resizable(false)
            .default_pos(ctx.content_rect().center() - vec2(230.0, 240.0))
            .fixed_size(vec2(460.0, 440.0))
            .frame(sheet())
            .show(ctx, |ui| {
                ui.set_width(460.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Smart playlist").font(medium(20.0)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        open = !icon_button(ui, Icon::Close, "Close", false).clicked();
                    });
                });
                ui.add_space(4.0);
                let row = |ui: &mut Ui, name: &str, add: &mut dyn FnMut(&mut Ui)| {
                    ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(vec2(104.0, 32.0), Layout::left_to_right(Align::Center), |ui| {
                            ui.set_min_width(104.0);
                            ui.label(RichText::new(name).font(body(14.0)).color(SECOND));
                        });
                        add(ui);
                    });
                };
                let field = |ui: &mut Ui, text: &mut String, hint: &str, width: f32| {
                    ui.add_sized(vec2(width, 32.0), egui::TextEdit::singleline(text).hint_text(hint).margin(Margin::symmetric(10, 7)));
                };
                row(ui, "Name", &mut |ui| field(ui, &mut rule.name, "My mix", 348.0));
                row(ui, "Words", &mut |ui| field(ui, &mut rule.words, "In the title, artist or album", 348.0));
                row(ui, "Genre", &mut |ui| field(ui, &mut rule.genre, "House, techno", 348.0));
                let hints = [["1990", "1999"], ["120", "130"]];
                for ((name, range), hint) in [("Year", &mut rule.years), ("BPM", &mut rule.tempo)].into_iter().zip(hints) {
                    row(ui, name, &mut |ui| {
                        field(ui, &mut range[0], hint[0], 80.0);
                        ui.label(RichText::new("to").font(body(14.0)).color(MUTED));
                        field(ui, &mut range[1], hint[1], 80.0);
                    });
                }
                row(ui, "At least", &mut |ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(120.0, 32.0), Sense::hover());
                    if let Some(n) = stars(ui, rect, Id::unique("rule stars"), rule.stars, true) {
                        rule.stars = if rule.stars == n { 0 } else { n };
                    }
                });
                row(ui, "Played", &mut |ui| {
                    for (heard, name) in [(Heard::Any, "Any"), (Heard::Never, "Never"), (Heard::Played, "At least once")] {
                        if tab(ui, name, rule.heard == heard).clicked() {
                            rule.heard = heard;
                        }
                    }
                });
                row(ui, "Order", &mut |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let all = [(Order::Random, "Random"), (Order::Rating, "Rating"), (Order::Plays, "Plays"), (Order::Newest, "New"), (Order::Tempo, "BPM")];
                    for (order, name) in all {
                        if tab(ui, name, rule.order == order).clicked() {
                            rule.order = order;
                        }
                    }
                });
                row(ui, "At most", &mut |ui| {
                    field(ui, &mut rule.most, "No limit", 80.0);
                    ui.label(RichText::new(format!("tracks, {fits} fit now")).font(body(14.0)).color(MUTED));
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    make = text_button(ui, Some(Icon::Play), "Make the playlist", false).clicked();
                    keep = text_button(ui, Some(Icon::Save), "Save for later", false).clicked();
                    let saved = self.saved.rules.iter().any(|r| r.name == rule.name.trim());
                    drop = saved && icon_button(ui, Icon::Trash, "Delete the saved rules", false).clicked();
                });
            });
        if ctx.input(|i| i.key_pressed(Key::Escape)) && ctx.memory(|m| m.focused().is_none()) {
            open = false;
        }
        if keep || drop {
            rule.name = if rule.name.trim().is_empty() { "My mix".into() } else { rule.name.trim().into() };
            self.saved.rules.retain(|r| r.name != rule.name);
            if keep {
                self.saved.rules.push(rule.clone());
                self.notice = Some(format!("{} is in the smart playlist menu now", rule.name));
            }
        }
        if make {
            self.build_list(&rule);
        }
        self.rule = Some(rule).filter(|_| open && !make && !drop);
    }

    fn totals(&self) -> Totals {
        let by_path: HashMap<&Path, &Arc<Track>> = self.shelf.tracks.iter().map(|t| (t.path.as_path(), t)).collect();
        let mut out = Totals::default();
        let mut artists: HashMap<&str, f32> = HashMap::new();
        for (path, note) in self.ledger.all().filter(|n| n.1.plays > 0) {
            out.plays += note.plays;
            let Some(track) = by_path.get(path.as_path()) else { continue };
            let seconds = track.seconds.unwrap_or(0.0) * note.plays as f32;
            out.seconds += seconds;
            *artists.entry(track.group()).or_default() += seconds;
            let name = if track.artist.is_empty() { track.title.clone() } else { format!("{}, {}", track.title, track.artist) };
            out.tracks.push((name, note.plays));
        }
        out.artists = artists.into_iter().map(|(n, s)| (n.to_string(), s)).collect();
        out.artists.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        out.tracks.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        out
    }

    pub fn stats_window(&mut self, ctx: &egui::Context) {
        if !self.stats_open {
            return;
        }
        let totals = self.totals();
        let today = (ledger::now() / 86400) as u32;
        let week: [f32; 14] = std::array::from_fn(|i| {
            let day = today + i as u32 - 13;
            self.saved.days.iter().filter(|d| d.0 == day).map(|d| d.1).sum()
        });
        let long = |secs: f32| {
            let minutes = (secs / 60.0).round() as u32;
            if minutes < 60 { format!("{minutes} min") } else { format!("{} h {} min", minutes / 60, minutes % 60) }
        };
        egui::Window::new("Listening")
            .id(Id::unique("stats window"))
            .title_bar(false)
            .resizable(false)
            .default_pos(ctx.content_rect().center() - vec2(230.0, 250.0))
            .fixed_size(vec2(460.0, 470.0))
            .frame(sheet())
            .show(ctx, |ui| {
                ui.set_width(460.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("What you listened to").font(medium(20.0)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, Icon::Close, "Close", false).clicked() {
                            self.stats_open = false;
                        }
                    });
                });
                let text = format!("{} counted plays, {} of music from your collection", totals.plays, long(totals.seconds));
                ui.label(RichText::new(text).font(body(14.0)).color(SECOND));
                heading(ui, "Last two weeks");
                let (rect, _) = ui.allocate_exact_size(vec2(460.0, 96.0), Sense::hover());
                let top = week.iter().copied().fold(60.0, f32::max);
                let p = ui.painter();
                for (i, secs) in week.into_iter().enumerate() {
                    let w = rect.width() / 14.0;
                    let slot = Rect::from_min_size(rect.min + vec2(w * i as f32, 0.0), vec2(w - 4.0, rect.height() - 18.0));
                    let h = (secs / top * slot.height()).max(2.0);
                    let bar = Rect::from_min_max(pos2(slot.left(), slot.bottom() - h), slot.max);
                    p.rect_filled(bar, 3.0, if i == 13 { accent() } else { MUTED });
                    let day = (today + i as u32 - 13 + 4) % 7;
                    let name = ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"][day as usize];
                    p.text(pos2(slot.center().x, rect.bottom() - 6.0), Align2::CENTER_CENTER, name, body(12.0), MUTED);
                    ui.interact(slot, Id::unique(("day", i)), Sense::hover()).on_hover_text(long(secs));
                }
                let row = |ui: &mut Ui, name: &str, value: String| {
                    let (rect, _) = ui.allocate_exact_size(vec2(460.0, 24.0), Sense::hover());
                    line(ui.painter(), Rect::from_min_max(rect.min, rect.max - vec2(100.0, 0.0)), name, body(14.0), TEXT, Align::Min);
                    line(ui.painter(), Rect::from_min_max(pos2(rect.right() - 96.0, rect.top()), rect.max), &value, mono(12.0), SECOND, Align::Max);
                };
                ui.spacing_mut().item_spacing.y = 2.0;
                if totals.artists.is_empty() {
                    ui.add_space(12.0);
                    ui.label(RichText::new("Artists and tracks show up here once you have heard at least half of a track.").font(body(14.0)).color(MUTED));
                    return;
                }
                heading(ui, "Artists");
                for (name, secs) in totals.artists.iter().take(5) {
                    row(ui, name, long(*secs));
                }
                heading(ui, "Tracks");
                for (name, plays) in totals.tracks.iter().take(5) {
                    row(ui, name, if *plays == 1 { "1 play".into() } else { format!("{plays} plays") });
                }
            });
        if ctx.input(|i| i.key_pressed(Key::Escape)) && ctx.memory(|m| m.focused().is_none()) {
            self.stats_open = false;
        }
    }

    pub fn up_next(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let track = |app: &Self, id: u64| app.find(id).map(|(l, i)| app.lists[l].entries[i].track.clone());
        let queued: Vec<(u64, Arc<Track>)> = self.queue.iter().filter_map(|id| Some((*id, track(self, *id)?))).collect();
        let place = self.decks[self.live].entry.and_then(|id| self.find(id));
        let gap = self.gap.and_then(|(list, at)| Some((self.lists.iter().position(|l| l.id == list)?, at)));
        let from = place.map(|(l, i)| (l, i + 1)).or(gap).unwrap_or((self.active, 0));
        let after: Vec<(u64, Arc<Track>)> = if self.saved.shuffle {
            Vec::new()
        } else {
            self.lists[from.0].entries.iter().skip(from.1).filter(|e| !self.queue.contains(&e.id)).take(50).map(|e| (e.id, e.track.clone())).collect()
        };
        let (mut play, mut add, mut remove, mut lift) = (None, None, None, None);
        ScrollArea::vertical().id_salt("queue").auto_shrink([false, false]).max_height(ui.available_height() - 8.0).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if !queued.is_empty() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Queue").font(body(13.0)).color(MUTED));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if text_button(ui, None, "Clear", false).clicked() {
                            remove = Some(None);
                        }
                    });
                });
            }
            for (n, (id, t)) in queued.iter().enumerate() {
                match self.queue_row(ui, ("queued", *id), t, &[(Icon::Close, "Remove from the queue"), (Icon::Up, "Play this first")][..if n > 0 { 2 } else { 1 }]) {
                    Some(0) => remove = Some(Some(*id)),
                    Some(1) => lift = Some(*id),
                    Some(_) => play = Some(*id),
                    None => {}
                }
            }
            if self.saved.shuffle {
                heading(ui, "After that");
                ui.label(RichText::new("Shuffle picks from the playlist.").font(body(14.0)).color(SECOND));
            } else if !after.is_empty() {
                heading(ui, &format!("Then from {}", self.lists[from.0].name));
            }
            for (id, t) in &after {
                match self.queue_row(ui, ("after", *id), t, &[(Icon::Plus, "Add to the queue")]) {
                    Some(0) => add = Some(*id),
                    Some(_) => play = Some(*id),
                    None => {}
                }
            }
            if queued.is_empty() && after.is_empty() && !self.saved.shuffle {
                ui.add_space(40.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("Nothing comes next").font(medium(18.0)));
                    ui.add_space(4.0);
                    ui.label(RichText::new("Right-click a track and choose Add to queue.").font(body(14.0)).color(SECOND));
                });
            }
        });
        match remove {
            Some(Some(id)) => self.queue.retain(|q| *q != id),
            Some(None) => self.queue.clear(),
            None => {}
        }
        if let Some(id) = lift {
            self.queue.retain(|q| *q != id);
            self.queue.insert(0, id);
        }
        self.queue.extend(add);
        if remove.is_some() || lift.is_some() || add.is_some() {
            self.replan();
        }
        if let Some(id) = play {
            self.play_entry(&ctx, id);
        }
    }

    fn queue_row(&self, ui: &mut Ui, id: (&str, u64), t: &Track, tools: &[(Icon, &str)]) -> Option<usize> {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
        let r = ui.interact(rect, Id::unique(id), Sense::click());
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Play {}", t.title)));
        let over = ui.rect_contains_pointer(rect);
        let p = ui.painter_at(rect);
        let mut right = rect.right() - 6.0;
        let mut hit = None;
        if over {
            p.rect_filled(rect.shrink2(vec2(0.0, 1.0)), 6.0, RAISED);
            for (i, (icon, hint)) in tools.iter().enumerate() {
                let b = Rect::from_center_size(pos2(right - 14.0, rect.center().y), vec2(28.0, 28.0));
                let h = ui.interact(b, r.id.with(i), Sense::click());
                h.widget_info(|| WidgetInfo::labeled(Role::Button, true, *hint));
                p.rect_filled(b, 6.0, if h.hovered() { HOVER } else { Color32::TRANSPARENT });
                paint_icon(&p, b.center(), *icon, if h.hovered() { TEXT } else { SECOND });
                if h.on_hover_text(*hint).clicked() {
                    hit = Some(i);
                }
                right -= 30.0;
            }
        } else {
            let time = t.seconds.map(clock).unwrap_or_default();
            line(&p, Rect::from_min_max(pos2(right - 48.0, rect.top()), pos2(right, rect.bottom())), &time, mono(11.0), MUTED, Align::Max);
            right -= 52.0;
        }
        let area = |y: f32, h: f32| Rect::from_min_max(rect.min + vec2(8.0, y), pos2(right - 4.0, rect.top() + y + h));
        if t.artist.is_empty() {
            line(&p, area(0.0, 44.0), &t.title, body(15.0), TEXT, Align::Min);
        } else {
            line(&p, area(4.0, 20.0), &t.title, body(15.0), TEXT, Align::Min);
            line(&p, area(22.0, 18.0), &t.artist, body(12.0), MUTED, Align::Min);
        }
        focus_ring(ui, &r, rect.shrink(2.0), 6.0);
        hit.or(r.on_hover_cursor(CursorIcon::PointingHand).clicked().then_some(usize::MAX))
    }

    pub fn pace_button(&mut self, ui: &mut Ui) {
        let text = format!("{}×", (self.pace * 100.0).round() / 100.0);
        let on = self.pace != 1.0 || self.part.0.is_some();
        let (rect, _) = ui.allocate_exact_size(vec2(48.0, 28.0), Sense::hover());
        let r = pad(ui, rect, Id::unique("pace"), &text, false, on, "Speed, and repeating a part");
        egui::Popup::menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            ui.set_width(272.0);
            ui.label(RichText::new("Speed, the pitch stays the same").font(body(13.0)).color(SECOND));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for pace in PACES {
                    let (rect, _) = ui.allocate_exact_size(vec2(34.0, 28.0), Sense::hover());
                    let hint = format!("{pace} times the normal speed");
                    if pad(ui, rect, Id::unique(("pace", pace.to_bits())), &pace.to_string(), self.pace == pace, false, &hint).clicked() {
                        self.pace = pace;
                    }
                }
            });
            let fader = Fader { label: "Speed", min: 0.5, max: 2.0, rest: Some(1.0), step: 0.05, ticks: 16, width: 272.0 };
            fader.show(ui, &mut self.pace);
            self.change_pace(0.0);
            ui.label(RichText::new("Repeat a part").font(body(13.0)).color(SECOND));
            let label = match self.part {
                (None, _) => "Start here (A)".to_string(),
                (Some(a), None) => format!("From {}, end here (A)", clock(a)),
                (Some(a), Some(b)) => format!("{} to {}, turn off (A)", clock(a), clock(b)),
            };
            if text_button(ui, Some(Icon::Repeat), &label, self.part.1.is_some()).clicked() {
                self.mark_part();
            }
        });
    }

    pub fn view_button(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let r = icon_button(ui, Icon::Expand, "Full screen and mini player", false);
        egui::Popup::menu(&r).show(|ui| {
            if ui.button("Full screen (F11)").clicked() {
                self.set_stage(&ctx, true);
            }
            if ui.button("Mini player (Ctrl+M)").clicked() {
                self.set_mini(&ctx, true);
            }
        });
    }

    pub fn set_mini(&mut self, ctx: &egui::Context, on: bool) {
        use egui::{ViewportCommand as V, WindowLevel};
        if on == self.mini.is_some() {
            return;
        }
        let size = match self.mini.take() {
            None => {
                self.mini = Some(ctx.content_rect().size());
                ctx.send_viewport_cmd(V::MinInnerSize(vec2(320.0, 96.0)));
                MINI
            }
            Some(old) => old,
        };
        ctx.send_viewport_cmd(V::WindowLevel(if on { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal }));
        ctx.send_viewport_cmd(V::InnerSize(size));
        if !on {
            ctx.send_viewport_cmd(V::MinInnerSize(vec2(960.0, 680.0)));
        }
    }

    pub fn compact(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let full = ctx.content_rect();
        ui.painter().rect_filled(full, 0.0, PANEL);
        let rect = full.shrink(12.0);
        let live = self.mix.as_ref().map_or(self.live, |m| m.to);
        let side = rect.height().min(rect.width() * 0.4);
        let art = Rect::from_min_size(pos2(rect.left(), rect.center().y - side / 2.0), vec2(side, side));
        match self.cover(live) {
            Some(c) => egui::Image::new(&c.texture).corner_radius(8.0).paint_at(ui, art),
            None => record(ui.painter(), art),
        }
        let high = rect.height().min(120.0);
        let area = Rect::from_center_size(rect.center(), vec2(rect.width(), high));
        let area = Rect::from_min_max(pos2(art.right() + 14.0, area.top()), area.max);
        let (title, artist) = self.decks[live].track.as_ref().map_or(("Nothing is playing", ""), |t| (&t.title, &t.artist));
        let p = ui.painter().clone();
        line(&p, Rect::from_min_size(area.min, vec2(area.width(), 22.0)), title, medium(16.0), TEXT, Align::Min);
        line(&p, Rect::from_min_size(area.min + vec2(0.0, 21.0), vec2(area.width(), 18.0)), artist, body(13.0), SECOND, Align::Min);
        if high > 96.0 {
            self.seek_bar(ui, Rect::from_min_size(area.min + vec2(0.0, 44.0), vec2(area.width(), 22.0)), live);
        }
        let row = Rect::from_min_max(pos2(area.left(), area.bottom() - 34.0), area.max);
        inside(ui, row, "compact", |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if icon_button(ui, Icon::Prev, "Previous (P)", false).clicked() {
                    self.previous(&ctx);
                }
                if play_button(ui, self.playing(live), "").clicked() {
                    self.toggle_live(&ctx);
                }
                if icon_button(ui, Icon::Next, "Next (N)", false).clicked() {
                    self.next(&ctx, false);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if self.mini.is_some() && icon_button(ui, Icon::Expand, "Back to the full window (Ctrl+M)", false).clicked() {
                        self.set_mini(&ctx, false);
                    }
                    let width = ui.available_width().min(120.0);
                    if width > 50.0 {
                        let fader = Fader { label: "Volume", min: 0.0, max: 1.0, rest: None, step: 0.05, ticks: 0, width };
                        fader.show(ui, &mut self.saved.volume).on_hover_text("Volume");
                    }
                });
            });
        });
    }

    pub fn key_settings(&self, ui: &mut Ui) {
        ScrollArea::vertical().max_height(370.0).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (title, keys) in KEYS {
                ui.label(RichText::new(title).font(medium(15.0)));
                ui.add_space(4.0);
                for (key, what) in keys {
                    let (rect, _) = ui.allocate_exact_size(vec2(440.0, 26.0), Sense::hover());
                    line(ui.painter(), Rect::from_min_size(rect.min, vec2(130.0, 26.0)), key, mono(12.0), TEXT, Align::Min);
                    line(ui.painter(), Rect::from_min_max(rect.min + vec2(136.0, 0.0), rect.max), what, body(14.0), SECOND, Align::Min);
                }
                ui.add_space(12.0);
            }
        });
    }

    pub fn blend_choice(&mut self, ui: &mut Ui, width: f32) {
        let (_, name, hint) = BLENDS.into_iter().find(|b| b.0 == self.saved.blend).unwrap_or(BLENDS[0]);
        let r = chip(ui, name, width, false, self.saved.blend != Blend::Fade, &format!("Mix style. {hint}"));
        egui::Popup::menu(&r).show(|ui| {
            for (blend, name, hint) in BLENDS {
                if ui.selectable_label(self.saved.blend == blend, name).on_hover_text(hint).clicked() {
                    self.saved.blend = blend;
                }
            }
        });
    }

    pub fn swatches(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (i, (color, name)) in SWATCHES.into_iter().enumerate() {
                let (rect, r) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
                r.widget_info(|| WidgetInfo::selected(Role::Button, true, self.saved.accent == i, name));
                ui.painter().circle_filled(rect.center(), 10.0, color);
                if self.saved.accent == i {
                    ui.painter().circle_stroke(rect.center(), 13.5, Stroke::new(1.5, TEXT));
                }
                focus_ring(ui, &r, rect, 8.0);
                if r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(name).clicked() {
                    self.saved.accent = i;
                }
            }
        });
    }
}
