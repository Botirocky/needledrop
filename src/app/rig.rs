use super::*;
use crate::deck::Reel;
use crate::midi::{Action, Signal};
use crate::{audio, sampler};
use rodio::Decoder;
use std::fs::File;

#[derive(Default)]
pub struct Rig {
    pub reels: [Option<Arc<Reel>>; audio::SLOTS],
    asked: bool,
    outputs: Vec<String>,
    pub learning: Option<Action>,
    pressed: HashSet<(u8, u8)>,
    knobs: HashMap<(u8, u8), (f32, f32)>,
    grabbed: [bool; audio::SLOTS],
    search: String,
}

impl Needledrop {
    pub fn fill_samples(&mut self, ctx: &egui::Context) {
        if std::mem::replace(&mut self.rig.asked, true) {
            return;
        }
        for slot in 0..audio::SLOTS {
            self.fill_sample(ctx, slot);
        }
    }

    fn fill_sample(&self, ctx: &egui::Context, slot: usize) {
        let (tx, ctx, file) = (self.tx.clone(), ctx.clone(), self.saved.samples[slot].clone());
        std::thread::spawn(move || {
            let own = file.as_ref().map(|f| File::open(f).ok().and_then(|f| Decoder::try_from(f).ok()).and_then(Reel::read));
            if let (Some(None), Some(file)) = (&own, file) {
                let _ = tx.send(Msg::Failed(format!("Cannot use {} as a sample", file.display())));
            }
            let _ = tx.send(Msg::Sample(slot, Arc::new(own.flatten().unwrap_or_else(|| sampler::builtin(slot)))));
            ctx.request_repaint();
        });
    }

