use crate::spectrum::{Spectrum, BARS};
use crate::theme::*;
use eframe::egui::{pos2, vec2, Color32, Mesh, Painter, Rect, Shape};

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    Blocks,
    Bars,
    Turbine,
    Levels,
    Off,
}

pub const KINDS: [(Kind, &str); 5] = [
    (Kind::Blocks, "Blocks"),
    (Kind::Bars, "Bars"),
    (Kind::Turbine, "Turbine"),
    (Kind::Levels, "Level meter"),
    (Kind::Off, "Off"),
];

const FALL: f32 = 33.0;
const FADE: f32 = 3.6;
const BLOCK: egui::Vec2 = vec2(4.0, 2.0);

use eframe::egui;

#[derive(Default)]
pub struct Analyzer {
    height: Vec<f32>,
    mark: Vec<(f32, f32)>,
    level: [f32; 2],
    hold: [(f32, f32); 2],
}

fn column(raw: &[f32; BARS], i: usize, n: usize) -> f32 {
    let (a, b) = (i as f32 * BARS as f32 / n as f32, (i + 1) as f32 * BARS as f32 / n as f32);
    if b - a <= 1.0 {
        let mid = ((a + b) * 0.5 - 0.5).clamp(0.0, BARS as f32 - 1.0);
        let k = mid as usize;
        raw[k] + (raw[(k + 1).min(BARS - 1)] - raw[k]) * mid.fract()
    } else {
        raw[a as usize..(b.ceil() as usize).min(BARS)].iter().cloned().fold(0.0, f32::max)
    }
}

impl Analyzer {
    pub fn moving(&self) -> bool {
        self.height.iter().any(|h| *h > 0.01) || self.mark.iter().any(|m| m.1 > 0.0) || self.level.iter().any(|l| *l > 0.001)
    }

    fn fall(&mut self, raw: &[f32; BARS], columns: usize, rows: f32, dt: f32) {
        self.height.resize(columns, 0.0);
        self.mark.resize(columns, (0.0, 0.0));
        for (i, (h, mark)) in self.height.iter_mut().zip(&mut self.mark).enumerate() {
            let target = column(raw, i, columns) * rows;
            *h = if target >= *h { target } else { (*h - FALL * dt * rows / 21.0).max(target).max(0.0) };
            mark.1 = (mark.1 - dt / FADE).max(0.0);
            if *h >= mark.0 || mark.1 <= 0.0 {
                *mark = (*h, if *h > 0.5 { 1.0 } else { 0.0 });
            }
        }
    }

    pub fn paint(&mut self, p: &Painter, rect: Rect, kind: Kind, spectrum: &Spectrum, peak: [f32; 2], dt: f32, tint: Color32) {
        let mut mesh = Mesh::default();
        let px = p.ctx().pixels_per_point();
        let snap = |v: f32| (v * px).round() / px;
        let (left, bottom) = (snap(rect.left()), snap(rect.bottom()));
        match kind {
            Kind::Off => {}
            Kind::Blocks => {
                let pitch = BLOCK + vec2(1.0, 1.0);
                let columns = ((rect.width() + 1.0) / pitch.x) as usize;
                let rows = ((rect.height() + 1.0) / pitch.y) as usize;
                self.fall(&spectrum.raw, columns, rows as f32, dt);
                let mut block = |x: usize, y: usize, color| {
                    let at = pos2(left + x as f32 * pitch.x, bottom - (y + 1) as f32 * pitch.y + 1.0);
                    mesh.add_colored_rect(Rect::from_min_size(at, BLOCK), color);
                };
                let idle = mix(PANEL, RAISED, 0.55);
                for x in 0..columns {
                    let lit = self.height[x].floor() as usize;
                    let (top, age) = self.mark[x];
                    let glow = (1.0 + age * 89.0).log10() / 90f32.log10();
                    let trail = mix(idle, tint, 0.34 * glow);
                    for y in 0..rows {
                        let up = y as f32 / rows as f32;
                        let color = if y < lit {
                            mix(mix(PANEL, tint, 0.42), tint, up * 1.25)
                        } else if y == lit && lit > 0 {
                            mix(tint, Color32::WHITE, 0.35)
                        } else if y < top as usize {
                            trail
                        } else {
                            idle
                        };
                        block(x, y, color);
                    }
                }
            }
            Kind::Bars | Kind::Turbine => {
                let columns = (rect.width() / 7.0) as usize;
                self.fall(&spectrum.raw, columns, 21.0, dt);
                let slot = rect.width() / columns.max(1) as f32;
                let turbine = kind == Kind::Turbine;
                let reach = if turbine { rect.height() * 0.5 } else { rect.height() };
                for x in 0..columns {
                    let h = (self.height[x] / 21.0 * reach).max(1.0);
                    let cap = self.mark[x].0 / 21.0 * reach;
                    let x0 = snap(rect.left() + slot * x as f32);
                    let bar = |from: f32, to: f32| Rect::from_min_max(pos2(x0, from), pos2(x0 + slot - 2.0, to));
                    let color = mix(mix(PANEL, tint, 0.5), tint, h / reach);
                    let edge = mix(PANEL, tint, 0.25 + 0.5 * self.mark[x].1);
                    if turbine {
                        let mid = rect.center().y;
                        mesh.add_colored_rect(bar(mid - h, mid + h), color);
                        if cap > h + 1.0 {
                            mesh.add_colored_rect(bar(mid - cap, mid - cap + 1.0), edge);
                            mesh.add_colored_rect(bar(mid + cap - 1.0, mid + cap), edge);
                        }
                    } else {
                        mesh.add_colored_rect(bar(bottom - h, bottom), color);
                        if cap > h + 1.0 {
                            mesh.add_colored_rect(bar(bottom - cap, bottom - cap + 2.0), edge);
                        }
                    }
                }
            }
            Kind::Levels => self.levels(p, &mut mesh, rect, peak, dt, tint),
        }
        p.add(Shape::mesh(mesh));
    }

