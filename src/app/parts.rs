use super::dj::NAMES;
use super::*;
use crate::stems::{self, News, Order, Stems, BASS, DRUMS, PARTS, VOCALS};
use std::sync::atomic::AtomicU32;

const COLORS: [Color32; PARTS] = [
    Color32::from_rgb(227, 176, 75),
    Color32::from_rgb(217, 112, 90),
    Color32::from_rgb(118, 163, 201),
    Color32::from_rgb(141, 181, 128),
    Color32::from_rgb(186, 158, 206),
    Color32::from_rgb(154, 148, 136),
];
const GAP: f32 = 12.0;
const SPAN: f32 = 8.0;

#[derive(Default)]
pub struct Crew {
    worker: Option<Sender<Order>>,
    installing: Option<Arc<AtomicU32>>,
    pub ahead: usize,
    asked: [Option<PathBuf>; 2],
    trouble: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    Empty,
    Missing,
    Installing(u32),
    Off,
    Long,
    Waiting,
    Splitting(f32),
    Ready,
}

impl Needledrop {
    pub fn stems(&self, d: usize) -> Option<Arc<Stems>> {
        self.engine.as_ref()?.kept(d)?.stems().cloned()
    }

    pub fn parted(&self, d: usize) -> bool {
        let at = self.position(d) as f64 * stems::RATE;
        self.stems(d).is_some_and(|s| s.ready(at))
    }

    fn installed() -> bool {
        stems::home().is_some_and(|h| stems::installed(&h))
    }

    pub fn state(&self, d: usize) -> State {
        let deck = &self.decks[d];
        if deck.track.as_ref().is_none_or(|t| t.live()) {
            return State::Empty;
        }
        if let Some(stems) = self.stems(d) {
            return if stems.complete() { State::Ready } else { State::Splitting(stems.share()) };
        }
        if let Some(p) = &self.crew.installing {
            return State::Installing(p.load(Ordering::Relaxed));
        }
        if deck.duration > stems::LONGEST {
            State::Long
        } else if self.crew.asked[d].is_some() {
            State::Waiting
        } else if Self::installed() {
            State::Off
        } else {
            State::Missing
        }
    }

    fn worker(&mut self, ctx: &egui::Context) -> Option<&Sender<Order>> {
        if self.crew.worker.is_none() {
            let (tx, ctx) = (self.tx.clone(), ctx.clone());
            self.crew.worker = Some(stems::hire(stems::home()?, move |news| {
                let _ = tx.send(Msg::Stems(news));
                ctx.request_repaint();
            }));
        }
        self.crew.worker.as_ref()
    }

