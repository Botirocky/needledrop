use crate::theme::*;
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, Key, Pos2, Rect, Response, Sense, Shape, Stroke,
    StrokeKind, Ui, Vec2, WidgetInfo, Role,
};

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Play,
    Pause,
    Prev,
    Next,
    Shuffle,
    Repeat,
    RepeatOne,
    File,
    Folder,
    Trash,
    Record,
    Library,
    Sliders,
    Mixer,
    Gear,
    Plus,
    Close,
    Search,
    Chevron,
    ChevronDown,
    Volume,
    Refresh,
    Save,
    Headphones,
    Moon,
    Expand,
    Menu,
    Up,
    Grid,
}

pub fn paint_icon(p: &egui::Painter, c: Pos2, icon: Icon, color: Color32) {
    let s = Stroke::new(1.5, color);
    let at = |x: f32, y: f32| pos2(c.x + x, c.y + y);
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(pts.iter().map(|&(x, y)| at(x, y)).collect(), s));
    };
    let fill = |pts: &[(f32, f32)]| {
        p.add(Shape::convex_polygon(pts.iter().map(|&(x, y)| at(x, y)).collect(), color, Stroke::NONE));
    };
    match icon {
        Icon::Play => fill(&[(-5.0, -7.5), (8.0, 0.0), (-5.0, 7.5)]),
        Icon::Pause => {
            p.rect_filled(Rect::from_min_max(at(-6.0, -7.0), at(-2.0, 7.0)), 1.0, color);
            p.rect_filled(Rect::from_min_max(at(2.0, -7.0), at(6.0, 7.0)), 1.0, color);
        }
        Icon::Prev => {
            fill(&[(6.0, -6.0), (-3.0, 0.0), (6.0, 6.0)]);
            line(&[(-6.0, -6.0), (-6.0, 6.0)]);
        }
        Icon::Next => {
            fill(&[(-6.0, -6.0), (3.0, 0.0), (-6.0, 6.0)]);
            line(&[(6.0, -6.0), (6.0, 6.0)]);
        }
        Icon::Shuffle => {
            line(&[(-8.0, -4.5), (-4.5, -4.5), (3.0, 4.5), (8.0, 4.5)]);
            line(&[(-8.0, 4.5), (-4.5, 4.5), (-2.0, 1.5)]);
            line(&[(0.8, -1.8), (3.0, -4.5), (8.0, -4.5)]);
            line(&[(5.5, -7.0), (8.0, -4.5), (5.5, -2.0)]);
            line(&[(5.5, 2.0), (8.0, 4.5), (5.5, 7.0)]);
        }
        Icon::Repeat | Icon::RepeatOne => {
            line(&[(-7.5, 0.0), (-7.5, -4.5), (7.0, -4.5)]);
            line(&[(4.5, -7.0), (7.0, -4.5), (4.5, -2.0)]);
            line(&[(7.5, 0.0), (7.5, 4.5), (-7.0, 4.5)]);
            line(&[(-4.5, 2.0), (-7.0, 4.5), (-4.5, 7.0)]);
            if icon == Icon::RepeatOne {
                p.circle_filled(at(0.0, 0.0), 1.8, color);
            }
        }
        Icon::File => {
            line(&[(2.0, -7.5), (-5.5, -7.5), (-5.5, 7.5), (5.5, 7.5), (5.5, -4.0), (2.0, -7.5), (2.0, -4.0), (5.5, -4.0)]);
        }
        Icon::Folder => {
            line(&[(-7.5, 6.0), (-7.5, -6.0), (-2.5, -6.0), (-0.5, -3.5), (7.5, -3.5), (7.5, 6.0), (-7.5, 6.0)]);
        }
        Icon::Trash => {
            line(&[(-7.0, -4.5), (7.0, -4.5)]);
            line(&[(-2.5, -4.5), (-2.5, -7.0), (2.5, -7.0), (2.5, -4.5)]);
            line(&[(-5.0, -4.5), (-4.2, 7.0), (4.2, 7.0), (5.0, -4.5)]);
        }
        Icon::Record => {
            p.circle_filled(c, 5.0, color);
        }
        Icon::Library => {
            line(&[(-7.0, -7.0), (-7.0, 7.0)]);
            line(&[(-3.0, -7.0), (-3.0, 7.0)]);
            line(&[(1.0, -6.5), (6.5, 6.5)]);
        }
        Icon::Sliders => {
            for (x, y) in [(-5.5, 2.5), (0.0, -3.0), (5.5, 0.5)] {
                line(&[(x, -7.0), (x, y - 2.0)]);
                line(&[(x, y + 2.0), (x, 7.0)]);
                line(&[(x - 2.5, y), (x + 2.5, y)]);
            }
        }
        Icon::Mixer => {
            for x in [-4.5, 4.5] {
                p.circle_stroke(at(x, -2.0), 3.6, s);
                p.circle_filled(at(x, -2.0), 1.0, color);
            }
            line(&[(-7.5, 6.0), (7.5, 6.0)]);
            line(&[(1.5, 4.0), (1.5, 8.0)]);
        }
        Icon::Gear => {
            p.circle_stroke(c, 2.4, s);
            p.circle_stroke(c, 5.4, s);
            for i in 0..8 {
                let d = Vec2::angled(i as f32 * std::f32::consts::TAU / 8.0);
                p.line_segment([c + d * 5.4, c + d * 7.8], s);
            }
        }
        Icon::Headphones => {
            let arc = (0..=16).map(|i| c + Vec2::angled(std::f32::consts::PI * (1.0 + i as f32 / 16.0)) * 6.5).collect();
            p.add(Shape::line(arc, s));
            for x in [-6.5, 4.0] {
                p.rect_filled(Rect::from_min_max(at(x - 0.5, 0.0), at(x + 3.0, 6.5)), 1.0, color);
            }
        }
        Icon::Moon => {
            let outer = (0..=20).map(|i| c + Vec2::angled(0.135 + 4.443 * i as f32 / 20.0) * 6.5);
            let inner = (0..=14).map(|i| at(3.2, -3.2) + Vec2::angled(-2.468 - 2.917 * i as f32 / 14.0) * 5.2);
            p.add(Shape::closed_line(outer.chain(inner).collect(), s));
        }
        Icon::Expand => {
            for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                line(&[(x * 2.5, y * 6.0), (x * 6.5, y * 6.0), (x * 6.5, y * 2.5)]);
            }
        }
        Icon::Menu => {
            for y in [-4.5, 0.0, 4.5] {
                line(&[(-6.0, y), (6.0, y)]);
            }
        }
        Icon::Grid => {
            for (x, y) in [(-6.5, -6.5), (1.0, -6.5), (-6.5, 1.0), (1.0, 1.0)] {
                p.rect_stroke(Rect::from_min_size(at(x, y), vec2(5.5, 5.5)), 1.0, s, StrokeKind::Middle);
            }
        }
        Icon::Up => {
            line(&[(-6.0, -6.0), (6.0, -6.0)]);
            line(&[(0.0, 6.5), (0.0, -2.5)]);
            line(&[(-3.5, 1.0), (0.0, -2.5), (3.5, 1.0)]);
        }
        Icon::Plus => {
            line(&[(-5.5, 0.0), (5.5, 0.0)]);
            line(&[(0.0, -5.5), (0.0, 5.5)]);
        }
        Icon::Close => {
            line(&[(-3.5, -3.5), (3.5, 3.5)]);
            line(&[(-3.5, 3.5), (3.5, -3.5)]);
        }
        Icon::Search => {
            p.circle_stroke(at(-1.0, -1.0), 4.6, s);
            line(&[(2.4, 2.4), (6.0, 6.0)]);
        }
        Icon::Chevron => line(&[(-1.5, -3.5), (2.0, 0.0), (-1.5, 3.5)]),
        Icon::ChevronDown => line(&[(-3.5, -1.5), (0.0, 2.0), (3.5, -1.5)]),
        Icon::Volume => {
            line(&[(-7.0, -2.5), (-4.0, -2.5), (0.0, -6.0), (0.0, 6.0), (-4.0, 2.5), (-7.0, 2.5), (-7.0, -2.5)]);
            for (r, a) in [(3.5, 0.7), (6.5, 0.8)] {
                let arc = (0..=8).map(|i| at(0.5, 0.0) + Vec2::angled(-a + 2.0 * a * i as f32 / 8.0) * r).collect();
                p.add(Shape::line(arc, s));
            }
        }
        Icon::Refresh => {
            let arc = (0..=20).map(|i| c + Vec2::angled(-0.5 + 5.2 * i as f32 / 20.0) * 5.8).collect();
            p.add(Shape::line(arc, s));
            line(&[(6.6, -6.4), (5.2, -2.6), (1.6, -3.6)]);
        }
        Icon::Save => {
            line(&[(0.0, -7.0), (0.0, 3.0)]);
            line(&[(-3.5, -0.5), (0.0, 3.0), (3.5, -0.5)]);
            line(&[(-6.5, 3.5), (-6.5, 6.5), (6.5, 6.5), (6.5, 3.5)]);
        }
    }
}

