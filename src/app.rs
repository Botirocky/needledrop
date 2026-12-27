use crate::audio::Engine;
use crate::dsp::{curve_db, BANDS, GAIN_RANGE};
use crate::library::{self, Track};
use crate::spectrum::{freq_to_x, x_to_freq, Spectrum, BARS};
use crate::theme::*;
use crate::widgets::*;
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CursorIcon, Frame, Id, Key, Layout, Margin, Mesh, Panel, Pos2, Rect,
    RichText, ScrollArea, Sense, Shape, Stroke, StrokeKind, TextureHandle, Ui, WidgetInfo, Role,
};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};

const PRESETS: [(&str, [f32; 10]); 8] = [
    ("Lapos", [0.0; 10]),
    ("Basszus", [6.0, 5.5, 4.0, 1.5, 0.0, 0.0, 0.0, 0.5, 1.0, 1.0]),
    ("Ének", [-2.0, -1.5, -1.0, 0.5, 2.0, 3.0, 3.5, 2.5, 1.0, 0.0]),
    ("Rock", [4.0, 3.0, 1.5, -0.5, -1.0, 0.5, 2.0, 3.0, 3.5, 3.0]),
    ("Elektronika", [5.0, 4.5, 2.0, 0.0, -1.5, 0.5, 1.0, 2.5, 4.0, 4.5]),
    ("Akusztikus", [2.0, 2.0, 1.5, 0.5, 1.0, 1.0, 2.0, 2.5, 2.0, 1.5]),
    ("Halk éjszaka", [5.0, 4.0, 2.5, 0.5, 0.0, 0.0, 0.5, 1.5, 3.0, 4.0]),
    ("Fejhallgató", [2.5, 3.0, 1.5, 0.0, -0.5, 0.0, -1.0, 0.5, -1.5, 2.0]),
];

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
enum Repeat {
    Off,
    All,
    One,
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Saved {
    paths: Vec<PathBuf>,
    current: Option<usize>,
    gains: [f32; 10],
    preamp: f32,
    width: f32,
    limiter: bool,
    volume: f32,
    shuffle: bool,
    repeat: Repeat,
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            paths: Vec::new(),
            current: None,
            gains: [0.0; 10],
            preamp: 0.0,
            width: 1.0,
            limiter: true,
            volume: 0.8,
            shuffle: false,
            repeat: Repeat::Off,
        }
    }
}

enum Msg {
    Pick(Vec<PathBuf>, bool),
    Tracks(u64, Vec<Track>, bool),
}

pub struct Zengo {
    engine: Option<Engine>,
    error: Option<String>,
    tracks: Vec<Track>,
    current: Option<usize>,
    duration: f32,
    cover: Option<TextureHandle>,
    spectrum: Spectrum,
    saved: Saved,
    bypass: bool,
    history: Vec<usize>,
    seed: u64,
    seeking: Option<f32>,
    generation: u64,
    reading: usize,
    controls_height: f32,
    resume: f32,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

fn clock(secs: f32) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn signed(v: f32) -> String {
    if v.abs() < 0.05 {
        "0".into()
    } else {
        format!("{v:+.1}").replace('.', ",").replace('-', "−")
    }
}

fn hz(f: f32) -> String {
    if f >= 1000.0 { format!("{}k", f / 1000.0) } else { format!("{f}") }
}

fn tuned(mut engine: Engine, saved: &Saved) -> Engine {
    for (i, g) in saved.gains.iter().enumerate() {
        engine.shared.set_gain(i, *g);
    }
    engine.shared.set_preamp(saved.preamp);
    engine.shared.set_width(saved.width);
    engine.shared.set_limiter(saved.limiter);
    engine.set_volume(saved.volume);
    engine
}

impl Zengo {
    pub fn new(cc: &eframe::CreationContext<'_>, args: Vec<PathBuf>) -> Self {
        let saved = cc.storage.and_then(|s| eframe::get_value(s, eframe::APP_KEY)).unwrap_or_default();
        Self::build(&cc.egui_ctx, saved, Engine::new(), args)
    }

