use super::dj::{beats, NAMES};
use super::mixer::show_percent;
use super::*;
use crate::groove::{self, Groove, DRUMS, KITS, PATTERNS, ROWS, STEPS};

const COLUMNS: usize = 8;
const SIDE: f32 = 196.0;
const LOWER: [Key; COLUMNS] = [Key::A, Key::S, Key::D, Key::F, Key::G, Key::H, Key::J, Key::K];
const UPPER: [Key; COLUMNS] = [Key::Q, Key::W, Key::E, Key::R, Key::T, Key::Z, Key::U, Key::I];

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Score {
    pub steps: [u16; ROWS],
    pub kit: usize,
    pub level: f32,
    pub swing: f32,
    pub bpm: f32,
    pub sound: usize,
    pub volume: f32,
    pub tone: f32,
    pub echo: f32,
    pub octave: i32,
    pub key: Option<Tone>,
    pub chord: bool,
    pub latch: bool,
    pub arp: usize,
}

impl Default for Score {
    fn default() -> Self {
        Self {
            steps: groove::pattern(&PATTERNS[0].1),
            kit: 0,
            level: 0.8,
            swing: 0.0,
            bpm: 120.0,
            sound: 0,
            volume: 0.8,
            tone: 0.6,
            echo: 0.25,
            octave: 0,
            key: None,
            chord: false,
            latch: false,
            arp: 0,
        }
    }
}

#[derive(Default)]
pub struct Jam {
    pub drums: bool,
    pub mouse: u32,
    pub midi: u32,
    typed: u32,
    typing: bool,
    before: u32,
    latched: u32,
    paint: bool,
}

fn degree(pad: usize) -> usize {
    pad / COLUMNS * 7 + pad % COLUMNS
}

fn spread(pads: u32, chord: bool) -> u32 {
    (0..COLUMNS * 2).filter(|p| pads & (1 << p) != 0).map(degree).fold(0, |m, d| m | (if chord { 0b10101 } else { 1 } << d))
}

fn pitch(key: Tone, octave: i32, degree: usize) -> i32 {
    let scale = if key.minor { [0, 2, 3, 5, 7, 8, 10] } else { [0, 2, 4, 5, 7, 9, 11] };
    48 + key.root as i32 + 12 * (octave + degree as i32 / 7) + scale[degree % 7]
}

impl Needledrop {
    fn leader(&self) -> Option<usize> {
        [self.live, 1 - self.live].into_iter().find(|&d| self.playing(d) && !self.live(d) && self.grid(d).is_some())
    }

    fn scale(&self) -> Option<Tone> {
        self.saved.score.key.or_else(|| self.key(self.live)).or_else(|| self.key(1 - self.live))
    }

    pub fn jamming(&self) -> bool {
        self.jam.drums || self.engine.as_ref().is_some_and(|e| e.groove.busy.load(Ordering::Relaxed))
    }

    pub fn sync_jam(&mut self) {
        let mixing = self.saved.view == View::Mixer;
        if !mixing {
            (self.jam.drums, self.jam.mouse, self.jam.typed, self.jam.latched) = (false, 0, 0, 0);
        }
        let jam = &mut self.jam;
        let down = if mixing { jam.mouse | jam.midi | jam.typed } else { 0 };
        let fresh = down & !jam.before;
        jam.before = down;
        if !self.saved.score.latch {
            jam.latched = 0;
        } else if fresh != 0 {
            let kept = if self.saved.score.chord { 0 } else { jam.latched };
            jam.latched = if jam.latched & fresh != 0 { jam.latched & !fresh } else { kept | fresh };
        }
        let held = spread(if self.saved.score.latch { jam.latched } else { down }, self.saved.score.chord);
        let leader = self.leader();
        if let Some(bpm) = leader.and_then(|d| Some(self.bpm(d)? * self.pace(d))) {
            self.saved.score.bpm = bpm;
        }
        let key = self.scale().unwrap_or(Tone { root: 0, minor: true });
        let Some(e) = &self.engine else { return };
        let (g, s) = (&e.groove, &self.saved.score);
        if let Some(grid) = leader.and_then(|d| self.grid(d)) {
            Groove::put(&g.beat, grid.beat());
            Groove::put(&g.offset, grid.offset);
        }
        for (slot, value) in [(&g.bpm, s.bpm), (&g.level, s.level), (&g.swing, s.swing), (&g.volume, s.volume), (&g.tone, s.tone), (&g.echo, s.echo)] {
            Groove::put(slot, value);
        }
        for (slot, row) in g.steps.iter().zip(s.steps) {
            slot.store(row as u32, Ordering::Relaxed);
        }
        for (i, slot) in g.notes.iter().enumerate() {
            Groove::put(slot, 440.0 * 2f32.powf((pitch(key, s.octave, i) - 69) as f32 / 12.0));
        }
        for (slot, value) in [
            (&g.lead, leader.map_or(0, |d| d as u32 + 1)),
            (&g.kit, s.kit as u32),
            (&g.sound, s.sound as u32),
            (&g.arp, s.arp as u32),
            (&g.held, held),
        ] {
            slot.store(value, Ordering::Relaxed);
        }
        g.drums.store(self.jam.drums, Ordering::Relaxed);
    }

