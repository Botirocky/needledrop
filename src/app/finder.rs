use super::extras::{sheet, SMART};
use super::*;

const ROW: f32 = 40.0;
const SHOWN: usize = 9;

type Run = fn(&mut Needledrop, &egui::Context);

const COMMANDS: [(&str, &str, Run); 48] = [
    ("Bleep explicit words on or off", "X", |a, c| a.toggle_bleep(c)),
    ("Drum machine", "", |a, _| {
        a.show_view(View::Mixer);
        a.saved.desk = Desk::Drums;
    }),
    ("Synth in the key of the track", "", |a, _| {
        a.show_view(View::Mixer);
        a.saved.desk = Desk::Synth;
    }),
    ("Stems: vocals, drums, bass, guitar, piano, other", "", |a, _| {
        a.show_view(View::Mixer);
        a.saved.desk = Desk::Stems;
    }),
    ("Get stem separation", "", |a, c| a.install_stems(c)),
    ("Split the whole playlist into stems", "", |a, c| a.split_ahead(c)),
    ("Play the same track on both decks", "D", |a, c| {
        if a.saved.view == View::Mixer {
            a.double(c);
        }
    }),
    ("Play or pause", "Space", |a, c| a.toggle_live(c)),
    ("Next track", "N", |a, c| a.next(c, false)),
    ("Previous track", "P", |a, c| a.previous(c)),
    ("Shuffle on or off", "", |a, _| a.toggle_shuffle()),
    ("Show the current track", "Ctrl+J", |a, _| a.show_current()),
    ("Album covers", "Ctrl+G", |a, _| a.saved.wall = !a.saved.wall),
    ("Equalizer", "E", |a, _| a.equalizer_open = !a.equalizer_open),
    ("Sound effects: headphone crossfeed, orbit, tape, vinyl, rain", "R", |a, _| a.room_open = !a.room_open),
    ("Turn down the vocals, karaoke", "", |a, _| a.karaoke = !a.karaoke),
    ("Original sound on or off", "B", |a, _| a.bypass = !a.bypass),
    ("Two-deck mixer or player", "", |a, _| a.show_view(if a.saved.view == View::Player { View::Mixer } else { View::Player })),
    ("Full screen", "F11", |a, c| a.set_stage(c, !a.stage)),
    ("Mini player", "Ctrl+M", |a, c| a.set_mini(c, a.mini.is_none())),
    ("Repeat a part: start, end, off", "A", |a, _| a.mark_part()),
    ("Normal speed", "", |a, _| a.pace = 1.0),
    ("Radio stations", "", |a, _| (a.saved.tab, a.saved.online) = (Tab::Radio, Online::Radio)),
    ("Podcasts", "", |a, _| (a.saved.tab, a.saved.online) = (Tab::Radio, Online::Podcasts)),
    ("YouTube: play a track or a playlist", "", |a, _| (a.saved.tab, a.saved.online) = (Tab::Radio, Online::YouTube)),
    ("Queue", "", |a, _| a.saved.tab = Tab::Queue),
    ("Cover and lyrics", "", |a, _| a.saved.tab = Tab::Playing),
    ("Collection", "", |a, _| a.saved.tab = Tab::Collection),
    ("Find lyrics online", "", |a, c| a.fetch_lyrics(c)),
    ("Find cover online", "", |a, c| a.fetch_cover(c)),
    ("New playlist", "", |a, _| a.active = a.new_list()),
    ("Build a smart playlist", "", |a, _| a.rule = Some(Rule::default())),
    ("Put the playlist in mixing order", "", |a, _| a.mixing_order()),
    ("Shuffle the playlist order", "", |a, _| a.shuffle_order()),
    ("Remove duplicates", "", |a, _| a.drop_duplicates()),
    ("Remove missing files from the playlist", "", |a, c| a.look_for_missing(c)),
    ("Measure tempo and key", "", |a, c| a.measure(c)),
    ("Copy the playlist files to a folder", "", |a, c| a.copy_files(c, false)),
    ("Undo a playlist change", "Ctrl+Z", |a, _| a.undo()),
    ("Listening statistics", "", |a, _| a.stats_open = true),
    ("Record what you hear", "", |a, c| a.toggle_recording(c)),
    ("Stop after this track", "", |a, _| a.set_stop_after(!a.stop_after)),
    ("Rescan the collection", "", |a, c| if !a.shelf.scanning { a.rescan(c) }),
    ("Settings", "", |a, _| (a.settings_open, a.settings_page) = (true, 0)),
    ("Speakers and headphones", "", |a, c| {
        (a.settings_open, a.settings_page) = (true, 1);
        a.look_for_gear(c);
    }),
    ("MIDI controller", "", |a, c| {
        (a.settings_open, a.settings_page) = (true, 2);
        a.look_for_gear(c);
    }),
    ("Keyboard shortcuts", "", |a, _| (a.settings_open, a.settings_page) = (true, 3)),
    ("Phone remote", "", |a, _| (a.settings_open, a.settings_page) = (true, 4)),
];