pub fn star(p: &egui::Painter, c: Pos2, r: f32, color: Color32) {
    let tip = |i: usize, r: f32| c + Vec2::angled(std::f32::consts::TAU * (i as f32 / 10.0 - 0.25)) * r;
    let points: Vec<Pos2> = (0..10).map(|i| tip(i, if i % 2 == 0 { r } else { r * 0.45 })).collect();
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(c, color);
    points.iter().for_each(|v| mesh.colored_vertex(*v, color));
    (0..10).for_each(|i| mesh.add_triangle(0, i + 1, (i + 1) % 10 + 1));
    p.add(Shape::mesh(mesh));
    p.add(Shape::closed_line(points, Stroke::new(0.5, color)));
}

pub fn stars(ui: &mut Ui, rect: Rect, id: egui::Id, value: u8, shown: bool) -> Option<u8> {
    let r = ui.interact(rect, id, Sense::click());
    r.widget_info(|| WidgetInfo::slider(true, value as f64, "Rating"));
    let step = (rect.width() / 5.0).min(24.0);
    let at = r.hover_pos().map(|p| (((p.x - rect.left()) / step).floor() as i32 + 1).clamp(1, 5) as u8);
    let mut picked = None;
    if r.has_focus() {
        let keys = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5];
        picked = keys.into_iter().position(|k| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k))).map(|i| i as u8 + 1);
    }
    if shown || value > 0 || at.is_some() {
        for i in 1..=5u8 {
            let c = pos2(rect.left() + step * (i as f32 - 0.5), rect.center().y);
            let color = if i <= at.unwrap_or(value) { accent() } else { HOVER };
            star(ui.painter(), c, step * 0.36, color);
        }
    }
    focus_ring(ui, &r, rect, 4.0);
    if r.clicked() {
        picked = at;
    }
    r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Rate this track, click the same star again to clear");
    picked
}

