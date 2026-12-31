use super::air::heading;
use super::*;
use crate::remote::{fresh_key, Ask, Desk as Remote};
use std::time::Duration;

#[derive(Default)]
pub struct Link {
    desk: Option<Remote>,
    told: Option<Instant>,
    code: Option<(String, TextureHandle)>,
}

fn mark_of(path: &Path) -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hash = DefaultHasher::new();
    path.hash(&mut hash);
    format!("{:016x}", hash.finish())
}

fn picture(address: &str) -> Option<ColorImage> {
    let code = qrcodegen::QrCode::encode_text(address, qrcodegen::QrCodeEcc::Medium).ok()?;
    let side = code.size() + 8;
    let dot = |i: i32| if code.get_module(i % side - 4, i / side - 4) { INK } else { FACE };
    Some(ColorImage::new([side as usize; 2], (0..side * side).map(dot).collect()))
}

impl Needledrop {
    pub fn open_link(&mut self, ctx: &egui::Context) {
        self.link = Link::default();
        if !self.saved.phone {
            return;
        }
        if self.saved.phone_key.len() < 20 {
            self.saved.phone_key = fresh_key();
        }
        match Remote::open(ctx, &self.saved.phone_key) {
            Ok(desk) => self.link.desk = Some(desk),
            Err(e) => {
                self.saved.phone = false;
                self.error = Some(e);
            }
        }
    }

    pub fn coming(&self, most: usize) -> Vec<(u64, Arc<Track>)> {
        let entry = |id: u64| self.find(id).map(|(l, i)| (id, self.lists[l].entries[i].track.clone()));
        let mut out: Vec<_> = self.queue.iter().filter_map(|id| entry(*id)).take(most).collect();
        if !self.saved.shuffle
            && let Some((list, at)) = self.decks[self.live].entry.and_then(|id| self.find(id))
        {
            let rest = self.lists[list].entries[at + 1..].iter().filter(|e| !self.queue.contains(&e.id));
            out.extend(rest.map(|e| (e.id, e.track.clone())).take(most - out.len()));
        }
        out
    }

    fn describe(&self) -> String {
        let live = self.mix.as_ref().map_or(self.live, |m| m.to);
        let track = self.decks[live].track.as_deref().cloned().unwrap_or_default();
        let [r, g, b, _] = accent().to_array();
        let next: Vec<_> = self
            .coming(8)
            .into_iter()
            .map(|(id, t)| serde_json::json!({ "id": id.to_string(), "title": t.title, "artist": t.artist }))
            .collect();
        serde_json::json!({
            "title": track.title, "artist": track.artist, "album": track.album,
            "playing": self.playing(live), "at": self.position(live), "length": self.decks[live].duration,
            "pace": self.pace(live), "volume": self.saved.volume, "shuffle": self.saved.shuffle,
            "art": if track.title.is_empty() || track.live() { String::new() } else { mark_of(&track.path) },
            "accent": format!("#{r:02x}{g:02x}{b:02x}"), "next": next,
        })
        .to_string()
    }

    pub fn serve_phone(&mut self, ctx: &egui::Context) {
        let mut asks = Vec::new();
        if let Some(desk) = &self.link.desk {
            asks.extend(desk.asks.try_iter());
        }
        let moved = !asks.is_empty();
        for ask in asks {
            match ask {
                Ask::Find(words, back) => drop(back.send(self.phone_find(&words))),
                Ask::Do(what, value) => self.phone_do(ctx, &what, &value),
            }
        }
        let Some(desk) = &self.link.desk else { return };
        if !moved && self.link.told.is_some_and(|t| t.elapsed() < Duration::from_millis(300)) {
            return;
        }
        let watched = |b: &crate::remote::Board| b.state.is_empty() || b.asked.is_some_and(|t| t.elapsed() < Duration::from_secs(20));
        if desk.board.try_lock().is_ok_and(|b| watched(&b)) {
            let state = self.describe();
            let live = self.mix.as_ref().map_or(self.live, |m| m.to);
            if let Ok(mut board) = desk.board.lock() {
                board.state = state;
                board.track = self.decks[live].track.as_ref().filter(|t| !t.live()).map(|t| t.path.clone());
            }
            self.link.told = Some(Instant::now());
        }
    }