#[derive(Clone)]
enum Hit {
    Command(usize),
    Track(Arc<Track>),
    List(u64, String),
    Smart(usize),
    Station(Station),
}

#[derive(Default)]
pub struct Finder {
    text: String,
    asked: Option<String>,
    hits: Vec<Hit>,
    at: usize,
    seen: bool,
}

impl Needledrop {
    fn look_for(&self, text: &str) -> Vec<Hit> {
        let words = library::words(text);
        let fits = |name: &str| {
            let name = library::fold(name);
            words.iter().all(|w| name.contains(w.as_str()))
        };
        let mut hits: Vec<Hit> = (0..COMMANDS.len()).filter(|&i| fits(COMMANDS[i].0)).map(Hit::Command).collect();
        if words.is_empty() {
            return hits;
        }
        let start = library::fold(text.trim());
        hits.sort_by_key(|h| !matches!(h, Hit::Command(i) if library::fold(COMMANDS[*i].0).starts_with(&start)));
        hits.truncate(4);
        hits.extend((0..SMART.len()).filter(|&i| fits(SMART[i].1)).map(Hit::Smart));
        hits.extend(self.lists.iter().filter(|l| fits(&l.name)).map(|l| Hit::List(l.id, l.name.clone())).take(4));
        hits.extend(self.saved.stations.iter().filter(|s| fits(&s.name)).cloned().map(Hit::Station).take(4));
        let mut tracks: Vec<&Arc<Track>> = self.shelf.tracks.iter().filter(|t| t.matches(&words)).collect();
        tracks.sort_by_key(|t| !library::fold(&t.title).starts_with(&start));
        hits.extend(tracks.into_iter().take(40).cloned().map(Hit::Track));
        hits
    }

    pub fn toggle_finder(&mut self) {
        self.finder = if self.finder.is_some() { None } else { Some(Finder::default()) };
    }

