use super::air::heading;
use super::*;
use crate::podcast::{self, Episode, Progress, Show};
use crate::radio::is_address;

type Feed = (Show, Vec<Episode>);

#[derive(Default)]
pub struct Casts {
    query: String,
    asked: String,
    found: Vec<Show>,
    searching: bool,
    open: Option<Show>,
    episodes: Vec<Episode>,
    reading: bool,
    loading: HashMap<String, Arc<Progress>>,
    here: HashSet<String>,
}

impl Casts {
    fn check_files(&mut self) {
        let (Some(show), Some(home)) = (&self.open, podcast::home()) else { return };
        let there = self.episodes.iter().filter(|e| e.file(&home, show).is_file());
        self.here = there.map(|e| e.url.clone()).collect();
    }
}

impl Needledrop {
    pub fn shows_found(&mut self, found: Result<Vec<Show>, String>) {
        self.casts.searching = false;
        match found {
            Ok(all) => self.casts.found = all,
            Err(e) => self.error = Some(e),
        }
    }

    pub fn feed_read(&mut self, url: String, feed: Result<Feed, String>) {
        if self.casts.open.as_ref().is_none_or(|s| s.url != url) {
            return;
        }
        self.casts.reading = false;
        match feed {
            Ok((show, episodes)) => {
                if let Some(kept) = self.saved.podcasts.iter_mut().find(|s| s.url == url && s.title == url) {
                    *kept = show.clone();
                }
                if self.casts.open.as_ref().is_some_and(|s| s.title == url) {
                    self.casts.open = Some(show);
                }
                self.casts.episodes = episodes;
                self.casts.check_files();
            }
            Err(e) => self.error = Some(e),
        }
    }

    pub fn episode_done(&mut self, ctx: &egui::Context, url: String, done: Result<Arc<Track>, String>) {
        let stopped = self.casts.loading.remove(&url).is_some_and(|p| p.cancelled.load(Ordering::Relaxed));
        self.casts.check_files();
        match done {
            Ok(track) => {
                let idle = !self.playing(0) && !self.playing(1);
                let title = track.title.clone();
                if idle {
                    self.play_episode(ctx, track);
                } else {
                    self.notice = Some(format!("{title} is ready in Podcasts"));
                }
            }
            Err(e) if !stopped => self.error = Some(e),
            Err(_) => {}
        }
    }

    fn play_episode(&mut self, ctx: &egui::Context, track: Arc<Track>) {
        let list = self.lists.iter().position(|l| l.name == "Podcasts").unwrap_or_else(|| {
            let id = self.id();
            self.lists.push(Playlist::new(id, "Podcasts".into()));
            self.lists.len() - 1
        });
        let there = self.lists[list].entries.iter().find(|e| e.track.path == track.path).map(|e| e.id);
        if let Some(id) = there.or_else(|| self.insert(list, None, vec![track])) {
            self.active = list;
            self.reveal = Some(id);
            self.play_entry(ctx, id);
        }
    }

