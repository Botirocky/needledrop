use super::*;
use crate::dsp::{slider_from_gain, GAIN_MAX, GAIN_MIN};

pub type Curve = [f32; 11];

const BUILTIN: [(&str, [i32; 10]); 18] = [
    ("Zero", [0; 10]),
    ("Classical", [0, 0, 0, 0, 0, 0, -40, -40, -40, -50]),
    ("Club", [0, 0, 20, 30, 30, 30, 20, 0, 0, 0]),
    ("Dance", [50, 35, 10, 0, 0, -30, -40, -40, 0, 0]),
    ("Full Bass", [70, 70, 70, 40, 20, -45, -50, -55, -55, -55]),
    ("Full Bass + Treble", [35, 30, 0, -40, -25, 10, 45, 55, 60, 60]),
    ("Full Treble", [-50, -50, -50, -25, 15, 55, 80, 80, 80, 85]),
    ("Laptop/Headphones", [25, 50, 25, -20, 0, -30, -40, -40, 0, 0]),
    ("Large Hall", [50, 50, 30, 30, 0, -25, -25, -25, 0, 0]),
    ("Live", [-25, 0, 20, 25, 30, 30, 20, 15, 15, 10]),
    ("Party", [35, 35, 0, 0, 0, 0, 0, 0, 35, 35]),
    ("Pop", [-10, 25, 35, 40, 25, -5, -15, -15, -10, -10]),
    ("Reggae", [0, 0, -5, -30, 0, -35, -35, 0, 0, 0]),
    ("Rock", [40, 25, -30, -40, -20, 20, 45, 55, 55, 55]),
    ("Ska", [-15, -25, -25, -5, 20, 30, 45, 50, 55, 50]),
    ("Soft", [25, 10, -5, -15, -5, 20, 45, 50, 55, 60]),
    ("Soft Rock", [20, 20, 10, -5, -25, -30, -20, -5, 15, 45]),
    ("Techno", [40, 30, 0, -30, -25, 0, 40, 50, 50, 45]),
];

fn tenth(v: f32) -> f32 {
    (v * 10.0).round() / 10.0
}

pub fn builtin(name: &str) -> Curve {
    let gains = BUILTIN.iter().find(|p| p.0 == name).map_or([0; 10], |p| p.1);
    std::array::from_fn(|i| if i == 0 { 0.0 } else { tenth(gain_from_slider(gains[i - 1] as f32 / 100.0)) })
}

impl Needledrop {
    pub fn curve(&self) -> Curve {
        std::array::from_fn(|i| if i == 0 { self.saved.preamp } else { self.saved.bands[i - 1] })
    }

    pub fn set_curve(&mut self, curve: Curve) {
        self.saved.preamp = curve[0];
        self.saved.bands.copy_from_slice(&curve[1..]);
        self.push_equalizer();
    }

    pub fn push_equalizer(&self) {
        let Some(e) = &self.engine else { return };
        let on = if self.saved.equalizer { 1.0 } else { 0.0 };
        for (i, g) in self.saved.bands.iter().enumerate() {
            e.shared.set_gain(i, g * on);
        }
        e.shared.set_preamp(self.saved.preamp * on);
        e.shared.set_balance(if self.saved.balancing { self.saved.balance } else { 0.0 });
    }

    fn preset_name(&self) -> String {
        let curve = self.curve();
        let own = self.saved.presets.iter().find(|p| p.1 == curve).map(|p| p.0.clone());
        own.or_else(|| BUILTIN.iter().map(|p| p.0).find(|n| builtin(n) == curve).map(Into::into))
            .unwrap_or("Custom".into())
    }

    pub fn equalizer_window(&mut self, ctx: &egui::Context) {
        if !self.equalizer_open {
            return;
        }
        let screen = ctx.content_rect();
        let size = vec2(672.0f32.min(screen.width() - 32.0), 408.0);
        let start = pos2(screen.right() - size.x - 16.0, screen.bottom() - size.y - 156.0);
        let frame = Frame::new().fill(PANEL).corner_radius(14.0).stroke(Stroke::new(1.0, HOVER)).shadow(egui::Shadow {
            offset: [0, 12],
            blur: 36,
            spread: 0,
            color: Color32::from_black_alpha(130),
        });
        egui::Window::new("Equalizer")
            .id(Id::unique("equalizer window"))
            .title_bar(false)
            .resizable(false)
            .default_pos(start.max(pos2(16.0, 16.0)))
            .fixed_size(size)
            .frame(frame)
            .show(ctx, |ui| self.equalizer_panel(ui, size));
        if ctx.input(|i| i.key_pressed(Key::Escape)) && ctx.memory(|m| m.focused().is_none()) {
            self.equalizer_open = false;
        }
    }