    fn build(ctx: &egui::Context, mut saved: Saved, engine: Result<Engine, String>, args: Vec<PathBuf>) -> Self {
        install(ctx);
        let (engine, error) = match engine {
            Ok(e) => (Some(tuned(e, &saved)), None),
            Err(e) => (None, Some(e)),
        };
        let (tx, rx) = channel();
        let restore = std::mem::take(&mut saved.paths);
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_nanos() as u64)
            | 1;
        let mut app = Self {
            engine,
            error,
            tracks: Vec::new(),
            current: None,
            duration: 0.0,
            cover: None,
            spectrum: Spectrum::new(),
            saved,
            bypass: false,
            history: Vec::new(),
            seed,
            seeking: None,
            generation: 0,
            reading: 0,
            controls_height: 96.0,
            resume: 0.0,
            tx,
            rx,
        };
        if args.is_empty() {
            app.saved.current = app.saved.current.filter(|&i| i < restore.len());
            app.add(ctx, restore, false);
        } else {
            app.saved.current = None;
            app.add(ctx, args, true);
        }
        app
    }

    fn add(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>, play: bool) {
        if paths.is_empty() {
            return;
        }
        self.reading += 1;
        let (tx, ctx, generation) = (self.tx.clone(), ctx.clone(), self.generation);
        std::thread::spawn(move || {
            let tracks = library::collect(paths).into_iter().map(Track::read).collect();
            let _ = tx.send(Msg::Tracks(generation, tracks, play));
            ctx.request_repaint();
        });
    }

