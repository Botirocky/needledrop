use super::collection::album_key;
use super::*;

const CELL: f32 = 164.0;
const GAP: f32 = 16.0;
const UNDER: f32 = 48.0;

#[derive(Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub enum Hang {
    #[default]
    Artist,
    Title,
    Year,
    Added,
}

const HANGS: [(Hang, &str); 4] = [(Hang::Artist, "Artist"), (Hang::Title, "Title"), (Hang::Year, "Year"), (Hang::Added, "Added")];

struct Album {
    key: String,
    tracks: Vec<Arc<Track>>,
}

#[derive(Default)]
pub struct Wall {
    albums: Vec<Album>,
    made: Option<(u64, Hang, String)>,
    filter: String,
    open: Option<String>,
}

fn hang(tracks: &[Arc<Track>], by: Hang, filter: &str) -> Vec<Album> {
    let words = library::words(filter);
    let mut found: HashMap<String, Vec<Arc<Track>>> = HashMap::new();
    for t in tracks.iter().filter(|t| !t.album.is_empty()) {
        found.entry(album_key(t)).or_default().push(t.clone());
    }
    let fits = |a: &Album| words.is_empty() || a.tracks.iter().any(|t| t.matches(&words));
    let mut all: Vec<Album> = found.into_iter().map(|(key, tracks)| Album { key, tracks }).filter(fits).collect();
    for a in &mut all {
        a.tracks.sort_by_key(|t| (t.disc, t.number, t.title.to_lowercase()));
    }
    all.sort_by(|a, b| a.key.cmp(&b.key));
    match by {
        Hang::Artist => {}
        Hang::Title => all.sort_by_cached_key(|a| library::fold(&a.tracks[0].album)),
        Hang::Year => all.sort_by_key(|a| std::cmp::Reverse(a.tracks[0].year)),
        Hang::Added => all.sort_by_key(|a| std::cmp::Reverse(a.tracks.iter().map(|t| t.modified).max())),
    }
    all
}

enum Act {
    Open(String),
    Play(usize, usize),
    Add(usize),
    Fresh(usize),
    Back,
}

impl Needledrop {
    pub fn wall(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let want = (self.shelf.version, self.saved.hang, self.wall.filter.clone());
        if self.wall.made.as_ref() != Some(&want) {
            self.wall.albums = hang(&self.shelf.tracks, want.1, &want.2);
            self.wall.made = Some(want);
        }
        let open = self.wall.open.as_ref().and_then(|k| self.wall.albums.iter().position(|a| a.key == *k));
        let mut act = None;
        match open {
            Some(at) => self.sleeve(ui, at, &mut act),
            None => self.covers(ui, &mut act),
        }
        let foot = Rect::from_min_max(pos2(ui.max_rect().left(), ui.max_rect().bottom() - 32.0), ui.max_rect().max);
        self.footer(ui, foot);
        match act {
            Some(Act::Open(key)) => self.wall.open = Some(key),
            Some(Act::Back) => self.wall.open = None,
            Some(Act::Play(at, from)) => {
                let tracks = self.wall.albums[at].tracks.clone();
                let list = self.lists[self.active].entries.len();
                self.insert(self.active, None, tracks);
                let id = self.lists[self.active].entries[list + from].id;
                self.reveal = Some(id);
                self.play_entry(&ctx, id);
            }
            Some(Act::Add(at)) => {
                let tracks = self.wall.albums[at].tracks.clone();
                self.notice = Some(format!("{} added to {}", count(tracks.len()), self.lists[self.active].name));
                self.insert(self.active, None, tracks);
            }
            Some(Act::Fresh(at)) => {
                let tracks = self.wall.albums[at].tracks.clone();
                let list = self.new_list();
                self.lists[list].name = tracks[0].album.clone();
                self.insert(list, None, tracks);
                self.saved.wall = false;
            }
            None => {}
        }
    }