    fn equalizer_panel(&mut self, ui: &mut Ui, size: egui::Vec2) {
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let head = Rect::from_min_size(rect.min + vec2(20.0, 16.0), vec2(size.x - 40.0, 36.0));
        inside(ui, head, "eq head", |ui| self.equalizer_head(ui));

        let area = Rect::from_min_max(rect.min + vec2(20.0, 68.0), pos2(rect.right() - 20.0, rect.bottom() - 68.0));
        let (top, bottom) = (area.top() + 28.0, area.bottom() - 24.0);
        let y_of = |db: f32| egui::remap(slider_from_gain(db), -1.0..=1.0, bottom..=top);
        let scale = 44.0;
        let gap = 20.0;
        let slot = (area.width() - scale - gap) / 11.0;
        let left = |i: usize| area.left() + slot * i as f32 + if i > 0 { scale + gap } else { 0.0 };
        let on = self.saved.equalizer && !self.bypass;
        let p = ui.painter().clone();
        for db in [12.0, 6.0, 0.0, -12.0, -24.0] {
            let y = y_of(db).round() + 0.5;
            let line = Stroke::new(1.0, TEXT.gamma_multiply(if db == 0.0 { 0.2 } else { 0.07 }));
            p.line_segment([pos2(area.left() + 8.0, y), pos2(left(0) + slot - 8.0, y)], line);
            p.line_segment([pos2(left(1) + 4.0, y), pos2(area.right(), y)], line);
            let text = if db == 0.0 { "0 dB".into() } else { signed(db).replace(".0", "") };
            p.text(pos2(left(1) - 8.0, y), Align2::RIGHT_CENTER, text, mono(11.0), MUTED);
        }
        for i in 0..11 {
            let x = left(i) + slot / 2.0;
            let zone = Rect::from_x_y_ranges(x - slot / 2.0 + 2.0..=x + slot / 2.0 - 2.0, area.top()..=area.bottom());
            let label = if i == 0 { "Preamp".into() } else { hz(BANDS[i - 1]) };
            let mut db = self.curve()[i];
            if i > 0 && on {
                self.band_glow(&p, i, x, slot, y_of(GAIN_MAX), bottom);
            }
            if equalizer_slider(ui, zone, i, &label, &mut db, (top, bottom), on) {
                let mut curve = self.curve();
                curve[i] = tenth(db.clamp(GAIN_MIN, GAIN_MAX));
                self.set_curve(curve);
            }
        }

        let foot = Rect::from_min_size(pos2(rect.left() + 20.0, rect.bottom() - 52.0), vec2(size.x - 40.0, 36.0));
        ui.painter().line_segment(
            [pos2(rect.left() + 20.0, foot.top() - 8.0), pos2(rect.right() - 20.0, foot.top() - 8.0)],
            hairline(),
        );
        inside(ui, foot, "eq foot", |ui| {
            ui.horizontal_centered(|ui| {
                let hint = "Shift the sound between left and right";
                let mut changed = switch(ui, &mut self.saved.balancing, "Stereo balance", hint).changed();
                ui.add_space(12.0);
                ui.add_enabled_ui(self.saved.balancing, |ui| {
                    ui.label(RichText::new("Left").font(body(13.0)).color(SECOND));
                    let fader =
                        Fader { label: "Balance", min: -1.0, max: 1.0, rest: Some(0.0), step: 0.05, ticks: 9, width: 220.0 };
                    if fader.show(ui, &mut self.saved.balance).changed() {
                        if self.saved.balance.abs() < 0.03 {
                            self.saved.balance = 0.0;
                        }
                        changed = true;
                    }
                    ui.label(RichText::new("Right").font(body(13.0)).color(SECOND));
                });
                if changed {
                    self.push_equalizer();
                }
            });
        });
    }

    fn band_glow(&self, p: &egui::Painter, i: usize, x: f32, slot: f32, top: f32, bottom: f32) {
        let f = BANDS[i - 1];
        let low = if i == 1 { 30.0 } else { (f * BANDS[i - 2]).sqrt() };
        let high = BANDS.get(i).map_or(19000.0, |n| (f * n).sqrt());
        let bar = |f: f32| ((crate::spectrum::freq_to_x(f) * crate::spectrum::BARS as f32) as usize).min(crate::spectrum::BARS - 1);
        let level = self.spectrum.level[bar(low)..=bar(high)].iter().cloned().fold(0.0, f32::max);
        let area = Rect::from_x_y_ranges(x - slot * 0.32..=x + slot * 0.32, bottom - (bottom - top) * level..=bottom);
        p.rect_filled(area, 2.0, accent().gamma_multiply(0.13));
    }

