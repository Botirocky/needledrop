use crate::analysis::{analyze, Analysis, Grid, Tone};
use crate::analyzer::{Analyzer, Kind, KINDS};
use crate::audio::Engine;
use crate::deck::{crossfade, Param};
use crate::dsp::{gain_from_slider, BANDS, GAIN_MAX, GAIN_MIN};
use crate::ledger::{Ledger, Note};
use crate::library::{self, Lyrics, Track};
use crate::media::{self, Media, Remote};
use crate::midi::{Action, Midi};
use crate::playlist::{Column, Entry, Playlist};
use crate::podcast::{Episode, Show};
use crate::radio::{Live, Station};
use crate::room::MOODS;
use crate::spectrum::Spectrum;
use crate::theme::*;
use crate::widgets::*;
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, ColorImage, CursorIcon, DragAndDrop, Frame, Id, Key, Layout, Margin,
    Mesh, Modifiers, Panel, Pos2, Rect, RichText, Role, ScrollArea, Sense, Shape, Stroke, StrokeKind, TextureHandle,
    Ui, UiBuilder, WidgetInfo,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Instant;

mod air;
mod bleep;
mod casts;
mod collection;
mod comfort;
mod dj;
mod equalizer;
mod extras;
mod finder;
mod jam;
mod link;
mod mixer;
mod parts;
mod player;
mod rig;
mod table;
mod tools;
mod tube;
mod wall;

pub use air::credits;
use air::{OnAir, Radio};
use collection::{By, Shelf};
use dj::{Marks, Pads, PERIODS};
use bleep::Bleeper;
use casts::Casts;
use extras::Editor;
use finder::Finder;
use jam::{Jam, Score};
use link::Link;
use mixer::eq_db;
use parts::Crew;
use rig::Rig;
use crate::stems::PARTS;
use tools::{shades, Blend, Rule, Tape};
use tube::Tube;
use wall::{Hang, Wall};

const PRELOAD: f32 = 8.0;

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
enum Repeat {
    Off,
    All,
    One,
}

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum View {
    Player,
    Mixer,
}

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
enum Tab {
    Collection,
    Radio,
    Queue,
    Playing,
}

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
enum Online {
    Radio,
    Podcasts,
    YouTube,
}

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
enum Desk {
    Waves,
    Stems,
    Touch,
    Equalizer,
    Sampler,
    Drums,
    Synth,
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Saved {
    paths: Vec<PathBuf>,
    lists: Vec<(String, Vec<PathBuf>)>,
    active: usize,
    at: Option<(usize, usize)>,
    resume: f32,
    folders: Option<Vec<PathBuf>>,
    view: View,
    tab: Tab,
    analyzer: Kind,
    tinted: bool,
    normalize: bool,
    equalizer: bool,
    bands: [f32; 10],
    presets: Vec<(String, equalizer::Curve)>,
    balancing: bool,
    balance: f32,
    preamp: f32,
    comp: f32,
    width: f32,
    limiter: bool,
    volume: f32,
    shuffle: bool,
    repeat: Repeat,
    automix: bool,
    mix_secs: f32,
    sharp: bool,
    quantize: bool,
    desk: Desk,
    marks: Vec<(PathBuf, Marks)>,
    autogain: bool,
    beatmix: bool,
    columns: [bool; 4],
    by: By,
    samples: [Option<PathBuf>; 8],
    sample_level: f32,
    output: Option<String>,
    phones: Option<String>,
    cue_mix: f32,
    midi: Vec<(u8, u8, Action)>,
    pickup: bool,
    stations: Vec<Station>,
    blend: Blend,
    rules: Vec<Rule>,
    days: Vec<(u32, f32)>,
    accent: usize,
    carry_on: bool,
    mood: [f32; MOODS],
    skip_silence: bool,
    endless: bool,
    alarm: Option<String>,
    alarm_text: String,
    wall: bool,
    hang: Hang,
    online: Online,
    tubes: Vec<Track>,
    podcasts: Vec<Show>,
    phone: bool,
    phone_key: String,
    stems: bool,
    score: Score,
    bleep: Bleeper,
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            paths: Vec::new(),
            lists: Vec::new(),
            active: 0,
            at: None,
            resume: 0.0,
            folders: None,
            view: View::Player,
            tab: Tab::Collection,
            analyzer: Kind::Blocks,
            tinted: true,
            normalize: false,
            equalizer: true,
            bands: [0.0; 10],
            presets: Vec::new(),
            balancing: false,
            balance: 0.0,
            preamp: 0.0,
            comp: 0.0,
            width: 1.0,
            limiter: true,
            volume: 0.8,
            shuffle: false,
            repeat: Repeat::Off,
            automix: false,
            mix_secs: 8.0,
            sharp: false,
            quantize: true,
            desk: Desk::Waves,
            marks: Vec::new(),
            autogain: false,
            beatmix: true,
            columns: [true, false, false, false],
            by: By::Artist,
            samples: Default::default(),
            sample_level: 0.8,
            output: None,
            phones: None,
            cue_mix: 0.0,
            midi: Vec::new(),
            pickup: true,
            stations: Vec::new(),
            blend: Blend::Fade,
            rules: Vec::new(),
            days: Vec::new(),
            accent: 0,
            carry_on: true,
            mood: [0.0; MOODS],
            skip_silence: false,
            endless: false,
            alarm: None,
            alarm_text: "07:00".into(),
            wall: false,
            hang: Hang::Artist,
            online: Online::Radio,
            tubes: Vec::new(),
            podcasts: Vec::new(),
            phone: false,
            phone_key: String::new(),
            stems: false,
            score: Score::default(),
            bleep: Bleeper::default(),
        }
    }
}

struct Art {
    image: ColorImage,
    tint: Option<Color32>,
    file: Option<PathBuf>,
}

struct Cover {
    texture: TextureHandle,
    tint: Option<Color32>,
    file: Option<PathBuf>,
}

enum Msg {
    Add(Vec<PathBuf>),
    Folder(PathBuf),
    Tracks { list: u64, tracks: Vec<Arc<Track>>, play: bool },
    Restored(Vec<Vec<Arc<Track>>>),
    Collection(Vec<Arc<Track>>, bool),
    Analyzed(PathBuf, Option<Arc<Analysis>>),
    Details(PathBuf, Option<Art>, Lyrics),
    Thumb(String, Option<ColorImage>),
    Record(PathBuf),
    Notice(String),
    Measured(PathBuf, Note),
    Lyrics(PathBuf, Result<Lyrics, String>),
    OnAir(u64, Result<Live, String>),
    Stations(Result<Vec<Station>, String>),
    Covered(String, PathBuf, Result<(), String>),
    Tagged(Vec<Arc<Track>>, Option<String>),
    Sample(usize, Arc<crate::deck::Reel>),
    SampleFile(usize, PathBuf),
    Gone(u64, HashSet<u64>),
    Shows(Result<Vec<Show>, String>),
    Feed(String, Result<(Show, Vec<Episode>), String>),
    Episode(String, Result<Arc<Track>, String>),
    Stems(crate::stems::News),
    Installed(Result<(), String>),
    Tube(crate::tube::Ask, Result<crate::tube::Found, String>),
    Fetched(PathBuf, Result<(), String>),
    Helper(Result<(), String>),
    Failed(String),
}

struct Deck {
    track: Option<Arc<Track>>,
    entry: Option<u64>,
    duration: f32,
    cover: Option<Cover>,
    lyrics: Lyrics,
    covered: usize,
    on_air: Option<OnAir>,
    cues: [Option<f32>; 8],
    home: f32,
    preview: bool,
    cue_held: bool,
    loop_size: f32,
    vocal: bool,
    counted: bool,
    easing: bool,
    loop_from: f32,
    looping: bool,
    roll: Option<f32>,
    roll_from: f32,
    pads: Pads,
    grid: Option<Grid>,
    taps: Vec<Instant>,
    sync: bool,
    lock: bool,
    slip: bool,
    reverse: bool,
    pitch: i32,
    bend: f32,
    nudge: f32,
    hold: Option<f64>,
    gripped: bool,
    dragged: bool,
    shown: f32,
    wound: bool,
    fx: usize,
    fx_amount: f32,
    fx_beats: usize,
    listen: bool,
    kills: [bool; 3],
    cued: bool,
    seeking: Option<f32>,
    resume: f32,
    trim: f32,
    lift: f32,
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
    parts: [f32; PARTS],
    off: [bool; PARTS],
    aim: usize,
    touch: Option<(f32, f32)>,
    chop: Option<(f32, f32)>,
    slice: Option<usize>,
    window: f32,
}

impl Default for Deck {
    fn default() -> Self {
        Self {
            track: None,
            entry: None,
            duration: 0.0,
            cover: None,
            lyrics: Lyrics::default(),
            covered: 0,
            on_air: None,
            cues: [None; 8],
            home: 0.0,
            preview: false,
            cue_held: false,
            loop_size: 4.0,
            vocal: false,
            counted: false,
            easing: false,
            loop_from: 0.0,
            looping: false,
            roll: None,
            roll_from: 0.0,
            pads: Pads::Cues,
            grid: None,
            taps: Vec::new(),
            sync: false,
            lock: false,
            slip: false,
            reverse: false,
            pitch: 0,
            bend: 0.0,
            nudge: 0.0,
            hold: None,
            gripped: false,
            dragged: false,
            shown: 0.0,
            wound: false,
            fx: 0,
            fx_amount: 0.5,
            fx_beats: 2,
            listen: false,
            kills: [false; 3],
            cued: false,
            seeking: None,
            resume: 0.0,
            trim: 0.0,
            lift: 0.0,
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
            parts: [1.0; PARTS],
            off: [false; PARTS],
            aim: 0,
            touch: None,
            chop: None,
            slice: None,
            window: 0.0,
        }
    }
}

struct Mix {
    to: usize,
    t: f32,
    matched: bool,
    style: Blend,
    from: f32,
    fired: bool,
}

struct Preload {
    generation: u32,
    entry: u64,
    cancelled: bool,
}

struct Undo {
    list: u64,
    name: String,
    at: usize,
    entries: Vec<Entry>,
}