    fn pick(&self, ctx: &egui::Context, folder: bool) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let dialog = rfd::FileDialog::new();
            let paths = if folder {
                dialog.set_title("Zenemappa megnyitása").pick_folders()
            } else {
                dialog.set_title("Zenék megnyitása").add_filter("Zene", library::extensions()).pick_files()
            };
            if let Some(paths) = paths {
                let _ = tx.send(Msg::Pick(paths, true));
                ctx.request_repaint();
            }
        });
    }

    fn receive(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Pick(paths, play) => self.add(ctx, paths, play),
                Msg::Tracks(generation, tracks, play) => {
                    self.reading = self.reading.saturating_sub(1);
                    if generation != self.generation {
                        continue;
                    }
                    let first = self.tracks.len();
                    if tracks.is_empty() && play {
                        self.error = Some("Nem találtam lejátszható zenét a kiválasztott helyen".into());
                    }
                    self.tracks.extend(tracks);
                    if self.tracks.len() > first && self.current.is_none() {
                        let i = if play { first } else { self.saved.current.unwrap_or(first) };
                        self.open(ctx, i.min(self.tracks.len() - 1), play);
                    }
                }
            }
        }
    }

    fn open(&mut self, ctx: &egui::Context, index: usize, play: bool) {
        let Some(track) = self.tracks.get(index) else { return };
        self.current = Some(index);
        self.seeking = None;
        self.resume = 0.0;
        self.error = None;
        self.duration = track.seconds.unwrap_or(0.0);
        self.cover = library::cover(&track.path)
            .and_then(|bytes| image::load_from_memory(&bytes).ok())
            .map(|img| {
                let img = img.resize_to_fill(384, 384, image::imageops::FilterType::Triangle).into_rgba8();
                let pixels = egui::ColorImage::from_rgba_unmultiplied([384, 384], img.as_raw());
                ctx.load_texture("cover", pixels, egui::TextureOptions::LINEAR)
            });
        if self.engine.is_none() {
            match Engine::new() {
                Ok(e) => self.engine = Some(tuned(e, &self.saved)),
                Err(e) => self.error = Some(e),
            }
        }
        if let Some(engine) = &mut self.engine {
            match engine.load(&track.path, play) {
                Ok(d) => {
                    if let Some(d) = d.filter(|_| self.duration <= 0.0) {
                        self.duration = d.as_secs_f32();
                    }
                }
                Err(e) => {
                    engine.stop();
                    self.error = Some(format!("{}: {e}", track.title));
                }
            }
        }
    }

    fn random(&mut self, n: usize) -> usize {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed % n as u64) as usize
    }

    fn step(&mut self, ctx: &egui::Context, forward: bool, auto: bool) {
        let Some(i) = self.current.filter(|_| !self.tracks.is_empty()) else { return };
        let n = self.tracks.len();
        if auto && self.saved.repeat == Repeat::One {
            return self.open(ctx, i, true);
        }
        if !forward {
            if self.engine.as_ref().is_some_and(|e| e.position() > 3.0) {
                return self.seek(0.0);
            }
            let prev = self.history.pop().filter(|&p| p < n).unwrap_or(if i == 0 { n - 1 } else { i - 1 });
            return self.open(ctx, prev, true);
        }
        let next = if self.saved.shuffle && n > 1 {
            (i + 1 + self.random(n - 1)) % n
        } else if i + 1 < n {
            i + 1
        } else if auto && self.saved.repeat == Repeat::Off {
            return self.open(ctx, i, false);
        } else {
            0
        };
        self.history.push(i);
        self.open(ctx, next, true);
    }

    fn seek(&mut self, secs: f32) {
        if let Some(e) = &self.engine
            && let Err(e) = e.seek(secs.min((self.duration - 0.2).max(0.0)))
        {
            self.error = Some(e);
        }
    }

    fn toggle(&mut self, ctx: &egui::Context) {
        match &self.engine {
            Some(e) if e.loaded() => e.toggle(),
            _ => {
                if let Some(i) = self.current.or((!self.tracks.is_empty()).then_some(0)) {
                    let resume = self.resume;
                    self.open(ctx, i, true);
                    if resume > 0.0 && self.engine.is_some() {
                        self.seek(resume);
                    } else {
                        self.resume = resume;
                    }
                }
            }
        }
    }

    fn reconnect(&mut self, ctx: &egui::Context) {
        let Some(old) = self.engine.take_if(|e| e.lost()) else { return };
        let (pos, playing) = (old.position(), old.playing());
        drop(old);
        if let Some(i) = self.current {
            self.open(ctx, i, playing);
            if self.engine.is_some() {
                self.seek(pos);
            } else {
                self.resume = pos;
            }
        }
    }

    fn clear(&mut self) {
        self.generation += 1;
        self.tracks.clear();
        self.history.clear();
        self.current = None;
        self.cover = None;
        self.duration = 0.0;
        self.error = None;
        if let Some(e) = &mut self.engine {
            e.stop();
        }
    }

    fn remove(&mut self, index: usize) {
        self.tracks.remove(index);
        self.history.clear();
        match self.current {
            Some(c) if c == index => {
                self.current = None;
                self.cover = None;
                self.duration = 0.0;
                if let Some(e) = &mut self.engine {
                    e.stop();
                }
            }
            Some(c) if c > index => self.current = Some(c - 1),
            _ => {}
        }
    }

    fn set_gain(&mut self, band: usize, gain: f32) {
        let gain = (gain * 10.0).round() / 10.0;
        self.saved.gains[band] = gain.clamp(-GAIN_RANGE, GAIN_RANGE);
        if let Some(e) = &self.engine {
            e.shared.set_gain(band, self.saved.gains[band]);
        }
    }

    fn set_volume(&mut self, v: f32) {
        self.saved.volume = v.clamp(0.0, 1.0);
        if let Some(e) = &mut self.engine {
            e.set_volume(self.saved.volume);
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        let hit = |k: Key| ctx.input(|i| i.key_pressed(k));
        if hit(Key::Space) {
            self.toggle(ctx);
        }
        if hit(Key::N) {
            self.step(ctx, true, false);
        }
        if hit(Key::P) {
            self.step(ctx, false, false);
        }
        let pos = self.engine.as_ref().map_or(0.0, |e| e.position());
        if hit(Key::ArrowRight) {
            self.seek(pos + 5.0);
        }
        if hit(Key::ArrowLeft) {
            self.seek(pos - 5.0);
        }
        if hit(Key::ArrowUp) {
            self.set_volume(self.saved.volume + 0.05);
        }
        if hit(Key::ArrowDown) {
            self.set_volume(self.saved.volume - 0.05);
        }
        if hit(Key::B) {
            self.bypass = !self.bypass;
        }
    }

    fn playlist(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
            mark(ui.painter(), rect);
            ui.label(RichText::new("Zengő").font(medium(22.0)));
        });
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            if text_button(ui, Some(Icon::File), "Fájlok", false).clicked() {
                self.pick(ui.ctx(), false);
            }
            if text_button(ui, Some(Icon::Folder), "Mappa", false).clicked() {
                self.pick(ui.ctx(), true);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !self.tracks.is_empty() && icon_button(ui, Icon::Trash, "Lista ürítése", false).clicked() {
                    self.clear();
                }
            });
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Lejátszási lista").font(body(13.0)).color(SECOND));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let text = if self.reading > 0 { "beolvasás".into() } else { format!("{} szám", self.tracks.len()) };
                ui.label(RichText::new(text).font(body(13.0)).color(MUTED));
            });
        });
        let (mut open, mut remove) = (None, None);
        let playing = self.engine.as_ref().is_some_and(|e| e.playing());
        ui.spacing_mut().item_spacing.y = 4.0;
        ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, 48.0, self.tracks.len(), |ui, range| {
            for i in range {
                let t = &self.tracks[i];
                let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::click());
                let active = self.current == Some(i);
                r.widget_info(|| WidgetInfo::selected(Role::Button, true, active, &t.title));
                let p = ui.painter_at(rect);
                if active || r.hovered() || r.has_focus() {
                    p.rect_filled(rect, 8.0, if active { RAISED } else { RAISED.gamma_multiply(0.6) });
                }
                if active || r.has_focus() {
                    let s = if r.has_focus() { Stroke::new(1.5, AMBER) } else { hairline() };
                    p.rect_stroke(rect, 8.0, s, StrokeKind::Inside);
                }
                let time = t.seconds.map(clock).unwrap_or_default();
                let right = p.text(
                    pos2(rect.right() - 12.0, rect.center().y),
                    Align2::RIGHT_CENTER,
                    time,
                    mono(12.0),
                    MUTED,
                );
                if active {
                    p.circle_filled(pos2(rect.left() + 12.0, rect.center().y), 3.0, if playing { AMBER } else { MUTED });
                }
                let left = rect.left() + 24.0;
                let line = |text: &str, font, color, y: f32| {
                    let mut job = egui::text::LayoutJob::simple_singleline(text.into(), font, color);
                    job.wrap = egui::text::TextWrapping::truncate_at_width(right.left() - 12.0 - left);
                    let g = ui.painter().layout_job(job);
                    p.galley(pos2(left, y - g.size().y / 2.0), g, color);
                };
                if t.artist.is_empty() {
                    line(&t.title, body(15.0), TEXT, rect.center().y);
                } else {
                    line(&t.title, body(15.0), TEXT, rect.top() + 16.0);
                    line(&t.artist, body(13.0), MUTED, rect.top() + 34.0);
                }
                if r.clicked() {
                    open = Some(i);
                }
                r.on_hover_cursor(CursorIcon::PointingHand).context_menu(|ui| {
                    if ui.button("Eltávolítás a listából").clicked() {
                        remove = Some(i);
                        ui.close();
                    }
                });
            }
        });
        if let Some(i) = open {
            if let Some(c) = self.current.filter(|&c| c != i) {
                self.history.push(c);
            }
            self.open(ui.ctx(), i, true);
        }
        if let Some(i) = remove {
            self.remove(i);
        }
    }

    fn header(&mut self, ui: &mut Ui) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 136.0), Sense::hover());
        let art = Rect::from_min_size(rect.min, vec2(136.0, 136.0));
        match &self.cover {
            Some(tex) => {
                egui::Image::new(tex).corner_radius(12.0).paint_at(ui, art);
            }
            None => record(ui.painter(), art),
        }
        let meter = vec2(148.0, 104.0);
        let right = Rect::from_min_size(pos2(rect.right() - meter.x, rect.center().y - meter.y / 2.0), meter);
        let left = right.translate(vec2(-meter.x - 12.0, 0.0));
        let x = art.right() + 24.0;
        let meters = left.left() - x > 180.0;
        if meters {
            vu_meter(ui.painter(), left, self.spectrum.vu[0], "Bal");
            vu_meter(ui.painter(), right, self.spectrum.vu[1], "Jobb");
        }
        let edge = if meters { left.left() - 24.0 } else { rect.right() };
        let width = (edge - x).max(40.0);
        let track = self.current.and_then(|i| self.tracks.get(i));
        let (title, artist, album) = match track {
            Some(t) => (t.title.as_str(), t.artist.as_str(), t.album.as_str()),
            None => ("Nincs betöltött zene", "Húzz ide fájlokat vagy egy mappát", ""),
        };
        let mut rows = vec![(title, medium(30.0), TEXT, 2)];
        if !artist.is_empty() {
            rows.push((artist, body(17.0), SECOND, 1));
        }
        if !album.is_empty() {
            rows.push((album, body(14.0), MUTED, 1));
        }
        let galleys: Vec<_> = rows
            .into_iter()
            .map(|(text, font, color, lines)| {
                let mut job = egui::text::LayoutJob::simple(text.into(), font, color, width);
                job.wrap.max_rows = lines;
                job.wrap.break_anywhere = false;
                (ui.painter().layout_job(job), color)
            })
            .collect();
        let total: f32 = galleys.iter().map(|(g, _)| g.size().y + 4.0).sum::<f32>() - 4.0;
        let mut y = rect.center().y - total / 2.0;
        for (g, color) in galleys {
            let h = g.size().y;
            ui.painter().galley(pos2(x, y), g, color);
            y += h + 4.0;
        }
    }

    fn equalizer(&mut self, ui: &mut Ui, height: f32) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let p = ui.painter().clone();
        p.rect(rect, 14.0, PANEL, hairline(), StrokeKind::Inside);
        let plot = Rect::from_min_max(rect.min + vec2(48.0, 20.0), rect.max - vec2(24.0, 52.0));
        let x_of = |f: f32| egui::lerp(plot.x_range(), freq_to_x(f));
        let y_of = |db: f32| egui::remap(db, -GAIN_RANGE - 2.0..=GAIN_RANGE + 2.0, plot.bottom()..=plot.top());

        for db in [-12.0, -6.0, 0.0, 6.0, 12.0] {
            let y = y_of(db).round() + 0.5;
            let alpha = if db == 0.0 { 40 } else { 14 };
            p.line_segment(
                [pos2(plot.left(), y), pos2(plot.right(), y)],
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(236, 232, 225, alpha)),
            );
            let text = if db == 0.0 { "0 dB".into() } else { signed(db).replace(",0", "") };
            p.text(pos2(plot.left() - 8.0, y), Align2::RIGHT_CENTER, text, mono(11.0), MUTED);
        }

        let slot = plot.width() / BARS as f32;
        for i in 0..BARS {
            let x = plot.left() + slot * i as f32;
            let level = self.spectrum.level[i];
            let h = level * plot.height();
            if h > 1.0 {
                let bar = Rect::from_min_max(pos2(x + 1.0, plot.bottom() - h), pos2(x + slot - 1.0, plot.bottom()));
                p.rect_filled(bar, 1.0, mix(Color32::from_rgb(52, 50, 48), Color32::from_rgb(138, 130, 118), level));
            }
            let peak = self.spectrum.peak[i];
            if peak > 0.02 {
                let y = plot.bottom() - peak * plot.height();
                p.line_segment([pos2(x + 1.0, y), pos2(x + slot - 1.0, y)], Stroke::new(1.5, MUTED));
            }
        }

        let accent = if self.bypass { MUTED } else { AMBER };
        let steps = 240;
        let curve: Vec<Pos2> = (0..=steps)
            .map(|i| {
                let t = i as f32 / steps as f32;
                let db = curve_db(&self.saved.gains, x_to_freq(t) as f64) as f32;
                pos2(egui::lerp(plot.x_range(), t), y_of(db.clamp(-GAIN_RANGE - 2.0, GAIN_RANGE + 2.0)))
            })
            .collect();
        let mut fill = Mesh::default();
        let tint = accent.gamma_multiply(0.14);
        for (i, c) in curve.iter().enumerate() {
            fill.colored_vertex(*c, tint);
            fill.colored_vertex(pos2(c.x, y_of(0.0)), tint);
            if i > 0 {
                let n = i as u32 * 2;
                fill.add_triangle(n - 2, n - 1, n);
                fill.add_triangle(n - 1, n, n + 1);
            }
        }
        p.add(Shape::mesh(fill));
        p.add(Shape::line(curve, Stroke::new(2.5, accent)));

        for i in 0..BANDS.len() {
            let x = x_of(BANDS[i]);
            let reach = (plot.width() * freq_to_x(BANDS[1])).min(plot.width() / 10.0) - 4.0;
            let zone = Rect::from_x_y_ranges(x - reach / 2.0..=x + reach / 2.0, plot.top()..=rect.bottom() - 4.0);
            let r = ui.interact(zone, Id::unique(("band", i)), Sense::click_and_drag());
            let mut gain = self.saved.gains[i];
            if (r.dragged() || r.clicked())
                && let Some(at) = r.interact_pointer_pos()
            {
                gain = egui::remap(at.y, plot.bottom()..=plot.top(), -GAIN_RANGE - 2.0..=GAIN_RANGE + 2.0);
                if gain.abs() < 0.35 {
                    gain = 0.0;
                }
            }
            if r.double_clicked() || r.secondary_clicked() {
                gain = 0.0;
            }
            if r.hovered() {
                let wheel = ui.input(|inp| inp.smooth_scroll_delta().y);
                gain += wheel * 0.03;
            }
            if r.has_focus() {
                ui.memory_mut(|m| {
                    m.set_focus_lock_filter(r.id, egui::EventFilter { vertical_arrows: true, ..Default::default() })
                });
                ui.input(|inp| {
                    gain += 0.5 * (inp.num_presses(Key::ArrowUp) as f32 - inp.num_presses(Key::ArrowDown) as f32);
                });
            }
            if gain != self.saved.gains[i] {
                self.set_gain(i, gain);
            }
            let gain = self.saved.gains[i];
            r.widget_info(|| WidgetInfo::slider(true, gain as f64, format!("{} Hz", hz(BANDS[i]))));
            let hot = ui.ctx().animate_bool(r.id, r.hovered() || r.dragged() || r.has_focus());
            let node = pos2(x, y_of(gain));
            p.circle(node, 6.0 + 2.0 * hot, mix(PANEL, accent, hot), Stroke::new(2.5, accent));
            if r.has_focus() {
                p.circle_stroke(node, 12.0, Stroke::new(1.5, TEXT));
            }
            let color = if gain.abs() < 0.05 { MUTED } else { TEXT };
            p.text(pos2(x, rect.bottom() - 34.0), Align2::CENTER_CENTER, signed(gain), mono(13.0), mix(color, TEXT, hot));
            p.text(pos2(x, rect.bottom() - 16.0), Align2::CENTER_CENTER, hz(BANDS[i]), mono(11.0), MUTED);
            r.on_hover_cursor(CursorIcon::ResizeVertical);
        }
        p.text(pos2(plot.left() - 8.0, rect.bottom() - 16.0), Align2::RIGHT_CENTER, "Hz", mono(11.0), MUTED);
    }

    fn controls(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            for (name, gains) in PRESETS {
                let selected = self.saved.gains == gains;
                if text_button(ui, None, name, selected).clicked() {
                    for (i, g) in gains.into_iter().enumerate() {
                        self.set_gain(i, g);
                    }
                }
            }
        });
        ui.add_space(8.0);
        let narrow = ui.available_width() < 830.0;
        let width = if narrow { ((ui.available_width() - 320.0) / 2.0).clamp(80.0, 180.0) } else { 150.0 };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            self.faders(ui, width);
            if !narrow {
                self.switches(ui);
            }
        });
        if narrow {
            ui.horizontal(|ui| self.switches(ui));
        }
    }

    fn faders(&mut self, ui: &mut Ui, width: f32) {
        let cell = |ui: &mut Ui, text: &str, w: Option<f32>, font, color| {
            let g = ui.painter().layout_no_wrap(text.into(), font, color);
            let (rect, _) = ui.allocate_exact_size(vec2(w.unwrap_or(g.size().x), 32.0), Sense::hover());
            ui.painter().galley(pos2(rect.left(), rect.center().y - g.size().y / 2.0), g, color);
        };
        cell(ui, "Előerősítés", None, body(14.0), SECOND);
        let fader = Fader { label: "Előerősítés", min: -12.0, max: 12.0, rest: Some(0.0), step: 0.5, ticks: 13, width };
        if fader.show(ui, &mut self.saved.preamp).changed()
            && let Some(e) = &self.engine
        {
            e.shared.set_preamp(self.saved.preamp);
        }
        cell(ui, &format!("{} dB", signed(self.saved.preamp)), Some(64.0), mono(13.0), TEXT);
        cell(ui, "Tér", None, body(14.0), SECOND);
        let fader = Fader { label: "Sztereó szélesség", min: 0.0, max: 2.0, rest: Some(1.0), step: 0.05, ticks: 11, width };
        if fader.show(ui, &mut self.saved.width).on_hover_text("Sztereó szélesség: 0% mono, 100% eredeti").changed()
            && let Some(e) = &self.engine
        {
            e.shared.set_width(self.saved.width);
        }
        cell(ui, &format!("{:.0}%", self.saved.width * 100.0), Some(44.0), mono(13.0), TEXT);
    }

    fn switches(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.x = 20.0;
        if switch(ui, &mut self.saved.limiter, "Limiter", "Megfogja a csúcsokat, hogy kiemelésnél se torzítson").changed()
            && let Some(e) = &self.engine
        {
            e.shared.set_limiter(self.saved.limiter);
        }
        switch(ui, &mut self.bypass, "Eredeti hang", "Összehasonlítás: minden feldolgozás kikapcsolva (B)");
    }

    fn transport(&mut self, ui: &mut Ui) {
        ui.horizontal_centered(|ui| {
            let ctx = ui.ctx().clone();
            if icon_button(ui, Icon::Prev, "Előző (P)", false).clicked() {
                self.step(&ctx, false, false);
            }
            if play_button(ui, self.engine.as_ref().is_some_and(|e| e.playing())).clicked() {
                self.toggle(&ctx);
            }
            if icon_button(ui, Icon::Next, "Következő (N)", false).clicked() {
                self.step(&ctx, true, false);
            }
            ui.add_space(12.0);
            let time = |ui: &mut Ui, secs: f32, align: Align2| {
                let (rect, _) = ui.allocate_exact_size(vec2(56.0, 32.0), Sense::hover());
                ui.painter().text(align.pos_in_rect(&rect), align, clock(secs), mono(13.0), SECOND);
            };
            let mut pos =
                self.seeking.unwrap_or_else(|| self.engine.as_ref().map_or(0.0, |e| e.position())).min(self.duration.max(0.0));
            time(ui, pos, Align2::RIGHT_CENTER);
            let width = (ui.available_width() - 56.0 - 2.0 * 36.0 - 36.0 - 112.0 - 6.0 * 8.0 - 12.0).max(80.0);
            let fader = Fader {
                label: "Pozíció",
                min: 0.0,
                max: self.duration.max(0.1),
                rest: None,
                step: 5.0,
                ticks: 41,
                width,
            };
            ui.add_enabled_ui(self.current.is_some(), |ui| {
                let r = fader.show(ui, &mut pos);
                if r.dragged() {
                    self.seeking = Some(pos);
                } else if r.changed() || r.drag_stopped() {
                    let target = self.seeking.take().unwrap_or(pos);
                    self.seek(target);
                }
            });
            time(ui, self.duration, Align2::LEFT_CENTER);
            if icon_button(ui, Icon::Shuffle, "Véletlen sorrend", self.saved.shuffle).clicked() {
                self.saved.shuffle = !self.saved.shuffle;
            }
            let (icon, label) = match self.saved.repeat {
                Repeat::Off => (Icon::Repeat, "Ismétlés kikapcsolva"),
                Repeat::All => (Icon::Repeat, "Teljes lista ismétlése"),
                Repeat::One => (Icon::RepeatOne, "Egy szám ismétlése"),
            };
            if icon_button(ui, icon, label, self.saved.repeat != Repeat::Off).clicked() {
                self.saved.repeat = match self.saved.repeat {
                    Repeat::Off => Repeat::All,
                    Repeat::All => Repeat::One,
                    Repeat::One => Repeat::Off,
                };
            }
            ui.add_space(12.0);
            let (rect, _) = ui.allocate_exact_size(vec2(24.0, 32.0), Sense::hover());
            paint_icon(ui.painter(), rect.center(), Icon::Speaker, SECOND);
            let mut v = self.saved.volume;
            let fader = Fader { label: "Hangerő", min: 0.0, max: 1.0, rest: None, step: 0.05, ticks: 11, width: 112.0 };
            if fader.show(ui, &mut v).on_hover_text(format!("Hangerő: {:.0}%", v * 100.0)).changed() {
                self.set_volume(v);
            }
        });
    }
}