    pub fn type_pads(&mut self, ctx: &egui::Context) {
        self.jam.typed = 0;
        if self.saved.view != View::Mixer || self.saved.desk != Desk::Synth || !self.jam.typing {
            return;
        }
        ctx.input_mut(|i| {
            if i.modifiers.any() {
                return;
            }
            for (pad, key) in LOWER.into_iter().chain(UPPER).enumerate() {
                let twin = if key == Key::Z { Key::Y } else { key };
                let tapped = i.consume_key(Modifiers::NONE, key) | i.consume_key(Modifiers::NONE, twin);
                if tapped || i.key_down(key) || i.key_down(twin) {
                    self.jam.typed |= 1 << pad;
                }
            }
        });
    }

    pub fn drum_tools(&mut self, ui: &mut Ui) {
        let label = if self.jam.drums { "Stop" } else { "Start" };
        let icon = if self.jam.drums { Icon::Pause } else { Icon::Play };
        if text_button(ui, Some(icon), label, self.jam.drums).on_hover_text("Drum machine on, off (G)").clicked() {
            self.jam.drums = !self.jam.drums;
        }
        let r = text_button(ui, None, "Pattern", false).on_hover_text("Start from a ready-made beat");
        egui::Popup::menu(&r).show(|ui| {
            for (name, rows) in &PATTERNS {
                if ui.button(*name).clicked() {
                    self.saved.score.steps = groove::pattern(rows);
                }
            }
        });
        if text_button(ui, None, "Clear", false).on_hover_text("Empty every row").clicked() {
            self.saved.score.steps = [0; ROWS];
        }
        ui.add_space(8.0);
        for (i, name) in KITS.iter().enumerate() {
            if text_button(ui, None, name, self.saved.score.kit == i).on_hover_text("Drum sounds").clicked() {
                self.saved.score.kit = i;
            }
        }
    }