    pub fn phone_find(&self, text: &str) -> String {
        let words = library::words(text);
        let hits = self.shelf.tracks.iter().filter(|t| !words.is_empty() && t.matches(&words)).take(40);
        let all: Vec<_> =
            hits.map(|t| serde_json::json!({ "id": mark_of(&t.path), "title": t.title, "artist": t.artist })).collect();
        serde_json::Value::from(all).to_string()
    }

    pub fn phone_do(&mut self, ctx: &egui::Context, what: &str, value: &str) {
        let number = value.parse::<f32>().ok().filter(|v| v.is_finite());
        match (what, number) {
            ("toggle", _) => self.toggle_live(ctx),
            ("next", _) => self.next(ctx, false),
            ("previous", _) => self.previous(ctx),
            ("shuffle", _) => self.toggle_shuffle(),
            ("mix", _) if self.playing(self.live) => self.start_mix(ctx, false),
            ("volume", Some(v)) => self.saved.volume = v.clamp(0.0, 1.0),
            ("seek", Some(v)) => self.seek(self.mix.as_ref().map_or(self.live, |m| m.to), v),
            ("jump", _) => {
                if let Some(id) = value.parse().ok().filter(|id| self.find(*id).is_some()) {
                    self.play_entry(ctx, id);
                }
            }
            ("play" | "queue", _) => {
                let Some(track) = self.shelf.tracks.iter().find(|t| mark_of(&t.path) == value).cloned() else { return };
                if what == "play" { self.play_track(ctx, track) } else { self.queue_track(track) }
            }
            _ => {}
        }
    }

    pub fn phone_settings(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let hint = "Opens a page on your own network. Nothing goes through the internet";
        if switch(ui, &mut self.saved.phone, "Control the music from your phone", hint).changed() {
            self.open_link(&ctx);
        }
        let Some(address) = self.link.desk.as_ref().map(|d| d.address.clone()) else {
            let text = "Play, skip, seek, change the volume and search your collection from any phone on the same network.";
            ui.label(RichText::new(text).font(body(14.0)).color(SECOND));
            return;
        };
        if self.link.code.as_ref().is_none_or(|c| c.0 != address) {
            let image = picture(&address).map(|i| ctx.load_texture("phone code", i, egui::TextureOptions::NEAREST));
            self.link.code = image.map(|t| (address.clone(), t));
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if let Some((_, code)) = &self.link.code {
                ui.add(egui::Image::new(code).fit_to_exact_size(vec2(196.0, 196.0)).corner_radius(10.0).alt_text("Code with the address of the phone page"));
            }
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.set_width(232.0);
                ui.label(RichText::new("Scan it with your phone").font(medium(15.0)));
                ui.label(RichText::new("Both have to be on the same network.").font(body(14.0)).color(SECOND));
                ui.add_space(4.0);
                if text_button(ui, None, "Copy the address", false).clicked() {
                    ctx.copy_text(address.clone());
                    self.notice = Some("Address copied".into());
                }
                let r = text_button(ui, Some(Icon::Refresh), "New address", false);
                if r.on_hover_text("Phones that use the old address lose access").clicked() {
                    self.saved.phone_key = fresh_key();
                    self.open_link(&ctx);
                }
            });
        });
        heading(ui, "Good to know");
        for text in [
            "Anyone who has the address can control the player, so share it only with people you trust.",
            "If the page does not open, allow incoming connections for Needledrop in your firewall.",
        ] {
            ui.label(RichText::new(text).font(body(14.0)).color(SECOND));
        }
    }
}