pub fn focus_ring(ui: &Ui, r: &Response, rect: Rect, radius: f32) {
    if r.has_focus() {
        ui.painter().rect_stroke(rect.expand(2.0), radius + 2.0, Stroke::new(1.5, accent()), StrokeKind::Outside);
    }
}

pub fn icon_button(ui: &mut Ui, icon: Icon, label: &str, on: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, label));
    let hot = ui.ctx().animate_bool(r.id, r.hovered());
    ui.painter().rect_filled(rect, 8.0, HOVER.gamma_multiply(hot));
    paint_icon(ui.painter(), rect.center(), icon, if on { accent() } else { mix(SECOND, TEXT, hot) });
    focus_ring(ui, &r, rect, 8.0);
    r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(label)
}

pub fn play_button(ui: &mut Ui, playing: bool, deck: &str) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
    let verb = if playing { "Pause" } else { "Play" };
    let label = if deck.is_empty() { format!("{verb} (Space)") } else { format!("{verb} deck {deck}") };
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
    let hot = ui.ctx().animate_bool(r.id, r.hovered());
    let radius = if r.is_pointer_button_down_on() { 15.0 } else { 16.0 };
    ui.painter().circle_filled(rect.center(), radius, mix(TEXT, Color32::WHITE, hot));
    paint_icon(ui.painter(), rect.center(), if playing { Icon::Pause } else { Icon::Play }, BG);
    focus_ring(ui, &r, rect, 16.0);
    r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(label)
}