    fn levels(&mut self, p: &Painter, mesh: &mut Mesh, rect: Rect, peak: [f32; 2], dt: f32, tint: Color32) {
        const MARKS: [f32; 8] = [-48.0, -36.0, -24.0, -18.0, -12.0, -6.0, -3.0, 0.0];
        let track = Rect::from_min_max(rect.min + vec2(16.0, 0.0), rect.max - vec2(8.0, 0.0));
        let place = |db: f32| ((db + 54.0) / 54.0).clamp(0.0, 1.0);
        let count = (track.width() / 5.0) as usize;
        let row = ((rect.height() - 20.0) / 2.0).min(18.0);
        let top = rect.center().y - (row * 2.0 + 20.0) / 2.0;
        for c in 0..2 {
            let db = 20.0 * peak[c].max(1e-6).log10();
            let level = &mut self.level[c];
            *level = place(db).max(*level - dt * 20.0 / 54.0);
            let hold = &mut self.hold[c];
            hold.1 -= dt;
            if *level >= hold.0 {
                *hold = (*level, 1.2);
            } else if hold.1 < 0.0 {
                hold.0 = (hold.0 - dt * 0.35).max(*level);
            }
            let y = if c == 0 { top } else { top + row + 20.0 };
            p.text(pos2(rect.left(), y + row / 2.0), egui::Align2::LEFT_CENTER, ["L", "R"][c], body(12.0), SECOND);
            for i in 0..count {
                let t = i as f32 / count as f32;
                let on = t < *level;
                let held = hold.0 > 0.01 && (t - hold.0).abs() < 0.5 / count as f32;
                let hot = if t >= place(-1.0) { RED } else { mix(mix(PANEL, tint, 0.5), tint, t * 1.2) };
                let at = pos2(track.left() + i as f32 * 5.0, y);
                let color = if on || held { hot } else { mix(PANEL, RAISED, 0.7) };
                mesh.add_colored_rect(Rect::from_min_size(at, vec2(4.0, row)), color);
            }
        }
        for db in MARKS {
            let x = track.left() + track.width() * place(db);
            let text = if db == 0.0 { "0".into() } else { format!("−{}", -db) };
            p.text(pos2(x, top + row + 10.0), egui::Align2::CENTER_CENTER, text, mono(10.0), MUTED);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_jump_up_and_fall_slowly() {
        let mut a = Analyzer::default();
        a.fall(&[1.0; BARS], 40, 21.0, 0.016);
        assert!(a.height.iter().all(|h| *h == 21.0));
        a.fall(&[0.0; BARS], 40, 21.0, 0.1);
        assert!(a.height.iter().all(|h| (*h - 17.7).abs() < 0.01), "{}", a.height[0]);
        assert!(a.mark.iter().all(|m| m.0 == 21.0 && m.1 > 0.9));
        for _ in 0..60 {
            a.fall(&[0.0; BARS], 40, 21.0, 0.1);
        }
        assert!(!a.moving());
    }

    #[test]
    fn every_column_count_covers_the_whole_spectrum() {
        let raw: [f32; BARS] = std::array::from_fn(|i| i as f32);
        for n in [10, 80, 112, 300] {
            assert!(column(&raw, 0, n) < BARS as f32 / n as f32 + 0.5 && column(&raw, n - 1, n) > 110.0, "{n}");
        }
    }
}
