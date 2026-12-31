use super::*;
use crate::radio::{self, Air, Live, Station};

#[derive(Default)]
pub struct Radio {
    query: String,
    asked: String,
    found: Vec<Station>,
    searching: bool,
    tickets: u64,
}

pub struct OnAir {
    ticket: u64,
    pub station: Station,
    air: Arc<Air>,
    song: String,
    pub connecting: bool,
    landed: bool,
}

impl OnAir {
    pub fn state(&self) -> &'static str {
        if self.connecting {
            "Connecting"
        } else if self.air.waiting.load(Ordering::Relaxed) {
            "Buffering"
        } else {
            "Live"
        }
    }
}

pub fn credits(text: &str, station: &str) -> (String, String) {
    match text.split_once(" - ") {
        _ if text.is_empty() => (station.into(), String::new()),
        Some((artist, title)) if !title.trim().is_empty() => (title.trim().into(), artist.trim().into()),
        _ => (text.into(), String::new()),
    }
}

impl Needledrop {
    pub fn live(&self, d: usize) -> bool {
        self.decks[d].track.as_ref().is_some_and(|t| t.live())
    }

    pub fn halt(&mut self, d: usize) {
        let live = self.live(d);
        if let Some(w) = &mut self.tube.waiting[d] {
            w.1 = false;
        }
        if let Some(on_air) = self.decks[d].on_air.as_mut().filter(|_| live) {
            on_air.ticket = 0;
            on_air.connecting = false;
        }
        if let Some(e) = &mut self.engine {
            if live { e.eject(d) } else { e.play(d, false) }
        }
    }

    pub fn tune_in(&mut self, ctx: &egui::Context, station: &Station) {
        self.finish_mix();
        let d = self.live;
        if let Some(id) = self.decks[d].entry.take() {
            self.gap = self.find(id).map(|(list, at)| (self.lists[list].id, at + 1));
            self.history.push(id);
        }
        let track = Track { path: station.url.clone().into(), title: station.name.clone(), ..Default::default() };
        self.load(ctx, d, Arc::new(track), true);
    }

