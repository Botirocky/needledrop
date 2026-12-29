use super::*;
use crate::dsp::{curve_db, slider_from_gain, GAIN_MAX, GAIN_MIN};
use crate::spectrum::{freq_to_x, x_to_freq, BARS};

const NAMES: [&str; 2] = ["A", "B"];
const STRIP: f32 = 196.0;
const CENTER: f32 = 232.0;
const CENTER_MAX: f32 = 420.0;
const MASTER: f32 = 268.0;
const CONSOLE: f32 = 304.0;
const GAP: f32 = 12.0;

pub fn eq_db(v: f32) -> f32 {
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

impl Needledrop {
    pub fn mixer_playlist(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
            mark(ui.painter(), rect);
            ui.label(RichText::new("Needledrop").font(medium(22.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(ui, Icon::Library, "Back to the player", false).clicked() {
                    self.show_view(View::Player);
                }
            });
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
                let some = !self.lists[self.active].entries.is_empty();
                if some && icon_button(ui, Icon::Trash, "Clear playlist", false).clicked() {
                    self.clear();
                }
            });
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(&self.lists[self.active].name).font(body(13.0)).color(SECOND));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let n = self.lists[self.active].entries.len();
                let text = match (self.reading, n) {
                    (0, 1) => "1 track".into(),
                    (0, _) => format!("{n} tracks"),
                    _ => "reading files".into(),
                };
                ui.label(RichText::new(text).font(body(13.0)).color(MUTED));
            });
        });
        let (mut open, mut remove, mut cue) = (None, None, None);
        let list = &self.lists[self.active];
        ui.spacing_mut().item_spacing.y = 4.0;
        ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, 48.0, list.entries.len(), |ui, range| {
            for i in range {
                let t = &list.entries[i].track;
                let i = list.entries[i].id;
                let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::click());
                let on: Vec<usize> = (0..2).filter(|&d| self.decks[d].entry == Some(i)).collect();
                let active = !on.is_empty();
                r.widget_info(|| WidgetInfo::selected(Role::Button, true, active, &t.title));
                let over = ui.rect_contains_pointer(rect);
                let p = ui.painter_at(rect);
                if active || over || r.has_focus() {
                    p.rect_filled(rect, 8.0, if active { RAISED } else { RAISED.gamma_multiply(0.6) });
                }
                if active || r.has_focus() {
                    let s = if r.has_focus() { Stroke::new(1.5, accent()) } else { hairline() };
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
                    let color = if self.playing(*d) { accent() } else { MUTED };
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
            self.history.extend(self.decks[self.live].entry.filter(|&c| c != i));
            self.open(&ctx, self.live, i, true);
            if !self.playing(1 - self.live) {
                self.cross = 0.5;
            }
        }
        if let Some(i) = remove {
            self.remove(&HashSet::from([i]));
        }
    }

    fn deck_panel(&mut self, ui: &mut Ui, rect: Rect, d: usize) {
        let ctx = ui.ctx().clone();
        let p = ui.painter().clone();
        let edge = if self.live == d { Stroke::new(1.0, MUTED) } else { hairline() };
        p.rect(rect, 14.0, PANEL, edge, StrokeKind::Inside);
        let inner = rect.shrink(GAP);
        let art = Rect::from_min_size(inner.min, vec2(44.0, 44.0));
        match self.cover(d) {
            Some(cover) => {
                egui::Image::new(&cover.texture).corner_radius(6.0).paint_at(ui, art);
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
            p.line_segment([pos2(x, wave.top()), pos2(x, wave.bottom())], Stroke::new(1.0, accent()));
            p.text(pos2(x + 4.0, wave.top()), Align2::LEFT_TOP, i + 1, mono(10.0), accent());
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
            p.rect_stroke(wave.expand(2.0), 4.0, Stroke::new(1.5, accent()), StrokeKind::Outside);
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
            (Knob { label: "Preamp", name: "Master", min: GAIN_MIN, max: GAIN_MAX, rest: 0.0, show: show_db }, 0),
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
                e.shared.set_comp(self.saved.comp);
                e.shared.set_width(self.saved.width);
                self.push_equalizer();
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
        let y_of = |db: f32| egui::remap(slider_from_gain(db), -1.08..=1.08, plot.bottom()..=plot.top());

        for db in [-24.0, -12.0, 0.0, 6.0, 12.0] {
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

        let accent = if self.bypass || !self.saved.equalizer { MUTED } else { accent() };
        let steps = 240;
        let curve: Vec<Pos2> = (0..=steps)
            .map(|i| {
                let t = i as f32 / steps as f32;
                let db = curve_db(&self.saved.bands, x_to_freq(t) as f64) as f32;
                pos2(egui::lerp(plot.x_range(), t), y_of(db.clamp(GAIN_MIN - 1.5, GAIN_MAX + 0.7)))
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
            let reach = plot.width() / 24.0;
            let left = if i == 0 { x - reach } else { (x - reach).max((x + x_of(BANDS[i - 1])) / 2.0) };
            let right = BANDS.get(i + 1).map_or(x + reach, |f| (x + reach).min((x + x_of(*f)) / 2.0));
            let zone = Rect::from_x_y_ranges(left..=right, plot.top()..=rect.bottom() - 4.0);
            let r = ui.interact(zone, Id::unique(("band", i)), Sense::click_and_drag());
            let mut gain = self.saved.bands[i];
            if (r.dragged() || r.clicked())
                && let Some(at) = r.interact_pointer_pos()
            {
                gain = gain_from_slider(egui::remap(at.y, plot.bottom()..=plot.top(), -1.08..=1.08));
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
            if gain != self.saved.bands[i] {
                self.set_gain(i, gain);
            }
            let gain = self.saved.bands[i];
            r.widget_info(|| WidgetInfo::slider(true, gain as f64, format!("{} Hz", hz(BANDS[i]))));
            let hot = ui.ctx().animate_bool(r.id, r.hovered() || r.dragged() || r.has_focus());
            let node = pos2(x, y_of(gain));
            p.circle(node, 6.0 + 2.0 * hot, mix(PANEL, accent, hot), Stroke::new(2.5, accent));
            if r.has_focus() {
                p.circle_stroke(node, 12.0, Stroke::new(1.5, TEXT));
            }
            let color = if gain.abs() < 0.05 { MUTED } else { TEXT };
            let crowded = BANDS[i] == 14000.0 && right - left < 42.0;
            if !crowded || hot > 0.5 {
                let size = if right - left < 42.0 { 11.0 } else { 13.0 };
                let color = mix(color, TEXT, hot);
                p.text(pos2(x, rect.bottom() - 34.0), Align2::CENTER_CENTER, signed(gain), mono(size), color);
                p.text(pos2(x, rect.bottom() - 16.0), Align2::CENTER_CENTER, hz(BANDS[i]), mono(11.0), MUTED);
            }
            r.on_hover_cursor(CursorIcon::ResizeVertical);
        }
        p.text(pos2(plot.left() - 8.0, rect.bottom() - 16.0), Align2::RIGHT_CENTER, "Hz", mono(11.0), MUTED);
    }

    pub fn desk(&mut self, ui: &mut Ui) {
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
            for name in ["Zero", "Classical", "Club", "Dance", "Full Bass", "Pop", "Rock", "Soft", "Techno"] {
                let params = equalizer::builtin(name);
                if text_button(ui, None, if name == "Zero" { "Flat" } else { name }, self.curve() == params).clicked() {
                    self.set_curve(params);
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