    fn pick_sample(&self, ctx: &egui::Context, slot: usize) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let dialog = rfd::FileDialog::new().set_title("Choose a sample").add_filter("Sound", &library::sounds());
            if let Some(path) = dialog.pick_file() {
                let _ = tx.send(Msg::SampleFile(slot, path));
                ctx.request_repaint();
            }
        });
    }

    pub fn set_sample(&mut self, ctx: &egui::Context, slot: usize, file: Option<PathBuf>) {
        self.saved.samples[slot] = file;
        self.rig.grabbed[slot] = false;
        self.fill_sample(ctx, slot);
    }

    pub fn sample_name(&self, slot: usize) -> String {
        match &self.saved.samples[slot] {
            _ if self.rig.grabbed[slot] => "Grabbed".into(),
            Some(f) => f.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
            None => sampler::NAMES[slot].into(),
        }
    }

    pub fn grab_sample(&mut self, slot: usize, d: usize, beats: f32) {
        let deck = &self.decks[d];
        let (from, size) = if deck.looping {
            (deck.loop_from, deck.loop_size)
        } else {
            (self.grid(d).map_or(self.position(d), |g| g.floor(self.position(d), 1.0)), beats)
        };
        match self.engine.as_ref().and_then(|e| e.grab(d, from, size * self.beat(d))) {
            Some(reel) => {
                self.rig.reels[slot] = Some(Arc::new(reel));
                self.rig.grabbed[slot] = true;
            }
            None => self.error = Some(format!("Deck {} has nothing to grab yet", dj::NAMES[d])),
        }
    }

    fn sounding(&self, slot: usize) -> bool {
        self.engine.as_ref().is_some_and(|e| e.rack.sounding[slot].load(Ordering::Relaxed))
    }

    pub fn any_sample(&self) -> bool {
        (0..audio::SLOTS).any(|i| self.sounding(i))
    }

    pub fn shoot(&self, slot: usize) {
        if let (Some(e), Some(reel)) = (&self.engine, &self.rig.reels[slot]) {
            e.shoot(slot, Some(reel.clone()));
        }
    }

    pub fn sampler(&mut self, ui: &mut Ui, height: f32) {
        let ctx = ui.ctx().clone();
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        ui.painter().rect(rect, 14.0, PANEL, hairline(), StrokeKind::Inside);
        let inner = rect.shrink(12.0);
        let grid = Rect::from_min_max(inner.min, inner.max - vec2(0.0, 40.0));
        let cell = vec2((grid.width() - 24.0) / 4.0, ((grid.height() - 8.0) / 2.0).min(96.0));
        for slot in 0..audio::SLOTS {
            let at = grid.min + vec2((slot % 4) as f32 * (cell.x + 8.0), (slot / 4) as f32 * (cell.y + 8.0));
            let rect = Rect::from_min_size(at, cell);
            let (name, on) = (self.sample_name(slot), self.sounding(slot));
            let r = ui.interact(rect, Id::unique(("sample", slot)), Sense::click());
            r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &name));
            let hot = ctx.animate_bool(r.id, r.hovered());
            let p = ui.painter_at(rect);
            p.rect(rect, 8.0, if on { accent() } else { mix(RAISED, HOVER, hot) }, hairline(), StrokeKind::Inside);
            let text = Rect::from_min_max(rect.min + vec2(12.0, 0.0), rect.max - vec2(40.0, 0.0));
            line(&p, text, &name, medium(16.0), if on { BG } else { TEXT }, Align::Min);
            let key = format!("F{}", slot + 1);
            p.text(rect.right_center() - vec2(12.0, 0.0), Align2::RIGHT_CENTER, key, mono(12.0), if on { BG } else { MUTED });
            focus_ring(ui, &r, rect, 8.0);
            let pressed = r.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed());
            let typed = r.clicked() && !ui.input(|i| i.pointer.any_released());
            if pressed || typed {
                self.shoot(slot);
            }
            let mut set = None;
            r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Play, right-click to change the sound").context_menu(|ui| {
                if ui.button("Use my own file").clicked() {
                    self.pick_sample(&ctx, slot);
                    ui.close();
                }
                for d in 0..2 {
                    if ui.button(format!("Grab 4 beats, or the loop, from deck {}", dj::NAMES[d])).clicked() {
                        self.grab_sample(slot, d, 4.0);
                        ui.close();
                    }
                }
                if (self.saved.samples[slot].is_some() || self.rig.grabbed[slot]) && ui.button(format!("Back to {}", sampler::NAMES[slot])).clicked() {
                    set = Some(None);
                    ui.close();
                }
            });
            if let Some(file) = set {
                self.set_sample(&ctx, slot, file);
            }
        }
        let row = Rect::from_min_max(pos2(inner.left(), inner.bottom() - 32.0), inner.max);
        inside(ui, row, "sampler row", |ui| {
            ui.horizontal_centered(|ui| {
                let fader =
                    Fader { label: "Sample volume", min: 0.0, max: 1.0, rest: Some(0.8), step: 0.05, ticks: 0, width: 140.0 };
                ui.label(RichText::new("Volume").font(body(13.0)).color(SECOND));
                fader.show(ui, &mut self.saved.sample_level).on_hover_text("Sample volume");
                if text_button(ui, None, "Stop all", false).clicked()
                    && let Some(e) = &self.engine
                {
                    (0..audio::SLOTS).for_each(|i| e.shoot(i, None));
                }
                switch(ui, &mut self.talk, "Talkover", "Turn the music down while you talk (T)");
            });
        });
    }

    pub fn obey_midi(&mut self, ctx: &egui::Context) {
        while let Ok(signal) = self.midi.signals.try_recv() {
            let Signal { key, value, .. } = signal;
            let note = key.0 & 0xF0 == 0x90;
            if let Some(action) = self.rig.learning.filter(|_| !note || value > 0.0) {
                self.saved.midi.retain(|b| (b.0, b.1) != key && b.2 != action);
                self.saved.midi.push((key.0, key.1, action));
                self.rig.learning = None;
                self.rig.pressed.insert(key);
                self.rig.knobs.insert(key, (value, f32::NAN));
                continue;
            }
            let down = value >= 0.5 || (note && value > 0.0);
            let edge = if down { self.rig.pressed.insert(key) } else { self.rig.pressed.remove(&key) };
            let Some(action) = self.saved.midi.iter().find(|b| (b.0, b.1) == key).map(|b| b.2) else { continue };
            if self.saved.view == View::Mixer || matches!(action, Action::Master) {
                if note || self.caught(key, value, action) {
                    self.act(ctx, action, signal, edge.then_some(down));
                }
                if let Some(knob) = self.level(action).filter(|_| !note) {
                    self.rig.knobs.entry(key).or_insert((value, f32::NAN)).0 = value;
                    if self.rig.knobs[&key].1.is_infinite() {
                        self.rig.knobs.insert(key, (value, knob));
                    }
                }
            }
        }
    }

    fn level(&self, action: Action) -> Option<f32> {
        let half = |v: f32| (v + 1.0) / 2.0;
        Some(match action {
            Action::Tempo(d) => half((self.decks[d].speed - 1.0) / 0.1),
            Action::Volume(d) => self.decks[d].fader,
            Action::Trim(d) => half(self.decks[d].trim / 12.0),
            Action::High(d) => half(self.decks[d].high),
            Action::Mid(d) => half(self.decks[d].mid),
            Action::Low(d) => half(self.decks[d].low),
            Action::Filter(d) => half(self.decks[d].filter),
            Action::Echo(d) => self.decks[d].echo,
            Action::Reverb(d) => self.decks[d].reverb,
            Action::Effect(d) => self.decks[d].fx_amount,
            Action::Cross => self.cross,
            Action::Master => self.saved.volume,
            Action::StemLevel(d, p) => self.decks[d].parts[p],
            _ => return None,
        })
    }

    fn caught(&mut self, key: (u8, u8), value: f32, action: Action) -> bool {
        let Some(now) = self.level(action).filter(|_| self.saved.pickup) else { return true };
        let (before, left) = self.rig.knobs.get(&key).copied().unwrap_or((f32::NAN, f32::NAN));
        let holding = (left - now).abs() < 0.002;
        let crossed = (before - now) * (value - now) <= 0.0;
        let caught = holding || crossed || (value - now).abs() < 0.05;
        if caught {
            self.rig.knobs.insert(key, (value, f32::INFINITY));
        }
        caught
    }

    fn act(&mut self, ctx: &egui::Context, action: Action, signal: Signal, edge: Option<bool>) {
        let v = signal.value;
        let both = if (v - 0.5).abs() < 0.012 { 0.0 } else { v * 2.0 - 1.0 };
        let pressed = edge == Some(true);
        match action {
            Action::Tempo(d) => {
                self.decks[d].speed = 1.0 + both * 0.1;
                self.decks[d].sync = false;
                self.decks[d].easing = false;
            }
            Action::Volume(d) => self.decks[d].fader = v,
            Action::Trim(d) => self.decks[d].trim = both * 12.0,
            Action::High(d) => self.decks[d].high = both,
            Action::Mid(d) => self.decks[d].mid = both,
            Action::Low(d) => self.decks[d].low = both,
            Action::Filter(d) => self.decks[d].filter = both,
            Action::Echo(d) => self.decks[d].echo = v,
            Action::Reverb(d) => self.decks[d].reverb = v,
            Action::Effect(d) => self.decks[d].fx_amount = v,
            Action::Cross => {
                self.cross = v;
                self.mix = None;
            }
            Action::Master => self.saved.volume = v,
            Action::StemLevel(d, p) => self.decks[d].parts[p] = v,
            Action::Jog(d) if self.playing(d) => {
                self.decks[d].nudge = (self.decks[d].nudge + signal.turn as f32 * 0.006).clamp(-0.12, 0.12);
            }
            Action::Jog(d) => self.seek(d, self.position(d) + signal.turn as f32 * 0.02),
            Action::Cue(d) => match edge {
                Some(true) => self.cue_down(d),
                Some(false) => self.cue_up(d),
                None => {}
            },
            Action::Pad(i) => match edge {
                Some(true) => self.jam.midi |= 1 << i,
                Some(false) => self.jam.midi &= !(1 << i),
                None => {}
            },
            _ if !pressed => {}
            Action::Play(d) => self.toggle(ctx, d),
            Action::Sync(d) => self.toggle_sync(d),
            Action::Loop(d) => self.toggle_loop(d, self.decks[d].loop_size),
            Action::Listen(d) => self.decks[d].listen = !self.decks[d].listen,
            Action::Hot(d, i) => self.cue(d, i),
            Action::Mix => self.start_mix(ctx, false),
            Action::Sample(i) => self.shoot(i),
            Action::Talk => self.talk = !self.talk,
            Action::Stem(d, p) => self.flip_part(d, p),
            Action::Double => self.double(ctx),
            Action::VocalsOver(d) => self.lend_vocals(d),
            Action::Drums => self.jam.drums = !self.jam.drums,
        }
    }

    pub fn plug_headphones(&mut self) {
        let want = self.saved.phones.clone().filter(|_| self.saved.view == View::Mixer);
        if let Some(e) = &mut self.engine
            && (want.is_some() || e.phones_open())
            && let Err(e) = e.headphones(want.as_deref())
        {
            self.error = Some(e);
        }
    }

    pub fn look_for_gear(&mut self, ctx: &egui::Context) {
        self.rig.outputs = audio::outputs();
        if let Err(e) = self.midi.scan(ctx) {
            self.error = Some(e);
        }
    }

    pub fn sound_settings(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        ui.spacing_mut().interact_size.y = 34.0;
        ui.spacing_mut().button_padding.x = 12.0;
        let choose = |ui: &mut Ui, id: &str, none: &str, names: &[String], now: &Option<String>| {
            let mut picked = None;
            egui::ComboBox::from_id_salt(id).width(440.0).truncate().selected_text(now.as_deref().unwrap_or(none)).show_ui(ui, |ui| {
                if ui.selectable_label(now.is_none(), none).clicked() {
                    picked = Some(None);
                }
                for name in names {
                    if ui.selectable_label(now.as_ref() == Some(name), name).clicked() {
                        picked = Some(Some(name.clone()));
                    }
                }
            });
            picked
        };
        ui.label(RichText::new("Speakers").font(medium(15.0)));
        if let Some(name) = choose(ui, "speakers", "System default", &self.rig.outputs, &self.saved.output) {
            self.saved.output = name;
            self.rebuild(&ctx);
        }
        ui.add_space(12.0);
        ui.label(RichText::new("Headphones in the mixer").font(medium(15.0)));
        if let Some(name) = choose(ui, "headphones", "No separate output", &self.rig.outputs, &self.saved.phones) {
            self.saved.phones = name;
            self.plug_headphones();
        }
        ui.label(
            RichText::new("Pick a second sound card to cue tracks privately. With one sound card, use Split cue in the mixer.")
                .font(body(13.0))
                .color(MUTED),
        );
        ui.add_space(8.0);
        if text_button(ui, Some(Icon::Refresh), "Look again", false).clicked() {
            self.look_for_gear(&ctx);
        }
        ui.add_space(12.0);
        self.bleep_settings(ui);
    }

    pub fn midi_settings(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let names = self.midi.names().join(", ");
        ui.horizontal(|ui| {
            let text = if names.is_empty() { "No controller connected".into() } else { names };
            ui.add(egui::Label::new(RichText::new(text).font(medium(15.0))).truncate());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(ui, Icon::Refresh, "Look for controllers", false).clicked() {
                    self.look_for_gear(&ctx);
                }
            });
        });
        ui.label(
            RichText::new("Press Learn, then move the knob or press the button on your controller. It works while the mixer is open.")
                .font(body(13.0))
                .color(MUTED),
        );
        let hint = "A knob takes over once it passes the value on screen, so nothing jumps";
        switch(ui, &mut self.saved.pickup, "Pick up knobs softly", hint);
        search(ui, Id::unique("midi filter"), &mut self.rig.search, "Search controls", 460.0);
        let words = library::words(&self.rig.search);
        let all: Vec<(Action, String)> = Action::all()
            .into_iter()
            .map(|a| (a, a.name()))
            .filter(|(_, name)| words.iter().all(|w| library::fold(name).contains(w)))
            .collect();
        ScrollArea::vertical().max_height(260.0).auto_shrink([false, false]).show_rows(ui, 36.0, all.len(), |ui, range| {
            for (action, name) in &all[range] {
                let bound = self.saved.midi.iter().find(|b| b.2 == *action).copied();
                ui.allocate_ui(vec2(448.0, 36.0), |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.label(RichText::new(name).font(body(14.0)));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let learning = self.rig.learning == Some(*action);
                            if text_button(ui, None, if learning { "Waiting" } else { "Learn" }, learning).clicked() {
                                self.rig.learning = (!learning).then_some(*action);
                            }
                            if let Some((status, number, _)) = bound {
                                if icon_button(ui, Icon::Close, "Forget", false).clicked() {
                                    self.saved.midi.retain(|b| b.2 != *action);
                                }
                                let kind = match status & 0xF0 {
                                    0x90 => "note",
                                    0xE0 => "bend",
                                    _ => "control",
                                };
                                let text = format!("{kind} {number}, channel {}", (status & 0x0F) + 1);
                                ui.label(RichText::new(text).font(mono(11.0)).color(SECOND));
                            }
                        });
                    });
                });
            }
        });
    }

    pub fn level_out(&mut self, d: usize) {
        let Some(track) = self.decks[d].track.as_ref().filter(|_| self.saved.autogain) else { return };
        if let Some(loud) = self.ledger.get(&track.path).loud {
            let extra = if self.saved.normalize { self.decks[d].lift } else { 0.0 };
            self.decks[d].trim = (-14.0 - loud - extra).clamp(-12.0, 12.0);
        }
    }
}