    pub fn dial(&mut self, ctx: &egui::Context, d: usize) {
        let Some(track) = &self.decks[d].track else { return };
        let url = track.path.to_string_lossy().into_owned();
        let known = self.decks[d].on_air.take().map(|o| o.station).filter(|s| s.url == url);
        let saved = || self.saved.stations.iter().chain(&self.radio.found).find(|s| s.url == url).cloned();
        let station = known.or_else(saved).unwrap_or(Station { name: track.title.clone(), url: url.clone(), about: String::new() });
        self.radio.tickets += 1;
        let (ticket, air) = (self.radio.tickets, Arc::new(Air::default()));
        self.decks[d].on_air = Some(OnAir { ticket, station, air: air.clone(), song: String::new(), connecting: true, landed: false });
        if let Some(e) = &mut self.engine {
            e.eject(d);
        }
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::OnAir(ticket, radio::tune(&url, air)));
            ctx.request_repaint();
        });
    }

    pub fn answered(&mut self, ticket: u64, live: Result<Live, String>) {
        let fits = |deck: &Deck| deck.on_air.as_ref().is_some_and(|o| o.ticket == ticket);
        let Some(d) = self.decks.iter().position(fits) else { return };
        if let Some(o) = &mut self.decks[d].on_air {
            o.landed = live.is_ok();
            o.connecting = live.is_ok();
        }
        match (live, &mut self.engine) {
            (Ok(live), Some(e)) => e.broadcast(d, live),
            (Err(e), _) => self.error = Some(e),
            _ => {}
        }
    }

    pub fn listen_in(&mut self) {
        for d in 0..2 {
            if !self.live(d) {
                self.decks[d].on_air = None;
                continue;
            }
            if self.engine.as_ref().is_some_and(|e| e.finished(d)) {
                self.halt(d);
                self.error = Some("The station stopped sending. Press play to try again".into());
            }
            let playing = self.playing(d);
            let deck = &mut self.decks[d];
            let (Some(o), Some(track)) = (&mut deck.on_air, &mut deck.track) else { continue };
            o.connecting &= !(o.landed && playing);
            let Some(song) = o.air.song.try_lock().ok().filter(|s| **s != o.song).map(|s| s.clone()) else { continue };
            let (title, artist) = credits(&song, &o.station.name);
            let album = if song.is_empty() { String::new() } else { o.station.name.clone() };
            *track = Arc::new(Track { path: track.path.clone(), title, artist, album, ..Default::default() });
            deck.lyrics = Lyrics::default();
            o.song = song;
        }
    }

    pub fn stations_found(&mut self, found: Result<Vec<Station>, String>) {
        self.radio.searching = false;
        match found {
            Ok(all) => self.radio.found = all,
            Err(e) => self.error = Some(e),
        }
    }

    fn look_up(&mut self, ctx: &egui::Context) {
        if std::mem::replace(&mut self.radio.searching, true) {
            return;
        }
        self.radio.asked = self.radio.query.trim().into();
        self.radio.found.clear();
        let (tx, ctx, query) = (self.tx.clone(), ctx.clone(), self.radio.asked.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Stations(radio::search(&query)));
            ctx.request_repaint();
        });
    }

    pub fn radio(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let width = ui.available_width();
        let id = Id::unique("radio search");
        let typing = ui.memory(|m| m.has_focus(id));
        let enter = typing && ui.input(|i| i.key_pressed(Key::Enter));
        search(ui, id, &mut self.radio.query, "Name, genre, country or address", width);
        let address = self.radio.query.trim().to_string();
        let own = radio::is_address(&address);
        let mut play = None;
        ui.horizontal(|ui| {
            if own {
                if text_button(ui, Some(Icon::Play), "Play this address", false).clicked() || enter {
                    play = Some(Station { name: address.clone(), url: address.clone(), about: "Added by hand".into() });
                }
                return;
            }
            let label = if self.radio.searching {
                "Searching"
            } else if address.is_empty() {
                "Popular stations"
            } else {
                "Search stations"
            };
            let r = ui.add_enabled_ui(!self.radio.searching, |ui| text_button(ui, Some(Icon::Search), label, false)).inner;
            if r.on_hover_text("Asks radio-browser.info, a public station directory").clicked() || enter {
                self.look_up(&ctx);
            }
            if self.live(self.live) && self.playing(self.live) {
                let recording = self.engine.as_ref().is_some_and(|e| e.recording());
                let r = text_button(ui, Some(Icon::Record), if recording { "Stop" } else { "Rec" }, recording);
                if r.on_hover_text("Record what you hear to a FLAC or WAV file").clicked() {
                    self.toggle_recording(&ctx);
                }
            }
        });
        let mut keep = None;
        ScrollArea::vertical().auto_shrink([false, false]).max_height(ui.available_height() - 8.0).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let mine = self.saved.stations.clone();
            if !mine.is_empty() {
                heading(ui, "Your stations");
            }
            for station in &mine {
                self.station_row(ui, station, true, &mut play, &mut keep);
            }
            let found: Vec<Station> = self.radio.found.iter().filter(|s| mine.iter().all(|m| m.url != s.url)).cloned().collect();
            if !found.is_empty() {
                heading(ui, if self.radio.asked.is_empty() { "Popular stations" } else { "Found" });
            }
            for station in &found {
                self.station_row(ui, station, false, &mut play, &mut keep);
            }
            if mine.is_empty() && found.is_empty() && !self.radio.searching {
                ui.add_space(40.0);
                let (title, text) = if self.radio.asked.is_empty() {
                    ("No stations yet", "Search for one, then keep it with the plus sign.")
                } else {
                    ("No station found", "Try a genre like jazz, or a country.")
                };
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(title).font(medium(18.0)));
                    ui.add_space(4.0);
                    ui.label(RichText::new(text).font(body(14.0)).color(SECOND));
                });
            }
        });
        if let Some((station, on)) = keep {
            self.saved.stations.retain(|s| s.url != station.url);
            if on {
                self.saved.stations.push(station);
            }
        }
        if let Some(station) = play {
            self.tune_in(&ctx, &station);
        }
    }

    fn station_row(&self, ui: &mut Ui, s: &Station, kept: bool, play: &mut Option<Station>, keep: &mut Option<(Station, bool)>) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
        if !ui.is_rect_visible(rect) {
            return;
        }
        let r = ui.interact(rect, Id::unique(("station", kept, &s.url)), Sense::click());
        let on = self.decks[self.live].on_air.as_ref().filter(|o| o.station.url == s.url && self.live(self.live));
        r.widget_info(|| WidgetInfo::selected(Role::Button, true, on.is_some(), &s.name));
        let over = ui.rect_contains_pointer(rect);
        let p = ui.painter_at(rect);
        if over || on.is_some() {
            p.rect_filled(rect.shrink2(vec2(0.0, 1.0)), 6.0, RAISED);
        }
        let button = Rect::from_center_size(pos2(rect.right() - 20.0, rect.center().y), vec2(28.0, 28.0));
        if over || r.has_focus() {
            let hint = if kept { "Remove from your stations" } else { "Keep this station" };
            let hit = ui.interact(button, r.id.with("keep"), Sense::click());
            hit.widget_info(|| WidgetInfo::labeled(Role::Button, true, hint));
            p.rect_filled(button, 6.0, if hit.hovered() { HOVER } else { Color32::TRANSPARENT });
            paint_icon(&p, button.center(), if kept { Icon::Close } else { Icon::Plus }, if hit.hovered() { TEXT } else { SECOND });
            if hit.on_hover_text(hint).clicked() {
                *keep = Some((s.clone(), !kept));
            }
        }
        let area = |y: f32| Rect::from_min_size(rect.min + vec2(8.0, y), vec2(rect.width() - 50.0, 20.0));
        line(&p, area(4.0), &s.name, medium(15.0), if on.is_some() { accent() } else { TEXT }, Align::Min);
        let playing = on.filter(|o| o.connecting || self.playing(self.live)).map(|o| o.state());
        line(&p, area(22.0), playing.unwrap_or(&s.about), body(12.0), MUTED, Align::Min);
        focus_ring(ui, &r, rect.shrink(2.0), 6.0);
        if r.on_hover_cursor(CursorIcon::PointingHand).clicked() && playing.is_none() {
            *play = Some(s.clone());
        }
    }
}

pub fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(8.0);
    ui.label(RichText::new(text).font(body(13.0)).color(MUTED));
    ui.add_space(4.0);
}