impl eframe::App for Zengo {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.receive(ctx);
        self.reconnect(ctx);
        if self.engine.as_ref().is_some_and(|e| e.finished()) {
            self.step(ctx, true, true);
        }
        let playing = self.engine.as_ref().is_some_and(|e| e.playing());
        if let Some(e) = &self.engine {
            e.shared.set_bypass_if_changed(self.bypass);
            let dt = ctx.input(|i| i.stable_dt).min(0.1);
            let rate = e.shared.rate.load(std::sync::atomic::Ordering::Relaxed) as f32;
            let tap = playing.then(|| e.shared.tap.lock().ok()).flatten();
            self.spectrum.update(tap.as_deref(), rate, dt);
        }
        if playing || self.spectrum.moving() {
            ctx.request_repaint();
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let dropped: Vec<PathBuf> =
            ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        self.add(&ctx, dropped, true);
        self.keys(&ctx);
        let narrow = ctx.content_rect().width() < 1100.0;
        let panel = |m: Margin| Frame::new().fill(PANEL).inner_margin(m);
        Panel::bottom("transport")
            .exact_size(80.0)
            .resizable(false)
            .frame(panel(Margin::symmetric(24, 8)))
            .show(ui, |ui| self.transport(ui));
        Panel::left("playlist")
            .exact_size(if narrow { 248.0 } else { 296.0 })
            .resizable(false)
            .frame(panel(Margin { left: 16, right: 12, top: 16, bottom: 0 }))
            .show(ui, |ui| self.playlist(ui));
        egui::CentralPanel::no_frame().frame(Frame::new().fill(BG).inner_margin(24)).show(ui, |ui| {
            self.header(ui);
            ui.add_space(12.0);
            let error = if self.error.is_some() { 32.0 } else { 0.0 };
            self.equalizer(ui, (ui.available_height() - self.controls_height - error - 24.0).max(200.0));
            ui.add_space(8.0);
            let measured = ui.scope(|ui| self.controls(ui)).response.rect.height();
            if (measured - self.controls_height).abs() > 0.5 {
                self.controls_height = measured;
                ui.ctx().request_repaint();
            }
            if let Some(e) = &self.error {
                ui.label(RichText::new(e).font(body(14.0)).color(ERROR));
            }
        });
        if ui.ctx().input(|i| !i.raw.hovered_files.is_empty()) {
            let rect = ui.ctx().content_rect();
            let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::unique("drop")));
            p.rect_filled(rect, 0.0, BG.gamma_multiply(0.88));
            p.text(rect.center(), Align2::CENTER_CENTER, "Engedd el, és már szól is", medium(30.0), TEXT);
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.saved.paths = self.tracks.iter().map(|t| t.path.clone()).collect();
        self.saved.current = self.current;
        eframe::set_value(storage, eframe::APP_KEY, &self.saved);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Event, Modifiers, PointerButton, RawInput};

    fn frame(ctx: &egui::Context, app: &mut Zengo, size: egui::Vec2, events: Vec<Event>) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            events,
            focused: true,
            ..Default::default()
        };
        let mut host = eframe::Frame::_new_kittest();
        ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut host)).textures_delta.clear();
    }

    fn press(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
    }

    fn setup() -> (egui::Context, Zengo) {
        let ctx = egui::Context::default();
        let app = Zengo::build(&ctx, Saved::default(), Err("teszt".into()), Vec::new());
        (ctx, app)
    }

    #[test]
    fn dragging_a_node_changes_only_that_band() {
        let (ctx, mut app) = setup();
        let size = vec2(1240.0, 800.0);
        for _ in 0..3 {
            frame(&ctx, &mut app, size, vec![]);
        }
        let zone = ctx.read_response(Id::unique(("band", 3usize))).unwrap().rect;
        let (from, to) = (zone.center(), pos2(zone.center().x, zone.top() + 40.0));
        frame(&ctx, &mut app, size, vec![Event::PointerMoved(from)]);
        frame(&ctx, &mut app, size, vec![press(from, true)]);
        frame(&ctx, &mut app, size, vec![Event::PointerMoved(to)]);
        frame(&ctx, &mut app, size, vec![press(to, false)]);
        assert!(app.saved.gains[3] > 6.0, "{:?}", app.saved.gains);
        assert!(app.saved.gains.iter().enumerate().all(|(i, g)| i == 3 || *g == 0.0));
    }

    #[test]
    fn every_window_size_lays_out() {
        let (ctx, mut app) = setup();
        for size in [vec2(640.0, 480.0), vec2(960.0, 1036.0), vec2(1240.0, 800.0), vec2(2560.0, 1440.0)] {
            for _ in 0..3 {
                frame(&ctx, &mut app, size, vec![]);
            }
        }
    }

    #[test]
    fn playlist_follows_repeat_and_removal() {
        let (ctx, mut app) = setup();
        app.tracks = (0..3).map(|i| Track::read(PathBuf::from(format!("/nincs/{i}.mp3")))).collect();
        app.open(&ctx, 2, true);
        app.step(&ctx, true, true);
        assert_eq!(app.current, Some(2));
        app.saved.repeat = Repeat::All;
        app.step(&ctx, true, true);
        assert_eq!(app.current, Some(0));
        app.step(&ctx, false, false);
        assert_eq!(app.current, Some(2));
        app.remove(0);
        assert_eq!(app.current, Some(1));
        app.remove(1);
        assert_eq!(app.current, None);
    }

    #[test]
    fn numbers_read_hungarian() {
        assert_eq!(signed(-2.5), "−2,5");
        assert_eq!(signed(3.0), "+3,0");
        assert_eq!(clock(3725.0), "1:02:05");
    }
}