pub fn text_button(ui: &mut Ui, icon: Option<Icon>, label: &str, selected: bool) -> Response {
    let galley = ui.painter().layout_no_wrap(label.into(), body(14.0), TEXT);
    let lead = if icon.is_some() { 24.0 } else { 0.0 };
    let (rect, r) = ui.allocate_exact_size(vec2(galley.size().x + 24.0 + lead, 32.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, label));
    let hot = ui.ctx().animate_bool(r.id, r.hovered());
    let fill = if selected { HOVER } else { mix(RAISED, HOVER, hot) };
    ui.painter().rect(rect, 8.0, fill, if selected { Stroke::new(1.0, SECOND) } else { hairline() }, StrokeKind::Inside);
    let color = if selected { TEXT } else { mix(SECOND, TEXT, hot) };
    if let Some(icon) = icon {
        paint_icon(ui.painter(), pos2(rect.left() + 20.0, rect.center().y), icon, color);
    }
    ui.painter().galley_with_override_text_color(
        pos2(rect.left() + 12.0 + lead, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    focus_ring(ui, &r, rect, 8.0);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn switch(ui: &mut Ui, on: &mut bool, label: &str, hint: &str) -> Response {
    let galley = ui.painter().layout_no_wrap(label.into(), body(14.0), TEXT);
    let (rect, mut r) = ui.allocate_exact_size(vec2(galley.size().x + 44.0, 32.0), Sense::click());
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, *on, label));
    let t = ui.ctx().animate_bool(r.id, *on);
    let pill = Rect::from_min_size(pos2(rect.left(), rect.center().y - 10.0), vec2(36.0, 20.0));
    ui.painter().rect(pill, 10.0, mix(HOVER, accent(), t), hairline(), StrokeKind::Inside);
    ui.painter().circle_filled(pos2(pill.left() + 10.0 + 16.0 * t, pill.center().y), 7.0, mix(SECOND, BG, t));
    ui.painter().galley(pos2(pill.right() + 8.0, rect.center().y - galley.size().y / 2.0), galley, TEXT);
    focus_ring(ui, &r, rect, 8.0);
    r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(hint)
}

pub fn tab(ui: &mut Ui, label: &str, on: bool) -> Response {
    wide_tab(ui, label, on, 0.0)
}

pub fn wide_tab(ui: &mut Ui, label: &str, on: bool, width: f32) -> Response {
    let galley = ui.painter().layout_no_wrap(label.into(), body(14.0), TEXT);
    let width = if width > 0.0 { width } else { galley.size().x + 24.0 };
    let (rect, r) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, label));
    let hot = ui.ctx().animate_bool(r.id, r.hovered());
    ui.painter().rect_filled(rect, 8.0, if on { HOVER } else { RAISED.gamma_multiply(hot) });
    let color = if on { TEXT } else { mix(SECOND, TEXT, hot) };
    ui.painter().galley_with_override_text_color(rect.center() - galley.size() / 2.0, galley, color);
    focus_ring(ui, &r, rect, 8.0);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn search(ui: &mut Ui, id: egui::Id, text: &mut String, hint: &str, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
    let focused = ui.memory(|m| m.has_focus(id));
    let edge = if focused { Stroke::new(1.5, accent()) } else { hairline() };
    ui.painter().rect(rect, 8.0, BG, edge, StrokeKind::Inside);
    paint_icon(ui.painter(), pos2(rect.left() + 16.0, rect.center().y), Icon::Search, MUTED);
    let field = Rect::from_min_max(rect.min + vec2(30.0, 0.0), rect.max - vec2(30.0, 0.0));
    let edit = egui::TextEdit::singleline(text)
        .id(id)
        .hint_text(egui::RichText::new(hint).color(MUTED))
        .font(body(14.0))
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO)
        .align(egui::Align2::LEFT_CENTER);
    ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(field)).add_sized(field.size(), edit);
    if text.is_empty() {
        return;
    }
    let close = Rect::from_min_max(pos2(rect.right() - 30.0, rect.top()), rect.max);
    let r = ui.interact(close, id.with("clear"), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Clear search"));
    paint_icon(ui.painter(), close.center(), Icon::Close, if r.hovered() { TEXT } else { SECOND });
    if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        text.clear();
    }
}

pub struct Fader<'a> {
    pub label: &'a str,
    pub min: f32,
    pub max: f32,
    pub rest: Option<f32>,
    pub step: f32,
    pub ticks: usize,
    pub width: f32,
}

impl Fader<'_> {
    pub fn show(&self, ui: &mut Ui, value: &mut f32) -> Response {
        let (rect, mut r) = ui.allocate_exact_size(vec2(self.width, 32.0), Sense::click_and_drag());
        let old = *value;
        let (left, right) = (rect.left() + 8.0, rect.right() - 8.0);
        let y = rect.top() + 12.0;
        if let Some(p) = r.interact_pointer_pos().filter(|_| r.dragged() || r.clicked()) {
            *value = self.min + ((p.x - left) / (right - left)).clamp(0.0, 1.0) * (self.max - self.min);
        }
        if r.double_clicked() && let Some(rest) = self.rest {
            *value = rest;
        }
        if r.has_focus() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(r.id, egui::EventFilter { horizontal_arrows: true, ..Default::default() })
            });
            ui.input(|i| {
                *value += self.step
                    * (i.num_presses(Key::ArrowRight) as f32 - i.num_presses(Key::ArrowLeft) as f32);
            });
        }
        *value = value.clamp(self.min, self.max);
        if *value != old {
            r.mark_changed();
        }
        r.widget_info(|| WidgetInfo::slider(true, *value as f64, self.label));
        let t = (*value - self.min) / (self.max - self.min);
        let x = egui::lerp(left..=right, t);
        let p = ui.painter();
        p.rect_filled(Rect::from_min_max(pos2(left, y - 2.0), pos2(right, y + 2.0)), 2.0, HOVER);
        let origin = self.rest.map_or(left, |v| egui::lerp(left..=right, (v - self.min) / (self.max - self.min)));
        p.rect_filled(
            Rect::from_min_max(pos2(origin.min(x), y - 2.0), pos2(origin.max(x), y + 2.0)),
            2.0,
            SECOND,
        );
        ruler(p, left, right, y + 12.0, self.ticks);
        let hot = ui.ctx().animate_bool(r.id, r.hovered() || r.dragged());
        p.circle_filled(pos2(x, y), 6.5 + hot, TEXT);
        focus_ring(ui, &r, rect, 8.0);
        r.on_hover_cursor(CursorIcon::PointingHand)
    }
}

