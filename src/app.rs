use crate::analysis::{analyze, Analysis};
use crate::audio::Engine;
use crate::deck::{crossfade, Param};
use crate::dsp::{curve_db, BANDS, GAIN_RANGE};
use crate::library::{self, Track};
use crate::spectrum::{freq_to_x, x_to_freq, Spectrum, BARS};
use crate::theme::*;
use crate::widgets::*;
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CursorIcon, Frame, Id, Key, Layout, Margin, Mesh, Panel, Pos2, Rect,
    RichText, Role, ScrollArea, Sense, Shape, Stroke, StrokeKind, TextureHandle, Ui, UiBuilder, WidgetInfo,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Instant;

const NAMES: [&str; 2] = ["A", "B"];
const LOOPS: [f32; 6] = [0.5, 1.0, 2.0, 4.0, 8.0, 16.0];
const STRIP: f32 = 196.0;
const CENTER: f32 = 232.0;
const CENTER_MAX: f32 = 420.0;
const MASTER: f32 = 268.0;
const CONSOLE: f32 = 304.0;
const GAP: f32 = 12.0;

const PRESETS: [(&str, [f32; 10]); 8] = [
    ("Flat", [0.0; 10]),
    ("Bass", [6.0, 5.5, 4.0, 1.5, 0.0, 0.0, 0.0, 0.5, 1.0, 1.0]),
    ("Vocal", [-2.0, -1.5, -1.0, 0.5, 2.0, 3.0, 3.5, 2.5, 1.0, 0.0]),
    ("Rock", [4.0, 3.0, 1.5, -0.5, -1.0, 0.5, 2.0, 3.0, 3.5, 3.0]),
    ("Electronic", [5.0, 4.5, 2.0, 0.0, -1.5, 0.5, 1.0, 2.5, 4.0, 4.5]),
    ("Acoustic", [2.0, 2.0, 1.5, 0.5, 1.0, 1.0, 2.0, 2.5, 2.0, 1.5]),
    ("Late night", [5.0, 4.0, 2.5, 0.5, 0.0, 0.0, 0.5, 1.5, 3.0, 4.0]),
    ("Headphones", [2.5, 3.0, 1.5, 0.0, -0.5, 0.0, -1.0, 0.5, -1.5, 2.0]),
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
    comp: f32,
    width: f32,
    limiter: bool,
    volume: f32,
    shuffle: bool,
    repeat: Repeat,
    automix: bool,
    mix_secs: f32,
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            paths: Vec::new(),
            current: None,
            gains: [0.0; 10],
            preamp: 0.0,
            comp: 0.0,
            width: 1.0,
            limiter: true,
            volume: 0.8,
            shuffle: false,
            repeat: Repeat::Off,
            automix: false,
            mix_secs: 8.0,
        }
    }
}

enum Msg {
    Pick(Vec<PathBuf>, bool),
    Tracks(u64, Vec<Track>, bool),
    Analyzed(PathBuf, Option<Arc<Analysis>>),
    Record(PathBuf),
}

struct Deck {
    track: Option<Track>,
    index: Option<usize>,
    duration: f32,
    cover: Option<TextureHandle>,
    cues: [Option<f32>; 3],
    loop_beats: usize,
    looping: bool,
    cued: bool,
    seeking: Option<f32>,
    resume: f32,
    trim: f32,
    high: f32,
    mid: f32,
    low: f32,
    filter: f32,
    echo: f32,
    reverb: f32,
    pan: f32,
    fader: f32,
    mute: bool,
    speed: f32,
    meter: [f32; 2],
}

impl Default for Deck {
    fn default() -> Self {
        Self {
            track: None,
            index: None,
            duration: 0.0,
            cover: None,
            cues: [None; 3],
            loop_beats: 3,
            looping: false,
            cued: false,
            seeking: None,
            resume: 0.0,
            trim: 0.0,
            high: 0.0,
            mid: 0.0,
            low: 0.0,
            filter: 0.0,
            echo: 0.0,
            reverb: 0.0,
            pan: 0.0,
            fader: 1.0,
            mute: false,
            speed: 1.0,
            meter: [0.0; 2],
        }
    }
}

struct Mix {
    to: usize,
    t: f32,
}

pub struct Needledrop {
    engine: Option<Engine>,
    error: Option<String>,
    notice: Option<String>,
    tracks: Vec<Track>,
    decks: [Deck; 2],
    live: usize,
    cross: f32,
    mix: Option<Mix>,
    analyses: HashMap<PathBuf, Option<Arc<Analysis>>>,
    spectrum: Spectrum,
    saved: Saved,
    bypass: bool,
    history: Vec<usize>,
    seed: u64,
    generation: u64,
    reading: usize,
    clock: Instant,
    content_height: f32,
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
        format!("{v:+.1}").replace('-', "−")
    }
}

fn hz(f: f32) -> String {
    if f >= 1000.0 { format!("{}k", f / 1000.0) } else { format!("{f}") }
}

fn eq_db(v: f32) -> f32 {
    if v < 0.0 { v * 26.0 } else { v * 9.0 }
}

fn show_eq(v: f32) -> String {
    format!("{} dB", signed(eq_db(v)))
}

fn show_db(v: f32) -> String {
    format!("{} dB", signed(v))
}

fn show_percent(v: f32) -> String {
    format!("{:.0}%", v * 100.0)
}

fn show_filter(v: f32) -> String {
    if v.abs() < 0.02 { "off".into() } else { format!("{} {:.0}", if v < 0.0 { "low" } else { "high" }, v.abs() * 100.0) }
}

fn show_pan(v: f32) -> String {
    if v.abs() < 0.02 { "center".into() } else { format!("{:.0} {}", v.abs() * 100.0, if v < 0.0 { "L" } else { "R" }) }
}

fn inside(ui: &mut Ui, rect: Rect, salt: impl std::hash::Hash + std::fmt::Debug, add: impl FnOnce(&mut Ui)) {
    add(&mut ui.new_child(UiBuilder::new().id_salt(salt).max_rect(rect)));
}

fn tuned(engine: Engine, saved: &Saved) -> Engine {
    for (i, g) in saved.gains.iter().enumerate() {
        engine.shared.set_gain(i, *g);
    }
    engine.shared.set_preamp(saved.preamp);
    engine.shared.set_comp(saved.comp);
    engine.shared.set_width(saved.width);
    engine.shared.set_limiter(saved.limiter);
    engine
}

