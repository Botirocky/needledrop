use super::air::heading;
use super::*;
use crate::tube::{self, Ask, Found};

const LIST: &str = "YouTube";

#[derive(Default)]
pub struct Tube {
    query: String,
    asked: String,
    found: Vec<Arc<Track>>,
    searching: bool,
    pub helper: Option<PathBuf>,
    getting: bool,
    loading: HashSet<PathBuf>,
    failed: HashSet<PathBuf>,
    pub waiting: [Option<(PathBuf, bool)>; 2],
    misses: usize,
    planned: Option<u64>,
}

impl Needledrop {
    pub fn play_in(&mut self, ctx: &egui::Context, name: &str, track: Arc<Track>) {
        let list = self.lists.iter().position(|l| l.name == name).unwrap_or_else(|| {
            let id = self.id();
            self.lists.push(Playlist::new(id, name.into()));
            self.lists.len() - 1
        });
        let there = self.lists[list].entries.iter().find(|e| e.track.path == track.path).map(|e| e.id);
        if let Some(id) = there.or_else(|| self.insert(list, None, vec![track])) {
            self.active = list;
            self.reveal = Some(id);
            self.play_entry(ctx, id);
        }
    }

    fn tube_helper(&mut self) -> Option<PathBuf> {
        if self.tube.helper.as_ref().is_none_or(|h| !h.is_file()) {
            self.tube.helper = tube::helper();
        }
        self.tube.helper.clone()
    }

    fn fetch_tube(&mut self, ctx: &egui::Context, path: &Path) -> bool {
        let Some(program) = self.tube_helper() else { return false };
        if self.tube.loading.insert(path.to_path_buf()) {
            let (tx, ctx, path) = (self.tx.clone(), ctx.clone(), path.to_path_buf());
            std::thread::spawn(move || {
                let done = tube::fetch(&program, &path);
                let _ = tx.send(Msg::Fetched(path, done));
                ctx.request_repaint();
            });
        }
        true
    }

    pub fn await_tube(&mut self, ctx: &egui::Context, d: usize, track: Arc<Track>, play: bool) -> bool {
        let path = track.path.clone();
        let title = track.title.clone();
        self.settle(ctx, d, track);
        self.decks[d].cued = !play;
        if let Some(e) = &mut self.engine {
            e.eject(d);
        }
        self.sync_params();
        self.tube.failed.remove(&path);
        let good = self.fetch_tube(ctx, &path);
        self.tube.waiting[d] = good.then_some((path, play));
        if good {
            self.notice = Some(format!("Getting {title} from YouTube"));
        } else {
            self.error = Some("YouTube needs the yt-dlp helper. Get it under Online, YouTube".into());
        }
        good
    }

    pub fn fetched(&mut self, ctx: &egui::Context, path: PathBuf, done: Result<(), String>) {
        self.tube.loading.remove(&path);
        if done.is_ok() {
            self.tube.misses = 0;
        } else {
            self.tube.failed.insert(path.clone());
        }
        for d in 0..2 {
            let Some((_, play)) = self.tube.waiting[d].take_if(|w| w.0 == path) else { continue };
            self.notice = None;
            match &done {
                Ok(()) => {
                    let resume = self.decks[d].resume;
                    let skipped = self.error.take();
                    if let Some(track) = self.decks[d].track.clone()
                        && self.load(ctx, d, track, play)
                        && resume > 1.0
                    {
                        self.decks[d].resume = resume;
                        self.seek(d, resume);
                    }
                    self.error = self.error.take().or(skipped);
                }
                Err(e) => {
                    self.tube.misses += 1;
                    if play && d == self.live && self.tube.misses < 4 {
                        self.next(ctx, false);
                    }
                    self.error = Some(e.clone());
                }
            }
        }
    }

    pub fn toggle_tube(&mut self, ctx: &egui::Context, d: usize) -> bool {
        let play = if let Some(w) = &mut self.tube.waiting[d] {
            w.1 = !w.1;
            w.1
        } else if let Some(track) = self.decks[d].track.clone().filter(|t| tube::missing(&t.path) && !self.playing(d)) {
            self.load(ctx, d, track, true)
        } else {
            return false;
        };
        self.decks[d].cued = !play;
        if play && !self.playing(1 - d) {
            self.live = d;
        }
        true
    }