pub fn ruler(p: &egui::Painter, left: f32, right: f32, y: f32, ticks: usize) {
    for i in 0..ticks {
        let x = egui::lerp(left..=right, i as f32 / (ticks - 1) as f32).round() + 0.5;
        let major = i == 0 || i == ticks - 1 || i * 2 == ticks - 1;
        let h = if major { 6.0 } else { 3.0 };
        p.line_segment([pos2(x, y), pos2(x, y + h)], Stroke::new(1.0, MUTED.gamma_multiply(0.7)));
    }
}

pub fn vu_meter(p: &egui::Painter, rect: Rect, value: f32, channel: &str) {
    p.rect(rect, 8.0, FACE, Stroke::new(1.0, FACE_EDGE), StrokeKind::Inside);
    let clip = p.with_clip_rect(rect.shrink(2.0).intersect(p.clip_rect()));
    let k = (rect.height() / 96.0).clamp(1.0, 1.8);
    let pivot = pos2(rect.center().x, rect.bottom() + rect.height() * 0.30);
    let radius = rect.height() * 0.90;
    let sweep = 0.62f32;
    let dir = |t: f32| {
        let a = -sweep + 2.0 * sweep * t;
        Vec2::new(a.sin(), -a.cos())
    };
    let arc = |from: f32, to: f32, r: f32| -> Vec<Pos2> {
        (0..=32).map(|i| pivot + dir(from + (to - from) * i as f32 / 32.0) * r).collect()
    };
    let zero = crate::spectrum::needle(0.0);
    clip.add(Shape::line(arc(0.0, zero, radius), Stroke::new(1.5 * k, INK)));
    clip.add(Shape::line(arc(zero, 1.0, radius - 1.5 * k), Stroke::new(4.0 * k, RED)));
    for (db, text) in
        [(-20.0, "20"), (-10.0, "10"), (-7.0, ""), (-5.0, "5"), (-3.0, "3"), (-1.0, ""), (0.0, "0"), (1.0, ""), (2.0, ""), (3.0, "3")]
    {
        let t = crate::spectrum::needle(db);
        let color = if db > 0.0 { RED } else { INK };
        let len = if text.is_empty() { 4.0 * k } else { 7.0 * k };
        clip.line_segment([pivot + dir(t) * radius, pivot + dir(t) * (radius + len)], Stroke::new(1.2, color));
        if !text.is_empty() {
            clip.text(pivot + dir(t) * (radius + 14.0 * k), Align2::CENTER_CENTER, text, mono(10.0 * k), color);
        }
    }
    clip.text(pos2(rect.center().x, rect.center().y + 14.0 * k), Align2::CENTER_CENTER, "VU", medium(14.0 * k), INK);
    clip.text(rect.right_bottom() + vec2(-10.0, -10.0), Align2::RIGHT_BOTTOM, channel, body(12.0 * k), INK);
    let d = dir(value);
    clip.line_segment(
        [pivot + d * 20.0 + vec2(2.0, 2.0), pivot + d * (radius + 3.0) + vec2(2.0, 2.0)],
        Stroke::new(1.5, INK.gamma_multiply(0.18)),
    );
    clip.line_segment([pivot + d * 20.0, pivot + d * (radius + 3.0)], Stroke::new(1.5 * k, INK));
    let hub = Rect::from_min_max(pos2(rect.left() + 1.0, rect.bottom() - 6.0), rect.max - vec2(1.0, 1.0));
    p.rect_filled(hub, CornerRadius { nw: 0, ne: 0, sw: 7, se: 7 }, INK);
}