impl Needledrop {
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
            notice: None,
            tracks: Vec::new(),
            decks: Default::default(),
            live: 0,
            cross: 0.5,
            mix: None,
            analyses: HashMap::new(),
            spectrum: Spectrum::new(),
            saved,
            bypass: false,
            history: Vec::new(),
            seed,
            generation: 0,
            reading: 0,
            clock: Instant::now(),
            content_height: 0.0,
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
                dialog.set_title("Open music folder").pick_folders()
            } else {
                dialog.set_title("Open music").add_filter("Music", library::extensions()).pick_files()
            };
            if let Some(paths) = paths {
                let _ = tx.send(Msg::Pick(paths, true));
                ctx.request_repaint();
            }
        });
    }

    fn toggle_recording(&mut self, ctx: &egui::Context) {
        if let Some(e) = &mut self.engine
            && let Some(result) = e.stop_recording()
        {
            match result {
                Ok(path) => self.notice = Some(format!("Recording saved to {}", path.display())),
                Err(e) => self.error = Some(e),
            }
            return;
        }
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let path = rfd::FileDialog::new()
                .set_title("Record the mix to")
                .set_file_name("mix.wav")
                .add_filter("WAV", &["wav"])
                .save_file();
            if let Some(path) = path {
                let _ = tx.send(Msg::Record(path));
                ctx.request_repaint();
            }
        });
    }

    fn receive(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Pick(paths, play) => self.add(ctx, paths, play),
                Msg::Analyzed(path, result) => {
                    self.analyses.insert(path, result);
                }
                Msg::Record(path) => {
                    self.notice = None;
                    if let Some(e) = &mut self.engine
                        && let Err(e) = e.record(path)
                    {
                        self.error = Some(e);
                    }
                }
                Msg::Tracks(generation, tracks, play) => {
                    self.reading = self.reading.saturating_sub(1);
                    if generation != self.generation {
                        continue;
                    }
                    let first = self.tracks.len();
                    if tracks.is_empty() && play {
                        self.error = Some("No playable music found there".into());
                    }
                    self.tracks.extend(tracks);
                    if self.tracks.len() > first && self.decks[self.live].track.is_none() {
                        let i = if play { first } else { self.saved.current.unwrap_or(first) };
                        self.open(ctx, self.live, i.min(self.tracks.len() - 1), play);
                    }
                }
            }
        }
    }

    fn open(&mut self, ctx: &egui::Context, d: usize, index: usize, play: bool) {
        let Some(track) = self.tracks.get(index).cloned() else { return };
        self.decks[d].index = Some(index);
        self.load(ctx, d, track, play);
    }

    fn load(&mut self, ctx: &egui::Context, d: usize, track: Track, play: bool) {
        self.error = None;
        if self.engine.is_none() {
            match Engine::new() {
                Ok(e) => self.engine = Some(tuned(e, &self.saved)),
                Err(e) => self.error = Some(e),
            }
        }
        if !self.analyses.contains_key(&track.path) {
            self.analyses.insert(track.path.clone(), None);
            let (tx, ctx, path) = (self.tx.clone(), ctx.clone(), track.path.clone());
            std::thread::spawn(move || {
                let result = analyze(&path).map(Arc::new);
                let _ = tx.send(Msg::Analyzed(path, result));
                ctx.request_repaint();
            });
        }
        let deck = &mut self.decks[d];
        deck.duration = track.seconds.unwrap_or(0.0);
        deck.cues = [None; 3];
        deck.looping = false;
        deck.seeking = None;
        deck.resume = 0.0;
        deck.speed = 1.0;
        deck.cued = !play;
        deck.cover = library::cover(&track.path)
            .and_then(|bytes| image::load_from_memory(&bytes).ok())
            .map(|img| {
                let img = img.resize_to_fill(128, 128, image::imageops::FilterType::Triangle).into_rgba8();
                let pixels = egui::ColorImage::from_rgba_unmultiplied([128, 128], img.as_raw());
                ctx.load_texture("cover", pixels, egui::TextureOptions::LINEAR)
            });
        if let Some(engine) = &mut self.engine {
            match engine.load(d, &track.path, play) {
                Ok(length) => {
                    if let Some(length) = length.filter(|_| deck.duration <= 0.0) {
                        deck.duration = length.as_secs_f32();
                    }
                }
                Err(e) => {
                    engine.eject(d);
                    self.error = Some(format!("{}: {e}", track.title));
                }
            }
        }
        deck.track = Some(track);
        self.sync_params();
    }

    fn playing(&self, d: usize) -> bool {
        self.engine.as_ref().is_some_and(|e| e.playing(d))
    }

    fn position(&self, d: usize) -> f32 {
        self.engine.as_ref().map_or(self.decks[d].resume, |e| e.position(d))
    }

    fn random(&mut self, n: usize) -> usize {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed % n as u64) as usize
    }

    fn upcoming(&mut self, auto: bool) -> Option<usize> {
        let n = self.tracks.len();
        if n == 0 {
            return None;
        }
        let Some(i) = self.decks[self.live].index else { return Some(0) };
        if self.saved.shuffle && n > 1 {
            Some((i + 1 + self.random(n - 1)) % n)
        } else if i + 1 < n {
            Some(i + 1)
        } else {
            (!auto || self.saved.repeat == Repeat::All).then_some(0)
        }
    }

    fn next(&mut self, ctx: &egui::Context, auto: bool) {
        let live = self.live;
        let index = self.decks[live].index;
        if auto
            && self.saved.repeat == Repeat::One
            && let Some(i) = index
        {
            return self.open(ctx, live, i, true);
        }
        if let Some(next) = self.upcoming(auto) {
            self.history.extend(index);
            self.open(ctx, live, next, true);
        }
    }

    fn previous(&mut self, ctx: &egui::Context) {
        let n = self.tracks.len();
        if self.position(self.live) > 3.0 || n == 0 {
            return self.seek(self.live, 0.0);
        }
        let i = self.decks[self.live].index.unwrap_or(0);
        let prev = self.history.pop().filter(|&p| p < n).unwrap_or((i + n - 1) % n);
        self.open(ctx, self.live, prev, true);
    }

    fn seek(&mut self, d: usize, secs: f32) {
        if let Some(e) = &self.engine
            && self.decks[d].track.is_some()
        {
            e.seek(d, secs.clamp(0.0, (self.decks[d].duration - 0.2).max(0.0)));
        }
    }

    fn toggle(&mut self, ctx: &egui::Context, d: usize) {
        if self.engine.is_none()
            && let Some(track) = self.decks[d].track.clone()
        {
            let resume = self.decks[d].resume;
            self.load(ctx, d, track, true);
            self.decks[d].resume = resume;
            self.seek(d, resume);
            return;
        }
        if self.decks[d].track.is_none() {
            if let Some(i) = self.upcoming(false) {
                self.open(ctx, d, i, true);
            }
        } else if let Some(e) = &self.engine {
            e.play(d, !e.playing(d));
        }
        self.decks[d].cued = false;
        if !self.playing(1 - d) {
            self.live = d;
            if crossfade(self.cross)[d] < 0.99 {
                self.cross = 0.5;
            }
        }
    }

    fn start_mix(&mut self, ctx: &egui::Context, auto: bool) {
        let to = 1 - self.live;
        if self.mix.is_some() {
            return;
        }
        let ready = self.decks[to].track.is_some() && (self.decks[to].cued || self.playing(to));
        if ready {
            if let Some(e) = &self.engine {
                e.play(to, true);
            }
            self.decks[to].cued = false;
        } else {
            let Some(i) = self.upcoming(auto) else { return };
            self.history.extend(self.decks[self.live].index);
            self.open(ctx, to, i, true);
        }
        self.cross = self.live as f32;
        self.mix = Some(Mix { to, t: 0.0 });
    }

    fn match_tempo(&mut self, d: usize) {
        let (Some(own), Some(other)) = (self.bpm(d), self.bpm(1 - d)) else { return };
        let mut ratio = other * self.decks[1 - d].speed / own;
        while ratio > 1.4 {
            ratio /= 2.0;
        }
        while ratio < 0.7 {
            ratio *= 2.0;
        }
        if (0.75..=1.25).contains(&ratio) {
            self.decks[d].speed = ratio;
        } else {
            self.error = Some("These tempos are too far apart to match".into());
        }
    }

    fn analysis(&self, d: usize) -> Option<&Arc<Analysis>> {
        self.analyses.get(&self.decks[d].track.as_ref()?.path)?.as_ref()
    }

    fn bpm(&self, d: usize) -> Option<f32> {
        self.analysis(d)?.bpm
    }

    fn clear(&mut self) {
        self.generation += 1;
        self.tracks.clear();
        self.history.clear();
        self.decks.iter_mut().for_each(|d| d.index = None);
    }

    fn remove(&mut self, index: usize) {
        self.tracks.remove(index);
        self.history.clear();
        for deck in &mut self.decks {
            deck.index = match deck.index {
                Some(c) if c == index => None,
                Some(c) if c > index => Some(c - 1),
                other => other,
            };
        }
    }

    fn set_gain(&mut self, band: usize, gain: f32) {
        let gain = (gain * 10.0).round() / 10.0;
        self.saved.gains[band] = gain.clamp(-GAIN_RANGE, GAIN_RANGE);
        if let Some(e) = &self.engine {
            e.shared.set_gain(band, self.saved.gains[band]);
        }
    }

    fn sync_params(&mut self) {
        let Some(e) = &self.engine else { return };
        e.shared.set_volume(self.saved.volume * self.saved.volume);
        e.shared.set_bypass_if_changed(self.bypass);
        let cross = crossfade(self.cross);
        for d in 0..2 {
            let deck = &self.decks[d];
            let beat = 60.0 / self.bpm(d).unwrap_or(120.0);
            let mute = if deck.mute { 0.0 } else { 1.0 };
            for (param, value) in [
                (Param::Trim, 10f32.powf(deck.trim / 20.0)),
                (Param::High, eq_db(deck.high)),
                (Param::Mid, eq_db(deck.mid)),
                (Param::Low, eq_db(deck.low)),
                (Param::Filter, deck.filter),
                (Param::Echo, deck.echo),
                (Param::Reverb, deck.reverb),
                (Param::Pan, deck.pan),
                (Param::Fader, deck.fader * deck.fader * mute),
                (Param::Cross, cross[d]),
                (Param::Speed, deck.speed),
                (Param::EchoTime, beat * 0.75 / deck.speed),
                (Param::Loop, if deck.looping { beat * LOOPS[deck.loop_beats] } else { 0.0 }),
            ] {
                e.decks[d].set(param, value);
            }
        }
    }

    fn advance(&mut self, ctx: &egui::Context, dt: f32) {
        let live = self.live;
        let finished = |app: &Self, d: usize| app.engine.as_ref().is_some_and(|e| e.finished(d));
        if let Some(mix) = &mut self.mix {
            mix.t += dt / self.saved.mix_secs.max(0.5);
            let (to, t) = (mix.to, mix.t.min(1.0));
            self.cross = if to == 1 { t } else { 1.0 - t };
            if t >= 1.0 {
                if let Some(e) = &self.engine {
                    e.play(live, false);
                }
                self.live = to;
                self.mix = None;
            }
        } else if finished(self, live) {
            if self.playing(1 - live) {
                self.live = 1 - live;
            } else {
                if crossfade(self.cross)[live] < 0.99 {
                    self.cross = 0.5;
                }
                if self.upcoming(true).is_some() || self.saved.repeat == Repeat::One {
                    self.next(ctx, true);
                }
            }
        } else if self.saved.automix
            && self.saved.repeat != Repeat::One
            && self.playing(live)
            && !self.playing(1 - live)
            && !self.decks[live].looping
            && self.decks[live].duration > self.saved.mix_secs * 2.0
            && (self.decks[live].duration - self.position(live)) / self.decks[live].speed < self.saved.mix_secs
        {
            self.start_mix(ctx, true);
        }
    }

    fn reconnect(&mut self, ctx: &egui::Context) {
        let Some(old) = self.engine.take_if(|e| e.lost()) else { return };
        let state = [0, 1].map(|d| (old.position(d), old.playing(d)));
        drop(old);
        for (d, (pos, playing)) in state.into_iter().enumerate() {
            if let Some(track) = self.decks[d].track.clone() {
                self.load(ctx, d, track, playing);
                self.decks[d].resume = pos;
                self.seek(d, pos);
            }
        }
    }

    fn cue(&mut self, d: usize, slot: usize) {
        match self.decks[d].cues[slot] {
            Some(at) => self.seek(d, at),
            None if self.decks[d].track.is_some() => self.decks[d].cues[slot] = Some(self.position(d)),
            None => {}
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        let hit = |k: Key| ctx.input(|i| i.key_pressed(k));
        let live = self.live;
        if hit(Key::Space) {
            self.toggle(ctx, live);
        }
        if hit(Key::N) {
            self.next(ctx, false);
        }
        if hit(Key::P) {
            self.previous(ctx);
        }
        if hit(Key::M) {
            self.start_mix(ctx, false);
        }
        if hit(Key::L) {
            self.decks[live].looping = !self.decks[live].looping;
        }
        if hit(Key::B) {
            self.bypass = !self.bypass;
        }
        for (slot, key) in [Key::Num1, Key::Num2, Key::Num3].into_iter().enumerate() {
            if hit(key) {
                self.cue(live, slot);
            }
        }
        if hit(Key::ArrowRight) {
            self.seek(live, self.position(live) + 5.0);
        }
        if hit(Key::ArrowLeft) {
            self.seek(live, self.position(live) - 5.0);
        }
        if hit(Key::ArrowUp) {
            self.saved.volume = (self.saved.volume + 0.05).min(1.0);
        }
        if hit(Key::ArrowDown) {
            self.saved.volume = (self.saved.volume - 0.05).max(0.0);
        }
    }

    fn playlist(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
            mark(ui.painter(), rect);
            ui.label(RichText::new("Needledrop").font(medium(22.0)));
        });
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            if text_button(ui, Some(Icon::File), "Files", false).clicked() {
                self.pick(ui.ctx(), false);
            }
            if text_button(ui, Some(Icon::Folder), "Folder", false).clicked() {
                self.pick(ui.ctx(), true);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !self.tracks.is_empty() && icon_button(ui, Icon::Trash, "Clear playlist", false).clicked() {
                    self.clear();
                }
            });
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Playlist").font(body(13.0)).color(SECOND));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let n = self.tracks.len();
                let text = match (self.reading, n) {
                    (0, 1) => "1 track".into(),
                    (0, _) => format!("{n} tracks"),
                    _ => "reading files".into(),
                };
                ui.label(RichText::new(text).font(body(13.0)).color(MUTED));
            });
        });
        let (mut open, mut remove, mut cue) = (None, None, None);
        ui.spacing_mut().item_spacing.y = 4.0;
        ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, 48.0, self.tracks.len(), |ui, range| {
            for i in range {
                let t = &self.tracks[i];
                let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::click());
                let on: Vec<usize> = (0..2).filter(|&d| self.decks[d].index == Some(i)).collect();
                let active = !on.is_empty();
                r.widget_info(|| WidgetInfo::selected(Role::Button, true, active, &t.title));
                let over = ui.rect_contains_pointer(rect);
                let p = ui.painter_at(rect);
                if active || over || r.has_focus() {
                    p.rect_filled(rect, 8.0, if active { RAISED } else { RAISED.gamma_multiply(0.6) });
                }
                if active || r.has_focus() {
                    let s = if r.has_focus() { Stroke::new(1.5, AMBER) } else { hairline() };
                    p.rect_stroke(rect, 8.0, s, StrokeKind::Inside);
                }
                let mut edge = rect.right() - 12.0;
                if over {
                    for d in [1, 0] {
                        let b = Rect::from_min_size(pos2(edge - 28.0, rect.center().y - 14.0), vec2(28.0, 28.0));
                        let hit = ui.interact(b, r.id.with(("load", d)), Sense::click());
                        let hint = format!("Load on deck {}", NAMES[d]);
                        hit.widget_info(|| WidgetInfo::labeled(Role::Button, true, &hint));
                        let fill = if hit.hovered() { TEXT } else { HOVER };
                        p.rect_filled(b, 6.0, fill);
                        let color = if hit.hovered() { BG } else { TEXT };
                        p.text(b.center(), Align2::CENTER_CENTER, NAMES[d], medium(14.0), color);
                        if hit.on_hover_text(hint).clicked() {
                            cue = Some((d, i));
                        }
                        edge -= 32.0;
                    }
                } else {
                    let time = t.seconds.map(clock).unwrap_or_default();
                    edge = p.text(pos2(edge, rect.center().y), Align2::RIGHT_CENTER, time, mono(12.0), MUTED).left();
                }
                for (k, d) in on.iter().enumerate() {
                    let y = rect.center().y + (k as f32 - (on.len() - 1) as f32 / 2.0) * 16.0;
                    let color = if self.playing(*d) { AMBER } else { MUTED };
                    p.text(pos2(rect.left() + 13.0, y), Align2::CENTER_CENTER, NAMES[*d], medium(13.0), color);
                }
                let left = rect.left() + 26.0;
                let line = |text: &str, font, color, y: f32| {
                    let mut job = egui::text::LayoutJob::simple_singleline(text.into(), font, color);
                    job.wrap = egui::text::TextWrapping::truncate_at_width(edge - 8.0 - left);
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
                    if ui.button("Remove from playlist").clicked() {
                        remove = Some(i);
                        ui.close();
                    }
                });
            }
        });
        let ctx = ui.ctx().clone();
        if let Some((d, i)) = cue {
            if self.mix.as_ref().is_some_and(|m| m.to == d) {
                self.mix = None;
            }
            self.open(&ctx, d, i, false);
        } else if let Some(i) = open {
            self.history.extend(self.decks[self.live].index.filter(|&c| c != i));
            self.open(&ctx, self.live, i, true);
            if !self.playing(1 - self.live) {
                self.cross = 0.5;
            }
        }
        if let Some(i) = remove {
            self.remove(i);
        }
    }

    fn deck_panel(&mut self, ui: &mut Ui, rect: Rect, d: usize) {
        let ctx = ui.ctx().clone();
        let p = ui.painter().clone();
        let edge = if self.live == d { Stroke::new(1.0, MUTED) } else { hairline() };
        p.rect(rect, 14.0, PANEL, edge, StrokeKind::Inside);
        let inner = rect.shrink(GAP);
        let art = Rect::from_min_size(inner.min, vec2(44.0, 44.0));
        match &self.decks[d].cover {
            Some(tex) => {
                egui::Image::new(tex).corner_radius(6.0).paint_at(ui, art);
            }
            None => record(&p, art),
        }
        let pos = self.decks[d].seeking.unwrap_or_else(|| self.position(d)).min(self.decks[d].duration);
        let bpm = self.bpm(d).map_or("no BPM".into(), |b| format!("{:.1} BPM", b * self.decks[d].speed));
        let deck = &self.decks[d];
        let (time, tempo) = match &deck.track {
            Some(_) => (format!("{} / {}", clock(pos), clock(deck.duration)), bpm),
            None => (String::new(), String::new()),
        };
        let a = p.text(inner.right_top() + vec2(0.0, 12.0), Align2::RIGHT_CENTER, time, mono(13.0), TEXT);
        let b = p.text(inner.right_top() + vec2(0.0, 32.0), Align2::RIGHT_CENTER, tempo, mono(12.0), MUTED);
        let x = art.right() + 12.0;
        let width = (a.left().min(b.left()) - 12.0 - x).max(20.0);
        let (title, artist) = match &deck.track {
            Some(t) => (t.title.as_str(), t.artist.as_str()),
            None => ("Empty deck", "Drop music or pick from the playlist"),
        };
        for (text, font, color, y) in [(title, medium(18.0), TEXT, 12.0), (artist, body(13.0), SECOND, 33.0)] {
            let mut job = egui::text::LayoutJob::simple_singleline(text.into(), font, color);
            job.wrap = egui::text::TextWrapping::truncate_at_width(width);
            let g = p.layout_job(job);
            p.galley(pos2(x, inner.top() + y - g.size().y / 2.0), g, color);
        }

        let wave = Rect::from_min_max(pos2(inner.left(), inner.top() + 52.0), pos2(inner.right(), inner.top() + 92.0));
        let duration = deck.duration.max(0.1);
        waveform(&p, wave, self.analysis(d).map_or(&[], |a| &a.wave), pos / duration);
        for (i, at) in self.decks[d].cues.iter().enumerate().filter_map(|(i, c)| c.map(|c| (i, c))) {
            let x = wave.left() + wave.width() * at / duration;
            p.line_segment([pos2(x, wave.top()), pos2(x, wave.bottom())], Stroke::new(1.0, AMBER));
            p.text(pos2(x + 4.0, wave.top()), Align2::LEFT_TOP, i + 1, mono(10.0), AMBER);
        }
        let r = ui.interact(wave, Id::unique(("wave", d)), Sense::click_and_drag());
        r.widget_info(|| WidgetInfo::slider(true, pos as f64, format!("Deck {} position", NAMES[d])));
        if let Some(at) = r.interact_pointer_pos().filter(|_| r.dragged() || r.clicked()) {
            let secs = ((at.x - wave.left()) / wave.width()).clamp(0.0, 1.0) * duration;
            if r.dragged() { self.decks[d].seeking = Some(secs) } else { self.seek(d, secs) }
        }
        if r.drag_stopped()
            && let Some(secs) = self.decks[d].seeking.take()
        {
            self.seek(d, secs);
        }
        if r.has_focus() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(r.id, egui::EventFilter { horizontal_arrows: true, ..Default::default() })
            });
            let steps = ui.input(|i| i.num_presses(Key::ArrowRight) as f32 - i.num_presses(Key::ArrowLeft) as f32);
            if steps != 0.0 {
                self.seek(d, pos + steps * 5.0);
            }
            p.rect_stroke(wave.expand(2.0), 4.0, Stroke::new(1.5, AMBER), StrokeKind::Outside);
        }
        r.on_hover_cursor(CursorIcon::PointingHand);

        let row = Rect::from_min_max(pos2(inner.left(), inner.bottom() - 32.0), inner.max);
        inside(ui, row, ("deck", d), |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if play_button(ui, self.playing(d), NAMES[d]).clicked() {
                    self.toggle(&ctx, d);
                }
                ui.add_space(4.0);
                for slot in 0..3 {
                    let set = self.decks[d].cues[slot].is_some();
                    let hint = if set { "Jump to cue, right-click to clear" } else { "Set a cue point here" };
                    let r = chip(ui, &(slot + 1).to_string(), 28.0, false, set, hint);
                    if r.clicked() {
                        self.cue(d, slot);
                    }
                    if r.secondary_clicked() {
                        self.decks[d].cues[slot] = None;
                    }
                }
                ui.add_space(4.0);
                let deck = &mut self.decks[d];
                if chip(ui, "Loop", 48.0, deck.looping, false, "Loop from here (L)").clicked() && deck.track.is_some() {
                    deck.looping = !deck.looping;
                }
                let beats = LOOPS[deck.loop_beats];
                let label = if beats < 1.0 { "½".into() } else { format!("{beats}") };
                let r = chip(ui, &label, 28.0, false, false, "Loop length in beats");
                if r.clicked() && !deck.looping {
                    deck.loop_beats = (deck.loop_beats + 1) % LOOPS.len();
                }
                ui.add_space(4.0);
                let roomy = ui.available_width() > 130.0;
                let width = (ui.available_width() - if roomy { 52.0 } else { 0.0 }).clamp(40.0, 260.0);
                let fader =
                    Fader { label: "Tempo", min: 0.75, max: 1.25, rest: Some(1.0), step: 0.005, ticks: 11, width };
                fader.show(ui, &mut deck.speed).on_hover_text("Tempo, double-click to reset");
                if roomy {
                    let (r, _) = ui.allocate_exact_size(vec2(44.0, 32.0), Sense::hover());
                    let text = format!("{}%", signed((deck.speed - 1.0) * 100.0));
                    ui.painter().text(r.right_center(), Align2::RIGHT_CENTER, text, mono(11.0), SECOND);
                }
            });
        });
    }

    fn strip(&mut self, ui: &mut Ui, rect: Rect, d: usize) {
        let name = ["Channel A", "Channel B"][d];
        let deck = &mut self.decks[d];
        ui.painter().rect(rect, 14.0, PANEL, hairline(), StrokeKind::Inside);
        let inner = rect.shrink(GAP);
        ui.painter().text(inner.min + vec2(4.0, 14.0), Align2::LEFT_CENTER, NAMES[d], medium(22.0), TEXT);
        let mute = Rect::from_min_size(pos2(inner.left() + 56.0, inner.top()), vec2(56.0, 28.0));
        inside(ui, mute, ("mute", d), |ui| {
            if chip(ui, "Mute", 56.0, deck.mute, false, "Mute this channel").clicked() {
                deck.mute = !deck.mute;
            }
        });
        let knob = |label, min, max, show| Knob { label, name, min, max, rest: 0.0, show };
        let knobs: [(Knob, &mut f32); 8] = [
            (knob("Trim", -12.0, 12.0, show_db), &mut deck.trim),
            (knob("Filter", -1.0, 1.0, show_filter), &mut deck.filter),
            (knob("High", -1.0, 1.0, show_eq), &mut deck.high),
            (knob("Echo", 0.0, 1.0, show_percent), &mut deck.echo),
            (knob("Mid", -1.0, 1.0, show_eq), &mut deck.mid),
            (knob("Reverb", 0.0, 1.0, show_percent), &mut deck.reverb),
            (knob("Low", -1.0, 1.0, show_eq), &mut deck.low),
            (knob("Pan", -1.0, 1.0, show_pan), &mut deck.pan),
        ];
        for (i, (knob, value)) in knobs.into_iter().enumerate() {
            let at = inner.min + vec2((i % 2) as f32 * 56.0, 40.0 + (i / 2) as f32 * 60.0);
            knob.show(ui, Rect::from_min_size(at, vec2(56.0, 60.0)), value);
        }
        let right = inner.right();
        let led = Rect::from_min_max(pos2(right - 12.0, inner.top() + 8.0), pos2(right, inner.bottom() - 8.0));
        led_meter(ui.painter(), led, deck.meter);
        let fader = Rect::from_min_max(pos2(right - 52.0, inner.top()), pos2(right - 20.0, inner.bottom()));
        channel_fader(ui, fader, name, &mut deck.fader);
    }

    fn mixer(&mut self, ui: &mut Ui, rect: Rect) {
        let ctx = ui.ctx().clone();
        ui.painter().rect(rect, 14.0, PANEL, hairline(), StrokeKind::Inside);
        let inner = rect.shrink(GAP);
        let line = |y: f32, h: f32| Rect::from_min_size(inner.min + vec2(0.0, y), vec2(inner.width(), h));
        inside(ui, line(0.0, 36.0), "transport", |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = ((inner.width() - 4.0 * 36.0) / 3.0).min(20.0);
                if icon_button(ui, Icon::Prev, "Previous (P)", false).clicked() {
                    self.previous(&ctx);
                }
                if icon_button(ui, Icon::Next, "Next (N)", false).clicked() {
                    self.next(&ctx, false);
                }
                if icon_button(ui, Icon::Shuffle, "Shuffle", self.saved.shuffle).clicked() {
                    self.saved.shuffle = !self.saved.shuffle;
                }
                let (icon, label, next) = match self.saved.repeat {
                    Repeat::Off => (Icon::Repeat, "Repeat off", Repeat::All),
                    Repeat::All => (Icon::Repeat, "Repeat playlist", Repeat::One),
                    Repeat::One => (Icon::RepeatOne, "Repeat track", Repeat::Off),
                };
                if icon_button(ui, icon, label, self.saved.repeat != Repeat::Off).clicked() {
                    self.saved.repeat = next;
                }
            });
        });
        inside(ui, line(48.0, 32.0), "mix", |ui| {
            ui.horizontal(|ui| {
                let r = text_button(ui, None, "Mix now", self.mix.is_some());
                if r.on_hover_text("Blend into the next track (M)").clicked() {
                    self.start_mix(&ctx, false);
                }
                ui.add_space(8.0);
                switch(ui, &mut self.saved.automix, "Auto", "Blend into the next track before this one ends");
            });
        });
        inside(ui, line(92.0, 32.0), "blend", |ui| {
            ui.horizontal(|ui| {
                let width = inner.width() - 48.0;
                let fader =
                    Fader { label: "Blend length", min: 2.0, max: 20.0, rest: Some(8.0), step: 1.0, ticks: 10, width };
                fader.show(ui, &mut self.saved.mix_secs).on_hover_text("Blend length");
                let (r, _) = ui.allocate_exact_size(vec2(40.0, 32.0), Sense::hover());
                let text = format!("{:.0} s", self.saved.mix_secs);
                ui.painter().text(r.right_center(), Align2::RIGHT_CENTER, text, mono(13.0), TEXT);
            });
        });
        let both = self.bpm(0).is_some() && self.bpm(1).is_some();
        ui.painter().text(line(144.0, 32.0).left_center(), Align2::LEFT_CENTER, "Match tempo", body(14.0), SECOND);
        let buttons = Rect::from_min_max(pos2(inner.right() - 84.0, inner.top() + 144.0), pos2(inner.right(), inner.top() + 176.0));
        inside(ui, buttons, "tempo", |ui| {
            ui.add_enabled_ui(both, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for d in 0..2 {
                        let hint = format!("Set deck {} to the tempo of deck {}", NAMES[d], NAMES[1 - d]);
                        if chip(ui, NAMES[d], 40.0, false, false, &hint).clicked() {
                            self.match_tempo(d);
                        }
                    }
                });
            });
        });
        let gains = crossfade(self.cross);
        let y = inner.bottom() - 72.0;
        for (d, x, align) in [(0, inner.left() + 4.0, Align2::LEFT_CENTER), (1, inner.right() - 4.0, Align2::RIGHT_CENTER)] {
            ui.painter().text(pos2(x, y), align, NAMES[d], medium(18.0), mix(MUTED, TEXT, gains[d]));
        }
        ui.painter().text(pos2(inner.center().x, y), Align2::CENTER_CENTER, "Crossfader", body(13.0), SECOND);
        let fader = Rect::from_min_max(pos2(inner.left(), inner.bottom() - 52.0), inner.max);
        if crossfader(ui, fader, &mut self.cross) {
            self.mix = None;
        }
    }

    fn master(&mut self, ui: &mut Ui, rect: Rect) {
        let ctx = ui.ctx().clone();
        ui.painter().rect(rect, 14.0, PANEL, hairline(), StrokeKind::Inside);
        let inner = rect.shrink(GAP);
        let wide = rect.width() > rect.height() * 1.5;
        let meter = if wide {
            let w = ((inner.width() - 252.0) / 2.0).min((inner.height() - 44.0) * 1.43);
            vec2(w, w / 1.43)
        } else {
            vec2(inner.width() - 112.0, 92.0)
        };
        let step = if wide { vec2(meter.x + 8.0, 0.0) } else { vec2(0.0, meter.y + 8.0) };
        for (i, side) in ["Left", "Right"].into_iter().enumerate() {
            let at = inner.min + step * i as f32;
            vu_meter(ui.painter(), Rect::from_min_size(at, meter), self.spectrum.vu[i], side);
        }
        let knobs = [
            (Knob { label: "Preamp", name: "Master", min: -12.0, max: 12.0, rest: 0.0, show: show_db }, 0),
            (Knob { label: "Glue", name: "Master", min: 0.0, max: 1.0, rest: 0.0, show: show_percent }, 1),
            (Knob { label: "Width", name: "Master", min: 0.0, max: 2.0, rest: 1.0, show: show_percent }, 2),
        ];
        let origin = inner.min + if wide { vec2(meter.x * 2.0 + 20.0, 0.0) } else { vec2(meter.x + 8.0, 4.0) };
        for (knob, i) in knobs {
            let at = origin + if wide { vec2(64.0 * i as f32, 8.0) } else { vec2(0.0, 64.0 * i as f32) };
            let value = [&mut self.saved.preamp, &mut self.saved.comp, &mut self.saved.width];
            let value = value.into_iter().nth(i).unwrap();
            if knob.show(ui, Rect::from_min_size(at, vec2(56.0, 60.0)), value)
                && let Some(e) = &self.engine
            {
                e.shared.set_preamp(self.saved.preamp);
                e.shared.set_comp(self.saved.comp);
                e.shared.set_width(self.saved.width);
            }
        }
        let right = inner.right();
        let fader = Rect::from_min_max(pos2(right - 36.0, inner.top()), inner.max);
        channel_fader(ui, fader, "Master", &mut self.saved.volume);
        let top = if wide { inner.top() + meter.y + 12.0 } else { inner.bottom() - 72.0 };
        let area = Rect::from_min_max(pos2(inner.left(), top), pos2(right - 44.0, inner.bottom()));
        inside(ui, area, "master", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                if switch(ui, &mut self.saved.limiter, "Limiter", "Catches peaks so boosted bands do not distort").changed()
                    && let Some(e) = &self.engine
                {
                    e.shared.set_limiter(self.saved.limiter);
                }
                let recording = self.engine.as_ref().is_some_and(|e| e.recording());
                let label = if recording { "Stop" } else { "Rec" };
                let r = text_button(ui, Some(Icon::Record), label, recording);
                if r.on_hover_text("Record the mix to a WAV file").clicked() {
                    self.toggle_recording(&ctx);
                }
                switch(ui, &mut self.bypass, "Original sound", "Compare with master processing off (B)");
            });
        });
    }

    fn console(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        let single = width >= 2.0 * STRIP + CENTER + MASTER + 3.0 * GAP;
        let height = if single { CONSOLE } else { CONSOLE + GAP + 156.0 };
        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let tail = if single { MASTER + GAP } else { 0.0 };
        let center = (width - 2.0 * STRIP - 2.0 * GAP - tail).clamp(CENTER, if single { CENTER_MAX } else { f32::INFINITY });
        let mut x = rect.left();
        let mut slot = |w: f32| {
            let r = Rect::from_min_size(pos2(x, rect.top()), vec2(w, CONSOLE));
            x += w + GAP;
            r
        };
        let (a, mid, b) = (slot(STRIP), slot(center), slot(STRIP));
        let master = if single {
            slot((width - 2.0 * STRIP - center - 3.0 * GAP).max(MASTER))
        } else {
            Rect::from_min_max(pos2(rect.left(), rect.top() + CONSOLE + GAP), rect.max)
        };
        self.strip(ui, a, 0);
        self.mixer(ui, mid);
        self.strip(ui, b, 1);
        self.master(ui, master);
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
            let text = if db == 0.0 { "0 dB".into() } else { signed(db).replace(".0", "") };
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
                let wheel = take_wheel(ui);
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

    fn desk(&mut self, ui: &mut Ui) {
        let start = ui.cursor().top();
        let spare = ui.clip_rect().height() - self.content_height;
        ui.spacing_mut().item_spacing.y = GAP;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 156.0), Sense::hover());
        let w = (rect.width() - GAP) / 2.0;
        for d in 0..2 {
            let at = rect.min + vec2(d as f32 * (w + GAP), 0.0);
            self.deck_panel(ui, Rect::from_min_size(at, vec2(w, 156.0)), d);
        }
        let eq = spare.max(196.0);
        self.equalizer(ui, eq);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            for (name, gains) in PRESETS {
                if text_button(ui, None, name, self.saved.gains == gains).clicked() {
                    for (i, g) in gains.into_iter().enumerate() {
                        self.set_gain(i, g);
                    }
                }
            }
        });
        self.console(ui);
        if let Some(e) = &self.error {
            ui.label(RichText::new(e).font(body(14.0)).color(ERROR));
        } else if let Some(n) = &self.notice {
            ui.label(RichText::new(n).font(body(14.0)).color(SECOND));
        }
        let rest = ui.cursor().top() - start - eq;
        if (rest - self.content_height).abs() > 0.5 {
            self.content_height = rest;
            ui.ctx().request_repaint();
        }
    }
}