    pub fn tube_ahead(&mut self, ctx: &egui::Context) {
        let live = self.live;
        let entry = self.decks[live].entry;
        if !self.playing(live) || self.stop_after || self.saved.repeat == Repeat::One {
            return;
        }
        if self.saved.shuffle && self.queue.is_empty() && std::mem::replace(&mut self.tube.planned, entry) == entry {
            return;
        }
        let Some(id) = self.upcoming(true) else { return };
        let Some((list, at)) = self.find(id) else { return };
        let path = self.lists[list].entries[at].track.path.clone();
        if self.tube.loading.contains(&path) || self.tube.failed.contains(&path) || !tube::missing(&path) {
            return;
        }
        if self.fetch_tube(ctx, &path) && self.saved.shuffle && self.queue.is_empty() {
            self.queue.push(id);
        }
    }

    pub fn not_here_yet(&mut self, ctx: &egui::Context, id: u64, auto: bool) -> bool {
        let Some((list, at)) = self.find(id) else { return false };
        let track = self.lists[list].entries[at].track.clone();
        if !tube::missing(&track.path) {
            return false;
        }
        if !self.tube.failed.contains(&track.path) || !auto {
            self.fetch_tube(ctx, &track.path);
        }
        if !auto {
            self.notice = Some(format!("Getting {} from YouTube. Mix again in a moment", track.title));
        }
        true
    }

    pub fn tubes(&self) -> Vec<Track> {
        let mut seen = HashSet::new();
        let all = self.lists.iter().flat_map(|l| &l.entries).map(|e| &e.track);
        all.filter(|t| tube::id_of(&t.path).is_some() && seen.insert(&t.path)).map(|t| (**t).clone()).collect()
    }

    pub fn helper_here(&mut self, done: Result<(), String>) {
        self.tube.getting = false;
        self.tube.helper = None;
        match done {
            Ok(()) => {
                self.tube.failed.clear();
                self.notice = Some("The YouTube helper is up to date".into());
            }
            Err(e) => self.error = Some(e),
        }
    }

