use super::*;

const BAR: f32 = 140.0;

impl Needledrop {
    pub fn player(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        Panel::bottom("player bar")
            .exact_size(BAR)
            .resizable(false)
            .frame(Frame::new().fill(PANEL).inner_margin(Margin::same(16)))
            .show(ui, |ui| self.bar(ui));
        Panel::left("sidebar")
            .default_size(320.0)
            .size_range(280.0..=460.0)
            .resizable(true)
            .frame(Frame::new().fill(PANEL).inner_margin(Margin { left: 16, right: 12, top: 12, bottom: 0 }))
            .show(ui, |ui| self.sidebar(ui));
        egui::CentralPanel::no_frame()
            .frame(Frame::new().fill(BG).inner_margin(Margin { left: 16, right: 16, top: 12, bottom: 0 }))
            .show(ui, |ui| if self.saved.wall { self.wall(ui) } else { self.playlists(ui) });
        self.equalizer_window(&ctx);
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
            mark(ui.painter(), rect);
            ui.label(RichText::new("Needledrop").font(medium(20.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if icon_button(ui, Icon::Gear, "Settings", self.settings_open).clicked() {
                    self.settings_open = !self.settings_open;
                }
                if icon_button(ui, Icon::Grid, "Album covers (Ctrl+G)", self.saved.wall).clicked() {
                    self.saved.wall = !self.saved.wall;
                }
                if icon_button(ui, Icon::Search, "Find anything (Ctrl+K)", false).clicked() {
                    self.toggle_finder();
                }
            });
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let width = (ui.available_width() - 12.0) / 4.0;
            let tabs = [(Tab::Collection, "Collection", 14.0), (Tab::Radio, "Online", -8.0), (Tab::Queue, "Queue", -6.0), (Tab::Playing, "Playing", 0.0)];
            for (which, name, extra) in tabs {
                if wide_tab(ui, name, self.saved.tab == which, width + extra).clicked() {
                    self.saved.tab = which;
                }
            }
        });
        ui.add_space(4.0);
        match self.saved.tab {
            Tab::Collection => self.collection(ui),
            Tab::Radio => {
                let width = ui.available_width();
                let (row, _) = ui.allocate_exact_size(vec2(width, 26.0), Sense::hover());
                for (i, (page, name)) in [(Online::Radio, "Radio"), (Online::Podcasts, "Podcasts"), (Online::YouTube, "YouTube")].into_iter().enumerate() {
                    let w = (width - 8.0) / 3.0;
                    let at = Rect::from_min_size(row.min + vec2((w + 4.0) * i as f32, 0.0), vec2(w, 26.0));
                    if pad(ui, at, Id::unique(("online", i)), name, false, self.saved.online == page, "").clicked() {
                        self.saved.online = page;
                    }
                }
                match self.saved.online {
                    Online::Radio => self.radio(ui),
                    Online::Podcasts => self.podcasts(ui),
                    Online::YouTube => self.youtube(ui),
                }
            }
            Tab::Queue => self.up_next(ui),
            Tab::Playing => self.now_playing(ui),
        }
    }

    fn now_playing(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let live = self.live;
        let Some(track) = self.decks[live].track.clone() else {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("Nothing is playing").font(medium(18.0)));
                ui.label(RichText::new("The cover and lyrics show up here.").font(body(14.0)).color(SECOND));
            });
            return;
        };
        let width = ui.available_width();
        let mut jump = None;
        let at = self.position(live);
        ScrollArea::vertical().id_salt(("playing", &track.path)).auto_shrink([false, false]).show(ui, |ui| {
            let side = (width - 4.0).min(360.0);
            let (rect, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
            match self.cover(live) {
                Some(c) => egui::Image::new(&c.texture).corner_radius(10.0).paint_at(ui, rect),
                None => record(ui.painter(), rect),
            }
            ui.add_space(8.0);
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(&track.title).font(medium(20.0)));
            for text in [&track.artist, &track.album] {
                if !text.is_empty() {
                    ui.label(RichText::new(text).font(body(15.0)).color(SECOND));
                }
            }
            let kind = track.path.extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_default();
            let on_air = self.decks[live].on_air.as_ref();
            let mut facts = match on_air {
                Some(o) if self.playing(live) || o.connecting => vec![o.state().into(), o.station.about.clone()],
                Some(o) => vec![o.station.about.clone()],
                None if crate::tube::id_of(&track.path).is_some() => vec!["YouTube".into()],
                None => vec![kind],
            };
            if track.bitrate > 0 {
                facts.push(format!("{} kbps", track.bitrate));
            }
            if track.rate > 0 {
                facts.push(format!("{} kHz", track.rate as f32 / 1000.0));
            }
            if track.channels == 1 {
                facts.push("mono".into());
            }
            if let Some(bpm) = self.bpm(live) {
                facts.push(format!("{bpm:.0} BPM"));
            }
            ui.add_space(4.0);
            ui.label(RichText::new(facts.join("  ")).font(mono(12.0)).color(MUTED));
            ui.add_space(6.0);
            if !track.live() {
                let note = self.note(&track);
                let (row, _) = ui.allocate_exact_size(vec2(120.0, 24.0), Sense::hover());
                if let Some(stars) = stars(ui, row, Id::unique("playing stars"), note.stars, true) {
                    self.rate(&track.path, stars);
                }
            }
            ui.add_space(12.0);
            if self.cover(live).is_none() && !track.live() {
                let busy = self.fetching_cover;
                ui.add_enabled_ui(!busy, |ui| {
                    let r = text_button(ui, Some(Icon::Search), if busy { "Searching" } else { "Find cover online" }, false);
                    if r.on_hover_text("Sends the artist, album and title to the iTunes catalogue").clicked() {
                        self.fetch_cover(&ctx);
                    }
                });
                ui.add_space(4.0);
            }
            if self.decks[live].lyrics.lines.is_empty() {
                let busy = self.fetching.is_some();
                ui.add_enabled_ui(!busy, |ui| {
                    let label = if busy { "Searching" } else { "Find lyrics online" };
                    let r = text_button(ui, Some(Icon::Search), label, false);
                    if r.on_hover_text("Sends the title, artist and album to lrclib.net").clicked() {
                        self.fetch_lyrics(&ctx);
                    }
                });
            }
            let lyrics = &self.decks[live].lyrics;
            let current = lyrics.lines.iter().rposition(|l| l.0.is_some_and(|t| t <= at + 0.2));
            let last = ui.data(|d| d.get_temp::<Option<usize>>(Id::unique("lyric line"))).flatten();
            for (i, (time, text)) in lyrics.lines.iter().enumerate() {
                let on = lyrics.synced && current == Some(i);
                let color = if on { accent() } else if lyrics.synced { MUTED } else { SECOND };
                let shown = if text.is_empty() { " " } else { text };
                let sense = if time.is_some() { Sense::click() } else { Sense::hover() };
                let r = ui.add(egui::Label::new(RichText::new(shown).font(body(15.0)).color(color)).sense(sense));
                if on && last != current && ui.clip_rect().intersects(r.rect.expand(80.0)) {
                    r.scroll_to_me(Some(Align::Center));
                }
                if r.clicked() {
                    jump = *time;
                }
                if time.is_some() {
                    r.on_hover_cursor(CursorIcon::PointingHand);
                }
                ui.add_space(4.0);
            }
            ui.data_mut(|d| d.insert_temp(Id::unique("lyric line"), current));
            ui.add_space(16.0);
        });
        if let Some(t) = jump {
            self.seek(live, t);
        }
    }

    fn bar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let rect = ui.max_rect();
        let live = self.mix.as_ref().map_or(self.live, |m| m.to);
        let art = Rect::from_min_size(rect.min, vec2(rect.height(), rect.height()));
        match self.cover(live) {
            Some(c) => egui::Image::new(&c.texture).corner_radius(8.0).paint_at(ui, art),
            None => record(ui.painter(), art),
        }
        let r = ui.interact(art, Id::unique("bar cover"), Sense::click());
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Show the current track"));
        if r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Show the current track").clicked() {
            self.show_current();
            self.saved.tab = Tab::Playing;
        }
        let right = Rect::from_min_max(pos2(rect.right() - (rect.width() * 0.28).clamp(350.0, 460.0), rect.top()), rect.max);
        let mid = Rect::from_min_max(pos2(art.right() + 16.0, rect.top()), pos2(right.left() - 24.0, rect.bottom()));

        let p = ui.painter().clone();
        let (title, under) = match &self.decks[live].track {
            Some(t) if self.tube.waiting[live].is_some() => (t.title.clone(), "Loading from YouTube".into()),
            Some(t) => {
                let parts: Vec<&str> = [&*t.artist, &*t.album].into_iter().filter(|s| !s.is_empty()).collect();
                (t.title.clone(), parts.join(", "))
            }
            None => ("Pick something to play".into(), String::new()),
        };
        line(&p, Rect::from_min_size(mid.min, vec2(mid.width(), 22.0)), &title, medium(18.0), TEXT, Align::Min);
        line(&p, Rect::from_min_size(mid.min + vec2(0.0, 22.0), vec2(mid.width(), 18.0)), &under, body(14.0), SECOND, Align::Min);
        self.seek_bar(ui, Rect::from_min_size(mid.min + vec2(0.0, 44.0), vec2(mid.width(), 26.0)), live);

        let row = Rect::from_min_max(pos2(mid.left(), rect.bottom() - 34.0), mid.max);
        inside(ui, row, "transport", |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.add_space(((mid.width() - 5.0 * 36.0 - 24.0) / 2.0).max(0.0));
                if icon_button(ui, Icon::Shuffle, "Shuffle", self.saved.shuffle).clicked() {
                    self.toggle_shuffle();
                }
                if icon_button(ui, Icon::Prev, "Previous (P)", false).clicked() {
                    self.previous(&ctx);
                }
                if play_button(ui, self.playing(live), "").clicked() {
                    self.toggle_live(&ctx);
                }
                if icon_button(ui, Icon::Next, "Next (N)", false).clicked() {
                    self.next(&ctx, false);
                }
                let (icon, label, next) = match self.saved.repeat {
                    Repeat::Off => (Icon::Repeat, "Repeat off", Repeat::All),
                    Repeat::All => (Icon::Repeat, "Repeat playlist", Repeat::One),
                    Repeat::One => (Icon::RepeatOne, "Repeat track", Repeat::Off),
                };
                if icon_button(ui, icon, label, self.saved.repeat != Repeat::Off).clicked() {
                    self.saved.repeat = next;
                    self.replan();
                }
            });
        });

        let screen = Rect::from_min_max(right.min, pos2(right.right(), right.bottom() - 42.0));
        let peak = std::array::from_fn(|c| self.decks[0].meter[c].max(self.decks[1].meter[c]));
        self.analyzer.paint(&p, screen, self.saved.analyzer, &self.spectrum, peak, self.dt.min(0.1), accent());
        let r = ui.interact(screen, Id::unique("analyzer"), Sense::click());
        let name = KINDS.iter().find(|k| k.0 == self.saved.analyzer).map_or("", |k| k.1);
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Analyzer: {name}")));
        if self.saved.analyzer == Kind::Off && r.hovered() {
            line(&p, screen, "Click for the analyzer", body(13.0), MUTED, Align::Center);
        }
        if r.clicked() {
            let at = KINDS.iter().position(|k| k.0 == self.saved.analyzer).unwrap_or(0);
            self.saved.analyzer = KINDS[(at + 1) % KINDS.len()].0;
        }
        r.on_hover_cursor(CursorIcon::PointingHand).context_menu(|ui| {
            for (kind, name) in KINDS {
                if ui.selectable_label(self.saved.analyzer == kind, name).clicked() {
                    self.saved.analyzer = kind;
                    ui.close();
                }
            }
        });

        let tools = Rect::from_min_max(pos2(right.left(), rect.bottom() - 34.0), right.max);
        inside(ui, tools, "tools", |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if icon_button(ui, Icon::Sliders, "Equalizer (E)", self.equalizer_open).clicked() {
                    self.equalizer_open = !self.equalizer_open;
                }
                if icon_button(ui, Icon::Mixer, "Two-deck mixer", false).clicked() {
                    self.show_view(View::Mixer);
                }
                self.sleep_button(ui);
                self.view_button(ui);
                self.pace_button(ui);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let width = (ui.available_width() - 40.0).clamp(80.0, 180.0);
                    let old = self.saved.volume;
                    let fader = Fader { label: "Volume", min: 0.0, max: 1.0, rest: None, step: 0.05, ticks: 0, width };
                    let r = fader.show(ui, &mut self.saved.volume);
                    if r.hovered() {
                        self.saved.volume = (self.saved.volume + take_wheel(ui) / 1000.0).clamp(0.0, 1.0);
                    }
                    r.on_hover_text(format!("Volume {:.0}%", old * 100.0));
                    let (icon, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
                    paint_icon(ui.painter(), icon.center(), Icon::Volume, SECOND);
                });
            });
        });
    }

    pub fn seek_bar(&mut self, ui: &mut Ui, rect: Rect, d: usize) {
        let duration = self.decks[d].duration;
        let pos = self.decks[d].seeking.unwrap_or_else(|| self.position(d)).min(duration.max(0.0));
        let p = ui.painter().clone();
        if let Some(o) = &self.decks[d].on_air {
            let on = self.playing(d) || o.connecting;
            let text = if on { format!("{}  {}", o.state(), clock(self.position(d))) } else { "Stopped, press play to listen again".into() };
            if on {
                p.circle_filled(pos2(rect.left() + 5.0, rect.center().y), 4.0, if o.state() == "Live" { RED } else { MUTED });
            }
            let area = Rect::from_min_max(rect.min + vec2(if on { 18.0 } else { 0.0 }, 0.0), rect.max);
            line(&p, area, &text, mono(12.0), SECOND, Align::Min);
            return;
        }
        let w = if duration >= 3600.0 { 60.0 } else { 44.0 };
        let loaded = self.decks[d].track.is_some();
        if loaded {
            line(&p, Rect::from_min_size(rect.min, vec2(w, rect.height())), &clock(pos), mono(12.0), TEXT, Align::Min);
            let end = Rect::from_min_max(pos2(rect.right() - w, rect.top()), rect.max);
            line(&p, end, &clock(duration), mono(12.0), MUTED, Align::Max);
        }
        let wave = Rect::from_min_max(rect.min + vec2(w + 4.0, 0.0), rect.max - vec2(w + 4.0, 0.0));
        waveform(&p, wave, self.analysis(d).map_or(&[], |a| &a.wave), pos / duration.max(0.1));
        if let (Some(from), true) = (self.part.0, d == self.live && duration > 0.0) {
            let x = |at: f32| wave.left() + wave.width() * (at / duration).clamp(0.0, 1.0);
            let to = self.part.1.map_or(x(from) + 1.5, x);
            p.rect_filled(Rect::from_x_y_ranges(x(from)..=to, wave.y_range().expand(3.0)), 2.0, accent().gamma_multiply(0.35));
        }
        let r = ui.interact(wave, Id::unique("seek"), Sense::click_and_drag());
        r.widget_info(|| WidgetInfo::slider(loaded, pos as f64, "Position"));
        if !loaded || duration <= 0.0 {
            return;
        }
        let secs = |x: f32| ((x - wave.left()) / wave.width()).clamp(0.0, 1.0) * duration;
        if let Some(at) = r.interact_pointer_pos().filter(|_| r.dragged() || r.clicked()) {
            if r.dragged() { self.decks[d].seeking = Some(secs(at.x)) } else { self.seek(d, secs(at.x)) }
        }
        if r.drag_stopped()
            && let Some(to) = self.decks[d].seeking.take()
        {
            self.seek(d, to);
        }
        if r.has_focus() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(r.id, egui::EventFilter { horizontal_arrows: true, ..Default::default() })
            });
            let steps = ui.input(|i| i.num_presses(Key::ArrowRight) as f32 - i.num_presses(Key::ArrowLeft) as f32);
            if steps != 0.0 {
                self.seek(d, pos + steps * 5.0);
            }
            p.rect_stroke(wave.expand(2.0), 4.0, Stroke::new(1.5, accent()), StrokeKind::Outside);
        }
        if let Some(at) = r.hover_pos() {
            let g = p.layout_no_wrap(clock(secs(at.x)), mono(11.0), BG);
            let tag = Rect::from_center_size(pos2(at.x, wave.top() - 10.0), g.size() + vec2(10.0, 4.0));
            p.vline(at.x, wave.y_range(), Stroke::new(1.0, TEXT.gamma_multiply(0.6)));
            p.rect_filled(tag, 4.0, TEXT);
            p.galley(tag.min + vec2(5.0, 2.0), g, BG);
        }
        r.on_hover_cursor(CursorIcon::PointingHand);
    }

    pub fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        egui::Window::new("Settings")
            .id(Id::unique("settings window"))
            .title_bar(false)
            .resizable(false)
            .default_pos(ctx.content_rect().center() - vec2(230.0, 260.0))
            .fixed_size(vec2(460.0, 480.0))
            .frame(extras::sheet())
            .show(ctx, |ui| self.settings_panel(ui));
        if ctx.input(|i| i.key_pressed(Key::Escape)) && ctx.memory(|m| m.focused().is_none()) {
            self.settings_open = false;
        }
    }

    fn settings_panel(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        ui.set_width(460.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Settings").font(medium(20.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(ui, Icon::Close, "Close", false).clicked() {
                    self.settings_open = false;
                }
            });
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (page, name) in ["General", "Sound", "MIDI", "Keyboard", "Phone"].into_iter().enumerate() {
                if tab(ui, name, self.settings_page == page).clicked() {
                    self.settings_page = page;
                    if page == 1 || page == 2 {
                        self.look_for_gear(&ctx);
                    }
                }
            }
        });
        ui.add_space(8.0);
        match self.settings_page {
            1 => return self.sound_settings(ui),
            2 => return self.midi_settings(ui),
            3 => return self.key_settings(ui),
            4 => return self.phone_settings(ui),
            _ => {}
        }
        ScrollArea::vertical().max_height(420.0).show(ui, |ui| self.general_settings(ui));
    }

    fn general_settings(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        ui.label(RichText::new("Music folders").font(medium(15.0)));
        let folders = self.saved.folders.clone().unwrap_or_default();
        for (i, folder) in folders.iter().enumerate() {
            let (rect, _) = ui.allocate_exact_size(vec2(460.0, 36.0), Sense::hover());
            ui.painter().rect_filled(rect, 8.0, RAISED);
            let text = Rect::from_min_max(rect.min + vec2(12.0, 0.0), rect.max - vec2(44.0, 0.0));
            line(ui.painter(), text, &folder.display().to_string(), body(14.0), TEXT, Align::Min);
            let close = Rect::from_min_max(pos2(rect.right() - 36.0, rect.top()), rect.max);
            inside(ui, close, ("folder", i), |ui| {
                if icon_button(ui, Icon::Close, "Remove from the collection", false).clicked() {
                    self.saved.folders.get_or_insert_default().remove(i);
                    self.rescan(&ctx);
                }
            });
        }
        if text_button(ui, Some(Icon::Folder), "Add folder", false).clicked() {
            self.pick_library(&ctx);
        }
        ui.add_space(12.0);
        ui.label(RichText::new("Playback").font(medium(15.0)));
        ui.horizontal(|ui| {
            let hint = "Blend the end of a track into the next one. Off means gapless playback.";
            if switch(ui, &mut self.saved.automix, "Crossfade", hint).changed() {
                self.replan();
            }
            ui.add_space(12.0);
            ui.add_enabled_ui(self.saved.automix, |ui| {
                let fader =
                    Fader { label: "Crossfade length", min: 2.0, max: 20.0, rest: Some(8.0), step: 1.0, ticks: 10, width: 150.0 };
                fader.show(ui, &mut self.saved.mix_secs);
                ui.label(RichText::new(format!("{:.0} s", self.saved.mix_secs)).font(mono(13.0)));
                self.blend_choice(ui, 84.0);
            });
        });
        switch(ui, &mut self.saved.normalize, "Even out loudness", "Uses the ReplayGain values in your files. Other tracks are measured the first time they play");
        switch(ui, &mut self.saved.skip_silence, "Skip silence", "Jumps over silence at the start and end of tracks");
        switch(ui, &mut self.saved.endless, "Keep the music going", "When the playlist ends, adds tracks from your collection that sound alike");
        if switch(ui, &mut self.saved.limiter, "Limiter", "Catches peaks so boosted bands do not distort").changed() {
            self.tune();
        }
        switch(ui, &mut self.saved.carry_on, "Carry on in long tracks", "Tracks over 20 minutes start where you left them");
        ui.add_space(12.0);
        ui.label(RichText::new("Look").font(medium(15.0)));
        switch(ui, &mut self.saved.tinted, "Color from the cover", "The accent color follows the album art");
        self.swatches(ui);
    }
}