pub fn record(p: &egui::Painter, rect: Rect) {
    let c = rect.center();
    let r = rect.width() * 0.44;
    p.rect_filled(rect, 12.0, RAISED);
    p.circle_filled(c, r, Color32::from_rgb(12, 12, 13));
    for i in 0..11 {
        let t = i as f32 / 10.0;
        let shade = if i % 4 == 0 { 40 } else { 26 };
        p.circle_stroke(c, egui::lerp(r * 0.46..=r * 0.95, t), Stroke::new(1.0, Color32::from_gray(shade)));
    }
    for (a0, a1) in [(-1.05f32, -0.65f32), (2.09, 2.49)] {
        for i in 0..14 {
            let rr = egui::lerp(r * 0.47..=r * 0.95, i as f32 / 13.0);
            let pts = (0..=8)
                .map(|k| c + Vec2::angled(egui::lerp(a0..=a1, k as f32 / 8.0)) * rr)
                .collect();
            p.add(Shape::line(pts, Stroke::new(1.0, Color32::from_gray(58))));
        }
    }
    p.circle_filled(c, r * 0.36, AMBER);
    p.circle_stroke(c, r * 0.30, Stroke::new(1.0, INK.gamma_multiply(0.45)));
    p.circle_filled(c, r * 0.045, BG);
}

pub fn mark(p: &egui::Painter, rect: Rect) {
    let r = rect.height().min(rect.width()) * 0.42;
    let c = rect.center() - vec2(r * 0.15, 0.0);
    p.circle_stroke(c, r, Stroke::new(2.0, TEXT));
    p.circle_filled(c, r * 0.34, AMBER);
    let pivot = c + vec2(r * 1.15, -r * 0.95);
    let elbow = c + vec2(r * 1.05, -r * 0.05);
    let tip = c + vec2(r * 0.62, r * 0.42);
    p.line_segment([elbow, tip], Stroke::new(5.0, BG));
    p.add(Shape::line(vec![pivot, elbow, tip], Stroke::new(2.0, AMBER)));
    p.circle_filled(pivot, 2.5, AMBER);
}

pub fn chip(ui: &mut Ui, label: &str, width: f32, on: bool, set: bool, hint: &str) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, hint));
    let hot = ui.ctx().animate_bool(r.id, r.hovered());
    let fill = if on { accent() } else { mix(RAISED, HOVER, hot) };
    ui.painter().rect(rect, 8.0, fill, hairline(), StrokeKind::Inside);
    let color = if on { BG } else if set { accent() } else { mix(SECOND, TEXT, hot) };
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, body(14.0), color);
    focus_ring(ui, &r, rect, 8.0);
    r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(hint)
}

pub fn pad(ui: &mut Ui, rect: Rect, id: egui::Id, label: &str, on: bool, set: bool, hint: &str) -> Response {
    let r = ui.interact(rect, id, Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, format!("{label}. {hint}")));
    let hot = ui.ctx().animate_bool(r.id, r.hovered());
    let fill = if on { accent() } else { mix(RAISED, HOVER, hot) };
    ui.painter().rect(rect, 6.0, fill, if set { Stroke::new(1.0, accent()) } else { hairline() }, StrokeKind::Inside);
    let color = if on { BG } else if set { TEXT } else { mix(SECOND, TEXT, hot) };
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, body(13.0), color);
    focus_ring(ui, &r, rect, 6.0);
    r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(hint)
}

pub struct Knob<'a> {
    pub label: &'a str,
    pub name: &'a str,
    pub min: f32,
    pub max: f32,
    pub rest: f32,
    pub show: fn(f32) -> String,
}