    pub fn finder_window(&mut self, ctx: &egui::Context) {
        let Some(mut f) = self.finder.take() else { return };
        let press = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        let queue = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
        let (up, down, enter, leave) = (press(Key::ArrowUp), press(Key::ArrowDown), press(Key::Enter), press(Key::Escape));
        if f.asked.as_ref() != Some(&f.text) {
            f.hits = self.look_for(&f.text);
            f.asked = Some(f.text.clone());
            f.at = 0;
        }
        let last = f.hits.len().saturating_sub(1);
        if up {
            f.at = f.at.checked_sub(1).unwrap_or(last);
        }
        if down {
            f.at = if f.at >= last { 0 } else { f.at + 1 };
        }
        let mut chosen = (enter || queue).then_some(f.at);
        let id = Id::unique("finder text");
        let screen = ctx.content_rect();
        let out = egui::Window::new("Find")
            .id(Id::unique("finder window"))
            .title_bar(false)
            .resizable(false)
            .fixed_pos(pos2(screen.center().x - 300.0, screen.top() + screen.height() * 0.14))
            .fixed_size(vec2(560.0, 440.0))
            .frame(sheet())
            .show(ctx, |ui| {
                ui.set_width(560.0);
                search(ui, id, &mut f.text, "Search tracks, playlists, stations and commands", 560.0);
                ui.memory_mut(|m| {
                    m.request_focus(id);
                    m.set_focus_lock_filter(id, egui::EventFilter { vertical_arrows: true, escape: true, horizontal_arrows: true, tab: false });
                });
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space(4.0);
                if f.hits.is_empty() {
                    ui.allocate_ui(vec2(560.0, ROW * 2.0), |ui| {
                        ui.add_space(24.0);
                        ui.label(RichText::new("No match. Try fewer words.").font(body(14.0)).color(SECOND));
                    });
                }
                ScrollArea::vertical().max_height(ROW * SHOWN as f32).show(ui, |ui| {
                    for (i, hit) in f.hits.iter().enumerate() {
                        let (rect, r) = ui.allocate_exact_size(vec2(560.0, ROW), Sense::click());
                        if i == f.at && (up || down) {
                            r.scroll_to_me(None);
                        }
                        if !ui.is_rect_visible(rect) {
                            continue;
                        }
                        let (icon, name, side) = self.finder_text(hit);
                        r.widget_info(|| WidgetInfo::selected(Role::Button, true, i == f.at, &name));
                        let p = ui.painter();
                        if i == f.at || r.hovered() {
                            p.rect_filled(rect, 8.0, if i == f.at { HOVER } else { RAISED });
                        }
                        paint_icon(p, pos2(rect.left() + 20.0, rect.center().y), icon, if i == f.at { accent() } else { MUTED });
                        let split = rect.right() - 12.0 - 180.0;
                        line(p, Rect::from_min_max(rect.min + vec2(40.0, 0.0), pos2(split - 8.0, rect.bottom())), &name, body(15.0), TEXT, Align::Min);
                        let font = if matches!(hit, Hit::Command(_)) { mono(12.0) } else { body(13.0) };
                        line(p, Rect::from_min_max(pos2(split, rect.top()), rect.max - vec2(12.0, 0.0)), &side, font, MUTED, Align::Max);
                        if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            chosen = Some(i);
                        }
                    }
                });
                ui.add_space(8.0);
                ui.label(RichText::new("Enter opens or plays, Ctrl+Enter adds a track to the queue").font(body(13.0)).color(MUTED));
            });
        let outside = f.seen && out.is_some_and(|o| o.response.clicked_elsewhere());
        f.seen = true;
        let hit = chosen.and_then(|i| f.hits.get(i).cloned());
        if hit.is_none() && !leave && !outside {
            self.finder = Some(f);
            return;
        }
        ctx.memory_mut(|m| m.surrender_focus(id));
        match hit {
            Some(Hit::Command(i)) => (COMMANDS[i].2)(self, ctx),
            Some(Hit::Track(track)) if queue => self.queue_track(track),
            Some(Hit::Track(track)) => self.play_track(ctx, track),
            Some(Hit::List(id, _)) => {
                self.active = self.lists.iter().position(|l| l.id == id).unwrap_or(self.active);
                self.saved.wall = false;
            }
            Some(Hit::Smart(i)) => {
                let tracks = self.smart(SMART[i].0);
                self.show_list(SMART[i].1, tracks);
                self.saved.wall = false;
            }
            Some(Hit::Station(station)) => self.tune_in(ctx, &station),
            None => {}
        }
    }

    fn finder_text(&self, hit: &Hit) -> (Icon, String, String) {
        match hit {
            Hit::Command(i) => (Icon::Chevron, COMMANDS[*i].0.into(), COMMANDS[*i].1.into()),
            Hit::Track(t) => (Icon::Play, t.title.clone(), t.artist.clone()),
            Hit::List(_, name) => (Icon::Menu, name.clone(), "Playlist".into()),
            Hit::Smart(i) => (Icon::Menu, SMART[*i].1.into(), "Smart playlist".into()),
            Hit::Station(s) => (Icon::Volume, s.name.clone(), "Station".into()),
        }
    }

    pub fn play_track(&mut self, ctx: &egui::Context, track: Arc<Track>) {
        let there = self.lists[self.active].entries.iter().find(|e| e.track.path == track.path).map(|e| e.id);
        if let Some(id) = there.or_else(|| self.insert(self.active, None, vec![track])) {
            self.reveal = Some(id);
            self.play_entry(ctx, id);
        }
    }

    pub fn queue_track(&mut self, track: Arc<Track>) {
        let there = self.lists[self.active].entries.iter().find(|e| e.track.path == track.path).map(|e| e.id);
        self.notice = Some(format!("{} is in the queue", track.title));
        if let Some(id) = there.or_else(|| self.insert(self.active, None, vec![track])) {
            self.queue.retain(|q| *q != id);
            self.queue.push(id);
            self.replan();
        }
    }

    pub fn toggle_shuffle(&mut self) {
        self.saved.shuffle = !self.saved.shuffle;
        self.played = self.decks[self.live].entry.into_iter().collect();
        self.replan();
    }
}