    pub fn drum_desk(&mut self, ui: &mut Ui, height: f32) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        ui.painter().rect(rect, 14.0, PANEL, hairline(), StrokeKind::Inside);
        let inner = rect.shrink(12.0);
        let side = Rect::from_min_max(pos2(inner.right() - SIDE + 12.0, inner.top()), inner.max);
        let grid = Rect::from_min_max(inner.min, pos2(side.left() - 16.0, inner.bottom()));
        let h = grid.height() / ROWS as f32;
        let names = if grid.width() > 520.0 { 92.0 } else { 56.0 };
        let w = (grid.width() - names - 24.0) / STEPS as f32;
        let now = self.engine.as_ref().map_or(u32::MAX, |e| e.groove.step.load(Ordering::Relaxed)) as usize;
        let at = |row: usize, step: usize| {
            let min = grid.min + vec2(names + step as f32 * w + (step / 4) as f32 * 8.0, row as f32 * h);
            Rect::from_min_size(min, vec2(w - 4.0, h - 4.0))
        };
        let (pointer, pressed, released) = ui.input(|i| (i.pointer.interact_pos(), i.pointer.primary_pressed(), i.pointer.any_released()));
        let mut over = None;
        for (row, name) in DRUMS.iter().enumerate() {
            let label = Rect::from_min_size(grid.min + vec2(0.0, row as f32 * h), vec2(names - 8.0, h - 4.0));
            let r = ui.interact(label, Id::unique(("drum", row)), Sense::click());
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, *name));
            let hot = ui.ctx().animate_bool(r.id, r.hovered());
            line(ui.painter(), label, name, body(13.0), mix(SECOND, TEXT, hot), Align::Min);
            focus_ring(ui, &r, label, 6.0);
            if ((r.is_pointer_button_down_on() && pressed) || (r.clicked() && !released))
                && let Some(e) = &self.engine
            {
                e.groove.hits.fetch_or(1 << row, Ordering::Relaxed);
            }
            let r = r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Listen, right-click for more");
            r.context_menu(|ui| {
                for (text, bits) in [("Every beat", 0x1111), ("Between the beats", 0x4444), ("Every second step", 0x5555), ("Every step", 0xFFFF), ("Empty", 0)] {
                    if ui.button(text).clicked() {
                        self.saved.score.steps[row] = bits;
                        ui.close();
                    }
                }
            });
            for step in 0..STEPS {
                let cell = at(row, step);
                let bit = 1u16 << step;
                let on = self.saved.score.steps[row] & bit != 0;
                let r = ui.interact(cell.expand(2.0), Id::unique(("step", row, step)), Sense::click_and_drag());
                r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, format!("{name}, step {}", step + 1)));
                if r.is_pointer_button_down_on() {
                    if pressed {
                        self.jam.paint = !on;
                    }
                    over = pointer;
                } else if r.clicked() && !released {
                    self.saved.score.steps[row] ^= bit;
                }
                let hot = ui.ctx().animate_bool(r.id, r.hovered());
                let base = if step % 4 == 0 { HOVER } else { RAISED };
                let fill = match (on, step == now) {
                    (true, true) => TEXT,
                    (true, false) => accent(),
                    (false, true) => mix(base, SECOND, 0.35),
                    (false, false) => mix(base, SECOND, hot * 0.2),
                };
                ui.painter().rect(cell, 5.0, fill, hairline(), StrokeKind::Inside);
                focus_ring(ui, &r, cell, 5.0);
                r.on_hover_cursor(CursorIcon::PointingHand);
            }
        }
        if let Some(p) = over {
            for (row, steps) in self.saved.score.steps.iter_mut().enumerate() {
                for step in (0..STEPS).filter(|s| at(row, *s).expand(2.0).contains(p)) {
                    *steps = if self.jam.paint { *steps | 1 << step } else { *steps & !(1 << step) };
                }
            }
        }
        let s = &mut self.saved.score;
        for (i, (label, rest, value)) in [("Volume", 0.8, &mut s.level), ("Swing", 0.0, &mut s.swing)].into_iter().enumerate() {
            let rect = Rect::from_min_size(side.min + vec2(24.0 + 72.0 * i as f32, 4.0), vec2(56.0, 60.0));
            Knob { label, name: "Drums", min: 0.0, max: 1.0, rest, show: show_percent }.show(ui, rect, value);
        }
        let leader = self.leader();
        let row = Rect::from_min_max(pos2(side.left(), side.top() + 72.0), pos2(side.right(), side.top() + 104.0));
        inside(ui, row, "drum tempo", |ui| {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let field = egui::DragValue::new(&mut self.saved.score.bpm).range(40.0..=220.0).speed(0.2).fixed_decimals(1).suffix(" BPM");
                ui.add_enabled(leader.is_none(), field).on_hover_text("Drag, or click to type");
                let text = leader.map_or("Own tempo".into(), |d| format!("From deck {}", NAMES[d]));
                ui.label(RichText::new(text).font(body(13.0)).color(SECOND));
            });
        });
    }

    pub fn synth_tools(&mut self, ui: &mut Ui) {
        let sound = groove::sounds().nth(self.saved.score.sound).unwrap_or_default();
        let r = text_button(ui, None, &format!("Sound: {sound}"), false).on_hover_text("Pick a sound");
        egui::Popup::menu(&r).show(|ui| {
            for (i, name) in groove::sounds().enumerate() {
                if ui.selectable_label(self.saved.score.sound == i, name).clicked() {
                    self.saved.score.sound = i;
                }
            }
        });
        ui.add_space(8.0);
        let s = &mut self.saved.score;
        switch(ui, &mut s.chord, "Chords", "One pad plays three notes that belong together");
        switch(ui, &mut s.latch, "Hold", "Notes keep sounding until you press them again");
        let label = if s.arp == 0 { "Arp off".into() } else { format!("Arp {}", beats([0.5, 0.25][s.arp - 1])) };
        if text_button(ui, None, &label, s.arp > 0).on_hover_text("Play the held notes one after the other, on the beat").clicked() {
            s.arp = (s.arp + 1) % 3;
        }
        switch(ui, &mut self.jam.typing, "Type", "Play with A to K and Q to I. Those keys do nothing else while this is on");
    }

    pub fn synth_desk(&mut self, ui: &mut Ui, height: f32) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        ui.painter().rect(rect, 14.0, PANEL, hairline(), StrokeKind::Inside);
        let inner = rect.shrink(12.0);
        let side = Rect::from_min_max(pos2(inner.right() - SIDE + 12.0, inner.top()), inner.max);
        let area = Rect::from_min_max(inner.min, pos2(side.left() - 16.0, inner.bottom()));
        let cell = vec2((area.width() + 8.0) / COLUMNS as f32, ((area.height() + 8.0) / 2.0).min(104.0));
        let at = |pad: usize| {
            let row = 1 - pad / COLUMNS;
            Rect::from_min_size(area.min + vec2((pad % COLUMNS) as f32 * cell.x, row as f32 * cell.y), cell - vec2(8.0, 8.0))
        };
        let key = self.scale();
        let tone = key.unwrap_or(Tone { root: 0, minor: true });
        let lit = self.engine.as_ref().map_or(0, |e| e.groove.lit.load(Ordering::Relaxed));
        let held = spread(self.jam.latched, self.saved.score.chord);
        let (pointer, released) = ui.input(|i| (i.pointer.interact_pos(), i.pointer.any_released()));
        let mut over = None;
        for pad in 0..COLUMNS * 2 {
            let (rect, bit) = (at(pad), 1u32 << degree(pad));
            let (on, kept) = (lit & bit != 0, held & bit != 0);
            let midi = pitch(tone, self.saved.score.octave, degree(pad)) - if self.saved.score.sound == 0 { 12 } else { 0 };
            let name = crate::analysis::NOTES[midi.rem_euclid(12) as usize];
            let r = ui.interact(rect, Id::unique(("synth", pad)), Sense::click_and_drag());
            r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, format!("{name}{}", midi / 12 - 1)));
            if r.is_pointer_button_down_on() {
                over = pointer;
            } else if r.clicked() && !released {
                self.jam.mouse |= 1 << pad;
            }
            let hot = ui.ctx().animate_bool(r.id, r.hovered());
            let root = degree(pad).is_multiple_of(7);
            let fill = if on { accent() } else { mix(if root { HOVER } else { RAISED }, SECOND, hot * 0.15) };
            let p = ui.painter();
            p.rect(rect, 8.0, fill, if kept { Stroke::new(1.0, accent()) } else { hairline() }, StrokeKind::Inside);
            p.text(rect.center(), Align2::CENTER_CENTER, name, medium(18.0), if on { BG } else { TEXT });
            if self.jam.typing {
                let key = LOWER.into_iter().chain(UPPER).nth(pad).map_or("", |k| k.name());
                p.text(rect.right_bottom() - vec2(10.0, 8.0), Align2::RIGHT_BOTTOM, key, mono(12.0), if on { BG } else { MUTED });
            }
            focus_ring(ui, &r, rect, 8.0);
            r.on_hover_cursor(CursorIcon::PointingHand);
        }
        if let Some(pad) = over.and_then(|p| (0..COLUMNS * 2).find(|i| at(*i).expand(4.0).contains(p))) {
            self.jam.mouse |= 1 << pad;
        }
        let s = &mut self.saved.score;
        for (i, (label, rest, value)) in [("Volume", 0.8, &mut s.volume), ("Tone", 0.6, &mut s.tone), ("Echo", 0.25, &mut s.echo)].into_iter().enumerate() {
            let rect = Rect::from_min_size(side.min + vec2(64.0 * i as f32, 4.0), vec2(56.0, 60.0));
            Knob { label, name: "Synth", min: 0.0, max: 1.0, rest, show: show_percent }.show(ui, rect, value);
        }
        let row = Rect::from_min_max(pos2(side.left(), side.top() + 72.0), pos2(side.right(), side.top() + 104.0));
        inside(ui, row, "synth key", |ui| {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let s = &mut self.saved.score;
                let r = text_button(ui, None, &tone.name(), s.key.is_some()).on_hover_text(match (s.key, key) {
                    (Some(_), _) => "The key you picked",
                    (None, Some(_)) => "The key of the track",
                    (None, None) => "No key found yet. Click to pick one",
                });
                egui::Popup::menu(&r).show(|ui| {
                    if ui.button("Follow the track").clicked() {
                        s.key = None;
                    }
                    ui.separator();
                    egui::Grid::new("synth keys").num_columns(2).show(ui, |ui| {
                        for root in 0..12 {
                            for minor in [false, true] {
                                let tone = Tone { root, minor };
                                if ui.selectable_label(s.key == Some(tone), tone.name()).clicked() {
                                    s.key = Some(tone);
                                    ui.close();
                                }
                            }
                            ui.end_row();
                        }
                    });
                });
                for (label, by) in [("−", -1), ("+", 1)] {
                    let hint = if by < 0 { "One octave down" } else { "One octave up" };
                    if chip(ui, label, 32.0, false, s.octave * by > 0, hint).clicked() {
                        s.octave = (s.octave + by).clamp(-2, 2);
                    }
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pads_follow_the_scale_and_stack_into_chords() {
        let notes = |root, minor| (0..8).map(|d| pitch(Tone { root, minor }, 0, d)).collect::<Vec<_>>();
        assert_eq!(notes(0, false), [48, 50, 52, 53, 55, 57, 59, 60]);
        assert_eq!(notes(9, true), [57, 59, 60, 62, 64, 65, 67, 69]);
        assert_eq!(spread(1 << 7 | 1 << 8, false), 1 << 7);
        assert_eq!(spread(1 << 15, true), 0b10101 << 14);
        assert!(spread(u32::MAX, true) < 1 << groove::DEGREES);
    }
}