impl Knob<'_> {
    pub fn show(&self, ui: &mut Ui, rect: Rect, value: &mut f32) -> bool {
        let r = ui.interact(rect, egui::Id::unique((self.name, self.label)), Sense::click_and_drag());
        let old = *value;
        let span = self.max - self.min;
        if r.dragged() {
            let d = r.drag_delta();
            *value += (d.x - d.y) / 160.0 * span;
        }
        if r.hovered() {
            let wheel = take_wheel(ui);
            *value += wheel / 900.0 * span;
        }
        if r.has_focus() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(r.id, egui::EventFilter { vertical_arrows: true, ..Default::default() })
            });
            ui.input(|i| {
                *value += span / 24.0 * (i.num_presses(Key::ArrowUp) as f32 - i.num_presses(Key::ArrowDown) as f32);
            });
        }
        if r.double_clicked() || r.secondary_clicked() {
            *value = self.rest;
        }
        *value = value.clamp(self.min, self.max);
        r.widget_info(|| WidgetInfo::slider(true, *value as f64, format!("{} {}", self.name, self.label)));
        let hot = ui.ctx().animate_bool(r.id, r.hovered() || r.dragged() || r.has_focus());
        let c = pos2(rect.center().x, rect.top() + 22.0);
        let angle = |v: f32| -2.36 + 4.72 * (v - self.min) / span;
        let at = |a: f32, len: f32| c + vec2(a.sin(), -a.cos()) * len;
        let p = ui.painter();
        let arc = |from: f32, to: f32, stroke: Stroke| {
            let pts = (0..=24).map(|i| at(egui::lerp(from..=to, i as f32 / 24.0), 18.0)).collect();
            p.add(Shape::line(pts, stroke));
        };
        arc(-2.36, 2.36, Stroke::new(2.0, HOVER));
        if (*value - self.rest).abs() > span * 0.004 {
            arc(angle(self.rest), angle(*value), Stroke::new(2.5, accent()));
        }
        p.line_segment([at(angle(self.rest), 20.0), at(angle(self.rest), 22.0)], Stroke::new(1.5, MUTED));
        p.circle(c, 13.0, mix(RAISED, HOVER, hot), Stroke::new(1.0, mix(HOVER, MUTED, 0.5)));
        p.line_segment([at(angle(*value), 4.0), at(angle(*value), 11.0)], Stroke::new(2.0, TEXT));
        let text = if hot > 0.5 { (self.show)(*value) } else { self.label.into() };
        let font = if hot > 0.5 { mono(11.0) } else { body(12.0) };
        p.text(pos2(c.x, rect.top() + 48.0), Align2::CENTER_CENTER, text, font, mix(SECOND, TEXT, hot));
        if r.has_focus() {
            p.circle_stroke(c, 23.0, Stroke::new(1.5, accent()));
        }
        r.on_hover_cursor(CursorIcon::ResizeVertical);
        *value != old
    }
}

pub fn cap(p: &egui::Painter, c: Pos2, size: Vec2, hot: f32) {
    let rect = Rect::from_center_size(c, size);
    p.rect_filled(rect.translate(vec2(0.0, 2.0)), 4.0, Color32::from_black_alpha(110));
    p.rect(rect, 4.0, mix(Color32::from_rgb(208, 203, 194), TEXT, hot), Stroke::new(1.0, INK), StrokeKind::Inside);
    let along = if size.x > size.y { vec2(size.x * 0.5 - 4.0, 0.0) } else { vec2(0.0, size.y * 0.5 - 4.0) };
    p.line_segment([c - along, c + along], Stroke::new(2.0, INK));
}

pub fn channel_fader(ui: &mut Ui, rect: Rect, name: &str, value: &mut f32) -> bool {
    let r = ui.interact(rect, egui::Id::unique((name, "fader")), Sense::click_and_drag());
    let old = *value;
    let (top, bottom) = (rect.top() + 12.0, rect.bottom() - 12.0);
    if let Some(at) = r.interact_pointer_pos().filter(|_| r.dragged() || r.clicked()) {
        *value = ((bottom - at.y) / (bottom - top)).clamp(0.0, 1.0);
    }
    if r.has_focus() {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(r.id, egui::EventFilter { vertical_arrows: true, ..Default::default() })
        });
        ui.input(|i| {
            *value += 0.05 * (i.num_presses(Key::ArrowUp) as f32 - i.num_presses(Key::ArrowDown) as f32);
        });
        *value = value.clamp(0.0, 1.0);
    }
    r.widget_info(|| WidgetInfo::slider(true, *value as f64, format!("{name} level")));
    let hot = ui.ctx().animate_bool(r.id, r.hovered() || r.dragged());
    let p = ui.painter();
    let x = rect.center().x;
    for i in 0..=10 {
        let y = egui::lerp(bottom..=top, i as f32 / 10.0).round() + 0.5;
        let half = if i % 5 == 0 { 13.0 } else { 9.0 };
        p.line_segment([pos2(x - half, y), pos2(x + half, y)], Stroke::new(1.0, MUTED.gamma_multiply(0.45)));
    }
    p.rect_filled(Rect::from_min_max(pos2(x - 2.0, top - 4.0), pos2(x + 2.0, bottom + 4.0)), 2.0, BG);
    cap(p, pos2(x, egui::lerp(bottom..=top, *value)), vec2(28.0, 18.0), hot);
    focus_ring(ui, &r, rect, 8.0);
    r.on_hover_cursor(CursorIcon::ResizeVertical).on_hover_text(format!("{name} level: {:.0}%", *value * 100.0));
    *value != old
}