impl eframe::App for Needledrop {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let dt = self.clock.elapsed().as_secs_f32();
        self.clock = Instant::now();
        self.receive(ctx);
        self.reconnect(ctx);
        self.advance(ctx, dt);
        self.sync_params();
        let mut busy = self.mix.is_some();
        if let Some(e) = &self.engine {
            let dt = dt.min(0.1);
            let rate = e.shared.rate.load(Ordering::Relaxed) as f32;
            let tap = e.shared.tap.lock().ok();
            self.spectrum.update(tap.as_deref(), rate, dt);
            for (deck, shared) in self.decks.iter_mut().zip(&e.decks) {
                for (level, peak) in deck.meter.iter_mut().zip(&shared.meter) {
                    let now = f32::from_bits(peak.swap(0, Ordering::Relaxed));
                    *level = now.max(*level * (-dt / 0.14).exp());
                    busy |= *level > 0.002;
                }
                busy |= shared.playing.load(Ordering::Relaxed);
                if shared.seek_failed.swap(false, Ordering::Relaxed) {
                    self.error = Some("Cannot seek in this file".into());
                }
            }
            busy |= e.recording();
        }
        if busy || self.spectrum.moving() {
            ctx.request_repaint();
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let dropped: Vec<PathBuf> =
            ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        self.add(&ctx, dropped, true);
        self.keys(&ctx);
        let narrow = ctx.content_rect().width() < 1300.0;
        Panel::left("playlist")
            .exact_size(if narrow { 248.0 } else { 296.0 })
            .resizable(false)
            .frame(Frame::new().fill(PANEL).inner_margin(Margin { left: 16, right: 12, top: 16, bottom: 0 }))
            .show(ui, |ui| self.playlist(ui));
        egui::CentralPanel::no_frame()
            .frame(Frame::new().fill(BG).inner_margin(Margin { left: 16, right: 16, top: 16, bottom: 4 }))
            .show(ui, |ui| {
                ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.desk(ui));
            });
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let rect = ctx.content_rect();
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::unique("drop")));
            p.rect_filled(rect, 0.0, BG.gamma_multiply(0.88));
            p.text(rect.center(), Align2::CENTER_CENTER, "Release to play", medium(30.0), TEXT);
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.saved.paths = self.tracks.iter().map(|t| t.path.clone()).collect();
        self.saved.current = self.decks[self.live].index;
        eframe::set_value(storage, eframe::APP_KEY, &self.saved);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::Console;
    use eframe::egui::{Event, Modifiers, PointerButton, RawInput};
    use rodio::SampleRate;

    fn frame(ctx: &egui::Context, app: &mut Needledrop, size: egui::Vec2, events: Vec<Event>) {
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

    fn setup() -> (egui::Context, Needledrop, Console) {
        let ctx = egui::Context::default();
        let (engine, console) = Engine::offline(SampleRate::new(8000).unwrap());
        let app = Needledrop::build(&ctx, Saved::default(), Ok(engine), Vec::new());
        (ctx, app, console)
    }

    fn drag(ctx: &egui::Context, app: &mut Needledrop, id: Id, by: egui::Vec2) {
        let size = vec2(1400.0, 900.0);
        for _ in 0..3 {
            frame(ctx, app, size, vec![]);
        }
        let from = ctx.read_response(id).unwrap().rect.center();
        frame(ctx, app, size, vec![Event::PointerMoved(from)]);
        frame(ctx, app, size, vec![press(from, true)]);
        frame(ctx, app, size, vec![Event::PointerMoved(from + by)]);
        frame(ctx, app, size, vec![press(from + by, false)]);
    }

    #[test]
    fn dragging_a_node_changes_only_that_band() {
        let (ctx, mut app, _console) = setup();
        drag(&ctx, &mut app, Id::unique(("band", 3usize)), vec2(0.0, -60.0));
        assert!(app.saved.gains[3] > 3.0, "{:?}", app.saved.gains);
        assert!(app.saved.gains.iter().enumerate().all(|(i, g)| i == 3 || *g == 0.0));
    }

    #[test]
    fn console_controls_move_their_own_channel() {
        let (ctx, mut app, _console) = setup();
        drag(&ctx, &mut app, Id::unique(("Channel B", "Low")), vec2(0.0, 80.0));
        assert!(app.decks[1].low < -0.5 && app.decks[0].low == 0.0);
        drag(&ctx, &mut app, Id::unique(("Channel A", "fader")), vec2(0.0, 40.0));
        assert!(app.decks[0].fader < 0.5 && app.decks[1].fader == 1.0);
        drag(&ctx, &mut app, Id::unique("crossfader"), vec2(300.0, 0.0));
        assert_eq!(app.cross, 1.0);
    }

    #[test]
    fn every_window_size_lays_out() {
        let (ctx, mut app, _console) = setup();
        for size in [vec2(640.0, 480.0), vec2(951.0, 1028.0), vec2(1360.0, 880.0), vec2(2560.0, 1440.0)] {
            for _ in 0..3 {
                frame(&ctx, &mut app, size, vec![]);
            }
        }
    }

    #[test]
    fn automatic_mix_hands_over_to_the_other_deck() {
        let dir = std::env::temp_dir().join(format!("needledrop-mix-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (ctx, mut app, mut console) = setup();
        for name in ["one.wav", "two.wav"] {
            let path = dir.join(name);
            app.engine.as_mut().unwrap().record(path.clone()).unwrap();
            console.by_ref().take(8000 * 2 * 10).for_each(drop);
            app.engine.as_mut().unwrap().stop_recording().unwrap().unwrap();
            app.tracks.push(Track::read(path));
        }
        app.saved.automix = true;
        app.saved.mix_secs = 2.0;
        app.open(&ctx, 0, 0, true);
        let mut run = |app: &mut Needledrop, secs: f32| {
            for _ in 0..(secs * 20.0) as usize {
                console.by_ref().take(800).for_each(drop);
                app.advance(&ctx, 0.05);
                app.sync_params();
            }
        };
        run(&mut app, 7.0);
        assert!(app.playing(0) && !app.playing(1) && app.mix.is_none());
        run(&mut app, 2.0);
        assert!(app.playing(0) && app.playing(1) && app.cross > 0.1 && app.cross < 0.9, "{}", app.cross);
        run(&mut app, 2.0);
        assert!(!app.playing(0) && app.playing(1));
        assert_eq!((app.live, app.cross, app.decks[1].index), (1, 1.0, Some(1)));
        run(&mut app, 9.0);
        assert!(!app.playing(0) && !app.playing(1));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn playlist_follows_repeat_and_removal() {
        let (ctx, mut app, _console) = setup();
        app.tracks = (0..3).map(|i| Track::read(PathBuf::from(format!("/missing/{i}.mp3")))).collect();
        app.open(&ctx, 0, 2, true);
        assert_eq!(app.upcoming(true), None);
        app.saved.repeat = Repeat::All;
        app.next(&ctx, true);
        assert_eq!(app.decks[0].index, Some(0));
        app.previous(&ctx);
        assert_eq!(app.decks[0].index, Some(2));
        app.remove(0);
        assert_eq!(app.decks[0].index, Some(1));
        app.remove(1);
        assert_eq!(app.decks[0].index, None);
    }

    #[test]
    fn numbers_are_formatted() {
        assert_eq!(signed(-2.5), "−2.5");
        assert_eq!(signed(3.0), "+3.0");
        assert_eq!(clock(3725.0), "1:02:05");
    }
}