    pub fn install_stems(&mut self, ctx: &egui::Context) {
        let Some(home) = stems::home().filter(|_| self.crew.installing.is_none()) else { return };
        let percent = Arc::new(AtomicU32::new(0));
        self.crew.installing = Some(percent.clone());
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let done = stems::install(&home, &|p| {
                if percent.swap(p, Ordering::Relaxed) != p {
                    ctx.request_repaint();
                }
            });
            let _ = tx.send(Msg::Installed(done));
            ctx.request_repaint();
        });
    }

    pub fn stems_installed(&mut self, done: Result<(), String>) {
        self.crew.installing = None;
        match done {
            Ok(()) => {
                self.saved.stems = true;
                self.notice = Some("Stem separation is ready. Tracks are split as you load them".into());
            }
            Err(e) => self.error = Some(e),
        }
    }

    pub fn stem_news(&mut self, news: News) {
        match news {
            News::Ahead(n) => self.crew.ahead = n,
            News::Failed(e) => {
                self.crew.trouble = true;
                self.crew.ahead = 0;
                self.error = Some(e);
            }
        }
    }

    pub fn want_stems(&mut self, ctx: &egui::Context, d: usize) {
        self.crew.trouble = false;
        match self.state(d) {
            State::Missing => self.install_stems(ctx),
            State::Off => {
                self.saved.stems = true;
                self.ask(ctx, d);
            }
            _ => {}
        }
    }

    fn ask(&mut self, ctx: &egui::Context, d: usize) {
        let at = self.position(d);
        let Some(reel) = self.engine.as_ref().and_then(|e| e.kept(d)) else { return };
        let Some(path) = self.decks[d].track.as_ref().map(|t| t.path.clone()) else { return };
        self.crew.asked[d] = Some(path.clone());
        if let Some(worker) = self.worker(ctx) {
            let _ = worker.send(Order::Deck(d, path, reel, at));
        }
    }

    pub fn split_decks(&mut self, ctx: &egui::Context) {
        for d in 0..2 {
            let now = self.decks[d].track.as_ref().map(|t| &t.path);
            if self.crew.asked[d].is_some() && self.crew.asked[d].as_ref() != now {
                self.crew.asked[d] = None;
                if let Some(worker) = &self.crew.worker {
                    let _ = worker.send(Order::Leave(d));
                }
            }
            if self.saved.stems && !self.crew.trouble && self.saved.view == View::Mixer && self.scratchable(d) && self.state(d) == State::Off {
                self.ask(ctx, d);
            }
        }
    }

    pub fn split_ahead(&mut self, ctx: &egui::Context) {
        if !Self::installed() {
            self.install_stems(ctx);
            self.notice = Some(format!("Downloading stem separation first, about {} MB", stems::PACK_MB));
            return;
        }
        if self.crew.ahead > 0 {
            if let Some(worker) = &self.crew.worker {
                let _ = worker.send(Order::Stop);
            }
            return;
        }
        self.crew.trouble = false;
        let paths: Vec<PathBuf> = self.lists[self.active]
            .entries
            .iter()
            .filter(|e| !e.track.live() && e.track.seconds.is_none_or(|s| s < stems::LONGEST))
            .map(|e| e.track.path.clone())
            .collect();
        self.notice = Some("Splitting this playlist in the background. Finished tracks load with their stems at once".into());
        if let Some(worker) = self.worker(ctx) {
            let _ = worker.send(Order::Ahead(paths));
        }
    }

    pub fn save_stems(&self, ctx: &egui::Context, d: usize) {
        let (Some(stems), Some(track)) = (self.stems(d), self.decks[d].track.clone()) else { return };
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let Some(dir) = rfd::FileDialog::new().set_title("Save the stems into this folder").pick_folder() else { return };
            let title = crate::podcast::safe_name(&track.title);
            let _ = tx.send(match stems::export(&stems, &dir.join(&title), &title) {
                Ok(()) => Msg::Notice(format!("Stems saved to {}", dir.join(&title).display())),
                Err(e) => Msg::Failed(e),
            });
            ctx.request_repaint();
        });
    }

    pub fn part_levels(&self, d: usize, shade: [f32; PARTS]) -> [f32; PARTS] {
        let deck = &self.decks[d];
        std::array::from_fn(|p| if deck.off[p] { 0.0 } else { deck.parts[p] * shade[p] })
    }

    pub fn flip_part(&mut self, d: usize, p: usize) {
        self.decks[d].off[p] = !self.decks[d].off[p];
    }

    pub fn solo_part(&mut self, d: usize, p: usize) {
        let only: [bool; PARTS] = std::array::from_fn(|q| q != p);
        self.decks[d].off = if self.decks[d].off == only { [false; PARTS] } else { only };
        self.decks[d].parts[p] = self.decks[d].parts[p].max(0.5);
    }

    pub fn whole(&mut self, d: usize) {
        self.decks[d].off = [false; PARTS];
        self.decks[d].parts = [1.0; PARTS];
    }

    pub fn lend_vocals(&mut self, from: usize) {
        if !self.parted(0) || !self.parted(1) {
            self.error = Some("This needs both tracks split into stems at the playhead".into());
            return;
        }
        for d in 0..2 {
            self.whole(d);
            self.decks[d].off = std::array::from_fn(|p| (p == VOCALS) != (d == from));
        }
        if !self.decks[0].sync && !self.decks[1].sync {
            self.toggle_sync(from);
        }
        self.cross = 0.5;
        self.notice = Some(format!("Vocals of deck {} over the music of deck {}", NAMES[from], NAMES[1 - from]));
    }

    pub fn stem_row(&mut self, ui: &mut Ui, row: Rect, d: usize) {
        let ctx = ui.ctx().clone();
        let state = self.state(d);
        let offer = match state {
            State::Ready | State::Splitting(_) | State::Empty => None,
            State::Missing => Some(format!("Get stem separation, {} MB", stems::PACK_MB)),
            State::Installing(p) => Some(format!("Downloading stem separation, {p}%")),
            State::Off => Some("Split into vocals, drums, bass and more".into()),
            State::Long => Some(format!("Tracks over {:.0} minutes cannot be split", stems::LONGEST / 60.0)),
            State::Waiting => Some("Splitting starts in a moment".into()),
        };
        if let Some(text) = offer {
            let hint = "Takes the track apart, so you can mute, solo and mix each instrument. Runs on this computer, nothing is uploaded";
            let r = pad(ui, row, Id::unique(("offer", d)), &text, false, false, hint);
            if let State::Installing(p) = state {
                let line = Rect::from_min_size(row.left_bottom() - vec2(-6.0, 3.0), vec2((row.width() - 12.0) * p as f32 / 100.0, 2.0));
                ui.painter().rect_filled(line, 1.0, accent());
            }
            if r.clicked() {
                self.want_stems(&ctx, d);
            }
            return;
        }
        let here = self.parted(d);
        let w = (row.width() - 5.0 * 4.0) / PARTS as f32;
        for p in 0..PARTS {
            let rect = Rect::from_min_size(row.min + vec2((w + 4.0) * p as f32, 0.0), vec2(w, row.height()));
            let r = ui.interact(rect, Id::unique(("part", d, p)), Sense::click_and_drag());
            let on = !self.decks[d].off[p];
            let name = stems::NAMES[p];
            r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, format!("Deck {} {name}", NAMES[d])));
            let hot = ctx.animate_bool(r.id, r.hovered());
            let level = self.decks[d].parts[p];
            let painter = ui.painter();
            painter.rect(rect, 6.0, if on { mix(RAISED, HOVER, hot) } else { BG }, hairline(), StrokeKind::Inside);
            if on && state != State::Empty {
                let bar = Rect::from_min_size(rect.left_bottom() + vec2(6.0, -5.0), vec2((w - 12.0) * level, 2.0));
                painter.rect_filled(bar, 1.0, if here { COLORS[p] } else { MUTED });
            }
            let color = if !on || state == State::Empty { MUTED } else if here { TEXT } else { SECOND };
            painter.text(rect.center() - vec2(0.0, 1.5), Align2::CENTER_CENTER, name, body(12.5), color);
            focus_ring(ui, &r, rect, 6.0);
            if state == State::Empty {
                continue;
            }
            if r.dragged() {
                let deck = &mut self.decks[d];
                deck.parts[p] = (deck.parts[p] + r.drag_delta().x / (w - 12.0)).clamp(0.0, 1.0);
            }
            if r.clicked() {
                self.flip_part(d, p);
            }
            if r.secondary_clicked() {
                self.solo_part(d, p);
            }
            let hint = match state {
                State::Splitting(share) if !here => format!("Splitting, {:.0}% done. This part of the track is not ready yet", share * 100.0),
                _ => format!("{name}: click to mute, right-click to hear only this, drag sideways for level"),
            };
            r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(hint);
        }
        if let State::Splitting(share) = state {
            let y = row.bottom() + 3.0;
            let p = ui.painter();
            p.line_segment([pos2(row.left(), y), pos2(row.right(), y)], Stroke::new(1.0, HOVER));
            p.line_segment([pos2(row.left(), y), pos2(row.left() + row.width() * share, y)], Stroke::new(1.0, accent()));
        }
    }

    pub fn stem_tools(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        for from in 0..2 {
            let label = format!("Vocals {} on {}", NAMES[from], NAMES[1 - from]);
            let hint = format!("Sing deck {} over the music of deck {}, in time", NAMES[from], NAMES[1 - from]);
            if text_button(ui, None, &label, false).on_hover_text(hint).clicked() {
                self.lend_vocals(from);
            }
        }
        if text_button(ui, None, "Reset", false).on_hover_text("Bring every stem back on both decks").clicked() {
            (0..2).for_each(|d| self.whole(d));
        }
        let hint = "Split every track you load in the mixer";
        if Self::installed() {
            switch(ui, &mut self.saved.stems, "Split on load", hint);
        }
        let r = icon_button(ui, Icon::Menu, "More for stems", self.crew.ahead > 0);
        egui::Popup::menu(&r).show(|ui| {
            for d in 0..2 {
                let ready = self.state(d) == State::Ready;
                if ui.add_enabled(ready, egui::Button::new(format!("Save the stems of deck {}", NAMES[d]))).clicked() {
                    self.save_stems(&ctx, d);
                }
            }
            let text = if self.crew.ahead > 0 { format!("Stop splitting, {} left", self.crew.ahead) } else { "Split the whole playlist".into() };
            if ui.button(text).on_hover_text("About a third of the playing time on a fast computer").clicked() {
                self.split_ahead(&ctx);
            }
        });
    }

    pub fn stem_desk(&mut self, ui: &mut Ui, height: f32) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let w = (rect.width() - GAP) / 2.0;
        for d in 0..2 {
            let own = Rect::from_min_size(rect.min + vec2((w + GAP) * d as f32, 0.0), vec2(w, height));
            ui.painter().rect(own, 14.0, PANEL, hairline(), StrokeKind::Inside);
            let inner = own.shrink2(vec2(GAP, 8.0));
            self.stem_head(ui, Rect::from_min_size(inner.min, vec2(inner.width(), 32.0)), d);
            let h = (inner.height() - 36.0) / PARTS as f32;
            for p in 0..PARTS {
                let row = Rect::from_min_size(inner.min + vec2(0.0, 36.0 + h * p as f32), vec2(inner.width(), h));
                self.lane(ui, row, d, p);
            }
        }
    }

    fn stem_head(&mut self, ui: &mut Ui, row: Rect, d: usize) {
        inside(ui, row, ("stem head", d), |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let (r, _) = ui.allocate_exact_size(vec2(20.0, 32.0), Sense::hover());
                ui.painter().text(r.left_center(), Align2::LEFT_CENTER, NAMES[d], medium(15.0), TEXT);
                let off = self.decks[d].off;
                let voice: [bool; PARTS] = std::array::from_fn(|p| p != VOCALS);
                let music: [bool; PARTS] = std::array::from_fn(|p| p == VOCALS);
                let beat: [bool; PARTS] = std::array::from_fn(|p| p != DRUMS && p != BASS);
                for (name, w, want, hint) in [
                    ("Full", 44.0, [false; PARTS], "Every stem"),
                    ("Acapella", 74.0, voice, "Only the vocals"),
                    ("Instrumental", 96.0, music, "Everything but the vocals"),
                    ("Rhythm", 64.0, beat, "Only drums and bass"),
                ] {
                    if chip(ui, name, w, off == want, false, hint).clicked() {
                        self.decks[d].off = want;
                    }
                }
                let aim = self.decks[d].aim;
                let label = if aim == 0 { "FX on all".into() } else { format!("FX on {}", stems::NAMES[aim - 1].to_lowercase()) };
                let r = chip(ui, &label, 104.0, false, aim > 0, "Which part goes through the effect, echo and reverb of this deck");
                egui::Popup::menu(&r).show(|ui| {
                    for (i, name) in ["Everything"].into_iter().chain(stems::NAMES).enumerate() {
                        if ui.selectable_label(aim == i, name).clicked() {
                            self.decks[d].aim = i;
                        }
                    }
                });
            });
        });
    }

    fn lane(&mut self, ui: &mut Ui, row: Rect, d: usize, p: usize) {
        let r = ui.interact(row, Id::unique(("lane", d, p)), Sense::click());
        let on = !self.decks[d].off[p];
        r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, format!("Deck {} {} lane", NAMES[d], stems::NAMES[p])));
        let painter = ui.painter_at(row);
        if r.hovered() {
            painter.rect_filled(row, 4.0, RAISED);
        }
        painter.text(row.left_center() + vec2(4.0, 0.0), Align2::LEFT_CENTER, stems::NAMES[p], body(12.0), if on { SECOND } else { MUTED });
        let wave = Rect::from_min_max(pos2(row.left() + 56.0, row.top() + 1.0), row.max - vec2(0.0, 1.0));
        let (mid, half) = (wave.center(), wave.height() / 2.0);
        painter.line_segment([wave.left_center(), wave.right_center()], Stroke::new(1.0, HOVER));
        if let Some(stems) = self.stems(d) {
            let step = 3.0;
            let per_px = SPAN / wave.width() * self.decks[d].speed;
            let first = self.decks[d].shown - wave.width() / 2.0 * per_px;
            let color = if on { COLORS[p].gamma_multiply(0.35 + 0.65 * self.decks[d].parts[p]) } else { HOVER };
            let mut mesh = Mesh::default();
            let start = (first / (per_px * step)).floor();
            for i in 0..=(wave.width() / step) as i32 {
                let from = (start + i as f32) * per_px * step;
                if from < 0.0 || from > self.decks[d].duration {
                    continue;
                }
                if let Some(level) = stems.peak(p, from, from + per_px * step) {
                    let x = wave.left() + (from - first) / per_px;
                    let h = (level.powf(0.7) * half).max(0.5);
                    mesh.add_colored_rect(Rect::from_min_max(pos2(x, mid.y - h), pos2(x + step - 1.0, mid.y + h)), color);
                }
            }
            painter.add(Shape::mesh(mesh));
        }
        painter.line_segment([pos2(mid.x, wave.top()), pos2(mid.x, wave.bottom())], Stroke::new(1.0, RED));
        focus_ring(ui, &r, row, 4.0);
        if r.clicked() {
            self.flip_part(d, p);
        }
        if r.secondary_clicked() {
            self.solo_part(d, p);
        }
        r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Click to mute, right-click to hear only this");
    }

    pub fn touch_desk(&mut self, ui: &mut Ui, height: f32) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let w = (rect.width() - GAP) / 2.0;
        for d in 0..2 {
            let own = Rect::from_min_size(rect.min + vec2((w + GAP) * d as f32, 0.0), vec2(w, height));
            let r = ui.interact(own, Id::unique(("touch", d)), Sense::drag());
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Deck {} touch pad", NAMES[d])));
            let held = r.is_pointer_button_down_on();
            let field = own.shrink(GAP);
            self.decks[d].touch = r.interact_pointer_pos().filter(|_| held).map(|at| {
                let x = ((at.x - field.left()) / field.width()).clamp(0.0, 1.0) * 2.0 - 1.0;
                let y = 1.0 - ((at.y - field.top()) / field.height()).clamp(0.0, 1.0) * 2.0;
                (x, y)
            });
            let p = ui.painter_at(own);
            p.rect(own, 14.0, PANEL, hairline(), StrokeKind::Inside);
            for i in 1..8 {
                let x = egui::lerp(field.x_range(), i as f32 / 8.0);
                p.line_segment([pos2(x, field.top()), pos2(x, field.bottom())], Stroke::new(1.0, if i == 4 { MUTED } else { RAISED }));
            }
            for i in 1..4 {
                let y = egui::lerp(field.y_range(), i as f32 / 4.0);
                p.line_segment([pos2(field.left(), y), pos2(field.right(), y)], Stroke::new(1.0, if i == 2 { MUTED } else { RAISED }));
            }
            p.text(field.left_top(), Align2::LEFT_TOP, NAMES[d], medium(18.0), TEXT);
            for (at, align, text) in [
                (field.left_center() + vec2(4.0, -10.0), Align2::LEFT_CENTER, "Low pass"),
                (field.right_center() + vec2(-4.0, -10.0), Align2::RIGHT_CENTER, "High pass"),
                (field.center_top() + vec2(6.0, 8.0), Align2::LEFT_CENTER, "Echo"),
                (field.center_bottom() + vec2(6.0, -8.0), Align2::LEFT_CENTER, "Reverb"),
            ] {
                p.text(at, align, text, body(12.0), MUTED);
            }
            if let Some((x, y)) = self.decks[d].touch {
                let at = pos2(egui::lerp(field.x_range(), (x + 1.0) / 2.0), egui::lerp(field.y_range(), (1.0 - y) / 2.0));
                p.line_segment([pos2(at.x, own.top()), pos2(at.x, own.bottom())], Stroke::new(1.0, accent()));
                p.line_segment([pos2(own.left(), at.y), pos2(own.right(), at.y)], Stroke::new(1.0, accent()));
                p.circle(at, 9.0, BG, Stroke::new(2.5, accent()));
            }
            r.on_hover_cursor(CursorIcon::Crosshair).on_hover_text("Hold and move: filter sideways, echo up, reverb down. Let go to get the clean sound back");
        }
    }

    pub fn effect_menu(&mut self, ui: &mut Ui, d: usize) {
        let now = self.decks[d].fx;
        let r = chip(ui, dj::EFFECTS[now], 66.0, now > 0, false, "Choose an effect, right-click to turn it off");
        if r.secondary_clicked() {
            self.decks[d].fx = 0;
        }
        egui::Popup::menu(&r).show(|ui| {
            for (i, name) in dj::EFFECTS.into_iter().enumerate() {
                if ui.selectable_label(now == i, name).clicked() {
                    self.decks[d].fx = i;
                }
            }
        });
    }

    pub fn match_key(&mut self, d: usize) {
        let own = self.analysis(d).and_then(|a| a.key);
        let other = self.analysis(1 - d).and_then(|a| a.key).map(|k| k.shifted(self.decks[1 - d].pitch));
        let found = own.zip(other).and_then(|(own, other)| [0, 1, -1, 2, -2, 3, -3, 4, -4, 5, -5, 6].into_iter().find(|by| own.shifted(*by).fits(other)));
        match found {
            Some(0) if self.decks[d].pitch == 0 => self.notice = Some("These keys already mix well".into()),
            Some(by) => {
                self.decks[d].pitch = by;
                self.notice = Some(format!("Deck {} shifted by {by:+} to fit the other key", NAMES[d]).replace('-', "−"));
            }
            None => self.error = Some("The key of both tracks is needed for this".into()),
        }
    }

    pub fn double(&mut self, ctx: &egui::Context) {
        let (from, to) = (self.live, 1 - self.live);
        let Some(track) = self.decks[from].track.clone().filter(|t| !t.live()) else { return };
        if !self.scratchable(from) || self.mix.is_some() {
            return;
        }
        let entry = self.decks[from].entry;
        if !self.load(ctx, to, track, false) {
            return;
        }
        let deck = &self.decks[from];
        let (speed, pitch, lock, off, parts, grid) = (deck.speed, deck.pitch, deck.lock, deck.off, deck.parts, deck.grid);
        let own = &mut self.decks[to];
        (own.entry, own.speed, own.pitch, own.lock, own.off, own.parts, own.grid) = (entry, speed, pitch, lock, off, parts, grid);
        own.wound = true;
        let at = self.position(from);
        if let Some(e) = &self.engine {
            e.double(from);
            e.seek(to, at);
            e.play(to, e.playing(from));
        }
        self.decks[to].cued = !self.playing(from);
        self.notice = Some(format!("The same track now plays on deck {} too", NAMES[to]));
    }

    pub fn prepare_next(&mut self, ctx: &egui::Context) {
        let (live, to) = (self.live, 1 - self.live);
        let left = (self.decks[live].duration - self.position(live)) / self.pace(live);
        if self.saved.automix
            && self.saved.stems
            && self.saved.blend == Blend::Stems
            && self.saved.view == View::Mixer
            && self.mix.is_none()
            && self.playing(live)
            && !self.playing(to)
            && !self.decks[to].cued
            && self.decks[live].duration > 0.0
            && left < self.saved.mix_secs + 40.0
            && !self.stop_after
            && self.saved.repeat != Repeat::One
            && let Some(id) = self.upcoming(true)
        {
            self.history.extend(self.decks[live].entry);
            self.open(ctx, to, id, false);
        }
    }
}