    fn covers(&mut self, ui: &mut Ui, act: &mut Option<Act>) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            ui.set_min_height(36.0);
            ui.label(RichText::new("Albums").font(medium(20.0)));
            ui.label(RichText::new(self.wall.albums.len().to_string()).font(mono(12.0)).color(MUTED));
            ui.add_space(8.0);
            ui.spacing_mut().item_spacing.x = 4.0;
            for (by, name) in HANGS {
                if tab(ui, name, self.saved.hang == by).clicked() {
                    self.saved.hang = by;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(ui, Icon::Close, "Back to the playlist (Ctrl+G)", false).clicked() {
                    self.saved.wall = false;
                }
                let width = ui.available_width().clamp(100.0, 260.0);
                search(ui, Id::unique("wall filter"), &mut self.wall.filter, "Search albums", width);
            });
        });
        ui.add_space(8.0);
        let width = ui.available_width() - 12.0;
        let height = ui.available_height() - 36.0;
        if self.wall.albums.is_empty() {
            let (title, text) = if self.wall.filter.is_empty() {
                ("No albums yet", "Tracks with an album name in their tags show up here.")
            } else {
                ("No match", "Try fewer words, or part of a title.")
            };
            let c = ui.available_rect_before_wrap().center();
            ui.painter().text(c - vec2(0.0, 14.0), Align2::CENTER_CENTER, title, medium(20.0), TEXT);
            ui.painter().text(c + vec2(0.0, 14.0), Align2::CENTER_CENTER, text, body(14.0), SECOND);
            return;
        }
        let across = (((width + GAP) / (CELL + GAP)) as usize).max(1);
        let side = (width + GAP) / across as f32 - GAP;
        let playing = self.decks[self.live].track.as_ref().filter(|t| !t.album.is_empty()).map(|t| album_key(t));
        ui.spacing_mut().item_spacing.y = GAP;
        let rows = self.wall.albums.len().div_ceil(across);
        ScrollArea::vertical().id_salt("wall").auto_shrink([false, false]).max_height(height).show_rows(ui, side + UNDER, rows, |ui, range| {
            for row in range {
                let (strip, _) = ui.allocate_exact_size(vec2(width, side + UNDER), Sense::hover());
                for at in row * across..((row + 1) * across).min(self.wall.albums.len()) {
                    let x = strip.left() + (at - row * across) as f32 * (side + GAP);
                    let cell = Rect::from_min_size(pos2(x, strip.top()), vec2(side, side + UNDER));
                    let album = &self.wall.albums[at];
                    let (key, first, songs) = (album.key.clone(), album.tracks[0].clone(), album.tracks.len());
                    let on = playing.as_ref() == Some(&key);
                    let r = ui.interact(cell, Id::unique(("album", &key)), Sense::click());
                    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{}, {}", first.album, first.group())));
                    let over = ui.rect_contains_pointer(cell);
                    let art = Rect::from_min_size(cell.min, vec2(side, side));
                    match self.thumb(&ctx, &first) {
                        Some(id) => egui::Image::new((id, art.size())).corner_radius(8.0).paint_at(ui, art),
                        None => {
                            ui.painter().rect_filled(art, 8.0, PANEL);
                            record(ui.painter(), art.shrink(side * 0.14));
                        }
                    }
                    let p = ui.painter().clone();
                    if on {
                        p.rect_stroke(art, 8.0, Stroke::new(2.0, accent()), StrokeKind::Inside);
                    }
                    if over {
                        for (i, (icon, hint)) in [(Icon::Play, "Play now"), (Icon::Plus, "Add to playlist")].into_iter().enumerate() {
                            let b = Rect::from_min_size(art.right_bottom() - vec2(44.0 + 44.0 * i as f32, 44.0), vec2(36.0, 36.0));
                            let hit = ui.interact(b, r.id.with(i), Sense::click());
                            hit.widget_info(|| WidgetInfo::labeled(Role::Button, true, hint));
                            p.rect_filled(b, 8.0, if hit.hovered() { TEXT } else { BG });
                            paint_icon(&p, b.center(), icon, if hit.hovered() { BG } else { TEXT });
                            if hit.on_hover_text(hint).clicked() {
                                *act = Some(if i == 0 { Act::Play(at, 0) } else { Act::Add(at) });
                            }
                        }
                    }
                    let text = |y: f32| Rect::from_min_size(pos2(cell.left(), art.bottom() + y), vec2(side, 20.0));
                    line(&p, text(6.0), &first.album, medium(14.0), if on { accent() } else { TEXT }, Align::Min);
                    let under = match (self.saved.hang, first.year) {
                        (Hang::Year, Some(year)) => format!("{year}, {}", first.group()),
                        _ => first.group().to_string(),
                    };
                    line(&p, text(26.0), &under, body(13.0), MUTED, Align::Min);
                    focus_ring(ui, &r, art, 8.0);
                    if r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(count(songs)).clicked() && act.is_none() {
                        *act = Some(Act::Open(key));
                    }
                }
            }
        });
    }

    fn sleeve(&mut self, ui: &mut Ui, at: usize, act: &mut Option<Act>) {
        let ctx = ui.ctx().clone();
        let tracks = self.wall.albums[at].tracks.clone();
        let first = tracks[0].clone();
        ui.horizontal(|ui| {
            if text_button(ui, None, "All albums", false).clicked() {
                *act = Some(Act::Back);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(ui, Icon::Close, "Back to the playlist (Ctrl+G)", false).clicked() {
                    self.saved.wall = false;
                }
            });
        });
        ui.add_space(8.0);
        let area = ui.available_rect_before_wrap();
        let side = (area.width() * 0.34).clamp(160.0, 340.0).min(area.height() - 200.0).max(120.0);
        let art = Rect::from_min_size(area.min, vec2(side, side));
        match self.thumb(&ctx, &first) {
            Some(id) => egui::Image::new((id, art.size())).corner_radius(10.0).paint_at(ui, art),
            None => record(ui.painter(), art),
        }
        let left = Rect::from_min_max(pos2(area.left(), art.bottom() + 12.0), pos2(art.right(), area.bottom()));
        inside(ui, left, "sleeve text", |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.label(RichText::new(&first.album).font(medium(20.0)));
            ui.label(RichText::new(first.group()).font(body(15.0)).color(SECOND));
            let seconds: f32 = tracks.iter().filter_map(|t| t.seconds).sum();
            let year = first.year.map(|y| y.to_string());
            let facts: Vec<String> = [year, Some(count(tracks.len())), Some(clock(seconds))].into_iter().flatten().collect();
            ui.label(RichText::new(facts.join("  ")).font(mono(12.0)).color(MUTED));
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                if text_button(ui, Some(Icon::Play), "Play", false).clicked() {
                    *act = Some(Act::Play(at, 0));
                }
                if text_button(ui, Some(Icon::Plus), "Add", false).on_hover_text("Add to the open playlist").clicked() {
                    *act = Some(Act::Add(at));
                }
                if text_button(ui, None, "New playlist", false).clicked() {
                    *act = Some(Act::Fresh(at));
                }
            });
        });
        let right = Rect::from_min_max(pos2(art.right() + 24.0, area.top()), area.max - vec2(0.0, 36.0));
        inside(ui, right, "sleeve tracks", |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ScrollArea::vertical().id_salt(("sleeve", at)).auto_shrink([false, false]).show(ui, |ui| {
                for (i, t) in tracks.iter().enumerate() {
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width() - 12.0, 36.0), Sense::hover());
                    let r = ui.interact(rect, Id::unique(("sleeve", &t.path)), Sense::click());
                    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Play {}", t.title)));
                    let on = self.decks[self.live].track.as_ref().is_some_and(|now| now.path == t.path);
                    let p = ui.painter();
                    if r.hovered() {
                        p.rect_filled(rect, 6.0, PANEL);
                    }
                    let part = |from: f32, to: f32| Rect::from_min_max(pos2(from, rect.top()), pos2(to, rect.bottom()));
                    let number = if t.number > 0 { t.number as usize } else { i + 1 };
                    if r.hovered() || on {
                        paint_icon(p, pos2(rect.left() + 20.0, rect.center().y), Icon::Play, if on { accent() } else { SECOND });
                    } else {
                        line(p, part(rect.left(), rect.left() + 40.0), &number.to_string(), mono(12.0), MUTED, Align::Center);
                    }
                    let name = if t.artist.is_empty() || t.artist == t.group() { t.title.clone() } else { format!("{}, {}", t.title, t.artist) };
                    line(p, part(rect.left() + 48.0, rect.right() - 64.0), &name, body(15.0), if on { accent() } else { TEXT }, Align::Min);
                    line(p, part(rect.right() - 60.0, rect.right() - 8.0), &t.seconds.map(clock).unwrap_or_default(), mono(12.0), MUTED, Align::Max);
                    focus_ring(ui, &r, rect.shrink(2.0), 6.0);
                    if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        *act = Some(Act::Play(at, i));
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
    fn albums_are_grouped_sorted_and_searched() {
        let song = |artist: &str, album: &str, year, number, modified| {
            let path = format!("/{artist}/{album}/{number}").into();
            Arc::new(Track { path, title: format!("T{number}"), artist: artist.into(), album: album.into(), year: Some(year), number, modified, ..Default::default() })
        };
        let all = [song("B", "Zed", 1990, 2, 5), song("B", "Zed", 1990, 1, 1), song("A", "Old", 1970, 1, 3), song("C", "New", 2020, 1, 4), song("D", "", 2000, 1, 9)];
        let names = |by, filter: &str| hang(&all, by, filter).iter().map(|a| a.tracks[0].album.clone()).collect::<Vec<_>>();
        assert_eq!(names(Hang::Artist, ""), ["Old", "Zed", "New"]);
        assert_eq!(names(Hang::Title, ""), ["New", "Old", "Zed"]);
        assert_eq!(names(Hang::Year, ""), ["New", "Zed", "Old"]);
        assert_eq!(names(Hang::Added, ""), ["Zed", "New", "Old"]);
        assert_eq!(names(Hang::Artist, "t2"), ["Zed"]);
        assert_eq!(hang(&all, Hang::Artist, "zed")[0].tracks[0].number, 1);
    }
}
