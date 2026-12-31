use super::*;
use crate::deck::{Stop, REEL_MINUTES};
use std::f32::consts::TAU;

pub const NAMES: [&str; 2] = ["A", "B"];
pub const DECK: f32 = 324.0;
const LOOPS: [f32; 8] = [0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0, 32.0];
const ROLLS: [f32; 8] = [0.0625, 0.125, 0.25, 0.375, 0.5, 0.75, 1.0, 2.0];
const JUMPS: [f32; 8] = [-16.0, -8.0, -4.0, -1.0, 1.0, 4.0, 8.0, 16.0];
pub const EFFECTS: [&str; 12] = ["No FX", "Flanger", "Phaser", "Gate", "Crush", "Tremolo", "Wah", "Robot", "Stutter", "Drive", "Riser", "Pump"];
const TONES: [i32; 8] = [-5, -3, -2, 0, 2, 3, 5, 7];
const EDITS: [(&str, &str); 8] = [
    ("In", "Start a loop here (I)"),
    ("Out", "End the loop here (O)"),
    ("½", "Halve the loop"),
    ("×2", "Double the loop"),
    ("‹", "Move the loop back by one beat"),
    ("›", "Move the loop on by one beat"),
    ("Exit", "Leave the loop"),
    ("Again", "Jump back into the last loop"),
];
pub const PERIODS: [f32; 7] = [0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0];
const TURN: f32 = 1.8;
const SPAN: f32 = 8.0;
const GAP: f32 = 12.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Pads {
    Cues,
    Loop,
    Roll,
    Jump,
    Edit,
    Slice,
    Keys,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Marks {
    pub cues: [Option<f32>; 8],
    pub grid: Option<Grid>,
}

pub fn beats(v: f32) -> String {
    match v {
        0.0625 => "1/16".into(),
        0.125 => "⅛".into(),
        0.25 => "¼".into(),
        0.375 => "⅜".into(),
        0.5 => "½".into(),
        0.75 => "¾".into(),
        _ => format!("{v}"),
    }
}

impl Needledrop {
    pub fn grid(&self, d: usize) -> Option<Grid> {
        self.decks[d].grid.or_else(|| self.analysis(d)?.grid)
    }

    pub fn bpm(&self, d: usize) -> Option<f32> {
        self.grid(d).map(|g| g.bpm)
    }

    pub fn beat(&self, d: usize) -> f32 {
        self.grid(d).map_or(0.5, |g| g.beat())
    }

    pub fn key(&self, d: usize) -> Option<Tone> {
        self.analysis(d)?.key.map(|k| k.shifted(self.decks[d].pitch))
    }

    pub fn scratchable(&self, d: usize) -> bool {
        self.engine.as_ref().is_some_and(|e| e.scratchable(d))
    }

    pub fn wind(&mut self, ctx: &egui::Context, d: usize) {
        if self.saved.view == View::Mixer
            && !self.live(d)
            && !self.decks[d].wound
            && let (Some(e), Some(track)) = (&self.engine, &self.decks[d].track)
        {
            let ctx = ctx.clone();
            e.reel(d, track.path.clone(), move || ctx.request_repaint());
            self.decks[d].wound = true;
        }
    }

    fn remember(&mut self, d: usize) {
        let Some(track) = &self.decks[d].track else { return };
        let marks = Marks { cues: self.decks[d].cues, grid: self.decks[d].grid };
        let path = track.path.clone();
        self.saved.marks.retain(|m| m.0 != path);
        if marks.grid.is_some() || marks.cues.iter().any(|c| c.is_some()) {
            self.saved.marks.push((path, marks));
        }
        if self.saved.marks.len() > 5000 {
            self.saved.marks.remove(0);
        }
    }

    fn snapped(&self, d: usize, at: f32) -> f32 {
        self.grid(d).filter(|_| self.saved.quantize).map_or(at, |g| g.snap(at, 1.0))
    }

    pub fn cue(&mut self, d: usize, slot: usize) {
        if self.decks[d].track.is_none() {
            return;
        }
        let pos = self.position(d);
        match self.decks[d].cues[slot] {
            Some(at) if self.playing(d) => self.seek(d, at + pos - self.snapped(d, pos)),
            Some(at) => self.seek(d, at),
            None => {
                self.decks[d].cues[slot] = Some(self.snapped(d, pos));
                self.remember(d);
            }
        }
    }

    pub fn find_cues(&mut self, d: usize) {
        let Some(found) = self.analysis(d).zip(self.grid(d)).map(|(a, g)| crate::analysis::landmarks(a, g)) else {
            self.error = Some("Finding cue points needs a tempo. Click the BPM readout in time with the music to tap one in".into());
            return;
        };
        self.notice = Some(format!("{} cue points set where the music changes", found.len()));
        for (slot, at) in self.decks[d].cues.iter_mut().zip(found) {
            *slot = Some(at);
        }
        self.remember(d);
    }

    fn clear_cue(&mut self, d: usize, slot: usize) {
        self.decks[d].cues[slot] = None;
        self.remember(d);
    }

    pub fn cue_down(&mut self, d: usize) {
        if self.decks[d].track.is_none() || self.decks[d].preview {
            return;
        }
        let (pos, home) = (self.position(d), self.decks[d].home);
        if self.playing(d) {
            self.run(d, false);
            self.seek(d, home);
        } else if (pos - home).abs() > 0.06 {
            self.decks[d].home = self.snapped(d, pos);
            self.seek(d, self.decks[d].home);
        } else {
            self.decks[d].preview = true;
            self.seek(d, home);
            self.run(d, true);
        }
    }

    pub fn cue_up(&mut self, d: usize) {
        if std::mem::take(&mut self.decks[d].preview) {
            self.run(d, false);
            self.seek(d, self.decks[d].home);
        }
    }

    fn run(&self, d: usize, on: bool) {
        if let Some(e) = &self.engine {
            e.play(d, on);
        }
    }

    pub fn toggle_loop(&mut self, d: usize, size: f32) {
        if self.decks[d].track.is_none() {
            return;
        }
        if self.decks[d].looping && self.decks[d].loop_size == size {
            self.decks[d].looping = false;
        } else {
            if !self.decks[d].looping {
                self.decks[d].loop_from = self.loop_start(d, size);
            }
            self.decks[d].loop_size = size;
            self.decks[d].looping = true;
        }
    }

    fn loop_start(&self, d: usize, size: f32) -> f32 {
        let pos = self.position(d);
        self.grid(d).filter(|_| self.saved.quantize).map_or(pos, |g| g.floor(pos, size.min(1.0)))
    }

    pub fn loop_in(&mut self, d: usize) {
        if self.decks[d].track.is_some() {
            self.decks[d].looping = false;
            self.decks[d].loop_from = self.snapped(d, self.position(d));
        }
    }

    pub fn loop_out(&mut self, d: usize) {
        if self.decks[d].track.is_none() {
            return;
        }
        let size = (self.position(d) - self.decks[d].loop_from) / self.beat(d);
        let size = if self.saved.quantize && self.grid(d).is_some() { size.round().max(1.0) } else { size };
        if size >= 1.0 / 32.0 {
            self.decks[d].loop_size = size;
            self.decks[d].looping = true;
        }
    }

    fn edit_loop(&mut self, d: usize, what: usize) {
        let beat = self.beat(d);
        let deck = &mut self.decks[d];
        match what {
            0 => self.loop_in(d),
            1 => self.loop_out(d),
            2 => deck.loop_size = (deck.loop_size / 2.0).max(1.0 / 32.0),
            3 => deck.loop_size = (deck.loop_size * 2.0).min(128.0),
            4 | 5 => {
                let by = if what == 4 { -beat } else { beat };
                deck.loop_from = (deck.loop_from + by).clamp(0.0, (deck.duration - beat).max(0.0));
            }
            6 => deck.looping = false,
            _ => {
                let from = deck.loop_from;
                deck.looping = true;
                self.seek(d, from);
            }
        }
    }

    pub fn match_mix(&mut self) {
        let Some(to) = self.mix.as_ref().filter(|m| !m.matched).map(|m| m.to) else { return };
        if self.saved.beatmix && self.saved.view == View::Mixer && !self.decks[to].sync && self.ratio(to).is_some() {
            self.decks[to].sync = true;
            self.decks[1 - to].sync = false;
            self.mix.as_mut().unwrap().matched = true;
        }
    }

    fn beat_jump(&mut self, d: usize, by: f32) {
        self.seek(d, self.position(d) + by * self.beat(d));
    }

    pub fn toggle_sync(&mut self, d: usize) {
        self.decks[d].easing = false;
        if self.decks[d].sync {
            self.decks[d].sync = false;
        } else if self.bpm(d).is_none() || self.bpm(1 - d).is_none() {
            self.error = Some("Sync needs a tempo on both decks. Click a BPM readout in time with the music to tap one in".into());
        } else if self.ratio(d).is_none() {
            self.error = Some("These tempos are too far apart to match".into());
        } else {
            self.error = None;
            self.decks[d].sync = true;
            self.decks[1 - d].sync = false;
        }
    }

    fn ratio(&self, d: usize) -> Option<(f32, f32)> {
        let (own, other) = (self.bpm(d)?, self.bpm(1 - d)?);
        let (mut ratio, mut fold) = (other * self.decks[1 - d].speed / own, 1.0);
        while ratio > 1.4 {
            ratio /= 2.0;
            fold /= 2.0;
        }
        while ratio < 0.7 {
            ratio *= 2.0;
            fold *= 2.0;
        }
        (0.75..=1.25).contains(&ratio).then_some((ratio, fold))
    }

    pub fn follow_beat(&mut self) {
        for d in 0..2 {
            self.decks[d].bend = self.decks[d].nudge;
            if !self.decks[d].sync || self.saved.view != View::Mixer {
                continue;
            }
            let Some((ratio, fold)) = self.ratio(d) else { continue };
            self.decks[d].speed = ratio;
            let (Some(own), Some(other)) = (self.grid(d), self.grid(1 - d)) else { continue };
            let busy = |x: &Deck| x.hold.is_some() || x.roll.is_some() || x.reverse || x.nudge.abs() > 1e-3;
            let halted = self.engine.as_ref().is_none_or(|e| e.decks.iter().any(|s| s.stopping()));
            if !self.playing(0) || !self.playing(1) || self.decks.iter().any(busy) || halted {
                continue;
            }
            let phase = |app: &Self, d: usize, g: Grid| (app.position(d) - g.offset) / g.beat();
            let gap = phase(self, 1 - d, other) * fold - phase(self, d, own);
            let gap = gap - gap.round();
            if gap.abs() > 0.1 {
                self.seek(d, self.position(d) + gap * own.beat());
            } else {
                self.decks[d].bend = (gap * own.beat() * 2.0).clamp(-0.04, 0.04);
            }
        }
    }

    pub fn settle_platters(&mut self, dt: f32) {
        for d in 0..2 {
            let at = self.position(d);
            let speed = if self.playing(d) { self.decks[d].speed } else { 0.0 };
            let deck = &mut self.decks[d];
            deck.nudge *= (-dt / 0.15).exp();
            if deck.nudge.abs() < 1e-3 {
                deck.nudge = 0.0;
            }
            deck.shown += dt * speed;
            let off = at - deck.shown;
            deck.shown = if off.abs() > 0.08 || speed == 0.0 { at } else { deck.shown + off * 0.15 };
        }
    }

    fn tap(&mut self, d: usize) {
        let now = Instant::now();
        let taps = &mut self.decks[d].taps;
        if taps.last().is_some_and(|t| now.duration_since(*t).as_secs_f32() > 2.0) {
            taps.clear();
        }
        taps.push(now);
        if taps.len() >= 4 {
            let span = now.duration_since(taps[0]).as_secs_f32() / (taps.len() - 1) as f32;
            let bpm = 60.0 / span / self.decks[d].speed;
            if (40.0..=250.0).contains(&bpm) {
                let bpm = (bpm * 10.0).round() / 10.0;
                self.set_grid(d, Some(Grid { bpm, offset: self.position(d).rem_euclid(60.0 / bpm) }));
            }
        }
    }

    fn set_grid(&mut self, d: usize, grid: Option<Grid>) {
        self.decks[d].grid = grid;
        self.remember(d);
    }

    fn grab(&mut self, d: usize, held: bool, by: f32) {
        if !held {
            self.decks[d].hold = None;
        } else if self.scratchable(d) {
            let at = self.decks[d].hold.unwrap_or(self.position(d) as f64);
            self.decks[d].hold = Some((at + by as f64).clamp(0.0, self.decks[d].duration as f64));
            self.decks[d].preview = false;
        }
    }

    fn platter(&mut self, ui: &mut Ui, rect: Rect, d: usize) {
        let r = ui.interact(rect, Id::unique(("platter", d)), Sense::click_and_drag());
        let c = rect.center();
        let radius = rect.width().min(rect.height()) / 2.0 - 2.0;
        let held = r.is_pointer_button_down_on();
        let mut turned = 0.0;
        if held
            && let Some(at) = r.interact_pointer_pos()
        {
            let (now, was) = (at - c, at - r.drag_delta() - c);
            if now.length() > 6.0 && was.length() > 6.0 {
                turned = (now.angle() - was.angle() + 3.0 * TAU / 2.0).rem_euclid(TAU) - TAU / 2.0;
            }
        }
        if held || self.decks[d].gripped {
            self.grab(d, held, turned / TAU * TURN);
            self.decks[d].gripped = held;
        }
        if r.hovered() {
            let wheel = take_wheel(ui);
            self.decks[d].nudge = (self.decks[d].nudge + wheel * 0.002).clamp(-0.12, 0.12);
        }
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Deck {} platter", NAMES[d])));
        let p = ui.painter();
        let ready = self.scratchable(d);
        let hot = ui.ctx().animate_bool(r.id, r.hovered() || held);
        p.circle(c, radius, BG, Stroke::new(1.0 + hot, mix(HOVER, accent(), if held { 1.0 } else { hot * 0.3 })));
        for k in [0.9, 0.8, 0.7, 0.6, 0.5] {
            p.circle_stroke(c, radius * k, Stroke::new(1.0, RAISED));
        }
        let angle = self.decks[d].shown / TURN * TAU - TAU / 4.0;
        let arm = egui::Vec2::angled(angle);
        let tint = if ready { TEXT } else { MUTED };
        p.line_segment([c + arm * radius * 0.4, c + arm * radius * 0.94], Stroke::new(3.0, tint));
        p.circle_filled(c, radius * 0.34, if self.decks[d].track.is_some() { accent() } else { RAISED });
        p.circle_filled(c + arm * radius * 0.24, 2.0, BG);
        p.circle_filled(c, 2.5, BG);
        focus_ring(ui, &r, rect, radius);
        let hint = if self.decks[d].track.is_none() {
            "Load a track to use the platter".into()
        } else if ready {
            "Drag to scratch, scroll to nudge".into()
        } else {
            format!("Getting ready. Tracks over {REEL_MINUTES} minutes cannot be scratched")
        };
        r.on_hover_cursor(CursorIcon::Grab).on_hover_text(hint);
    }

    pub fn deck_panel(&mut self, ui: &mut Ui, rect: Rect, d: usize) {
        let p = ui.painter().clone();
        let edge = if self.live == d { Stroke::new(1.0, MUTED) } else { hairline() };
        p.rect(rect, 14.0, PANEL, edge, StrokeKind::Inside);
        let inner = rect.shrink(GAP);
        self.deck_head(ui, inner, d);
        self.overview(ui, Rect::from_min_size(inner.min + vec2(0.0, 52.0), vec2(inner.width(), 26.0)), d);

        let body_top = inner.top() + 88.0;
        let side = if inner.width() > 420.0 { 140.0 } else { 104.0 };
        self.platter(ui, Rect::from_min_size(pos2(inner.left(), body_top), vec2(side, 140.0)), d);
        let right = Rect::from_min_max(pos2(inner.left() + side + GAP, body_top), pos2(inner.right(), body_top + 140.0));
        self.transport(ui, Rect::from_min_size(right.min, vec2(right.width(), 32.0)), d);

        let tabs = [(Pads::Cues, "Cues"), (Pads::Loop, "Loop"), (Pads::Roll, "Roll"), (Pads::Jump, "Jump"), (Pads::Edit, "Edit"), (Pads::Slice, "Slice"), (Pads::Keys, "Keys")];
        let w = (right.width() - 12.0) / 4.0;
        let t = (right.width() - 24.0) / 7.0;
        for (i, (which, name)) in tabs.into_iter().enumerate() {
            let at = Rect::from_min_size(right.min + vec2((t + 4.0) * i as f32, 40.0), vec2(t, 24.0));
            let r = ui.interact(at, Id::unique(("pads", d, name)), Sense::click());
            let on = self.decks[d].pads == which;
            r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, format!("Deck {} {name} pads", NAMES[d])));
            let hot = ui.ctx().animate_bool(r.id, r.hovered());
            p.text(at.center(), Align2::CENTER_CENTER, name, body(if t < 36.0 { 11.5 } else { 13.0 }), if on { TEXT } else { mix(MUTED, TEXT, hot) });
            let color = if on { accent() } else { HOVER };
            p.line_segment([at.left_bottom(), at.right_bottom()], Stroke::new(if on { 2.0 } else { 1.0 }, color));
            focus_ring(ui, &r, at, 4.0);
            if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.decks[d].pads = which;
            }
        }
        let (mut rolling, mut held) = (None, None);
        if self.decks[d].slice.is_none() {
            let step = self.beat(d) * 8.0;
            let pos = self.position(d);
            self.decks[d].window = self.grid(d).map_or((pos / step).floor() * step, |g| g.floor(pos, 8.0));
        }
        for i in 0..8 {
            let at = right.min + vec2((w + 4.0) * (i % 4) as f32, 72.0 + 36.0 * (i / 4) as f32);
            self.pad(ui, Rect::from_min_size(at, vec2(w, 32.0)), d, i, &mut rolling, &mut held);
        }
        if held != self.decks[d].slice {
            self.decks[d].slice = held;
            self.decks[d].chop = held.map(|i| (self.decks[d].window + i as f32 * self.beat(d), 1.0));
        }
        if rolling != self.decks[d].roll {
            if let Some(size) = rolling.filter(|_| self.decks[d].roll.is_none()) {
                self.decks[d].roll_from = self.loop_start(d, size);
            }
            self.decks[d].roll = rolling;
        }
        let row = Rect::from_min_max(pos2(inner.left(), inner.bottom() - 28.0), inner.max);
        self.tricks(ui, row, d);
        self.stem_row(ui, row.translate(vec2(0.0, -36.0)), d);
    }

    fn deck_head(&mut self, ui: &mut Ui, inner: Rect, d: usize) {
        let p = ui.painter().clone();
        let art = Rect::from_min_size(inner.min, vec2(44.0, 44.0));
        match self.cover(d) {
            Some(cover) => {
                egui::Image::new(&cover.texture).corner_radius(6.0).paint_at(ui, art);
            }
            None => record(&p, art),
        }
        let pos = self.decks[d].seeking.unwrap_or_else(|| self.position(d)).min(self.decks[d].duration);
        let deck = &self.decks[d];
        let mut edge = inner.right();
        if deck.track.is_some() {
            let time = format!("{} / {}", clock(pos), clock(deck.duration));
            let a = p.text(inner.right_top() + vec2(0.0, 12.0), Align2::RIGHT_CENTER, time, mono(13.0), TEXT);
            let key = self.key(d);
            let mut x = inner.right();
            if let Some(key) = key {
                let fits = self.key(1 - d).is_some_and(|k| k.fits(key));
                let color = if fits { accent() } else { MUTED };
                let g = p.text(pos2(x, inner.top() + 32.0), Align2::RIGHT_CENTER, key.code(), mono(12.0), color);
                let mix = if fits { ", mixes well with the other deck" } else { "" };
                ui.interact(g.expand(4.0), Id::unique(("key", d)), Sense::hover())
                    .on_hover_text(format!("{}{mix}", key.name()));
                x = g.left() - 12.0;
            }
            let bpm = self.bpm(d).map_or("no BPM".into(), |b| format!("{:.1} BPM", b * deck.speed));
            let b = p.text(pos2(x, inner.top() + 32.0), Align2::RIGHT_CENTER, bpm, mono(12.0), SECOND);
            edge = a.left().min(b.left()) - 12.0;
            let r = ui.interact(b.expand(4.0), Id::unique(("bpm", d)), Sense::click());
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Deck {} tempo", NAMES[d])));
            focus_ring(ui, &r, b.expand(4.0), 4.0);
            if r.clicked() {
                self.tap(d);
            }
            let r = r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Click in time to tap the tempo, right-click for more");
            let mut set = None;
            r.context_menu(|ui| {
                if let Some(g) = self.grid(d) {
                    if ui.button("Half tempo").clicked() {
                        set = Some(Some(Grid { bpm: g.bpm / 2.0, ..g }));
                    }
                    if ui.button("Double tempo").clicked() {
                        set = Some(Some(Grid { bpm: g.bpm * 2.0, offset: g.offset.rem_euclid(g.beat() / 2.0) }));
                    }
                    if ui.button("Put a beat here").clicked() {
                        set = Some(Some(Grid { offset: self.position(d).rem_euclid(g.beat()), ..g }));
                    }
                }
                if self.decks[d].grid.is_some() && ui.button("Back to the detected tempo").clicked() {
                    set = Some(None);
                }
                if set.is_some() {
                    ui.close();
                }
            });
            if let Some(grid) = set {
                self.set_grid(d, grid);
            }
        }
        let (title, artist) = match &self.decks[d].track {
            Some(t) => (t.title.as_str(), t.artist.as_str()),
            None => ("Empty deck", "Drop music or pick from the playlist"),
        };
        let x = art.right() + 12.0;
        for (text, font, color, y) in [(title, medium(18.0), TEXT, 12.0), (artist, body(13.0), SECOND, 33.0)] {
            let row = Rect::from_min_max(pos2(x, inner.top() + y - 11.0), pos2(edge, inner.top() + y + 11.0));
            line(&p, row, text, font, color, Align::Min);
        }
    }

    fn overview(&mut self, ui: &mut Ui, wave: Rect, d: usize) {
        let p = ui.painter().clone();
        let duration = self.decks[d].duration.max(0.1);
        let pos = self.decks[d].seeking.unwrap_or_else(|| self.position(d)).min(duration);
        waveform(&p, wave, self.analysis(d).map_or(&[], |a| &a.wave), pos / duration);
        let x_of = |at: f32| wave.left() + wave.width() * (at / duration).min(1.0);
        if self.decks[d].looping {
            let from = self.decks[d].loop_from;
            let to = from + self.beat(d) * self.decks[d].loop_size;
            let area = Rect::from_x_y_ranges(x_of(from)..=x_of(to).max(x_of(from) + 2.0), wave.y_range());
            p.rect_filled(area, 0.0, accent().gamma_multiply(0.3));
        }
        for (i, at) in self.decks[d].cues.iter().enumerate().filter_map(|(i, c)| c.map(|c| (i, c))) {
            let x = x_of(at);
            p.line_segment([pos2(x, wave.top()), pos2(x, wave.bottom())], Stroke::new(1.0, accent()));
            p.text(pos2(x + 3.0, wave.top() - 2.0), Align2::LEFT_TOP, i + 1, mono(10.0), accent());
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
    }

    fn transport(&mut self, ui: &mut Ui, row: Rect, d: usize) {
        let ctx = ui.ctx().clone();
        inside(ui, row, ("deck", d), |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if play_button(ui, self.playing(d) && !self.decks[d].preview, NAMES[d]).clicked() {
                    self.toggle(&ctx, d);
                }
                let r = chip(ui, "Cue", 44.0, self.decks[d].preview, false, "Paused: set the cue point, hold to listen. Playing: back to the cue point (C)");
                let down = r.is_pointer_button_down_on();
                if down != self.decks[d].cue_held {
                    self.decks[d].cue_held = down;
                    if down { self.cue_down(d) } else { self.cue_up(d) }
                }
                let hint = format!("Match the tempo and beats of deck {} (S)", NAMES[1 - d]);
                if chip(ui, "Sync", 48.0, self.decks[d].sync, false, &hint).clicked() {
                    self.toggle_sync(d);
                }
                let deck = &mut self.decks[d];
                let roomy = ui.available_width() > 130.0;
                let width = (ui.available_width() - if roomy { 48.0 } else { 0.0 }).clamp(30.0, 260.0);
                let fader =
                    Fader { label: "Tempo", min: 0.75, max: 1.25, rest: Some(1.0), step: 0.005, ticks: 11, width };
                let before = deck.speed;
                fader.show(ui, &mut deck.speed).on_hover_text("Tempo, double-click to reset");
                if deck.speed != before {
                    deck.sync = false;
                    deck.easing = false;
                }
                if roomy {
                    let (r, _) = ui.allocate_exact_size(vec2(44.0, 32.0), Sense::hover());
                    let text = format!("{}%", signed((deck.speed - 1.0) * 100.0));
                    ui.painter().text(r.right_center(), Align2::RIGHT_CENTER, text, mono(11.0), SECOND);
                }
            });
        });
    }

    fn pad(&mut self, ui: &mut Ui, rect: Rect, d: usize, i: usize, rolling: &mut Option<f32>, held: &mut Option<usize>) {
        let deck = &self.decks[d];
        let loaded = deck.track.is_some();
        let blank = loaded && !deck.track.as_ref().is_some_and(|t| t.live()) && deck.cues.iter().all(|c| c.is_none());
        let auto = deck.pads == Pads::Cues && i == 7 && blank;
        let (label, on, set, hint) = match deck.pads {
            Pads::Cues if auto => ("Auto".into(), false, false, "Set cue points where the music changes"),
            Pads::Cues => match deck.cues[i] {
                Some(at) => (format!("{}  {}", i + 1, clock(at)), false, true, "Jump to this cue, right-click to clear"),
                None => (format!("{}", i + 1), false, false, "Set a hot cue here"),
            },
            Pads::Loop => {
                (beats(LOOPS[i]), deck.looping && deck.loop_size == LOOPS[i], false, "Loop this many beats, press again to leave")
            }
            Pads::Roll => {
                (beats(ROLLS[i]), deck.roll == Some(ROLLS[i]), false, "Hold to repeat this many beats, then carry on in time")
            }
            Pads::Edit => {
                let label = if i == 1 && deck.looping { format!("{}", (deck.loop_size * 100.0).round() / 100.0) } else { EDITS[i].0.into() };
                (label, i == 1 && deck.looping, false, EDITS[i].1)
            }
            Pads::Slice => (format!("{}", i + 1), deck.slice == Some(i), false, "Hold to repeat this beat out of the current eight, then carry on in time"),
            Pads::Keys => {
                let hint = "Play from the first hot cue in this key, in semitones";
                (format!("{:+}", TONES[i]).replace('-', "−").replace("+0", "0"), deck.pitch == TONES[i], false, hint)
            }
            Pads::Jump => (format!("{:+}", JUMPS[i]).replace('-', "−"), false, false, "Jump this many beats"),
        };
        let r = pad(ui, rect, Id::unique(("pad", d, i)), &label, on, set, hint);
        if !loaded {
            return;
        }
        match self.decks[d].pads {
            Pads::Cues if auto => {
                if r.clicked() {
                    self.find_cues(d);
                }
            }
            Pads::Cues => {
                if r.clicked() {
                    self.cue(d, i);
                }
                if r.secondary_clicked() {
                    self.clear_cue(d, i);
                }
            }
            Pads::Loop if r.clicked() => self.toggle_loop(d, LOOPS[i]),
            Pads::Roll if r.is_pointer_button_down_on() => *rolling = Some(ROLLS[i]),
            Pads::Slice if r.is_pointer_button_down_on() => *held = Some(i),
            Pads::Keys if r.clicked() => {
                self.decks[d].pitch = TONES[i];
                self.seek(d, self.decks[d].cues[0].unwrap_or(self.decks[d].home));
            }
            Pads::Jump if r.clicked() => self.beat_jump(d, JUMPS[i]),
            Pads::Edit if r.clicked() => self.edit_loop(d, i),
            _ => {}
        }
    }

    fn tricks(&mut self, ui: &mut Ui, row: Rect, d: usize) {
        let roomy = row.width() > 460.0;
        inside(ui, row, ("tricks", d), |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let ready = self.scratchable(d);
                let mut fit = false;
                let deck = &mut self.decks[d];
                let name = |long, short| if roomy { long } else { short };
                let size = |long, short| if roomy { long } else { short };
                if chip(ui, name("Key lock", "Lock"), size(72.0, 46.0), deck.lock, false, "Keep the pitch when the tempo changes (K)").clicked() {
                    deck.lock = !deck.lock;
                }
                if chip(ui, "Slip", 42.0, deck.slip, false, "After a scratch, loop or reverse, carry on where the track would be").clicked() {
                    deck.slip = !deck.slip;
                }
                ui.add_enabled_ui(ready, |ui| {
                    if chip(ui, name("Reverse", "Rev"), size(68.0, 42.0), deck.reverse, false, "Play backwards").clicked() {
                        deck.reverse = !deck.reverse;
                    }
                });
                for (long, short, w, how, hint) in [
                    ("Brake", "Brake", 52.0, Stop::Brake, "Slow down to a stop like a turntable"),
                    ("Spinback", "Spin", 76.0, Stop::Spinback, "Throw the record back and stop"),
                ] {
                    if chip(ui, name(long, short), size(w, 48.0), false, false, hint).clicked()
                        && self.playing(d)
                        && let Some(e) = &self.engine
                    {
                        e.stop(d, how);
                    }
                }
                if ui.available_width() < 120.0 {
                    return;
                }
                let deck = &mut self.decks[d];
                if chip(ui, "−", 26.0, false, false, "Key down a semitone").clicked() {
                    deck.pitch = (deck.pitch - 1).max(-6);
                }
                let text = if deck.pitch == 0 { "Key".into() } else { format!("Key {:+}", deck.pitch).replace('-', "−") };
                if chip(ui, &text, 56.0, false, deck.pitch != 0, "Click to fit the key of the other deck, click again to reset").clicked() {
                    if deck.pitch == 0 { fit = true } else { deck.pitch = 0 }
                }
                if chip(ui, "+", 26.0, false, false, "Key up a semitone").clicked() {
                    deck.pitch = (deck.pitch + 1).min(6);
                }
                if fit {
                    self.match_key(d);
                }
            });
        });
    }

    pub fn waves(&mut self, ui: &mut Ui, height: f32) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        ui.painter().rect(rect, 14.0, PANEL, hairline(), StrokeKind::Inside);
        let inner = rect.shrink2(vec2(1.0, 8.0));
        let h = (inner.height() - 4.0) / 2.0;
        for d in 0..2 {
            let row = Rect::from_min_size(inner.min + vec2(0.0, (h + 4.0) * d as f32), vec2(inner.width(), h));
            self.scroll_wave(ui, row, d);
        }
    }

    fn scroll_wave(&mut self, ui: &mut Ui, row: Rect, d: usize) {
        let r = ui.interact(row, Id::unique(("scroll", d)), Sense::click_and_drag());
        let speed = self.decks[d].speed;
        let per_px = SPAN / row.width() * speed;
        let held = r.is_pointer_button_down_on();
        if held || self.decks[d].dragged {
            self.grab(d, held, -r.drag_delta().x * per_px);
            self.decks[d].dragged = held;
        }
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Deck {} waveform", NAMES[d])));
        let p = ui.painter_at(row);
        let (mid, half) = (row.center(), row.height() / 2.0 - 2.0);
        let now = self.decks[d].shown;
        let x_of = |at: f32| mid.x + (at - now) / per_px;
        let first = now - row.width() / 2.0 * per_px;
        let last = now + row.width() / 2.0 * per_px;
        if let Some(g) = self.grid(d) {
            let from = ((first - g.offset) / g.beat()).ceil().max(0.0) as i32;
            let to = ((last.min(self.decks[d].duration) - g.offset) / g.beat()).floor() as i32;
            for n in from..=to {
                let x = x_of(g.offset + n as f32 * g.beat());
                let color = if n % 4 == 0 { MUTED } else { HOVER };
                p.line_segment([pos2(x, row.top()), pos2(x, row.bottom())], Stroke::new(1.0, color));
            }
        }
        let deck = &self.decks[d];
        let region = match deck.roll {
            Some(size) => Some((deck.roll_from, size)),
            None => deck.looping.then(|| (deck.loop_from, deck.loop_size)),
        };
        if let Some((from, size)) = region {
            let area = Rect::from_x_y_ranges(x_of(from)..=x_of(from + size * self.beat(d)), row.y_range());
            p.rect_filled(area, 0.0, accent().gamma_multiply(0.18));
        }
        if let Some(a) = self.analysis(d) {
            let mut mesh = Mesh::default();
            let step = 2.0;
            for i in 0..(row.width() / step) as i32 {
                let slot = (first / (per_px * step)).floor() + i as f32;
                let from = slot * per_px * step;
                let (k, end) = ((from / a.hop).floor(), ((from + per_px * step) / a.hop).ceil());
                if from < 0.0 || k as usize >= a.detail.len() {
                    continue;
                }
                let part = &a.detail[k as usize..(end as usize).clamp(k as usize + 1, a.detail.len())];
                let top = part.iter().fold([0u8; 3], |m, v| std::array::from_fn(|c| m[c].max(v[c])));
                let [full, low, high] = top.map(|v| (v as f32 / 255.0).powf(0.7) * half);
                let x = x_of(from);
                let mut bar = |h: f32, color| {
                    let bar = Rect::from_min_max(pos2(x, mid.y - h.max(0.5)), pos2(x + step, mid.y + h.max(0.5)));
                    mesh.add_colored_rect(bar, color);
                };
                bar(full, Color32::from_rgb(92, 87, 80));
                bar(low.min(full), accent().gamma_multiply(0.85));
                bar(high.min(full) * 0.7, TEXT);
            }
            p.add(Shape::mesh(mesh));
        }
        for (i, at) in deck.cues.iter().enumerate().filter_map(|(i, c)| c.map(|c| (i, c))) {
            let x = x_of(at);
            p.line_segment([pos2(x, row.top()), pos2(x, row.bottom())], Stroke::new(2.0, TEXT));
            let tag = Rect::from_min_size(pos2(x, row.top()), vec2(16.0, 16.0));
            p.rect_filled(tag, 2.0, TEXT);
            p.text(tag.center(), Align2::CENTER_CENTER, i + 1, mono(11.0), BG);
        }
        p.line_segment([pos2(mid.x, row.top()), pos2(mid.x, row.bottom())], Stroke::new(2.0, RED));
        let badge = Rect::from_center_size(pos2(row.left() + 20.0, row.center().y), vec2(24.0, 24.0));
        p.rect_filled(badge, 6.0, PANEL);
        p.text(badge.center(), Align2::CENTER_CENTER, NAMES[d], medium(15.0), TEXT);
        if r.hovered() {
            let wheel = take_wheel(ui);
            self.decks[d].nudge = (self.decks[d].nudge + wheel * 0.002).clamp(-0.12, 0.12);
        }
        r.on_hover_cursor(CursorIcon::Grab);
    }
}