    fn open_show(&mut self, ctx: &egui::Context, show: Show) {
        let url = show.url.clone();
        self.casts.open = Some(show);
        self.casts.episodes.clear();
        self.casts.reading = true;
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let feed = podcast::episodes(&url);
            let _ = tx.send(Msg::Feed(url, feed));
            ctx.request_repaint();
        });
    }

    fn fetch_episode(&mut self, ctx: &egui::Context, episode: &Episode) {
        let (Some(show), Some(home)) = (self.casts.open.clone(), podcast::home()) else { return };
        let progress = Arc::new(Progress::default());
        self.casts.loading.insert(episode.url.clone(), progress.clone());
        let (tx, ctx, episode, file) = (self.tx.clone(), ctx.clone(), episode.clone(), episode.file(&home, &show));
        std::thread::spawn(move || {
            let done = if file.is_file() { Ok(()) } else { podcast::download(&episode, &file, &progress, || ctx.request_repaint()) };
            let _ = tx.send(Msg::Episode(episode.url, done.map(|()| Arc::new(Track::read(file)))));
            ctx.request_repaint();
        });
    }

    pub fn podcasts(&mut self, ui: &mut Ui) {
        if self.casts.open.is_some() {
            return self.show_page(ui);
        }
        let ctx = ui.ctx().clone();
        let id = Id::unique("podcast search");
        let enter = ui.memory(|m| m.has_focus(id)) && ui.input(|i| i.key_pressed(Key::Enter));
        let width = ui.available_width();
        search(ui, id, &mut self.casts.query, "Name, topic or feed address", width);
        let text = self.casts.query.trim().to_string();
        let mut open = None;
        if is_address(&text) {
            if text_button(ui, None, "Open this feed", false).clicked() || enter {
                open = Some(Show { title: text.clone(), author: String::new(), url: text });
            }
        } else if !text.is_empty() {
            let busy = self.casts.searching;
            let r = ui.add_enabled_ui(!busy, |ui| text_button(ui, Some(Icon::Search), if busy { "Searching" } else { "Search podcasts" }, false)).inner;
            if (r.on_hover_text("Asks the Apple Podcasts directory").clicked() || enter) && !busy {
                self.casts.searching = true;
                self.casts.asked = text.clone();
                self.casts.found.clear();
                let (tx, ctx) = (self.tx.clone(), ctx.clone());
                std::thread::spawn(move || {
                    let _ = tx.send(Msg::Shows(podcast::search(&text)));
                    ctx.request_repaint();
                });
            }
        }
        let mine = self.saved.podcasts.clone();
        let found: Vec<Show> = self.casts.found.iter().filter(|s| mine.iter().all(|m| m.url != s.url)).cloned().collect();
        let mut keep = None;
        ScrollArea::vertical().id_salt("shows").auto_shrink([false, false]).max_height(ui.available_height() - 8.0).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (title, shows, kept) in [("Your podcasts", &mine, true), ("Found", &found, false)] {
                if !shows.is_empty() {
                    heading(ui, title);
                }
                for show in shows {
                    let tool = if kept { (Icon::Close, "Remove from your podcasts") } else { (Icon::Plus, "Keep this podcast") };
                    match self.cast_row(ui, ("show", &show.url), &show.title, &show.author, Some(tool), false) {
                        Some(true) => keep = Some((show.clone(), !kept)),
                        Some(false) => open = Some(show.clone()),
                        None => {}
                    }
                }
            }
            if mine.is_empty() && found.is_empty() && !self.casts.searching {
                let (title, text) = if self.casts.asked.is_empty() {
                    ("No podcasts yet", "Search for one, then keep it with the plus sign.")
                } else {
                    ("No podcast found", "Try fewer words, or paste the feed address.")
                };
                ui.add_space(40.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(title).font(medium(18.0)));
                    ui.add_space(4.0);
                    ui.label(RichText::new(text).font(body(14.0)).color(SECOND));
                });
            }
        });
        if let Some((show, on)) = keep {
            self.keep_show(show, on);
        }
        if let Some(show) = open {
            self.open_show(&ctx, show);
        }
    }

    fn keep_show(&mut self, show: Show, on: bool) {
        self.saved.podcasts.retain(|s| s.url != show.url);
        if on {
            self.saved.podcasts.push(show);
        }
    }

    fn show_page(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let Some(show) = self.casts.open.clone() else { return };
        let kept = self.saved.podcasts.iter().any(|s| s.url == show.url);
        let mut back = false;
        ui.horizontal(|ui| {
            back = text_button(ui, None, "All podcasts", false).clicked();
            if text_button(ui, None, if kept { "Remove" } else { "Keep" }, false).clicked() {
                self.keep_show(show.clone(), !kept);
            }
        });
        ui.add_space(4.0);
        ui.add(egui::Label::new(RichText::new(&show.title).font(medium(18.0))).truncate());
        if self.casts.reading {
            ui.label(RichText::new("Reading the episodes").font(body(14.0)).color(SECOND));
        } else if self.casts.episodes.is_empty() {
            ui.label(RichText::new("No episodes to play here.").font(body(14.0)).color(SECOND));
        }
        let now = self.decks[self.live].track.as_ref().map(|t| t.path.clone());
        let home = podcast::home().unwrap_or_default();
        let episodes = std::mem::take(&mut self.casts.episodes);
        let (mut start, mut remove) = (None, None);
        ui.spacing_mut().item_spacing.y = 0.0;
        let height = ui.available_height() - 8.0;
        ScrollArea::vertical().id_salt(("episodes", &show.url)).auto_shrink([false, false]).max_height(height).show_rows(ui, 44.0, episodes.len(), |ui, range| {
            for i in range {
                let e = &episodes[i];
                let loading = self.casts.loading.get(&e.url).cloned();
                let here = self.casts.here.contains(&e.url);
                let length = e.seconds.map(|s| if s < 3600.0 { format!("{:.0} min", (s / 60.0).max(1.0)) } else { format!("{:.0} h {:.0} min", (s / 3600.0).floor(), s % 3600.0 / 60.0) });
                let mut facts: Vec<String> = [Some(e.date.clone()).filter(|d| !d.is_empty()), length].into_iter().flatten().collect();
                let tool = match &loading {
                    Some(p) => {
                        facts = vec![match p.percent.load(Ordering::Relaxed) {
                            0 => "Downloading".into(),
                            n => format!("Downloading, {n}%"),
                        }];
                        Some((Icon::Close, "Stop the download"))
                    }
                    None if here => {
                        facts.push("downloaded".into());
                        Some((Icon::Trash, "Delete the downloaded file"))
                    }
                    None => None,
                };
                let on = here && now.as_ref().is_some_and(|n| *n == e.file(&home, &show));
                match self.cast_row(ui, ("episode", &e.url), &e.title, &facts.join(", "), tool, on) {
                    Some(true) => match loading {
                        Some(p) => p.cancelled.store(true, Ordering::Relaxed),
                        None => remove = Some(i),
                    },
                    Some(false) if loading.is_none() => start = Some(i),
                    _ => {}
                }
            }
        });
        if let Some(i) = start {
            if self.casts.here.contains(&episodes[i].url) {
                self.play_episode(&ctx, Arc::new(Track::read(episodes[i].file(&home, &show))));
            } else {
                self.fetch_episode(&ctx, &episodes[i]);
            }
        }
        if let Some(i) = remove {
            let file = episodes[i].file(&home, &show);
            match std::fs::remove_file(&file) {
                Ok(()) => self.notice = Some(format!("{} deleted from this computer", episodes[i].title)),
                Err(e) => self.error = Some(format!("Cannot delete the episode: {e}")),
            }
        }
        self.casts.episodes = episodes;
        if remove.is_some() {
            self.casts.check_files();
        }
        if back {
            self.casts.open = None;
        }
    }

    fn cast_row(&self, ui: &mut Ui, id: (&str, &str), title: &str, under: &str, tool: Option<(Icon, &str)>, on: bool) -> Option<bool> {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
        if !ui.is_rect_visible(rect) {
            return None;
        }
        let r = ui.interact(rect, Id::unique(id), Sense::click());
        r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, title));
        let over = ui.rect_contains_pointer(rect) || r.has_focus();
        let p = ui.painter_at(rect);
        if over || on {
            p.rect_filled(rect.shrink2(vec2(0.0, 1.0)), 6.0, RAISED);
        }
        let mut hit = None;
        if let Some((icon, hint)) = tool.filter(|_| over) {
            let b = Rect::from_center_size(pos2(rect.right() - 20.0, rect.center().y), vec2(28.0, 28.0));
            let h = ui.interact(b, r.id.with("tool"), Sense::click());
            h.widget_info(|| WidgetInfo::labeled(Role::Button, true, hint));
            p.rect_filled(b, 6.0, if h.hovered() { HOVER } else { Color32::TRANSPARENT });
            paint_icon(&p, b.center(), icon, if h.hovered() { TEXT } else { SECOND });
            if h.on_hover_text(hint).clicked() {
                hit = Some(true);
            }
        }
        let width = rect.width() - if over && tool.is_some() { 50.0 } else { 16.0 };
        let area = |y: f32| Rect::from_min_size(rect.min + vec2(8.0, y), vec2(width, 20.0));
        line(&p, area(4.0), title, body(15.0), if on { accent() } else { TEXT }, Align::Min);
        line(&p, area(22.0), under, body(12.0), MUTED, Align::Min);
        focus_ring(ui, &r, rect.shrink(2.0), 6.0);
        hit.or(r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(title).clicked().then_some(false))
    }
}