pub fn crossfader(ui: &mut Ui, rect: Rect, value: &mut f32) -> bool {
    let r = ui.interact(rect, egui::Id::unique("crossfader"), Sense::click_and_drag());
    let old = *value;
    let (left, right) = (rect.left() + 14.0, rect.right() - 14.0);
    if let Some(at) = r.interact_pointer_pos().filter(|_| r.dragged() || r.clicked()) {
        *value = ((at.x - left) / (right - left)).clamp(0.0, 1.0);
        if (*value - 0.5).abs() < 0.03 {
            *value = 0.5;
        }
    }
    if r.double_clicked() {
        *value = 0.5;
    }
    if r.has_focus() {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(r.id, egui::EventFilter { horizontal_arrows: true, ..Default::default() })
        });
        ui.input(|i| {
            *value += 0.05 * (i.num_presses(Key::ArrowRight) as f32 - i.num_presses(Key::ArrowLeft) as f32);
        });
        *value = value.clamp(0.0, 1.0);
    }
    r.widget_info(|| WidgetInfo::slider(true, *value as f64, "Crossfader"));
    let hot = ui.ctx().animate_bool(r.id, r.hovered() || r.dragged());
    let p = ui.painter();
    let y = rect.center().y;
    for i in 0..=10 {
        let x = egui::lerp(left..=right, i as f32 / 10.0).round() + 0.5;
        let half = if i % 5 == 0 { 13.0 } else { 9.0 };
        p.line_segment([pos2(x, y - half), pos2(x, y + half)], Stroke::new(1.0, MUTED.gamma_multiply(0.45)));
    }
    p.rect_filled(Rect::from_min_max(pos2(left - 4.0, y - 2.0), pos2(right + 4.0, y + 2.0)), 2.0, BG);
    cap(p, pos2(egui::lerp(left..=right, *value), y), vec2(20.0, 32.0), hot);
    focus_ring(ui, &r, rect, 8.0);
    r.on_hover_cursor(CursorIcon::ResizeHorizontal);
    *value != old
}

pub fn led_meter(p: &egui::Painter, rect: Rect, level: [f32; 2]) {
    let count = (rect.height() / 8.0) as usize;
    let step = rect.height() / count as f32;
    let w = (rect.width() - 2.0) / 2.0;
    for (c, v) in level.into_iter().enumerate() {
        let lit = (20.0 * v.max(1e-6).log10() + 42.0) / 45.0 * count as f32;
        for i in 0..count {
            let y = rect.bottom() - step * (i + 1) as f32;
            let seg = Rect::from_min_size(pos2(rect.left() + (w + 2.0) * c as f32, y + 1.0), vec2(w, step - 2.0));
            let db = i as f32 / count as f32 * 45.0 - 42.0;
            let on = if db >= -1.0 { RED } else if db >= -9.0 { accent() } else { SECOND };
            p.rect_filled(seg, 1.0, if (i as f32) < lit { on } else { RAISED });
        }
    }
}

pub fn waveform(p: &egui::Painter, rect: Rect, wave: &[[f32; 2]], progress: f32) {
    let n = (rect.width() / 3.0) as usize;
    let mid = rect.center().y;
    for i in 0..n {
        let [full, deep] = if wave.is_empty() {
            [0.03, 0.0]
        } else {
            let (a, b) = (i * wave.len() / n, ((i + 1) * wave.len() / n).max(i * wave.len() / n + 1));
            wave[a..b].iter().fold([0.0; 2], |m: [f32; 2], w| [m[0].max(w[0]), m[1].max(w[1])])
        };
        let x = rect.left() + i as f32 * 3.0;
        let played = (i as f32 + 0.5) / n as f32 <= progress;
        let bar = |h: f32, color| {
            let h = (h * rect.height() * 0.5).max(1.0);
            p.rect_filled(Rect::from_min_max(pos2(x, mid - h), pos2(x + 2.0, mid + h)), 1.0, color);
        };
        bar(full, if played { SECOND } else { Color32::from_rgb(74, 71, 67) });
        if deep > 0.02 {
            bar(deep.min(full), if played { TEXT } else { Color32::from_rgb(110, 105, 98) });
        }
    }
    let x = rect.left() + rect.width() * progress.clamp(0.0, 1.0);
    p.line_segment([pos2(x, rect.top() - 2.0), pos2(x, rect.bottom() + 2.0)], Stroke::new(2.0, accent()));
}

pub fn take_wheel(ui: &Ui) -> f32 {
    ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y))
}