    fn get_helper(&mut self, ctx: &egui::Context) {
        if std::mem::replace(&mut self.tube.getting, true) {
            return;
        }
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Helper(tube::get_helper()));
            ctx.request_repaint();
        });
    }

    fn ask_tube(&mut self, ctx: &egui::Context, ask: Ask) {
        let Some(program) = self.tube_helper().filter(|_| !self.tube.searching) else { return };
        self.tube.searching = true;
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let found = tube::look(&program, &ask);
            let _ = tx.send(Msg::Tube(ask, found));
            ctx.request_repaint();
        });
    }

    pub fn tube_found(&mut self, ctx: &egui::Context, ask: Ask, found: Result<Found, String>) {
        self.tube.searching = false;
        let found = match found {
            Ok(f) => f,
            Err(e) => return self.error = Some(e),
        };
        let mut tracks = found.tracks.into_iter().map(Arc::new);
        match ask {
            Ask::Search(text) => {
                self.tube.asked = text;
                self.tube.found = tracks.collect();
            }
            Ask::Track(_) => {
                self.tube.query.clear();
                if let Some(track) = tracks.next() {
                    self.play_in(ctx, LIST, track);
                }
            }
            Ask::List(_) => {
                self.tube.query.clear();
                let ours = |l: &Playlist| l.name == found.name && l.entries.iter().all(|e| tube::id_of(&e.track.path).is_some());
                match self.lists.iter().position(ours) {
                    Some(at) => {
                        self.active = at;
                        self.clear();
                    }
                    None => {
                        self.active = self.new_list();
                        self.lists[self.active].name = found.name;
                    }
                }
                if let Some(id) = self.insert(self.active, None, tracks.collect()) {
                    self.play_entry(ctx, id);
                }
            }
        }
    }

    pub fn youtube(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let width = ui.available_width();
        let label = if self.tube.getting { "Downloading the helper" } else { "Get the YouTube helper, 40 MB" };
        if self.tube_helper().is_none() {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("One thing is missing").font(medium(18.0)));
                ui.add_space(4.0);
                ui.label(RichText::new("YouTube is read with yt-dlp, a free program. Needledrop can get it from its GitHub page.").font(body(14.0)).color(SECOND));
                ui.add_space(8.0);
                if ui.add_enabled_ui(!self.tube.getting, |ui| text_button(ui, None, label, false)).inner.clicked() {
                    self.get_helper(&ctx);
                }
            });
            return;
        }
        let id = Id::unique("youtube search");
        let enter = ui.memory(|m| m.has_focus(id)) && ui.input(|i| i.key_pressed(Key::Enter));
        search(ui, id, &mut self.tube.query, "Title, artist, video or playlist address", width);
        let text = self.tube.query.trim().to_string();
        let links = tube::read_address(&text);
        let busy = self.tube.searching;
        let mut ask = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if busy {
                ui.add_enabled_ui(false, |ui| text_button(ui, Some(Icon::Search), "Asking YouTube", false));
                return;
            }
            for link in links.iter().rev() {
                let name = if matches!(link, Ask::List(_)) { "Play the playlist" } else { "Play this track" };
                if text_button(ui, Some(Icon::Play), name, false).clicked() {
                    ask = Some(link.clone());
                }
            }
            if links.is_empty() && !text.is_empty() && text_button(ui, Some(Icon::Search), "Search YouTube", false).clicked() {
                ask = Some(Ask::Search(text.clone()));
            }
        });
        if enter && !busy && !text.is_empty() {
            ask = links.into_iter().last().or(Some(Ask::Search(text)));
        }
        if let Some(ask) = ask {
            self.ask_tube(&ctx, ask);
        }
        let now = self.decks[self.live].track.as_ref().map(|t| t.path.clone());
        let found = std::mem::take(&mut self.tube.found);
        let (mut play, mut add) = (None, None);
        ui.spacing_mut().item_spacing.y = 0.0;
        if !found.is_empty() {
            heading(ui, "Found");
        }
        let height = ui.available_height() - 38.0;
        ScrollArea::vertical().id_salt("youtube").auto_shrink([false, false]).max_height(height).show(ui, |ui| {
            for track in &found {
                let length = track.seconds.map(clock).unwrap_or_default();
                let facts: Vec<&str> = [track.artist.as_str(), &length].into_iter().filter(|s| !s.is_empty()).collect();
                let on = now.as_ref() == Some(&track.path);
                let key = track.path.to_string_lossy();
                match self.cast_row(ui, ("youtube", &key), &track.title, &facts.join(", "), Some((Icon::Plus, "Add to the open playlist")), on) {
                    Some(true) => add = Some(track.clone()),
                    Some(false) => play = Some(track.clone()),
                    None => {}
                }
            }
            if found.is_empty() && !busy {
                let (title, text) = if self.tube.asked.is_empty() {
                    ("Play from YouTube", "Search for a track, or paste the address of a video or a whole playlist.")
                } else {
                    ("Nothing found", "Try fewer words, or paste the address.")
                };
                ui.add_space(40.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(title).font(medium(18.0)));
                    ui.add_space(4.0);
                    ui.label(RichText::new(text).font(body(14.0)).color(SECOND));
                });
            }
        });
        self.tube.found = found;
        ui.add_space(4.0);
        let label = if self.tube.getting { "Updating" } else { "Update the YouTube helper" };
        let r = ui.add_enabled_ui(!self.tube.getting, |ui| text_button(ui, None, label, false)).inner;
        if r.on_hover_text("YouTube changes often. If tracks stop loading, this gets the newest yt-dlp from GitHub").clicked() {
            self.get_helper(&ctx);
        }
        if let Some(track) = add {
            self.notice = Some(format!("{} added to {}", track.title, self.lists[self.active].name));
            self.insert(self.active, None, vec![track]);
        }
        if let Some(track) = play {
            self.play_in(&ctx, LIST, track);
        }
    }
}