pub struct Needledrop {
    engine: Option<Engine>,
    error: Option<String>,
    notice: Option<String>,
    lists: Vec<Playlist>,
    active: usize,
    ids: u64,
    undo: Vec<Undo>,
    queue: Vec<u64>,
    history: Vec<u64>,
    played: HashSet<u64>,
    gap: Option<(u64, usize)>,
    reveal: Option<u64>,
    scroll: (f32, f32),
    renaming: Option<(u64, String)>,
    shelf: Shelf,
    decks: [Deck; 2],
    live: usize,
    cross: f32,
    mix: Option<Mix>,
    preload: Option<Preload>,
    analyses: HashMap<PathBuf, Option<Arc<Analysis>>>,
    spectrum: Spectrum,
    analyzer: Analyzer,
    saved: Saved,
    bypass: bool,
    split: bool,
    equalizer_open: bool,
    settings_open: bool,
    settings_page: usize,
    naming: Option<String>,
    seed: u64,
    reading: usize,
    restoring: bool,
    clock: Instant,
    dt: f32,
    content_height: f32,
    media: Option<Media>,
    remotes: Receiver<Remote>,
    ledger: Ledger,
    midi: Midi,
    rig: Rig,
    crew: Crew,
    editor: Option<Editor>,
    talk: bool,
    jam: Jam,
    looked_up: HashSet<PathBuf>,
    stage: bool,
    sleep: Option<Instant>,
    stop_after: bool,
    hush: f32,
    measuring: usize,
    fetching: Option<PathBuf>,
    fetching_cover: bool,
    radio: Radio,
    pace: f32,
    part: (Option<f32>, Option<f32>),
    tape: Option<Tape>,
    rule: Option<Rule>,
    stats_open: bool,
    mini: Option<egui::Vec2>,
    finder: Option<Finder>,
    wall: Wall,
    casts: Casts,
    tube: Tube,
    link: Link,
    room_open: bool,
    karaoke: bool,
    alarm: Option<chrono::NaiveDateTime>,
    waking: Option<Instant>,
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

fn count(n: usize) -> String {
    if n == 1 { "1 track".into() } else { format!("{n} tracks") }
}

fn inside(ui: &mut Ui, rect: Rect, salt: impl std::hash::Hash + std::fmt::Debug, add: impl FnOnce(&mut Ui)) {
    add(&mut ui.new_child(UiBuilder::new().id_salt(salt).max_rect(rect)));
}

fn line(p: &egui::Painter, rect: Rect, text: &str, font: egui::FontId, color: Color32, align: Align) {
    if rect.width() < 8.0 || text.is_empty() {
        return;
    }
    let mut job = egui::text::LayoutJob::simple_singleline(text.into(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width());
    let g = p.layout_job(job);
    let x = match align {
        Align::Min => rect.left(),
        Align::Center => rect.center().x - g.size().x / 2.0,
        Align::Max => rect.right() - g.size().x,
    };
    p.galley(pos2(x, rect.center().y - g.size().y / 2.0), g, color);
}

fn cache_file() -> Option<PathBuf> {
    Some(eframe::storage_dir("needledrop")?.join("collection.json"))
}

fn details(path: &Path) -> (Option<Art>, Lyrics) {
    let art = library::cover(path).map(|img| {
        let image = library::thumbnail(&img, 512);
        let file = media::art_dir().and_then(|dir| {
            use std::hash::{DefaultHasher, Hash, Hasher};
            let mut hash = DefaultHasher::new();
            path.hash(&mut hash);
            let file = dir.join(format!("cover-{:016x}.jpg", hash.finish()));
            std::fs::create_dir_all(&dir).ok()?;
            for old in std::fs::read_dir(&dir).ok()?.flatten().map(|e| e.path()) {
                let ours = old.file_name().is_some_and(|n| n.to_string_lossy().starts_with("cover-"));
                let aged = old.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
                if ours && aged.is_some_and(|a| a.as_secs() > 3600) {
                    let _ = std::fs::remove_file(old);
                }
            }
            img.thumbnail(512, 512).into_rgb8().save(&file).ok()?;
            Some(file)
        });
        Art { tint: library::tint(&image), image, file }
    });
    (art, library::lyrics(path))
}

impl Needledrop {
    pub fn new(cc: &eframe::CreationContext<'_>, args: Vec<PathBuf>) -> Self {
        let saved: Saved = cc.storage.and_then(|s| eframe::get_value(s, eframe::APP_KEY)).unwrap_or_default();
        let engine = Self::connect(&saved);
        let mut app = Self::build(&cc.egui_ctx, saved, engine);
        if let Some(dir) = eframe::storage_dir("needledrop") {
            app.ledger = Ledger::open(dir.join("notes.json"));
        }
        app.plug_headphones();
        let _ = app.midi.scan(&cc.egui_ctx);
        let (send, remotes) = channel();
        app.media = Media::new(&cc.egui_ctx, send);
        app.remotes = remotes;
        app.plan_alarm();
        app.open_link(&cc.egui_ctx);
        app.start(&cc.egui_ctx, args);
        app
    }

    fn connect(saved: &Saved) -> Result<Engine, String> {
        let chosen = saved.output.as_deref();
        Engine::new(chosen).or_else(|e| if chosen.is_some() { Engine::new(None) } else { Err(e) })
    }

    fn build(ctx: &egui::Context, saved: Saved, engine: Result<Engine, String>) -> Self {
        install(ctx);
        let (engine, error) = match engine {
            Ok(e) => (Some(e), None),
            Err(e) => (None, Some(e)),
        };
        let (tx, rx) = channel();
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_nanos() as u64)
            | 1;
        let app = Self {
            engine,
            error,
            notice: None,
            lists: vec![Playlist::new(0, "Playlist".into())],
            active: 0,
            ids: 0,
            undo: Vec::new(),
            queue: Vec::new(),
            history: Vec::new(),
            played: HashSet::new(),
            gap: None,
            reveal: None,
            scroll: (0.0, 0.0),
            renaming: None,
            shelf: Shelf::default(),
            decks: Default::default(),
            live: 0,
            cross: 0.5,
            mix: None,
            preload: None,
            analyses: HashMap::new(),
            spectrum: Spectrum::new(),
            analyzer: Analyzer::default(),
            saved,
            bypass: false,
            split: false,
            equalizer_open: false,
            settings_open: false,
            settings_page: 0,
            naming: None,
            seed,
            reading: 0,
            restoring: false,
            clock: Instant::now(),
            dt: 0.0,
            content_height: 0.0,
            media: None,
            remotes: channel().1,
            ledger: Ledger::default(),
            midi: Midi::new(),
            rig: Rig::default(),
            crew: Crew::default(),
            editor: None,
            talk: false,
            jam: Jam::default(),
            looked_up: HashSet::new(),
            stage: false,
            sleep: None,
            stop_after: false,
            hush: 1.0,
            measuring: 0,
            fetching: None,
            fetching_cover: false,
            radio: Radio::default(),
            pace: 1.0,
            part: (None, None),
            tape: None,
            rule: None,
            stats_open: false,
            mini: None,
            finder: None,
            wall: Wall::default(),
            casts: Casts::default(),
            tube: Tube::default(),
            link: Link::default(),
            room_open: false,
            karaoke: false,
            alarm: None,
            waking: None,
            tx,
            rx,
        };
        app.tune();
        app
    }

    fn tune(&self) {
        let Some(e) = &self.engine else { return };
        e.shared.set_comp(self.saved.comp);
        e.shared.set_width(self.saved.width);
        e.shared.set_limiter(self.saved.limiter);
        self.push_equalizer();
    }

    fn id(&mut self) -> u64 {
        self.ids += 1;
        self.ids
    }

    fn start(&mut self, ctx: &egui::Context, args: Vec<PathBuf>) {
        let old = std::mem::take(&mut self.saved.paths);
        if self.saved.lists.is_empty() && !old.is_empty() {
            self.saved.lists.push(("Playlist".into(), old));
        }
        if self.saved.folders.is_none() {
            self.saved.folders = Some(library::music_folder().into_iter().collect());
        }
        self.restoring = true;
        self.shelf.scanning = true;
        let lists: Vec<Vec<PathBuf>> = self.saved.lists.iter().map(|l| l.1.clone()).collect();
        let folders = self.saved.folders.clone().unwrap_or_default();
        let tubes = self.saved.tubes.clone();
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let send = |msg| {
                let _ = tx.send(msg);
                ctx.request_repaint();
            };
            let cached: Vec<Arc<Track>> = cache_file()
                .and_then(|f| std::fs::read(f).ok())
                .and_then(|b| serde_json::from_slice::<Vec<Track>>(&b).ok())
                .map(|v| v.into_iter().map(Arc::new).collect())
                .unwrap_or_default();
            send(Msg::Collection(cached.clone(), false));
            let known = cached.into_iter().chain(tubes.into_iter().map(Arc::new)).map(|t| (t.path.clone(), t)).collect();
            send(Msg::Restored(lists.into_iter().map(|paths| library::read_all(paths, &known)).collect()));
            if !args.is_empty() {
                send(Msg::Add(args));
            }
            send(Msg::Collection(collection::scan(folders, &known), true));
        });
    }

    fn rescan(&mut self, ctx: &egui::Context) {
        self.shelf.scanning = true;
        self.shelf.scans += 1;
        let known = self.shelf.known();
        let folders = self.saved.folders.clone().unwrap_or_default();
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Collection(collection::scan(folders, &known), true));
            ctx.request_repaint();
        });
    }

    fn add(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        self.reading += 1;
        let (tx, ctx, list, known) = (self.tx.clone(), ctx.clone(), self.lists[self.active].id, self.shelf.known());
        std::thread::spawn(move || {
            let tracks = library::read_all(library::collect(paths), &known);
            let _ = tx.send(Msg::Tracks { list, tracks, play: true });
            ctx.request_repaint();
        });
    }

    fn insert(&mut self, list: usize, at: Option<usize>, tracks: Vec<Arc<Track>>) -> Option<u64> {
        let entries: Vec<Entry> = tracks.into_iter().map(|track| Entry { id: self.id(), track }).collect();
        let first = entries.first().map(|e| e.id);
        self.lists[list].insert(at, entries);
        self.replan();
        first
    }

    fn pick(&self, ctx: &egui::Context, folder: bool) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let dialog = rfd::FileDialog::new();
            let paths = if folder {
                dialog.set_title("Add music folder").pick_folders()
            } else {
                dialog.set_title("Add music").add_filter("Music", &library::extensions()).pick_files()
            };
            if let Some(paths) = paths {
                let _ = tx.send(Msg::Add(paths));
                ctx.request_repaint();
            }
        });
    }

    fn pick_library(&self, ctx: &egui::Context) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            if let Some(path) = rfd::FileDialog::new().set_title("Add a folder to the collection").pick_folder() {
                let _ = tx.send(Msg::Folder(path));
                ctx.request_repaint();
            }
        });
    }

    fn export(&self, ctx: &egui::Context, list: usize) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        let name = self.lists[list].name.replace(['/', '\\'], "-");
        let outside = |t: &Arc<Track>| match crate::tube::id_of(&t.path) {
            Some(id) => Arc::new(Track { path: crate::tube::address(id).into(), ..(**t).clone() }),
            None => t.clone(),
        };
        let tracks: Vec<Arc<Track>> = self.lists[list].entries.iter().map(|e| outside(&e.track)).collect();
        std::thread::spawn(move || {
            let dialog = rfd::FileDialog::new().set_title("Save playlist").add_filter("Playlist", &["m3u8"]);
            let Some(path) = dialog.set_file_name(format!("{name}.m3u8")).save_file() else { return };
            let _ = tx.send(match library::write_m3u(&path, &tracks) {
                Ok(()) => Msg::Notice(format!("Playlist saved to {}", path.display())),
                Err(e) => Msg::Failed(format!("Cannot save {}: {e}", path.display())),
            });
            ctx.request_repaint();
        });
    }

    fn toggle_recording(&mut self, ctx: &egui::Context) {
        if let Some(e) = &mut self.engine
            && let Some(result) = e.stop_recording()
        {
            match result {
                Ok(path) => {
                    let list = if self.stop_tape() { ", with a cue sheet next to it" } else { "" };
                    self.notice = Some(format!("Recording saved to {}{list}", path.display()));
                }
                Err(e) => {
                    self.tape = None;
                    self.error = Some(e);
                }
            }
            return;
        }
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let path = rfd::FileDialog::new()
                .set_title("Record the mix to")
                .set_file_name("mix.flac")
                .add_filter("FLAC or WAV", &["flac", "wav"])
                .save_file();
            if let Some(mut path) = path {
                if path.extension().is_none() {
                    path.set_extension("flac");
                }
                let _ = tx.send(Msg::Record(path));
                ctx.request_repaint();
            }
        });
    }

    fn receive(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
            match msg {
                Msg::Add(paths) => self.add(ctx, paths),
                Msg::Notice(text) => self.notice = Some(text),
                Msg::Failed(text) => self.error = Some(text),
                Msg::Stems(news) => self.stem_news(news),
                Msg::Installed(done) => self.stems_installed(done),
                Msg::Tube(ask, found) => self.tube_found(ctx, ask, found),
                Msg::Fetched(path, done) => self.fetched(ctx, path, done),
                Msg::Helper(done) => self.helper_here(done),
                Msg::Gone(list, gone) => self.missing_found(list, gone),
                Msg::Shows(found) => self.shows_found(found),
                Msg::Feed(url, feed) => self.feed_read(url, feed),
                Msg::Episode(url, done) => self.episode_done(ctx, url, done),
                Msg::Folder(path) => {
                    let folders = self.saved.folders.get_or_insert_default();
                    if !folders.contains(&path) {
                        folders.push(path);
                    }
                    self.rescan(ctx);
                }
                Msg::Collection(tracks, done) => {
                    if done {
                        self.shelf.scans = self.shelf.scans.saturating_sub(1);
                        self.shelf.scanning = self.shelf.scans > 0;
                        collection::store(tracks.clone());
                    }
                    self.shelf.fill(tracks);
                }
                Msg::Restored(lists) => self.restore(ctx, lists),
                Msg::Measured(path, note) => self.measured(&path, note),
                Msg::Lyrics(path, found) => {
                    self.fetching = None;
                    match found {
                        Ok(lyrics) => {
                            for deck in self.decks.iter_mut().filter(|d| d.track.as_ref().is_some_and(|t| t.path == path)) {
                                deck.lyrics = lyrics.clone();
                            }
                            self.cover_up();
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
                Msg::OnAir(ticket, live) => self.answered(ticket, live),
                Msg::Stations(found) => self.stations_found(found),
                Msg::Covered(key, path, done) => self.covered(ctx, key, path, done),
                Msg::Tagged(tracks, failed) => self.tagged(tracks, failed),
                Msg::Sample(slot, reel) => self.rig.reels[slot] = Some(reel),
                Msg::SampleFile(slot, path) => self.set_sample(ctx, slot, Some(path)),
                Msg::Analyzed(path, result) => {
                    if let Some(a) = &result {
                        self.ledger.edit(&path, |n| n.learn(a));
                    }
                    for d in 0..2 {
                        let deck = &self.decks[d];
                        let same = deck.track.as_ref().is_some_and(|t| t.path == path);
                        if same && deck.trim == 0.0 {
                            self.level_out(d);
                        }
                    }
                    self.analyses.insert(path, result);
                }
                Msg::Details(path, art, lyrics) => {
                    for deck in &mut self.decks {
                        if deck.track.as_ref().is_some_and(|t| t.path == path) {
                            deck.lyrics = lyrics.clone();
                            deck.cover = art.as_ref().map(|a| Cover {
                                texture: ctx.load_texture("cover", a.image.clone(), egui::TextureOptions::LINEAR),
                                tint: a.tint,
                                file: a.file.clone(),
                            });
                        }
                    }
                    self.cover_up();
                    (0..2).for_each(|d| self.look_up_words(ctx, d));
                }
                Msg::Thumb(key, image) => {
                    let texture = image.map(|i| ctx.load_texture("thumb", i, egui::TextureOptions::LINEAR));
                    self.shelf.thumbs.insert(key, texture);
                }
                Msg::Record(path) => {
                    self.notice = None;
                    if let Some(e) = &mut self.engine {
                        match e.record(path.clone()) {
                            Ok(()) => self.start_tape(path),
                            Err(e) => self.error = Some(e),
                        }
                    }
                }
                Msg::Tracks { list, tracks, play } => {
                    self.reading = self.reading.saturating_sub(1);
                    if tracks.is_empty() {
                        self.error = Some("No playable music found there".into());
                    }
                    let Some(list) = self.lists.iter().position(|l| l.id == list) else { continue };
                    let first = self.insert(list, None, tracks);
                    if let Some(id) = first.filter(|_| play && !self.playing(0) && !self.playing(1)) {
                        self.open(ctx, self.live, id, true);
                    }
                }
            }
        }
    }

    fn restore(&mut self, ctx: &egui::Context, lists: Vec<Vec<Arc<Track>>>) {
        self.restoring = false;
        let names: Vec<String> = self.saved.lists.iter().map(|l| l.0.clone()).collect();
        if !lists.is_empty() {
            self.lists.clear();
        }
        for (name, tracks) in names.into_iter().zip(lists) {
            let id = self.id();
            self.lists.push(Playlist::new(id, name));
            self.insert(self.lists.len() - 1, None, tracks);
        }
        self.active = self.saved.active.min(self.lists.len() - 1);
        if let Some((list, at)) = self.saved.at
            && let Some(id) = self.lists.get(list).and_then(|l| l.entries.get(at)).map(|e| e.id)
            && self.decks[self.live].track.is_none()
        {
            let resume = self.saved.resume;
            if self.open(ctx, self.live, id, false) && resume > 1.0 {
                self.decks[self.live].resume = resume;
                self.seek(self.live, resume);
            }
            self.reveal = Some(id);
        }
    }

    fn find(&self, id: u64) -> Option<(usize, usize)> {
        self.lists.iter().enumerate().find_map(|(l, list)| Some((l, list.index(id)?)))
    }

    fn open(&mut self, ctx: &egui::Context, d: usize, id: u64, play: bool) -> bool {
        let Some((list, at)) = self.find(id) else { return false };
        let track = self.lists[list].entries[at].track.clone();
        self.arrive(d, id);
        self.load(ctx, d, track, play)
    }

    fn arrive(&mut self, d: usize, id: u64) {
        self.decks[d].entry = Some(id);
        self.queue.retain(|q| *q != id);
        self.played.insert(id);
        self.gap = None;
    }

    fn load(&mut self, ctx: &egui::Context, d: usize, track: Arc<Track>, play: bool) -> bool {
        self.error = None;
        if self.engine.is_none() {
            match Self::connect(&self.saved) {
                Ok(e) => {
                    self.engine = Some(e);
                    self.tune();
                    self.plug_headphones();
                }
                Err(e) => self.error = Some(e),
            }
        }
        if d == self.live {
            self.preload = None;
        }
        self.bookmark(d);
        self.tube.waiting[d] = None;
        if crate::tube::missing(&track.path) {
            return self.await_tube(ctx, d, track, play);
        }
        self.settle(ctx, d, track.clone());
        self.decks[d].cued = !play;
        if track.live() {
            if play {
                self.dial(ctx, d);
            } else {
                self.halt(d);
            }
            self.sync_params();
            return true;
        }
        let (mut good, gain) = (true, self.evenness(&track));
        if let Some(engine) = &mut self.engine {
            match engine.load(d, &track.path, gain, play) {
                Ok(length) => {
                    if let Some(length) = length.filter(|_| self.decks[d].duration <= 0.0 || crate::tube::id_of(&track.path).is_some()) {
                        self.decks[d].duration = length.as_secs_f32();
                    }
                }
                Err(e) => {
                    engine.eject(d);
                    self.error = Some(format!("{}: {e}", track.title));
                    good = false;
                }
            }
        }
        self.sync_params();
        if good && play {
            self.carry_on(d);
        }
        good
    }

    fn settle(&mut self, ctx: &egui::Context, d: usize, track: Arc<Track>) {
        let live = track.live();
        let here = !live && !crate::tube::missing(&track.path);
        if here && !self.analyses.contains_key(&track.path) {
            self.analyses.insert(track.path.clone(), None);
            let (tx, ctx, path) = (self.tx.clone(), ctx.clone(), track.path.clone());
            std::thread::spawn(move || {
                let result = analyze(&path).map(Arc::new);
                let _ = tx.send(Msg::Analyzed(path, result));
                ctx.request_repaint();
            });
        }
        if here {
            self.look_inside(ctx, track.path.clone());
        }
        if d == self.live {
            self.part = (None, None);
        }
        let deck = &mut self.decks[d];
        let same = deck.track.as_ref().is_some_and(|t| !t.album.is_empty() && t.album == track.album && t.group() == track.group());
        if !same {
            deck.cover = None;
        }
        deck.lyrics = Lyrics::default();
        if deck.track.as_ref().is_none_or(|t| t.path != track.path) {
            deck.on_air = None;
        }
        deck.duration = track.seconds.unwrap_or(0.0);
        let marks = self.saved.marks.iter().find(|m| m.0 == track.path).map(|m| m.1.clone()).unwrap_or_default();
        deck.cues = marks.cues;
        deck.grid = marks.grid;
        deck.home = 0.0;
        deck.preview = false;
        deck.looping = false;
        deck.roll = None;
        deck.reverse = false;
        deck.hold = None;
        deck.taps.clear();
        deck.parts = [1.0; PARTS];
        deck.off = [false; PARTS];
        deck.chop = None;
        deck.slice = None;
        deck.shown = 0.0;
        deck.wound = false;
        deck.seeking = None;
        deck.resume = 0.0;
        deck.speed = 1.0;
        deck.easing = false;
        deck.counted = false;
        deck.cued = false;
        let lift = self.evenness(&track);
        let deck = &mut self.decks[d];
        deck.lift = lift;
        deck.track = Some(track);
        self.cover_up();
        if self.saved.autogain {
            self.decks[d].trim = 0.0;
            self.level_out(d);
        }
    }

    fn look_inside(&self, ctx: &egui::Context, path: PathBuf) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let (art, lyrics) = details(&path);
            let _ = tx.send(Msg::Details(path, art, lyrics));
            ctx.request_repaint();
        });
    }

    fn cover(&self, d: usize) -> Option<&Cover> {
        self.decks[d].cover.as_ref()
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

    fn upcoming(&mut self, auto: bool) -> Option<u64> {
        if let Some(&id) = self.queue.first() {
            return Some(id);
        }
        let place = self.decks[self.live].entry.and_then(|id| self.find(id));
        let gap = self.gap.and_then(|(list, at)| Some((self.lists.iter().position(|l| l.id == list)?, at)));
        let (list, next) = match (place, gap) {
            (Some((list, at)), _) => (list, at + 1),
            (None, Some((list, at))) => (list, at),
            _ => (self.active, 0),
        };
        let wrap = !auto || self.saved.repeat == Repeat::All;
        if self.saved.shuffle {
            let current = self.decks[self.live].entry;
            let fresh = |app: &Self| -> Vec<u64> {
                app.lists[list].entries.iter().map(|e| e.id).filter(|id| !app.played.contains(id)).collect()
            };
            let mut left = fresh(self);
            if left.is_empty() && wrap {
                self.played.clear();
                if self.lists[list].entries.len() > 1 {
                    self.played.extend(current);
                }
                left = fresh(self);
            }
            return if left.is_empty() { None } else { Some(left[self.random(left.len())]) };
        }
        let entries = &self.lists[list].entries;
        entries.get(next).or(entries.first().filter(|_| wrap)).map(|e| e.id)
    }

    fn next(&mut self, ctx: &egui::Context, auto: bool) {
        self.finish_mix();
        let live = self.live;
        let entry = self.decks[live].entry;
        if auto
            && self.saved.repeat == Repeat::One
            && let Some(id) = entry
        {
            self.open(ctx, live, id, true);
            return;
        }
        self.history.extend(entry);
        for _ in 0..20 {
            let Some(id) = self.upcoming(auto) else { return };
            if self.open(ctx, live, id, true) {
                return;
            }
        }
    }

    fn previous(&mut self, ctx: &egui::Context) {
        self.finish_mix();
        if self.position(self.live) > 3.0 && !self.live(self.live) {
            return self.seek(self.live, 0.0);
        }
        while let Some(id) = self.history.pop() {
            if self.find(id).is_some() {
                self.open(ctx, self.live, id, true);
                return;
            }
        }
        let place = self.decks[self.live].entry.and_then(|id| self.find(id));
        let (list, at) = place.unwrap_or((self.active, 0));
        let entries = &self.lists[list].entries;
        if let Some(id) = entries.get((at + entries.len()).saturating_sub(1) % entries.len().max(1)).map(|e| e.id) {
            self.open(ctx, self.live, id, true);
        }
    }

    fn play_entry(&mut self, ctx: &egui::Context, id: u64) {
        self.finish_mix();
        self.history.extend(self.decks[self.live].entry.filter(|e| *e != id));
        self.open(ctx, self.live, id, true);
    }

    fn seek(&mut self, d: usize, secs: f32) {
        if let Some(e) = &self.engine
            && self.decks[d].track.as_ref().is_some_and(|t| !t.live())
        {
            let secs = secs.clamp(0.0, (self.decks[d].duration - 0.2).max(0.0));
            e.seek(d, secs);
            let from = self.decks[d].loop_from;
            let len = self.beat(d) * self.decks[d].loop_size;
            self.decks[d].looping &= (from - 0.02..from + len).contains(&secs);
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
        if let Some(track) = self.decks[d].track.clone().filter(|t| t.live()) {
            let calling = self.decks[d].on_air.as_ref().is_some_and(|o| o.connecting);
            if self.playing(d) || calling {
                self.halt(d);
            } else {
                self.load(ctx, d, track, true);
                if !self.playing(1 - d) {
                    self.live = d;
                }
            }
            return;
        }
        if self.toggle_tube(ctx, d) {
            return;
        }
        if std::mem::take(&mut self.decks[d].preview) {
            self.live = d;
            return;
        }
        if self.decks[d].track.is_none() {
            if let Some(id) = self.upcoming(false) {
                self.open(ctx, d, id, true);
            }
        } else if let Some(e) = &self.engine {
            e.play(d, !e.playing(d));
        }
        self.decks[d].cued = false;
        if !self.playing(1 - d) {
            if self.live != d {
                self.replan();
            }
            self.live = d;
            let private = self.decks[d].listen && self.saved.view == View::Mixer;
            if self.gains()[d] < 0.99 && !private {
                self.cross = 0.5;
            }
        }
    }

    fn toggle_live(&mut self, ctx: &egui::Context) {
        self.finish_mix();
        self.toggle(ctx, self.live);
    }

    fn start_mix(&mut self, ctx: &egui::Context, auto: bool) {
        let to = 1 - self.live;
        if self.mix.is_some() {
            return;
        }
        if self.tube.waiting[to].is_some() {
            return;
        }
        self.replan();
        let cued = self.saved.view == View::Mixer && self.decks[to].cued;
        if self.decks[to].track.is_some() && (cued || self.playing(to)) {
            if let Some(e) = &self.engine {
                e.play(to, true);
            }
            self.decks[to].cued = false;
        } else {
            let Some(id) = self.upcoming(auto) else { return };
            if self.not_here_yet(ctx, id, auto) {
                return;
            }
            self.history.extend(self.decks[self.live].entry);
            if !self.open(ctx, to, id, true) {
                return;
            }
        }
        self.cross = self.live as f32;
        let style = match self.saved.blend {
            Blend::Random => [Blend::Fade, Blend::Bass, Blend::Filter, Blend::Echo, Blend::Cut, Blend::Roll, Blend::Spin][self.random(7)],
            Blend::Stems if !self.parted(0) || !self.parted(1) => Blend::Bass,
            style => style,
        };
        let from = self.grid(self.live).map_or(self.position(self.live), |g| g.floor(self.position(self.live), 1.0));
        self.mix = Some(Mix { to, t: 0.0, matched: false, style, from, fired: false });
    }

    fn gains(&self) -> [f32; 2] {
        crossfade(self.cross, self.saved.sharp && self.mix.is_none())
    }

    fn finish_mix(&mut self) {
        if self.saved.view == View::Player
            && let Some(mix) = self.mix.take()
        {
            self.halt(1 - mix.to);
            self.live = mix.to;
            self.cross = mix.to as f32;
        }
    }

    pub fn show_view(&mut self, view: View) {
        if view == View::Player {
            self.finish_mix_now();
            self.halt(1 - self.live);
            for deck in &mut self.decks {
                deck.speed = 1.0;
                deck.looping = false;
                deck.roll = None;
                deck.hold = None;
                deck.reverse = false;
                deck.sync = false;
                deck.easing = false;
                deck.preview = false;
                deck.chop = None;
                deck.touch = None;
            }
        } else {
            self.cross = 0.5;
        }
        self.saved.view = view;
        self.talk = false;
        self.plug_headphones();
    }

    fn finish_mix_now(&mut self) {
        if let Some(mix) = self.mix.take() {
            self.live = mix.to;
            self.cross = mix.to as f32;
        }
    }

    fn analysis(&self, d: usize) -> Option<&Arc<Analysis>> {
        self.analyses.get(&self.decks[d].track.as_ref()?.path)?.as_ref()
    }

    fn snapshot(&mut self, at: usize) {
        let list = &self.lists[at];
        self.undo.push(Undo { list: list.id, name: list.name.clone(), at, entries: list.entries.clone() });
        if self.undo.len() > 30 {
            self.undo.remove(0);
        }
    }

    fn undo(&mut self) {
        let Some(u) = self.undo.pop() else { return };
        let at = self.lists.iter().position(|l| l.id == u.list).unwrap_or_else(|| {
            let at = u.at.min(self.lists.len());
            self.lists.insert(at, Playlist::new(u.list, u.name));
            at
        });
        self.lists[at].entries = u.entries;
        self.lists[at].sorted = None;
        self.lists[at].touch();
        self.active = at;
        for deck in &mut self.decks {
            if deck.entry.is_none()
                && let Some(track) = &deck.track
            {
                deck.entry = self.lists[at].entries.iter().find(|e| e.track.path == track.path).map(|e| e.id);
            }
        }
        self.replan();
    }

    fn clear(&mut self) {
        let all = self.lists[self.active].entries.iter().map(|e| e.id).collect();
        self.remove(&all);
    }

    fn remove(&mut self, ids: &HashSet<u64>) {
        if ids.is_empty() {
            return;
        }
        self.snapshot(self.active);
        self.forget(ids);
        self.lists[self.active].remove(ids);
        self.replan();
    }

    fn forget(&mut self, ids: &HashSet<u64>) {
        if let Some(id) = self.decks[self.live].entry.filter(|id| ids.contains(id))
            && let Some((list, at)) = self.find(id)
        {
            let list = &self.lists[list];
            let before = list.entries[..at].iter().filter(|e| !ids.contains(&e.id)).count();
            self.gap = Some((list.id, before));
        }
        self.queue.retain(|id| !ids.contains(id));
        self.history.retain(|id| !ids.contains(id));
        for deck in &mut self.decks {
            deck.entry = deck.entry.filter(|id| !ids.contains(id));
        }
    }

    fn close_list(&mut self, at: usize) {
        self.snapshot(at);
        let ids = self.lists[at].entries.iter().map(|e| e.id).collect();
        self.forget(&ids);
        self.lists.remove(at);
        if self.lists.is_empty() {
            let id = self.id();
            self.lists.push(Playlist::new(id, "Playlist".into()));
        }
        if self.active > at || self.active >= self.lists.len() {
            self.active -= 1;
        }
        self.replan();
    }

    fn new_list(&mut self) -> usize {
        let id = self.id();
        let taken = |n: &str| self.lists.iter().any(|l| l.name == n);
        let name = (2..).map(|i| format!("Playlist {i}")).find(|n| !taken(n)).unwrap();
        self.lists.push(Playlist::new(id, name));
        self.active = self.lists.len() - 1;
        self.active
    }

    fn replan(&mut self) {
        if let Some(p) = &mut self.preload
            && !p.cancelled
        {
            p.cancelled = true;
            if let Some(e) = &mut self.engine {
                e.cancel_preload(self.live);
            }
        }
    }

    fn follow(&mut self, ctx: &egui::Context) {
        let live = self.live;
        if let Some(p) = &self.preload
            && self.engine.as_mut().is_some_and(|e| e.adopt(live, p.generation))
        {
            let id = p.entry;
            self.preload = None;
            if let Some((list, at)) = self.find(id) {
                self.history.extend(self.decks[live].entry.filter(|e| *e != id));
                if let Some(old) = self.decks[live].track.as_ref().filter(|_| self.decks[live].duration > tools::LONG) {
                    self.ledger.edit(&old.path, |n| n.at = 0.0);
                }
                let track = self.lists[list].entries[at].track.clone();
                self.arrive(live, id);
                self.settle(ctx, live, track);
            }
        }
        let deck = &self.decks[live];
        let left = (deck.duration - self.position(live)) / self.pace(live);
        if self.playing(live)
            && self.preload.as_ref().is_none_or(|p| p.cancelled)
            && self.mix.is_none()
            && !self.saved.automix
            && !self.stop_after
            && self.part.1.is_none()
            && !deck.looping
            && !self.playing(1 - live)
            && deck.duration > 0.0
            && left < PRELOAD
        {
            let same = deck.entry.filter(|_| self.saved.repeat == Repeat::One);
            let Some(id) = same.or_else(|| self.upcoming(true)) else { return };
            let Some((list, at)) = self.find(id) else { return };
            let track = self.lists[list].entries[at].track.clone();
            let gain = self.evenness(&track);
            let Some(e) = &mut self.engine else { return };
            let generation = e.preload(live, &track.path, gain).unwrap_or(u32::MAX);
            self.preload = Some(Preload { generation, entry: id, cancelled: false });
        }
    }

    fn set_gain(&mut self, band: usize, gain: f32) {
        self.saved.bands[band] = ((gain * 10.0).round() / 10.0).clamp(GAIN_MIN, GAIN_MAX);
        self.push_equalizer();
    }

    fn sync_params(&mut self) {
        self.sync_jam();
        let Some(e) = &self.engine else { return };
        e.shared.set_volume(self.saved.volume * self.saved.volume * self.hush);
        e.rack.duck.store(self.talk && self.saved.view == View::Mixer, Ordering::Relaxed);
        e.rack.level.store(self.saved.sample_level.to_bits(), Ordering::Relaxed);
        e.rack.blend.store(self.saved.cue_mix.to_bits(), Ordering::Relaxed);
        e.shared.set_bypass_if_changed(self.bypass);
        e.shared.set_mood(if self.saved.view == View::Player { self.saved.mood } else { [0.0; MOODS] });
        e.split.store(self.split && self.saved.view == View::Mixer, Ordering::Relaxed);
        let plain = Deck::default();
        let mixing = self.saved.view == View::Mixer;
        let cross = if mixing || self.mix.is_some() { self.gains() } else { [1.0; 2] };
        let mut shade = [None; 2];
        if let Some(mix) = &self.mix {
            let [out, new] = shades(mix.style, mix.t.min(1.0));
            shade[1 - mix.to] = Some(out);
            shade[mix.to] = Some(new);
        }
        let player = self.saved.view == View::Player;
        for d in 0..2 {
            let own = &self.decks[d];
            let deck = if mixing { own } else { &plain };
            let beat = self.beat(d);
            let eq = |v: f32, killed: bool| if killed { -48.0 } else { eq_db(v) };
            let (loop_start, loop_beats) = match deck.roll {
                _ if deck.chop.is_some() => deck.chop.unwrap(),
                Some(size) => (own.roll_from, size),
                None if own.looping => (own.loop_from, own.loop_size),
                None => (0.0, 0.0),
            };
            let on = |v: bool| if v { 1.0 } else { 0.0 };
            e.decks[d].hold(deck.hold);
            let shade = shade[d].unwrap_or(tools::Shade { cross: cross[d], dry: 1.0, filter: 0.0, echo: 0.0, bass: true, parts: [1.0; PARTS] });
            let (across, up) = deck.touch.unwrap_or((0.0, 0.0));
            let filter = if shade.filter != 0.0 { shade.filter } else if across.abs() > 0.06 { across } else { deck.filter };
            let levels = if mixing { self.part_levels(d, shade.parts) } else { [1.0; PARTS] };
            e.decks[d].part(levels, std::array::from_fn(|p| if deck.aim == 0 || deck.aim == p + 1 { 1.0 } else { 0.0 }));
            let mute = if deck.mute { 0.0 } else { 1.0 };
            for (param, value) in [
                (Param::Trim, 10f32.powf(deck.trim / 20.0) * shade.dry),
                (Param::High, eq(deck.high, deck.kills[0])),
                (Param::Mid, eq(deck.mid, deck.kills[1])),
                (Param::Low, eq(deck.low, deck.kills[2] || !shade.bass)),
                (Param::Filter, filter),
                (Param::Echo, deck.echo.max(shade.echo).max(up)),
                (Param::Reverb, deck.reverb.max(-up)),
                (Param::Pan, deck.pan),
                (Param::Fader, deck.fader * deck.fader * mute),
                (Param::Cross, shade.cross),
                (Param::Speed, self.pace(d)),
                (Param::EchoTime, beat * 0.75 / own.speed),
                (Param::LoopStart, loop_start),
                (Param::Loop, beat * loop_beats),
                (Param::Reverse, on(deck.reverse)),
                (Param::Slip, on(deck.slip || deck.roll.is_some() || deck.chop.is_some())),
                (Param::Snap, on(deck.chop.is_some())),
                (Param::Bend, deck.bend),
                (Param::KeyLock, on(deck.lock || player)),
                (Param::Pitch, 2f32.powf(deck.pitch as f32 / 12.0)),
                (Param::FxKind, deck.fx as f32),
                (Param::FxAmount, if deck.fx == 0 { 0.0 } else { deck.fx_amount }),
                (Param::FxPeriod, beat * PERIODS[deck.fx_beats]),
                (Param::Grid, self.grid(d).map_or(0.0, |g| g.offset)),
                (Param::Listen, on(deck.listen)),
                (Param::Vocal, on(deck.vocal || (player && self.karaoke && !self.bypass))),
                (Param::ReplayGain, on(self.saved.normalize)),
                (Param::Bleep, self.bleep_kind()),
            ] {
                e.decks[d].set(param, value);
            }
        }
    }

    fn advance(&mut self, ctx: &egui::Context, dt: f32) {
        self.listen_in();
        self.keep_going();
        self.tube_ahead(ctx);
        self.follow(ctx);
        self.skip_silence(ctx);
        self.repeat_part();
        self.note_tape();
        self.log_listening(dt);
        for d in 0..2 {
            self.wind(ctx, d);
            self.count_play(d);
        }
        self.split_decks(ctx);
        self.prepare_next(ctx);
        self.doze(ctx);
        self.rouse(ctx);
        self.match_mix();
        for deck in &mut self.decks {
            if deck.easing && !deck.sync {
                deck.speed += (1.0 - deck.speed) * (dt * 0.3).min(1.0);
                if (deck.speed - 1.0).abs() < 0.0005 {
                    deck.speed = 1.0;
                    deck.easing = false;
                }
            }
        }
        self.settle_platters(dt);
        self.follow_beat();
        let live = self.live;
        let finished = |app: &Self, d: usize| app.engine.as_ref().is_some_and(|e| e.finished(d));
        if let Some(mix) = &mut self.mix {
            mix.t += dt / self.saved.mix_secs.max(0.5);
            let (to, t, matched) = (mix.to, mix.t.min(1.0), mix.matched);
            let spin = mix.style == Blend::Spin && t >= 0.5 && !std::mem::replace(&mut mix.fired, t >= 0.5);
            let (rolling, from) = (mix.style == Blend::Roll, mix.from);
            if spin && let Some(e) = &self.engine {
                e.stop(live, crate::deck::Stop::Spinback);
            }
            if rolling {
                self.decks[live].chop = tools::roll_out(t).map(|size| (from, size));
            }
            self.cross = if to == 1 { t } else { 1.0 - t };
            if t >= 1.0 {
                self.halt(live);
                self.live = to;
                self.mix = None;
                self.preload = None;
                self.decks[live].chop = None;
                if matched {
                    self.decks[to].sync = false;
                    self.decks[to].easing = true;
                }
            }
        } else if finished(self, live) && self.tube.waiting[live].is_none() {
            if self.playing(1 - live) {
                self.live = 1 - live;
                self.preload = None;
            } else {
                if self.gains()[live] < 0.99 {
                    self.cross = 0.5;
                }
                if self.stop_after {
                    if self.position(live) > 0.0 {
                        self.set_stop_after(false);
                        self.seek(live, 0.0);
                    }
                } else if self.saved.repeat == Repeat::One || self.upcoming(true).is_some() {
                    self.next(ctx, true);
                }
            }
        } else if self.saved.automix
            && !self.stop_after
            && self.saved.repeat != Repeat::One
            && self.playing(live)
            && !self.playing(1 - live)
            && !self.decks[live].looping
            && self.decks[live].duration > self.saved.mix_secs * 2.0
            && (self.decks[live].duration - self.position(live)) / self.pace(live) < self.saved.mix_secs
            && self.part.1.is_none()
        {
            self.start_mix(ctx, true);
        }
    }

    fn reconnect(&mut self, ctx: &egui::Context) {
        if self.engine.as_ref().is_some_and(|e| e.phones_lost()) {
            self.error = Some("The headphone output went away. Pick it again in Settings".into());
            if let Some(e) = &mut self.engine {
                let _ = e.headphones(None);
            }
        }
        if self.engine.as_ref().is_some_and(|e| e.lost()) {
            self.rebuild(ctx);
        }
    }

    fn rebuild(&mut self, ctx: &egui::Context) {
        let Some(old) = self.engine.take() else { return };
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

    fn obey(&mut self, ctx: &egui::Context) {
        while let Ok(remote) = self.remotes.try_recv() {
            let live = self.live;
            match remote {
                Remote::Play if !self.playing(live) => self.toggle_live(ctx),
                Remote::Pause if self.playing(live) => self.toggle_live(ctx),
                Remote::Play | Remote::Pause => {}
                Remote::Toggle => self.toggle_live(ctx),
                Remote::Next => self.next(ctx, false),
                Remote::Previous => self.previous(ctx),
                Remote::Stop => {
                    if self.playing(live) {
                        self.toggle_live(ctx);
                    }
                    self.seek(self.live, 0.0);
                }
                Remote::SeekBy(by) => self.seek(live, self.position(live) + by),
                Remote::SeekTo(at) => self.seek(live, at),
                Remote::Volume(v) => self.saved.volume = v.clamp(0.0, 1.0),
                Remote::Raise => ctx.send_viewport_cmd(egui::ViewportCommand::Focus),
                Remote::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            }
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        let combo = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        let player = self.saved.view == View::Player;
        if combo(Modifiers::COMMAND, Key::F) {
            let field = if !player { "mixer filter" } else if self.saved.wall { "wall filter" } else { "playlist filter" };
            ctx.memory_mut(|m| m.request_focus(Id::unique(field)));
        }
        if combo(Modifiers::COMMAND, Key::K) {
            self.toggle_finder();
        }
        if player && combo(Modifiers::COMMAND, Key::G) {
            self.saved.wall = !self.saved.wall;
        }
        if self.finder.is_some() {
            return;
        }
        if ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        self.type_pads(ctx);
        for (key, by) in [(Key::ArrowUp, 0.05), (Key::ArrowDown, -0.05)] {
            if combo(Modifiers::COMMAND, key) || (!player && combo(Modifiers::NONE, key)) {
                self.saved.volume = (self.saved.volume + by).clamp(0.0, 1.0);
            }
        }
        if combo(Modifiers::COMMAND, Key::Z) {
            self.undo();
        }
        if player && !self.saved.wall {
            self.table_keys(ctx);
        }
        let hit = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        let live = self.live;
        if combo(Modifiers::COMMAND, Key::M) {
            self.set_mini(ctx, self.mini.is_none());
        }
        if hit(Key::F11) {
            self.set_stage(ctx, !self.stage);
        }
        if hit(Key::Space) {
            self.toggle_live(ctx);
        }
        if hit(Key::N) {
            self.next(ctx, false);
        }
        if hit(Key::P) {
            self.previous(ctx);
        }
        if hit(Key::E) {
            self.equalizer_open = !self.equalizer_open && player;
        }
        if hit(Key::X) {
            self.toggle_bleep(ctx);
        }
        if hit(Key::B) {
            self.bypass = !self.bypass;
        }
        if hit(Key::ArrowRight) {
            self.seek(live, self.position(live) + 5.0);
        }
        if hit(Key::ArrowLeft) {
            self.seek(live, self.position(live) - 5.0);
        }
        if player {
            for (key, by) in [(Key::Comma, -0.05), (Key::Period, 0.05)] {
                if hit(key) {
                    self.change_pace(by);
                }
            }
            if hit(Key::A) {
                self.mark_part();
            }
            if hit(Key::R) {
                self.room_open = !self.room_open;
            }
            return;
        }
        if hit(Key::G) {
            self.jam.drums = !self.jam.drums;
        }
        if hit(Key::M) {
            self.start_mix(ctx, false);
        }
        if hit(Key::L) {
            self.toggle_loop(live, self.decks[live].loop_size);
        }
        if hit(Key::S) {
            self.toggle_sync(live);
        }
        if hit(Key::K) {
            self.decks[live].lock = !self.decks[live].lock;
        }
        if hit(Key::T) {
            self.talk = !self.talk;
        }
        if hit(Key::V) {
            self.flip_part(live, crate::stems::VOCALS);
        }
        if hit(Key::D) {
            self.double(ctx);
        }
        for (p, key) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6].into_iter().enumerate() {
            if combo(Modifiers::COMMAND, key) {
                self.flip_part(live, p);
            }
        }
        if hit(Key::I) {
            self.loop_in(live);
        }
        if hit(Key::O) {
            self.loop_out(live);
        }
        for (slot, key) in [Key::F1, Key::F2, Key::F3, Key::F4, Key::F5, Key::F6, Key::F7, Key::F8].into_iter().enumerate() {
            if hit(key) {
                self.shoot(slot);
            }
        }
        for (key, by) in [(Key::Comma, -0.04), (Key::Period, 0.04)] {
            if ctx.input(|i| i.key_down(key)) {
                self.decks[live].nudge = by;
            }
        }
        let (down, up) = ctx.input(|i| {
            let fresh = |e: &egui::Event| matches!(e, egui::Event::Key { key: Key::C, pressed: true, repeat: false, .. });
            (i.events.iter().any(fresh), i.key_released(Key::C))
        });
        if down {
            self.cue_down(live);
        }
        if up {
            self.cue_up(live);
        }
        let digits = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8];
        for (slot, key) in digits.into_iter().enumerate() {
            if hit(key) {
                self.cue(live, slot);
            }
        }
    }
}

impl eframe::App for Needledrop {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.dt = self.clock.elapsed().as_secs_f32();
        self.clock = Instant::now();
        self.receive(ctx);
        self.obey(ctx);
        self.obey_midi(ctx);
        self.serve_phone(ctx);
        self.reconnect(ctx);
        self.advance(ctx, self.dt);
        self.sync_params();
        let tint = self.decks[self.live].cover.as_ref().and_then(|c| c.tint).filter(|_| self.saved.tinted);
        set_accent(tint.unwrap_or(SWATCHES[self.saved.accent.min(SWATCHES.len() - 1)].0));
        let mut busy = self.mix.is_some();
        if let Some(e) = &self.engine {
            let dt = self.dt.min(0.1);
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
            busy |= self.any_sample() || self.jamming();
            busy |= self.decks.iter().any(|d| d.on_air.as_ref().is_some_and(|o| o.connecting));
            busy |= e.recording() || self.decks.iter().any(|d| d.hold.is_some());
        }
        let (live, at) = (self.live, self.position(self.live));
        let playing = self.playing(live);
        if let Some(media) = &mut self.media {
            let deck = &self.decks[live];
            let art = deck.cover.as_ref().and_then(|c| c.file.as_deref());
            media.update(deck.track.as_deref(), deck.duration, art, playing, at, self.saved.volume);
        }
        if busy || self.spectrum.moving() || self.analyzer.moving() {
            ctx.request_repaint();
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let dropped: Vec<PathBuf> =
            ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        self.add(&ctx, dropped);
        self.keys(&ctx);
        if self.stage {
            self.stage(ui);
            self.finder_window(&ctx);
            return;
        }
        let size = ctx.content_rect().size();
        if self.mini.is_some() || size.x < 600.0 || size.y < 400.0 {
            self.compact(ui);
            return;
        }
        if self.saved.view == View::Mixer {
            self.fill_samples(&ctx);
        }
        match self.saved.view {
            View::Player => self.player(ui),
            View::Mixer => {
                let narrow = ctx.content_rect().width() < 1300.0;
                Panel::left("mixer playlist")
                    .exact_size(if narrow { 248.0 } else { 296.0 })
                    .resizable(false)
                    .frame(Frame::new().fill(PANEL).inner_margin(Margin { left: 16, right: 12, top: 16, bottom: 0 }))
                    .show(ui, |ui| self.mixer_playlist(ui));
                egui::CentralPanel::no_frame()
                    .frame(Frame::new().fill(BG).inner_margin(Margin { left: 16, right: 16, top: 16, bottom: 4 }))
                    .show(ui, |ui| {
                        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.desk(ui));
                    });
            }
        }
        self.settings_window(&ctx);
        self.tag_window(&ctx);
        self.rule_window(&ctx);
        self.stats_window(&ctx);
        self.room_window(&ctx);
        self.finder_window(&ctx);
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let rect = ctx.content_rect();
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::unique("drop")));
            p.rect_filled(rect, 0.0, BG.gamma_multiply(0.88));
            p.text(rect.center(), Align2::CENTER_CENTER, "Release to add to the playlist", medium(30.0), TEXT);
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if !self.restoring {
            let paths = |l: &Playlist| l.entries.iter().map(|e| e.track.path.clone()).collect();
            self.saved.lists = self.lists.iter().map(|l| (l.name.clone(), paths(l))).collect();
            self.saved.tubes = self.tubes();
            self.saved.active = self.active;
            self.saved.at = self.decks[self.live].entry.and_then(|id| self.find(id));
            self.saved.resume = self.position(self.live);
            (0..2).for_each(|d| self.bookmark(d));
        }
        eframe::set_value(storage, eframe::APP_KEY, &self.saved);
        self.ledger.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::Console;
    use eframe::egui::{Event, PointerButton, RawInput};
    use rodio::SampleRate;
    use std::time::Duration;

    const SIZE: egui::Vec2 = vec2(1400.0, 900.0);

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

    fn setup(view: View) -> (egui::Context, Needledrop, Console) {
        let ctx = egui::Context::default();
        let (engine, console) = Engine::offline(SampleRate::new(8000).unwrap());
        let app = Needledrop::build(&ctx, Saved { view, ..Default::default() }, Ok(engine));
        (ctx, app, console)
    }

    fn drag(ctx: &egui::Context, app: &mut Needledrop, id: Id, by: egui::Vec2) {
        for _ in 0..3 {
            frame(ctx, app, SIZE, vec![]);
        }
        let from = ctx.read_response(id).unwrap().rect.center();
        frame(ctx, app, SIZE, vec![Event::PointerMoved(from)]);
        frame(ctx, app, SIZE, vec![press(from, true)]);
        frame(ctx, app, SIZE, vec![Event::PointerMoved(from + by)]);
        frame(ctx, app, SIZE, vec![press(from + by, false)]);
    }

    fn ghosts(n: usize) -> Vec<Arc<Track>> {
        (0..n).map(|i| Arc::new(Track::read(PathBuf::from(format!("/missing/{i}.mp3"))))).collect()
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("needledrop-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn silence(app: &mut Needledrop, console: &mut Console, dir: &Path, names: &[&str]) -> Vec<Arc<Track>> {
        let tape = |name: &&str| {
            let path = dir.join(name);
            app.engine.as_mut().unwrap().record(path.clone()).unwrap();
            console.by_ref().take(8000 * 2 * 10).for_each(drop);
            app.engine.as_mut().unwrap().stop_recording().unwrap().unwrap();
            Arc::new(Track::read(path))
        };
        names.iter().map(tape).collect()
    }

    fn run(ctx: &egui::Context, app: &mut Needledrop, console: &mut Console, secs: f32) {
        for _ in 0..(secs * 20.0) as usize {
            console.by_ref().take(800).for_each(drop);
            app.advance(ctx, 0.05);
            app.sync_params();
        }
    }

    #[test]
    fn dragging_a_node_changes_only_that_band() {
        let (ctx, mut app, _console) = setup(View::Mixer);
        app.saved.desk = Desk::Equalizer;
        drag(&ctx, &mut app, Id::unique(("band", 3usize)), vec2(0.0, -60.0));
        assert!(app.saved.bands[3] > 3.0, "{:?}", app.saved.bands);
        assert!(app.saved.bands.iter().enumerate().all(|(i, g)| i == 3 || *g == 0.0));
    }

    #[test]
    fn equalizer_sliders_and_presets_reach_the_engine() {
        let (ctx, mut app, _console) = setup(View::Player);
        app.equalizer_open = true;
        drag(&ctx, &mut app, Id::unique(("slider", 5usize)), vec2(0.0, -60.0));
        assert!(app.saved.bands[4] > 3.0 && app.saved.bands[3] == 0.0, "{:?}", app.saved.bands);
        let gains = |app: &Needledrop| app.engine.as_ref().unwrap().shared.gains();
        assert_eq!(gains(&app), app.saved.bands);
        app.saved.equalizer = false;
        app.push_equalizer();
        assert_eq!(gains(&app), [0.0; 10]);
    }

    #[test]
    fn console_controls_move_their_own_channel() {
        let (ctx, mut app, _console) = setup(View::Mixer);
        drag(&ctx, &mut app, Id::unique(("Channel B", "Low")), vec2(0.0, 80.0));
        assert!(app.decks[1].low < -0.5 && app.decks[0].low == 0.0);
        drag(&ctx, &mut app, Id::unique(("Channel A", "fader")), vec2(0.0, 40.0));
        assert!(app.decks[0].fader < 0.5 && app.decks[1].fader == 1.0);
        drag(&ctx, &mut app, Id::unique("crossfader"), vec2(300.0, 0.0));
        assert_eq!(app.cross, 1.0);
    }

    fn center(ctx: &egui::Context, app: &mut Needledrop, id: Id) -> Pos2 {
        for _ in 0..3 {
            frame(ctx, app, SIZE, vec![]);
        }
        ctx.read_response(id).unwrap().rect.center()
    }

    #[test]
    fn explicit_words_in_the_lyrics_are_covered_only_while_the_bleep_is_on() {
        let dir = folder("bleep");
        let (ctx, mut app, mut console) = setup(View::Player);
        let tracks = silence(&mut app, &mut console, &dir, &["one.wav", "two.wav"]);
        std::fs::write(dir.join("one.lrc"), "[00:01.00]Clean words here\n[00:03.00]Oh shit\n[00:05.00]Clean again").unwrap();
        app.insert(0, None, tracks);
        app.open(&ctx, 0, app.lists[0].entries[0].id, true);
        let start = Instant::now();
        while !app.decks[0].lyrics.synced {
            app.receive(&ctx);
            assert!(start.elapsed().as_secs() < 20);
        }
        let mut loudest = |app: &mut Needledrop, at: f32| {
            app.seek(0, at);
            app.sync_params();
            console.by_ref().take(3200).for_each(drop);
            console.by_ref().take(3200).fold(0f32, |m, s| m.max(s.abs()))
        };
        assert!(app.decks[0].covered == 0 && loudest(&mut app, 3.4) < 1e-4);
        app.toggle_bleep(&ctx);
        assert_eq!(app.decks[0].covered, 1);
        assert!(loudest(&mut app, 3.4) > 0.02 && loudest(&mut app, 1.2) < 1e-3);
        app.saved.bleep.sound = 3;
        assert!(loudest(&mut app, 3.4) < 1e-3);
        app.open(&ctx, 0, app.lists[0].entries[1].id, true);
        assert_eq!(app.decks[0].covered, 0);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn drums_and_synth_follow_the_live_deck_and_the_mouse() {
        let dir = folder("jam");
        let (ctx, mut app, mut console) = setup(View::Mixer);
        let tracks = silence(&mut app, &mut console, &dir, &["one.wav"]);
        let grid = Some(Grid { bpm: 100.0, offset: 0.2 });
        app.saved.marks = vec![(tracks[0].path.clone(), Marks { grid, ..Default::default() })];
        app.insert(0, None, tracks);
        app.open(&ctx, 0, app.lists[0].entries[0].id, true);
        app.saved.desk = Desk::Drums;
        app.saved.score.steps = [0; 6];
        let (first, last) = [2usize, 5].map(|s| Id::unique(("step", 1usize, s))).map(|id| center(&ctx, &mut app, id)).into();
        frame(&ctx, &mut app, SIZE, vec![Event::PointerMoved(first)]);
        frame(&ctx, &mut app, SIZE, vec![press(first, true)]);
        for i in 1..=6 {
            frame(&ctx, &mut app, SIZE, vec![Event::PointerMoved(first.lerp(last, i as f32 / 6.0))]);
        }
        frame(&ctx, &mut app, SIZE, vec![press(last, false)]);
        assert_eq!(app.saved.score.steps, [0, 0b111100, 0, 0, 0, 0]);
        app.jam.drums = true;
        app.decks[0].speed = 1.1;
        run(&ctx, &mut app, &mut console, 1.0);
        assert!((app.saved.score.bpm - 110.0).abs() < 0.01);
        let groove = app.engine.as_ref().unwrap().groove.clone();
        assert!(groove.lead.load(Ordering::Relaxed) == 1 && groove.step.load(Ordering::Relaxed) < 16);

        app.saved.desk = Desk::Synth;
        app.saved.score.latch = true;
        let pad = center(&ctx, &mut app, Id::unique(("synth", 3usize)));
        let click = |app: &mut Needledrop| {
            frame(&ctx, app, SIZE, vec![Event::PointerMoved(pad)]);
            frame(&ctx, app, SIZE, vec![press(pad, true)]);
            app.sync_params();
            frame(&ctx, app, SIZE, vec![press(pad, false)]);
            app.sync_params();
            groove.held.load(Ordering::Relaxed)
        };
        assert_eq!(click(&mut app), 1 << 3);
        app.saved.score.chord = true;
        app.sync_params();
        assert_eq!(groove.held.load(Ordering::Relaxed), 0b10101 << 3);
        assert_eq!(click(&mut app), 0);
        app.show_view(View::Player);
        app.sync_params();
        assert!(!groove.drums.load(Ordering::Relaxed) && !app.jam.drums);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn every_window_size_lays_out() {
        for view in [View::Player, View::Mixer] {
            let (ctx, mut app, _console) = setup(view);
            app.insert(0, None, ghosts(40));
            app.shelf.fill(ghosts(40));
            app.saved.columns = [true; 4];
            app.edit_tags(ghosts(2));
            app.stats_open = true;
            app.saved.stations = vec![Station { name: "One".into(), url: "http://localhost/".into(), about: "Jazz".into() }];
            app.queue = app.lists[0].entries.iter().take(3).map(|e| e.id).collect();
            for (page, tab) in [Tab::Collection, Tab::Radio, Tab::Queue, Tab::Playing, Tab::Radio].into_iter().enumerate() {
                app.saved.online = [Online::Radio, Online::Podcasts, Online::YouTube][page % 3];
                app.saved.wall = page % 2 == 0;
                app.saved.analyzer = KINDS[page + 3].0;
                app.room_open = true;
                app.finder = Some(Finder::default());
                app.saved.tab = tab;
                app.settings_page = page;
                app.rule = Some(Rule::default());
                app.saved.desk = [Desk::Waves, Desk::Equalizer, Desk::Sampler, Desk::Drums, Desk::Synth][page];
                app.stage = page == 1 && view == View::Player;
                app.equalizer_open = true;
                app.settings_open = true;
                for size in [vec2(320.0, 96.0), vec2(440.0, 132.0), vec2(640.0, 480.0), vec2(951.0, 1028.0), vec2(1360.0, 880.0), vec2(2560.0, 1440.0)] {
                    for _ in 0..3 {
                        frame(&ctx, &mut app, size, vec![]);
                    }
                }
            }
        }
    }

    #[test]
    fn ctrl_m_opens_the_mini_player_and_a_plain_m_mixes() {
        let dir = folder("keys");
        let (ctx, mut app, mut console) = setup(View::Mixer);
        let tracks = silence(&mut app, &mut console, &dir, &["one.wav", "two.wav"]);
        app.insert(0, None, tracks);
        app.open(&ctx, 0, app.lists[0].entries[0].id, true);
        run(&ctx, &mut app, &mut console, 0.2);
        let tap = |app: &mut Needledrop, modifiers: Modifiers| {
            let key = |pressed| Event::Key { key: Key::M, physical_key: None, pressed, repeat: false, modifiers };
            frame(&ctx, app, SIZE, vec![Event::ModifiersChanged(modifiers), key(true), key(false)]);
        };
        tap(&mut app, Modifiers::COMMAND | Modifiers::CTRL);
        assert!(app.mini.is_some() && app.mix.is_none());
        tap(&mut app, Modifiers::COMMAND | Modifiers::CTRL);
        assert!(app.mini.is_none() && app.mix.is_none());
        tap(&mut app, Modifiers::NONE);
        assert!(app.mini.is_none() && app.mix.is_some());
        let _ = std::fs::remove_dir_all(dir);
    }

    fn tone(path: &Path, parts: &[(f32, f32)]) -> Arc<Track> {
        let sound: Vec<i16> = parts
            .iter()
            .flat_map(|(secs, level)| (0..(secs * 8000.0) as usize).map(move |i| ((i as f32 * 0.3).sin() * level * 32000.0) as i16))
            .collect();
        let size = sound.len() as u32 * 2;
        let mut wav = [b"RIFF", (36 + size).to_le_bytes().as_slice(), b"WAVEfmt ", &16u32.to_le_bytes()].concat();
        wav.extend([1u8, 0, 1, 0, 0x40, 0x1f, 0, 0, 0x80, 0x3e, 0, 0, 2, 0, 16, 0]);
        wav.extend([b"data".as_slice(), &size.to_le_bytes()].concat());
        wav.extend(sound.iter().flat_map(|s| s.to_le_bytes()));
        std::fs::write(path, wav).unwrap();
        Arc::new(Track::read(path.to_path_buf()))
    }

    fn learned(ctx: &egui::Context, app: &mut Needledrop) {
        let start = Instant::now();
        while app.analysis(app.live).is_none() && start.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(5));
            app.receive(ctx);
        }
    }

    #[test]
    fn silence_at_both_ends_is_skipped_only_when_asked() {
        let dir = folder("quiet");
        for skip in [true, false] {
            let (ctx, mut app, mut console) = setup(View::Player);
            app.saved.skip_silence = skip;
            let tracks = vec![tone(&dir.join("a.wav"), &[(3.0, 0.0), (4.0, 0.5), (5.0, 0.0)]), tone(&dir.join("b.wav"), &[(20.0, 0.5)])];
            app.insert(0, None, tracks);
            let ids: Vec<u64> = app.lists[0].entries.iter().map(|e| e.id).collect();
            app.open(&ctx, 0, ids[0], true);
            learned(&ctx, &mut app);
            run(&ctx, &mut app, &mut console, 0.5);
            assert_eq!(app.position(0) > 2.8, skip, "{}", app.position(0));
            run(&ctx, &mut app, &mut console, 5.0);
            assert_eq!(app.decks[0].entry == Some(ids[1]), skip);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_music_keeps_going_with_tracks_like_the_last_one() {
        let dir = folder("endless");
        let (ctx, mut app, mut console) = setup(View::Player);
        let genre = |name: &str, genre: &str| Arc::new(Track { genre: genre.into(), ..(*tone(&dir.join(name), &[(4.0, 0.5)])).clone() });
        let first = genre("first.wav", "Jazz");
        let mut shelf = vec![first.clone()];
        shelf.extend((0..5).map(|i| genre(&format!("jazz{i}.wav"), "jazz")));
        shelf.extend((0..5).map(|i| genre(&format!("rock{i}.wav"), "Rock")));
        app.shelf.fill(shelf);
        app.insert(0, None, vec![first]);
        let id = app.lists[0].entries[0].id;
        app.open(&ctx, 0, id, true);
        run(&ctx, &mut app, &mut console, 0.2);
        assert_eq!(app.lists[0].entries.len(), 1);
        app.saved.endless = true;
        run(&ctx, &mut app, &mut console, 5.0);
        assert_eq!(app.lists[0].entries.len(), 6);
        assert!(app.lists[0].entries.iter().all(|e| e.track.genre.eq_ignore_ascii_case("jazz")));
        assert!(app.playing(0) && app.decks[0].entry != Some(id));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_finder_runs_commands_and_plays_or_queues_tracks() {
        let dir = folder("finder");
        let (ctx, mut app, _console) = setup(View::Player);
        app.shelf.fill(vec![tone(&dir.join("Alpha.wav"), &[(2.0, 0.5)]), tone(&dir.join("Beta.wav"), &[(2.0, 0.5)])]);
        let tap = |app: &mut Needledrop, key: Key, modifiers: Modifiers| {
            let event = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
            frame(&ctx, app, SIZE, vec![Event::ModifiersChanged(modifiers), event(true), event(false)]);
        };
        let ctrl = Modifiers::COMMAND | Modifiers::CTRL;
        let find = |app: &mut Needledrop, text: &str, modifiers| {
            tap(app, Key::K, ctrl);
            assert!(app.finder.is_some());
            frame(&ctx, app, SIZE, vec![]);
            frame(&ctx, app, SIZE, vec![Event::Text(text.into())]);
            frame(&ctx, app, SIZE, vec![]);
            tap(app, Key::Enter, modifiers);
            assert!(app.finder.is_none(), "{text}");
        };
        find(&mut app, "alph", Modifiers::NONE);
        assert_eq!(app.decks[0].track.as_ref().unwrap().title, "Alpha");
        find(&mut app, "beta", ctrl);
        assert_eq!(app.queue, [app.lists[0].entries[1].id]);
        find(&mut app, "album cov", Modifiers::NONE);
        assert!(app.saved.wall);
        tap(&mut app, Key::K, ctrl);
        tap(&mut app, Key::Escape, Modifiers::NONE);
        assert!(app.finder.is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_phone_can_only_do_what_it_should() {
        let dir = folder("phone");
        let (ctx, mut app, _console) = setup(View::Player);
        let track = tone(&dir.join("Alpha.wav"), &[(9.0, 0.5)]);
        app.shelf.fill(vec![track.clone()]);
        app.phone_do(&ctx, "play", &track.path.to_string_lossy());
        app.phone_do(&ctx, "jump", "999");
        assert!(app.decks[0].track.is_none());
        app.phone_do(&ctx, "volume", "NaN");
        assert_eq!(app.saved.volume, 0.8);
        app.phone_do(&ctx, "volume", "7");
        assert_eq!(app.saved.volume, 1.0);
        let list: serde_json::Value = serde_json::from_str(&app.phone_find("alp")).unwrap();
        app.phone_do(&ctx, "play", list[0]["id"].as_str().unwrap());
        assert_eq!(app.decks[0].track.as_ref().unwrap().title, "Alpha");
        app.phone_do(&ctx, "nonsense", "");
        assert_eq!(app.phone_find(""), "[]");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn effects_work_in_the_player_and_not_in_the_mixer() {
        let dir = folder("mood");
        let (ctx, mut app, mut console) = setup(View::Player);
        app.insert(0, None, vec![tone(&dir.join("a.wav"), &[(9.0, 0.3)])]);
        app.open(&ctx, 0, app.lists[0].entries[0].id, true);
        app.saved.mood[crate::room::ORBIT] = 1.0;
        let apart = |app: &mut Needledrop, console: &mut Console| {
            run(&ctx, app, console, 1.0);
            let out: Vec<f32> = console.by_ref().take(4000).collect();
            out.chunks(2).map(|f| (f[0] - f[1]).abs()).fold(0.0, f32::max)
        };
        assert!(apart(&mut app, &mut console) > 0.02);
        app.show_view(View::Mixer);
        assert!(apart(&mut app, &mut console) < 0.001);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn every_mix_style_starts_and_ends_clean() {
        for (style, name, _) in tools::BLENDS {
            let [out, new] = shades(style, 0.0);
            assert!(out.cross > 0.99 && out.dry == 1.0 && out.filter == 0.0 && out.echo == 0.0 && out.bass, "{name}");
            assert!(new.cross < 0.01, "{name}");
            let [out, new] = shades(style, 1.0);
            assert!(new.cross > 0.99 && new.dry == 1.0 && new.filter == 0.0 && new.echo == 0.0 && new.bass, "{name}");
            assert!(out.cross < 0.01, "{name}");
            for i in 0..=100 {
                let [out, new] = shades(style, i as f32 / 100.0);
                assert!(out.cross.max(new.cross) > 0.6 && (style != Blend::Bass || out.bass != new.bass), "{name} {i}");
            }
        }
    }

    #[test]
    fn smart_rules_pick_the_right_tracks() {
        let (_, mut app, _console) = setup(View::Player);
        let track = |i: u16, genre: &str| {
            Arc::new(Track { path: format!("/rule/{i}").into(), title: format!("T{i}"), genre: genre.into(), year: Some(1990 + i), ..Default::default() })
        };
        app.shelf.fill(vec![track(0, "Deep House"), track(1, "Techno"), track(2, "Jazz"), track(3, "House")]);
        for (i, stars) in [(0, 2), (1, 5), (3, 4)] {
            app.ledger.edit(Path::new(&format!("/rule/{i}")), |n| (n.stars, n.bpm, n.plays) = (stars, Some(120.0 + i as f32), i));
        }
        let mut titles = |rule: Rule| {
            app.build_list(&rule);
            app.lists[app.active].entries.iter().map(|e| e.track.title.clone()).collect::<Vec<_>>()
        };
        let rule = || Rule { order: tools::Order::Rating, ..Default::default() };
        assert_eq!(titles(Rule { genre: "house, techno".into(), ..rule() }), ["T1", "T3", "T0"]);
        assert_eq!(titles(Rule { stars: 4, years: ["".into(), "1992".into()], ..rule() }), ["T1"]);
        assert_eq!(titles(Rule { tempo: ["121".into(), "".into()], most: "1".into(), ..rule() }), ["T1"]);
        assert_eq!(titles(Rule { heard: tools::Heard::Never, stars: 1, ..rule() }), ["T0"]);
    }

    #[test]
    fn cue_sheets_and_song_names_are_well_formed() {
        let sheet = tools::cue_sheet("my \"mix\".flac", &[(0.0, "One".into(), "A".into()), (3725.5, "Two".into(), "".into())]);
        assert!(sheet.starts_with("FILE \"my 'mix'.flac\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"One\"\n    PERFORMER \"A\"\n    INDEX 01 00:00:00\n"));
        assert!(sheet.ends_with("TITLE \"Two\"\n    INDEX 01 62:05:37\n"), "{sheet}");
        assert_eq!(air::credits("A - B - C", "S"), ("B - C".into(), "A".into()));
        assert_eq!(air::credits("News", "S"), ("News".into(), "".into()));
        assert_eq!(air::credits("", "S"), ("S".into(), "".into()));
    }

    #[test]
    fn a_recording_comes_with_a_cue_sheet() {
        let dir = folder("tape");
        let (ctx, mut app, mut console) = setup(View::Player);
        let tracks = silence(&mut app, &mut console, &dir, &["one.wav", "two.wav"]);
        app.insert(0, None, tracks);
        app.open(&ctx, 0, app.lists[0].entries[0].id, true);
        app.tx.send(Msg::Record(dir.join("mix.flac"))).unwrap();
        app.receive(&ctx);
        run(&ctx, &mut app, &mut console, 1.0);
        app.next(&ctx, false);
        run(&ctx, &mut app, &mut console, 1.0);
        app.toggle_recording(&ctx);
        assert!(app.error.is_none() && Track::read(dir.join("mix.flac")).seconds.is_some_and(|s| (s - 2.0).abs() < 0.2));
        let sheet = std::fs::read_to_string(dir.join("mix.cue")).unwrap();
        assert!(sheet.contains("TITLE \"one\"") && sheet.contains("TRACK 02 AUDIO\n    TITLE \"two\""), "{sheet}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_part_repeats_and_the_speed_changes() {
        let dir = folder("part");
        let (ctx, mut app, mut console) = setup(View::Player);
        let tracks = silence(&mut app, &mut console, &dir, &["one.wav"]);
        app.insert(0, None, tracks);
        app.open(&ctx, 0, app.lists[0].entries[0].id, true);
        run(&ctx, &mut app, &mut console, 1.0);
        app.mark_part();
        app.change_pace(0.5);
        run(&ctx, &mut app, &mut console, 1.0);
        assert!((app.position(0) - 2.5).abs() < 0.2, "{}", app.position(0));
        app.mark_part();
        run(&ctx, &mut app, &mut console, 6.0);
        assert!(app.playing(0) && (0.9..2.8).contains(&app.position(0)), "{}", app.position(0));
        app.mark_part();
        run(&ctx, &mut app, &mut console, 2.0);
        assert!(app.position(0) > 3.0, "{}", app.position(0));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn long_tracks_carry_on_where_they_stopped() {
        let dir = folder("long");
        let (ctx, mut app, mut console) = setup(View::Player);
        let tracks = silence(&mut app, &mut console, &dir, &["one.wav", "two.wav"]);
        app.load(&ctx, 0, tracks[0].clone(), true);
        run(&ctx, &mut app, &mut console, 0.2);
        app.seek(0, 5.0);
        run(&ctx, &mut app, &mut console, 0.2);
        app.bookmark(0);
        assert_eq!(app.ledger.get(&tracks[0].path).at, 0.0);
        app.ledger.edit(&tracks[0].path, |n| n.at = 6.0);
        app.load(&ctx, 0, tracks[1].clone(), true);
        app.load(&ctx, 0, tracks[0].clone(), true);
        run(&ctx, &mut app, &mut console, 0.2);
        assert!((app.position(0) - 6.2).abs() < 0.3, "{}", app.position(0));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_station_plays_shows_its_song_and_lets_the_playlist_go_on() {
        use std::io::{Read, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", server.local_addr().unwrap());
        std::thread::spawn(move || {
            for link in server.incoming() {
                std::thread::spawn(move || {
                    let mut link = link.unwrap();
                    let mut seen = Vec::new();
                    while !seen.ends_with(b"\r\n\r\n") {
                        let mut b = [0u8];
                        link.read_exact(&mut b).unwrap();
                        seen.push(b[0]);
                    }
                    let _ = write!(link, "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nicy-metaint: 16000\r\nConnection: close\r\n\r\n");
                    let mut wav = b"RIFF\xff\xff\xff\x7fWAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data\xdb\xff\xff\x7f".to_vec();
                    wav.extend((0..200000).flat_map(|_| 8192i16.to_le_bytes()));
                    let mut note = b"\x02StreamTitle='Band - Song';".to_vec();
                    note.resize(33, 0);
                    for part in wav.chunks(16000) {
                        let _ = link.write_all(part);
                        let _ = link.write_all(&note);
                    }
                    std::thread::sleep(Duration::from_secs(5));
                });
            }
        });
        let dir = folder("air");
        let (ctx, mut app, mut console) = setup(View::Player);
        let tracks = silence(&mut app, &mut console, &dir, &["one.wav", "two.wav"]);
        app.insert(0, None, tracks);
        let second = app.lists[0].entries[1].id;
        app.open(&ctx, 0, app.lists[0].entries[0].id, true);
        run(&ctx, &mut app, &mut console, 0.2);
        app.tune_in(&ctx, &Station { name: "Test FM".into(), url, about: String::new() });
        let mut wait = |app: &mut Needledrop, on: bool| {
            for _ in 0..200 {
                std::thread::sleep(Duration::from_millis(20));
                app.receive(&ctx);
                run(&ctx, app, &mut console, 0.05);
                if app.playing(0) == on && (!on || app.position(0) > 0.5) {
                    return;
                }
            }
            panic!("still waiting for {on}: {:?}", app.error);
        };
        wait(&mut app, true);
        let track = app.decks[0].track.clone().unwrap();
        assert_eq!((track.title.as_str(), track.artist.as_str(), track.album.as_str()), ("Song", "Band", "Test FM"));
        app.toggle(&ctx, 0);
        wait(&mut app, false);
        app.toggle(&ctx, 0);
        wait(&mut app, true);
        assert_eq!(app.decks[0].on_air.as_ref().unwrap().station.name, "Test FM");
        app.next(&ctx, false);
        assert_eq!(app.decks[0].entry, Some(second));
        assert!(app.decks[0].on_air.is_none() || !app.live(0));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn youtube_tracks_are_fetched_kept_ahead_and_skipped_when_gone() {
        use crate::tube::{self, Ask};
        use std::os::unix::fs::PermissionsExt;
        let (ctx, mut app, mut console) = setup(View::Player);
        let dir = folder("clips");
        silence(&mut app, &mut console, &dir, &["a.wav"]);
        let script = dir.join("yt-dlp");
        let body = format!(
            "#!/bin/sh\nwhile [ $# -gt 1 ]; do [ \"$1\" = -o ] && to=$2; shift; done\ncase $1 in *bbbbbbbbbbb) echo 'ERROR: [youtube] bbbbbbbbbbb: Gone' >&2; exit 1;; esac\ncp {} \"$to\"\n",
            dir.join("a.wav").display()
        );
        std::fs::write(&script, body).unwrap();
        std::fs::set_permissions(&script, PermissionsExt::from_mode(0o755)).unwrap();
        app.tube.helper = Some(script);
        let track = |id: &str| Track { path: tube::home().unwrap().join(format!("{id}.m4a")), title: id.into(), seconds: Some(9.0), ..Default::default() };
        let tracks: Vec<Track> = ["aaaaaaaaaaa", "bbbbbbbbbbb", "ccccccccccc"].map(track).into();
        let paths: Vec<PathBuf> = tracks.iter().map(|t| t.path.clone()).collect();
        app.tube_found(&ctx, Ask::List("x".into()), Ok(tube::Found { name: "Mix".into(), tracks }));
        assert_eq!((app.lists[app.active].name.as_str(), app.lists[app.active].entries.len()), ("Mix", 3));
        assert!(app.tube.waiting[0].is_some() && !app.playing(0));
        let until = |app: &mut Needledrop, console: &mut Console, done: &dyn Fn(&Needledrop) -> bool| {
            for _ in 0..200 {
                app.receive(&ctx);
                if done(app) {
                    return;
                }
                run(&ctx, app, console, 0.05);
                std::thread::sleep(Duration::from_millis(10));
            }
            panic!("nothing came");
        };
        until(&mut app, &mut console, &|a| a.playing(0));
        assert!(paths[0].is_file() && app.tube.waiting[0].is_none());
        assert!((app.decks[0].duration - 10.0).abs() < 0.1);
        app.next(&ctx, false);
        until(&mut app, &mut console, &|a| a.playing(0) && a.decks[0].track.as_ref().unwrap().path == paths[2]);
        assert!(!paths[1].exists());
        assert!(app.error.as_deref().is_some_and(|e| e.contains("Gone")), "{:?} {:?}", app.error, app.notice);
        std::fs::remove_file(&paths[2]).unwrap();
        app.toggle(&ctx, 0);
        app.toggle(&ctx, 0);
        assert!(app.tube.waiting[0].is_some());
        app.toggle(&ctx, 0);
        until(&mut app, &mut console, &|a| a.tube.waiting[0].is_none());
        assert!(!app.playing(0) && paths[2].is_file());
        let known = app.tubes().into_iter().map(|t| (t.path.clone(), Arc::new(t))).collect();
        assert_eq!(library::read_all(vec![paths[1].clone()], &known)[0].title, "bbbbbbbbbbb");
        std::fs::remove_dir_all(dir).unwrap();
        std::fs::remove_dir_all(tube::home().unwrap()).unwrap();
    }

    #[test]
    fn the_mixer_playlist_can_be_searched() {
        let (ctx, mut app, _) = setup(View::Mixer);
        app.insert(0, None, ghosts(12));
        frame(&ctx, &mut app, SIZE, vec![]);
        let key = Event::Key { key: Key::F, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::COMMAND };
        ctx.input_mut(|i| i.events.push(key));
        app.keys(&ctx);
        frame(&ctx, &mut app, SIZE, vec![]);
        frame(&ctx, &mut app, SIZE, vec![Event::Text("11".into())]);
        assert_eq!(app.lists[0].filter, "11");
        assert_eq!(app.lists[0].shown(), [11]);
    }

    #[test]
    fn stems_mute_solo_and_need_both_decks_for_a_swap() {
        let (_, mut app, _) = setup(View::Mixer);
        app.flip_part(0, 1);
        app.decks[0].parts[2] = 0.5;
        assert_eq!(app.part_levels(0, [1.0; PARTS]), [1.0, 0.0, 0.5, 1.0, 1.0, 1.0]);
        app.solo_part(0, 0);
        assert_eq!(app.part_levels(0, [1.0; PARTS])[0], 1.0);
        assert_eq!(app.part_levels(0, [1.0; PARTS])[1..], [0.0; PARTS - 1]);
        app.solo_part(0, 0);
        assert_eq!(app.decks[0].off, [false; PARTS]);
        assert_eq!(app.state(0), parts::State::Empty);
        app.lend_vocals(0);
        assert!(app.error.is_some() && app.decks[1].off == [false; PARTS]);
    }

    #[test]
    fn rows_can_be_dragged_and_the_change_undone() {
        let (ctx, mut app, _console) = setup(View::Player);
        app.insert(0, None, ghosts(5));
        let ids = |app: &Needledrop| app.lists[0].entries.iter().map(|e| e.id).collect::<Vec<_>>();
        let before = ids(&app);
        drag(&ctx, &mut app, Id::unique(("row", before[0])), vec2(0.0, 75.0));
        assert_eq!(ids(&app), [before[1], before[2], before[0], before[3], before[4]]);
        app.undo();
        assert_eq!(ids(&app), before);
        app.clear();
        assert!(ids(&app).is_empty());
        app.undo();
        assert_eq!(ids(&app), before);
        app.close_list(0);
        assert!(ids(&app).is_empty());
        app.undo();
        assert_eq!(ids(&app), before);
    }

    #[test]
    fn automatic_mix_hands_over_to_the_other_deck() {
        for view in [View::Player, View::Mixer] {
            let dir = folder(if view == View::Player { "fade" } else { "mix" });
            let (ctx, mut app, mut console) = setup(view);
            let tracks = silence(&mut app, &mut console, &dir, &["one.wav", "two.wav"]);
            app.insert(0, None, tracks);
            let second = app.lists[0].entries[1].id;
            app.saved.automix = true;
            app.saved.mix_secs = 2.0;
            app.open(&ctx, 0, app.lists[0].entries[0].id, true);
            run(&ctx, &mut app, &mut console, 7.0);
            assert!(app.playing(0) && !app.playing(1) && app.mix.is_none());
            run(&ctx, &mut app, &mut console, 2.0);
            assert!(app.playing(0) && app.playing(1) && app.cross > 0.1 && app.cross < 0.9, "{}", app.cross);
            run(&ctx, &mut app, &mut console, 2.0);
            assert!(!app.playing(0) && app.playing(1));
            assert_eq!((app.live, app.cross, app.decks[1].entry), (1, 1.0, Some(second)));
            run(&ctx, &mut app, &mut console, 9.0);
            assert!(!app.playing(0) && !app.playing(1));
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn gapless_follows_the_list_even_when_it_changes_late() {
        let dir = folder("gapless");
        let (ctx, mut app, mut console) = setup(View::Player);
        let tracks = silence(&mut app, &mut console, &dir, &["a.wav", "b.wav", "c.wav"]);
        app.insert(0, None, tracks);
        let id: Vec<u64> = app.lists[0].entries.iter().map(|e| e.id).collect();
        app.open(&ctx, 0, id[0], true);
        run(&ctx, &mut app, &mut console, 5.0);
        assert_eq!(app.preload.as_ref().map(|p| p.entry), Some(id[1]));
        app.remove(&HashSet::from([id[1]]));
        run(&ctx, &mut app, &mut console, 6.0);
        assert!(app.playing(0) && app.live == 0);
        assert_eq!(app.decks[0].entry, Some(id[2]));
        assert!(app.position(0) > 0.3 && app.position(0) < 2.0, "{}", app.position(0));
        run(&ctx, &mut app, &mut console, 11.0);
        assert!(!app.playing(0));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn mixer_settings_do_not_colour_the_player() {
        let (_ctx, mut app, _console) = setup(View::Mixer);
        app.decks[0].fader = 0.0;
        app.sync_params();
        let fader = |app: &Needledrop| app.engine.as_ref().unwrap().decks[0].get(Param::Fader);
        assert_eq!(fader(&app), 0.0);
        app.show_view(View::Player);
        app.sync_params();
        assert_eq!(fader(&app), 1.0);
    }

    #[test]
    fn playlist_follows_repeat_queue_and_removal() {
        let (ctx, mut app, _console) = setup(View::Player);
        app.insert(0, None, ghosts(4));
        let id: Vec<u64> = app.lists[0].entries.iter().map(|e| e.id).collect();
        app.open(&ctx, 0, id[3], true);
        assert_eq!(app.upcoming(true), None);
        app.saved.repeat = Repeat::All;
        assert_eq!(app.upcoming(true), Some(id[0]));
        app.queue.push(id[2]);
        assert_eq!(app.upcoming(true), Some(id[2]));
        app.open(&ctx, 0, id[2], true);
        assert!(app.queue.is_empty());
        app.history.push(id[3]);
        app.previous(&ctx);
        assert_eq!(app.decks[0].entry, Some(id[3]));
        app.open(&ctx, 0, id[1], true);
        app.remove(&HashSet::from([id[0], id[1]]));
        assert_eq!(app.decks[0].entry, None);
        assert_eq!(app.upcoming(true), Some(id[2]));
    }

    #[test]
    fn shuffle_plays_every_track_once() {
        let (ctx, mut app, _console) = setup(View::Player);
        app.insert(0, None, ghosts(12));
        app.saved.shuffle = true;
        let mut seen = HashSet::new();
        while let Some(id) = app.upcoming(true) {
            assert!(seen.insert(id));
            app.open(&ctx, 0, id, true);
        }
        assert_eq!(seen.len(), 12);
    }

    #[test]
    fn numbers_are_formatted() {
        assert_eq!(signed(-2.5), "−2.5");
        assert_eq!(signed(3.0), "+3.0");
        assert_eq!(clock(3725.0), "1:02:05");
    }

    fn clicks(dir: &Path, name: &str, bpm: f32, first: f32) -> Arc<Track> {
        let rate = 8000u32;
        let mut pcm = vec![0i16; rate as usize * 40];
        let mut t = first;
        while ((t + 0.05) * rate as f32) < pcm.len() as f32 {
            for k in 0..320 {
                let x = (k as f32 * 0.09).sin() * (-(k as f32) / 90.0).exp();
                pcm[(t * rate as f32) as usize + k] = (x * 24000.0) as i16;
            }
            t += 60.0 / bpm;
        }
        let bytes = pcm.len() as u32 * 2;
        let mut out = Vec::new();
        out.extend(b"RIFF");
        out.extend((36 + bytes).to_le_bytes());
        out.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        out.extend(rate.to_le_bytes());
        out.extend((rate * 2).to_le_bytes());
        out.extend(b"\x02\0\x10\0data");
        out.extend(bytes.to_le_bytes());
        out.extend(pcm.iter().flat_map(|s| s.to_le_bytes()));
        let path = dir.join(name);
        std::fs::write(&path, out).unwrap();
        Arc::new(Track::read(path))
    }

    fn two_decks(dir: &Path) -> (egui::Context, Needledrop, Console) {
        let (ctx, mut app, mut console) = setup(View::Mixer);
        let tracks = vec![clicks(dir, "a.wav", 120.0, 0.20), clicks(dir, "b.wav", 126.0, 0.33)];
        app.insert(0, None, tracks);
        for d in 0..2 {
            let id = app.lists[0].entries[d].id;
            assert!(app.open(&ctx, d, id, false));
        }
        for _ in 0..400 {
            app.receive(&ctx);
            run(&ctx, &mut app, &mut console, 0.05);
            if (0..2).all(|d| app.scratchable(d) && app.grid(d).is_some()) {
                return (ctx, app, console);
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("decks never got ready");
    }

    #[test]
    fn sync_locks_tempo_and_beats_and_follows_the_other_deck() {
        let dir = folder("sync");
        let (ctx, mut app, mut console) = two_decks(&dir);
        assert!((app.bpm(0).unwrap() - 120.0).abs() < 0.3, "{:?}", app.grid(0));
        assert!((app.bpm(1).unwrap() - 126.0).abs() < 0.3, "{:?}", app.grid(1));
        app.toggle(&ctx, 0);
        run(&ctx, &mut app, &mut console, 1.1);
        app.toggle(&ctx, 1);
        app.toggle_sync(1);
        run(&ctx, &mut app, &mut console, 4.0);
        let gap = |app: &Needledrop| {
            let phase = |d: usize, first: f32, bpm: f32| (app.position(d) - first) * bpm / 60.0;
            let gap = phase(0, 0.20, 120.0) - phase(1, 0.33, 126.0);
            (gap - gap.round()).abs()
        };
        assert!(gap(&app) < 0.05, "{}", gap(&app));
        app.decks[0].speed = 1.05;
        run(&ctx, &mut app, &mut console, 4.0);
        assert!((app.decks[1].speed - 1.0).abs() < 0.005 && gap(&app) < 0.05, "{} {}", app.decks[1].speed, gap(&app));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn pads_cue_loop_roll_and_come_back_after_reloading() {
        let dir = folder("pads");
        let (ctx, mut app, mut console) = two_decks(&dir);
        let near = |a: f32, b: f32| assert!((a - b).abs() < 0.06, "{a} is not {b}");
        app.seek(0, 4.25);
        run(&ctx, &mut app, &mut console, 0.05);
        app.cue(0, 5);
        near(app.decks[0].cues[5].unwrap(), 4.20);
        app.cue_down(0);
        near(app.decks[0].home, 4.20);
        app.cue_up(0);
        app.cue_down(0);
        run(&ctx, &mut app, &mut console, 1.0);
        near(app.position(0), 5.20);
        app.cue_up(0);
        run(&ctx, &mut app, &mut console, 0.2);
        assert!(!app.playing(0));
        near(app.position(0), 4.20);

        app.toggle(&ctx, 0);
        app.toggle_loop(0, 1.0);
        run(&ctx, &mut app, &mut console, 3.1);
        assert!(app.position(0) < 4.75);
        app.toggle_loop(0, 1.0);
        run(&ctx, &mut app, &mut console, 1.0);
        let before = app.position(0);
        assert!(before > 4.75);
        app.decks[0].roll_from = before;
        app.decks[0].roll = Some(0.25);
        run(&ctx, &mut app, &mut console, 1.0);
        assert!(app.position(0) < before + 0.2);
        app.decks[0].roll = None;
        run(&ctx, &mut app, &mut console, 0.1);
        near(app.position(0), before + 1.1);

        let id = app.lists[0].entries[0].id;
        app.open(&ctx, 0, id, false);
        near(app.decks[0].cues[5].unwrap(), 4.20);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn loops_can_be_set_by_hand_and_resized() {
        let dir = folder("edit");
        let (ctx, mut app, mut console) = two_decks(&dir);
        app.seek(0, 2.20);
        run(&ctx, &mut app, &mut console, 0.05);
        app.loop_in(0);
        app.toggle(&ctx, 0);
        run(&ctx, &mut app, &mut console, 1.05);
        app.loop_out(0);
        assert!(app.decks[0].looping && app.decks[0].loop_size == 2.0, "{}", app.decks[0].loop_size);
        run(&ctx, &mut app, &mut console, 3.0);
        assert!((2.1..3.3).contains(&app.position(0)), "{}", app.position(0));
        app.toggle_loop(0, 2.0);
        run(&ctx, &mut app, &mut console, 2.0);
        assert!(app.position(0) > 3.5);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_mix_matches_the_beat_and_then_returns_to_normal_speed() {
        let dir = folder("match");
        let (ctx, mut app, mut console) = two_decks(&dir);
        app.saved.mix_secs = 4.0;
        app.toggle(&ctx, 0);
        run(&ctx, &mut app, &mut console, 1.0);
        app.start_mix(&ctx, false);
        run(&ctx, &mut app, &mut console, 2.0);
        assert!((app.decks[1].speed - 120.0 / 126.0).abs() < 0.005, "{}", app.decks[1].speed);
        run(&ctx, &mut app, &mut console, 3.0);
        assert!(app.live == 1 && !app.decks[1].sync && !app.playing(0));
        run(&ctx, &mut app, &mut console, 20.0);
        assert_eq!(app.decks[1].speed, 1.0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_controller_can_be_taught_and_then_drives_the_mixer() {
        let (ctx, mut app, _console) = setup(View::Mixer);
        app.rig.learning = Some(Action::Low(1));
        app.midi.feed(&[0xB0, 20, 90]);
        app.obey_midi(&ctx);
        assert_eq!(app.saved.midi, [(0xB0, 20, Action::Low(1))]);
        assert_eq!(app.decks[1].low, 0.0);
        app.decks[1].low = 1.0;
        app.midi.feed(&[0xB0, 20, 60]);
        app.obey_midi(&ctx);
        assert_eq!(app.decks[1].low, 1.0);
        app.decks[1].low = -0.9;
        app.midi.feed(&[0xB0, 20, 0]);
        app.obey_midi(&ctx);
        assert_eq!(app.decks[1].low, -1.0);
        app.rig.learning = Some(Action::Listen(0));
        for message in [[0x90, 5, 0], [0x90, 5, 100], [0x80, 5, 0], [0x90, 5, 100], [0x90, 5, 0]] {
            app.midi.feed(&message);
        }
        app.obey_midi(&ctx);
        assert!(app.decks[0].listen);
        app.saved.view = View::Player;
        app.midi.feed(&[0xB0, 20, 127]);
        app.obey_midi(&ctx);
        assert_eq!(app.decks[1].low, -1.0);
    }

    #[test]
    fn smart_lists_ratings_and_duplicates() {
        let (_ctx, mut app, _console) = setup(View::Player);
        let tracks = ghosts(5);
        app.shelf.fill(tracks.clone());
        app.rate(&tracks[2].path, 3);
        app.rate(&tracks[4].path, 5);
        let titles = |t: Vec<Arc<Track>>| t.iter().map(|t| t.title.clone()).collect::<Vec<_>>();
        assert_eq!(titles(app.smart(extras::Smart::Top)), ["4", "2"]);
        app.rate(&tracks[4].path, 5);
        assert_eq!(titles(app.smart(extras::Smart::Top)), ["2"]);
        assert_eq!(app.smart(extras::Smart::Random).len(), 5);
        assert!(app.smart(extras::Smart::Recent).is_empty());
        let doubled = tracks.iter().chain(&tracks[..2]).cloned().collect();
        app.show_list("Test", doubled);
        app.drop_duplicates();
        assert_eq!(app.lists[app.active].entries.len(), 5);
        app.undo();
        assert_eq!(app.lists[app.active].entries.len(), 7);
        app.shuffle_order();
        assert_eq!(app.lists[app.active].entries.len(), 7);
    }

    #[test]
    fn plays_are_counted_and_the_music_can_stop_by_itself() {
        let dir = folder("sleep");
        let (ctx, mut app, mut console) = setup(View::Player);
        let tracks = silence(&mut app, &mut console, &dir, &["a.wav", "b.wav"]);
        app.insert(0, None, tracks.clone());
        let id = app.lists[0].entries[0].id;
        app.open(&ctx, 0, id, true);
        app.set_stop_after(true);
        run(&ctx, &mut app, &mut console, 4.0);
        assert_eq!(app.note(&tracks[0]).plays, 0);
        run(&ctx, &mut app, &mut console, 8.0);
        assert_eq!(app.note(&tracks[0]).plays, 1);
        assert!(!app.playing(0) && !app.stop_after && app.decks[0].entry == Some(id));
        run(&ctx, &mut app, &mut console, 1.0);
        assert!(!app.playing(0) && app.decks[0].entry == Some(id));
        app.toggle_live(&ctx);
        run(&ctx, &mut app, &mut console, 1.0);
        assert!(app.playing(0));
        app.sleep = Some(Instant::now());
        run(&ctx, &mut app, &mut console, 0.2);
        assert!(!app.playing(0) && app.sleep.is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn edited_tags_reach_the_file_and_every_list() {
        let dir = folder("tags");
        let (ctx, mut app, mut console) = setup(View::Player);
        let tracks = silence(&mut app, &mut console, &dir, &["a.wav", "b.wav"]);
        app.insert(0, None, tracks.clone());
        app.shelf.fill(tracks.clone());
        let edit = library::Edit { artist: Some("Őszi Kar".into()), year: Some("1999".into()), number: Some("7".into()), ..Default::default() };
        let new = library::write_tags(&tracks[0].path, &edit).unwrap();
        assert_eq!((new.artist.as_str(), new.year, new.number, new.title.as_str()), ("Őszi Kar", Some(1999), 7, "a"));
        assert!(new.seconds.is_some_and(|s| (s - tracks[0].seconds.unwrap()).abs() < 0.01));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        app.edit_tags(vec![Arc::new(new.clone()), tracks[1].clone()]);
        for _ in 0..3 {
            frame(&ctx, &mut app, SIZE, vec![]);
        }
        app.tagged(vec![Arc::new(new)], None);
        assert_eq!(app.lists[0].entries[0].track.artist, "Őszi Kar");
        assert!(app.shelf.tracks.iter().any(|t| t.artist == "Őszi Kar") && app.editor.is_none());
        assert!(library::write_tags(&dir.join("none.mp3"), &edit).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn listening_in_the_headphones_leaves_the_crossfader_alone() {
        let dir = folder("private");
        let (ctx, mut app, mut console) = two_decks(&dir);
        app.cross = 1.0;
        app.decks[0].listen = true;
        app.toggle(&ctx, 0);
        run(&ctx, &mut app, &mut console, 0.5);
        assert!(app.playing(0) && app.cross == 1.0);
        app.toggle(&ctx, 0);
        app.decks[0].listen = false;
        app.toggle(&ctx, 0);
        assert_eq!(app.cross, 0.5);
        let _ = std::fs::remove_dir_all(dir);
    }
}