    fn equalizer_head(&mut self, ui: &mut Ui) {
        ui.horizontal_centered(|ui| {
            if switch(ui, &mut self.saved.equalizer, "Equalizer", "Turn the equalizer on or off").changed() {
                self.push_equalizer();
            }
            ui.add_space(12.0);
            if let Some(mut name) = self.naming.take() {
                let edit = ui.add(egui::TextEdit::singleline(&mut name).hint_text("Preset name").desired_width(180.0));
                if name.is_empty() && !edit.lost_focus() {
                    edit.request_focus();
                }
                let done = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                let save = text_button(ui, None, "Save", true).clicked();
                let cancel = text_button(ui, None, "Cancel", false).clicked() || ui.input(|i| i.key_pressed(Key::Escape));
                let title = name.trim().to_string();
                if (done || save) && !title.is_empty() {
                    let curve = self.curve();
                    self.saved.presets.retain(|p| p.0 != title);
                    self.saved.presets.push((title, curve));
                } else if !cancel {
                    self.naming = Some(name);
                }
                return;
            }
            let current = self.preset_name();
            ui.spacing_mut().interact_size.y = 32.0;
            let mut pick = None;
            egui::ComboBox::from_id_salt("preset").width(196.0).height(360.0).selected_text(&current).show_ui(ui, |ui| {
                for (name, curve) in &self.saved.presets {
                    if ui.selectable_label(*name == current, name).clicked() {
                        pick = Some(*curve);
                    }
                }
                if !self.saved.presets.is_empty() {
                    ui.separator();
                }
                for (name, _) in BUILTIN {
                    if ui.selectable_label(name == current, name).clicked() {
                        pick = Some(builtin(name));
                    }
                }
            });
            if let Some(curve) = pick {
                self.set_curve(curve);
                self.saved.equalizer = true;
                self.push_equalizer();
            }
            if icon_button(ui, Icon::Save, "Save as a preset", false).clicked() {
                self.naming = Some(String::new());
            }
            let own = self.saved.presets.iter().position(|p| p.0 == current);
            if let Some(i) = own
                && icon_button(ui, Icon::Trash, "Delete this preset", false).clicked()
            {
                self.saved.presets.remove(i);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(ui, Icon::Close, "Close", false).clicked() {
                    self.equalizer_open = false;
                }
                if text_button(ui, None, "Effects", self.room_open).on_hover_text("Crossfeed, orbit, tape, vinyl and rain (R)").clicked() {
                    self.room_open = !self.room_open;
                }
                if text_button(ui, None, "Reset", false).clicked() {
                    self.set_curve([0.0; 11]);
                }
            });
        });
    }
}

fn equalizer_slider(ui: &mut Ui, zone: Rect, i: usize, label: &str, db: &mut f32, y: (f32, f32), on: bool) -> bool {
    let (top, bottom) = y;
    let r = ui.interact(zone, Id::unique(("slider", i)), Sense::click_and_drag());
    let old = *db;
    let mut t = slider_from_gain(old);
    if let Some(at) = r.interact_pointer_pos().filter(|_| r.dragged() || r.clicked()) {
        t = egui::remap(at.y, bottom..=top, -1.0..=1.0);
        if t.abs() < 0.03 {
            t = 0.0;
        }
    }
    if r.double_clicked() || r.secondary_clicked() {
        t = 0.0;
    }
    if r.hovered() {
        t += take_wheel(ui) / 1000.0;
    }
    if r.has_focus() {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(r.id, egui::EventFilter { vertical_arrows: true, ..Default::default() })
        });
        ui.input(|i| t += 0.05 * (i.num_presses(Key::ArrowUp) as f32 - i.num_presses(Key::ArrowDown) as f32));
    }
    t = t.clamp(-1.0, 1.0);
    if (t - slider_from_gain(old)).abs() > 1e-5 {
        *db = gain_from_slider(t);
    }
    r.widget_info(|| WidgetInfo::slider(true, *db as f64, format!("{label} gain")));
    let hot = ui.ctx().animate_bool(r.id, r.hovered() || r.dragged() || r.has_focus());
    let p = ui.painter();
    let x = zone.center().x.round();
    let zero = egui::remap(0.0, -1.0..=1.0, bottom..=top);
    let at = egui::remap(t, -1.0..=1.0, bottom..=top);
    p.rect_filled(Rect::from_min_max(pos2(x - 2.0, top - 4.0), pos2(x + 2.0, bottom + 4.0)), 2.0, BG);
    let tint = if on { accent() } else { MUTED };
    p.rect_filled(Rect::from_min_max(pos2(x - 2.0, at.min(zero)), pos2(x + 2.0, at.max(zero))), 2.0, tint);
    cap(p, pos2(x, at), vec2(26.0, 16.0), hot);
    let color = if (*db).abs() < 0.05 { MUTED } else { TEXT };
    p.text(pos2(x, zone.top() + 8.0), Align2::CENTER_CENTER, signed(*db), mono(12.0), mix(color, TEXT, hot));
    p.text(pos2(x, zone.bottom() - 6.0), Align2::CENTER_CENTER, label, body(12.0), mix(SECOND, TEXT, hot));
    if r.has_focus() {
        p.rect_stroke(zone, 6.0, Stroke::new(1.5, accent()), StrokeKind::Inside);
    }
    r.on_hover_cursor(CursorIcon::ResizeVertical);
    *db != old
}
