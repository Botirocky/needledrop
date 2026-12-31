use super::collection::Carry;
use super::*;

const ROW: f32 = 30.0;

impl Needledrop {
    pub fn table_keys(&mut self, ctx: &egui::Context) {
        let hit = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        let page = ((self.scroll.1 / ROW) as isize - 1).max(1);
        let list = &mut self.lists[self.active];
        let mut moved = false;
        let far = list.entries.len() as isize;
        for (key, by) in [
            (Key::ArrowUp, -1),
            (Key::ArrowDown, 1),
            (Key::PageUp, -page),
            (Key::PageDown, page),
            (Key::Home, -far),
            (Key::End, far),
        ] {
            for extend in [true, false] {
                if hit(if extend { Modifiers::SHIFT } else { Modifiers::NONE }, key) {
                    list.step(by, extend);
                    moved = true;
                }
            }
        }
        if hit(Modifiers::COMMAND, Key::A) {
            list.select_all();
        }
        if moved {
            self.reveal = list.cursor;
        }
        if hit(Modifiers::COMMAND, Key::J) {
            self.show_current();
        }
        if hit(Modifiers::NONE, Key::Delete) {
            let picked = self.lists[self.active].selected.clone();
            self.remove(&picked);
        }
        if hit(Modifiers::NONE, Key::Enter)
            && let Some(id) = self.lists[self.active].cursor
        {
            self.play_entry(ctx, id);
        }
    }

    pub fn show_current(&mut self) {
        if let Some(id) = self.decks[self.live].entry
            && let Some((list, _)) = self.find(id)
        {
            self.active = list;
            self.lists[list].filter.clear();
            self.lists[list].touch();
            self.lists[list].click(id, false, false);
            self.reveal = Some(id);
        }
    }

    pub fn playlists(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.tabs(ui);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if text_button(ui, Some(Icon::File), "Add files", false).clicked() {
                self.pick(&ctx, false);
            }
            if text_button(ui, Some(Icon::Folder), "Add folder", false).clicked() {
                self.pick(&ctx, true);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let width = (ui.available_width() - 124.0).clamp(100.0, 260.0);
                let list = &mut self.lists[self.active];
                let old = list.filter.clone();
                search(ui, Id::unique("playlist filter"), &mut list.filter, "Search playlist", width);
                if old != list.filter {
                    list.touch();
                }
                let some = !list.entries.is_empty();
                self.list_menu(ui);
                if some && icon_button(ui, Icon::Trash, "Clear playlist", false).clicked() {
                    self.clear();
                }
                if some && icon_button(ui, Icon::Save, "Save playlist to a file", false).clicked() {
                    self.export(&ctx, self.active);
                }
            });
        });
        ui.add_space(4.0);
        self.table(ui);
    }

    fn tabs(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let (mut open, mut close, mut save) = (None, None, None);
        ScrollArea::horizontal().auto_shrink([false, true]).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for i in 0..self.lists.len() {
                    let id = self.lists[i].id;
                    if let Some((which, mut name)) = self.renaming.take_if(|r| r.0 == id) {
                        let edit = ui.add(egui::TextEdit::singleline(&mut name).desired_width(140.0));
                        let done = edit.lost_focus();
                        if !done {
                            edit.request_focus();
                            self.renaming = Some((which, name));
                        } else if !name.trim().is_empty() && !ui.input(|i| i.key_pressed(Key::Escape)) {
                            self.lists[i].name = name.trim().into();
                        }
                        continue;
                    }
                    let r = tab(ui, &self.lists[i].name, self.active == i);
                    if r.clicked() {
                        open = Some(i);
                    }
                    if r.double_clicked() {
                        self.renaming = Some((id, self.lists[i].name.clone()));
                    }
                    if r.middle_clicked() {
                        close = Some(i);
                    }
                    r.context_menu(|ui| {
                        if ui.button("Rename").clicked() {
                            self.renaming = Some((id, self.lists[i].name.clone()));
                            ui.close();
                        }
                        if ui.button("Save to a file").clicked() {
                            save = Some(i);
                            ui.close();
                        }
                        if ui.button("Close").clicked() {
                            close = Some(i);
                            ui.close();
                        }
                    });
                }
                if icon_button(ui, Icon::Plus, "New playlist", false).clicked() {
                    self.new_list();
                }
            });
        });
        if let Some(i) = open {
            self.active = i;
        }
        if let Some(i) = save {
            self.export(&ctx, i);
        }
        if let Some(i) = close {
            self.close_list(i);
            self.notice = Some("Playlist closed. Press Ctrl+Z to bring it back.".into());
        }
    }

    fn columns(&self, rect: Rect) -> Vec<(Column, &'static str, Rect, Align)> {
        let shown = |i: usize, w: f32| if self.saved.columns[i] && rect.width() > 520.0 { w } else { 0.0 };
        let extra = [shown(0, 88.0), shown(1, 56.0), shown(2, 56.0), shown(3, 52.0)];
        let wide = rect.width() - extra.iter().sum::<f32>();
        let genre = if wide > 900.0 { 120.0 } else { 0.0 };
        let year = if wide > 760.0 { 56.0 } else { 0.0 };
        let rest = wide - 52.0 - genre - year - 72.0;
        let mut x = rect.left();
        [
            (Column::Order, "#", 52.0, Align::Center),
            (Column::Title, "Title", rest * 0.40, Align::Min),
            (Column::Artist, "Artist", rest * 0.28, Align::Min),
            (Column::Album, "Album", rest * 0.32, Align::Min),
            (Column::Genre, "Genre", genre, Align::Min),
            (Column::Year, "Year", year, Align::Max),
            (Column::Rating, "Rating", extra[0], Align::Min),
            (Column::Plays, "Plays", extra[1], Align::Max),
            (Column::Tempo, "BPM", extra[2], Align::Max),
            (Column::Key, "Key", extra[3], Align::Max),
            (Column::Length, "Length", 72.0, Align::Max),
        ]
        .into_iter()
        .filter(|c| c.2 > 0.0)
        .map(|(column, name, width, align)| {
            let cell = Rect::from_x_y_ranges(x + 4.0..=x + width - 12.0, rect.y_range());
            x += width;
            (column, name, cell, align)
        })
        .collect()
    }

    fn table(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
        let sorted = self.lists[self.active].sorted;
        let mut sort = None;
        for (column, name, cell, align) in self.columns(head) {
            let r = ui.interact(cell, Id::unique(("column", name)), Sense::click());
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Sort by {name}")));
            let active = sorted.filter(|s| s.0 == column);
            let color = if active.is_some() || r.hovered() || r.has_focus() { TEXT } else { MUTED };
            line(ui.painter(), cell, name, body(13.0), color, align);
            if let Some((_, down)) = active {
                let w = ui.painter().layout_no_wrap(name.into(), body(13.0), TEXT).size().x;
                let x = match align {
                    Align::Min => cell.left() + w + 9.0,
                    Align::Center => cell.center().x + w / 2.0 + 9.0,
                    Align::Max => cell.right() + 7.0,
                };
                let k = if down { 1.0 } else { -1.0 };
                let c = pos2(x, cell.center().y);
                let points = vec![c + vec2(-3.0, -1.5 * k), c + vec2(0.0, 1.5 * k), c + vec2(3.0, -1.5 * k)];
                ui.painter().add(Shape::line(points, Stroke::new(1.5, accent())));
            }
            let hint = if column == Column::Order { "Sort by artist, album and track number".into() } else { format!("Sort by {}", name.to_lowercase()) };
            let r = r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(format!("{hint}. Right-click to choose columns"));
            if r.clicked() {
                sort = Some(column);
            }
            r.context_menu(|ui| {
                for (on, name) in self.saved.columns.iter_mut().zip(["Rating", "Plays", "BPM", "Key"]) {
                    ui.checkbox(on, name);
                }
            });
        }
        ui.painter().hline(head.x_range(), head.bottom(), hairline());
        if let Some(column) = sort {
            self.snapshot(self.active);
            let ledger = &self.ledger;
            self.lists[self.active].sort(column, &|t| ledger.get(&t.path));
            self.replan();
        }

        ui.spacing_mut().item_spacing.y = 0.0;
        let area = Rect::from_min_max(ui.cursor().min, pos2(ui.max_rect().right(), ui.max_rect().bottom() - 32.0));
        let shown = self.lists[self.active].shown().to_vec();
        let mut scroll = ScrollArea::vertical()
            .id_salt(("rows", self.lists[self.active].id))
            .auto_shrink([false, false])
            .max_height(area.height());
        if let Some(id) = self.reveal.take() {
            let list = &self.lists[self.active];
            if let Some(row) = shown.iter().position(|&i| list.entries[i].id == id) {
                let (top, view) = (row as f32 * ROW, area.height());
                let now = self.scroll.0;
                if top < now {
                    scroll = scroll.vertical_scroll_offset(top);
                } else if top + ROW > now + view {
                    scroll = scroll.vertical_scroll_offset(top + ROW - view);
                }
            }
        }
        if shown.is_empty() {
            let searching = !self.lists[self.active].filter.is_empty();
            let (title, text) = match (searching, self.reading > 0 || self.restoring) {
                (true, _) => ("No match", "Nothing in this playlist fits the search."),
                (_, true) => ("Reading files", ""),
                _ => ("This playlist is empty", "Drag albums here from the collection, or drop files from your file manager."),
            };
            let c = area.center();
            ui.painter().text(c - vec2(0.0, 14.0), Align2::CENTER_CENTER, title, medium(20.0), TEXT);
            ui.painter().text(c + vec2(0.0, 14.0), Align2::CENTER_CENTER, text, body(14.0), SECOND);
        }
        let mut play = None;
        let mut menu = None;
        let out = scroll.show_rows(ui, ROW, shown.len(), |ui, range| {
            for row in range {
                let entry = self.lists[self.active].entries[shown[row]].clone();
                self.table_row(ui, row, &entry, &mut play, &mut menu);
            }
        });
        self.scroll = (out.state.clamped_offset().y, area.height());
        self.drop_target(ui, area, &shown);
        let (foot, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
        self.footer(ui, foot);
        if let Some(id) = play {
            self.play_entry(&ctx, id);
        }
        if let Some(act) = menu {
            self.table_act(&ctx, act);
        }
    }

    fn table_row(&mut self, ui: &mut Ui, row: usize, entry: &Entry, play: &mut Option<u64>, menu: &mut Option<Act>) {
        let (id, t) = (entry.id, &entry.track);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
        let r = ui.interact(rect, Id::unique(("row", id)), Sense::click_and_drag());
        let picked = self.lists[self.active].selected.contains(&id);
        let on = self.decks[self.live].entry == Some(id);
        r.widget_info(|| WidgetInfo::selected(Role::Button, true, picked, format!("{}, {}", t.title, t.artist)));
        let p = ui.painter_at(rect);
        if picked {
            p.rect_filled(rect, 4.0, mix(BG, accent(), 0.22));
        } else if r.hovered() {
            p.rect_filled(rect, 4.0, PANEL);
        }
        let bright = if on { accent() } else { TEXT };
        let note = self.note(t);
        let quiet = if on || picked { mix(SECOND, bright, 0.45) } else { SECOND };
        for (column, _, cell, align) in self.columns(rect) {
            match column {
                Column::Order if on => {
                    let icon = if self.playing(self.live) { Icon::Play } else { Icon::Pause };
                    paint_icon(&p, cell.center(), icon, accent());
                }
                Column::Order => match self.queue.iter().position(|q| *q == id) {
                    Some(at) => {
                        let badge = Rect::from_center_size(cell.center(), vec2(26.0, 18.0));
                        p.rect_filled(badge, 9.0, HOVER);
                        line(&p, badge, &(at + 1).to_string(), mono(11.0), TEXT, Align::Center);
                    }
                    None => line(&p, cell, &(row + 1).to_string(), mono(11.0), MUTED, align),
                },
                Column::Title => line(&p, cell, &t.title, if on { medium(14.0) } else { body(14.0) }, bright, align),
                Column::Artist => line(&p, cell, &t.artist, body(14.0), quiet, align),
                Column::Album => line(&p, cell, &t.album, body(14.0), quiet, align),
                Column::Genre => line(&p, cell, &t.genre, body(13.0), quiet, align),
                Column::Year => {
                    line(&p, cell, &t.year.map(|y| y.to_string()).unwrap_or_default(), mono(12.0), quiet, align)
                }
                Column::Rating => {
                    let over = ui.rect_contains_pointer(rect);
                    if let Some(stars) = stars(ui, cell, Id::unique(("stars", id)), note.stars, over) {
                        self.rate(&t.path, stars);
                    }
                }
                Column::Plays if note.plays > 0 => line(&p, cell, &note.plays.to_string(), mono(12.0), quiet, align),
                Column::Plays => {}
                Column::Tempo => {
                    line(&p, cell, &note.bpm.map(|b| format!("{b:.0}")).unwrap_or_default(), mono(12.0), quiet, align)
                }
                Column::Key => {
                    let color = if self.facts(t).1 { accent() } else { quiet };
                    line(&p, cell, &note.key.map(|k| k.code()).unwrap_or_default(), mono(12.0), color, align)
                }
                Column::Length => line(&p, cell, &t.seconds.map(clock).unwrap_or_default(), mono(12.0), quiet, align),
            }
        }
        if r.has_focus() {
            p.rect_stroke(rect.shrink(1.0), 4.0, Stroke::new(1.5, accent()), StrokeKind::Inside);
        }
        let mods = ui.input(|i| i.modifiers);
        let list = &mut self.lists[self.active];
        if r.double_clicked() {
            *play = Some(id);
        } else if r.clicked() {
            list.click(id, mods.shift, mods.command);
        }
        if (r.secondary_clicked() || r.drag_started()) && !picked {
            list.click(id, false, false);
        }
        if r.drag_started() {
            r.dnd_set_drag_payload(Carry::Rows);
        }
        r.context_menu(|ui| {
            let queued = self.queue.contains(&id);
            for (text, act) in [
                ("Play", Act::Play(id)),
                ("Play next", Act::Next),
                (if queued { "Remove from queue" } else { "Add to queue" }, Act::Queue(!queued)),
                ("Move to new playlist", Act::Split),
                ("Find tracks that mix well", Act::Blend(entry.track.clone())),
                ("Edit tags", Act::Tags),
                ("Copy files to a folder", Act::Copy),
                ("Show in file manager", Act::Reveal(t.path.clone())),
                ("Remove from playlist", Act::Remove),
            ] {
                if ui.button(text).clicked() {
                    *menu = Some(act);
                    ui.close();
                }
            }
        });
    }

    fn table_act(&mut self, ctx: &egui::Context, act: Act) {
        let picked = self.lists[self.active].picked();
        match act {
            Act::Play(id) => self.play_entry(ctx, id),
            Act::Next => {
                self.queue.retain(|q| !picked.contains(q));
                self.queue.splice(0..0, picked);
                self.replan();
            }
            Act::Queue(add) => {
                self.queue.retain(|q| !picked.contains(q));
                if add {
                    self.queue.extend(picked);
                }
                self.replan();
            }
            Act::Blend(track) => self.blend_list(&track),
            Act::Tags => {
                let list = &self.lists[self.active];
                let tracks = list.entries.iter().filter(|e| list.selected.contains(&e.id)).map(|e| e.track.clone()).collect();
                self.edit_tags(tracks);
            }
            Act::Copy => self.copy_files(ctx, true),
            Act::Remove => self.remove(&picked.into_iter().collect()),
            Act::Split => {
                let list = &self.lists[self.active];
                let entries: Vec<Entry> = list.entries.iter().filter(|e| list.selected.contains(&e.id)).cloned().collect();
                self.snapshot(self.active);
                self.lists[self.active].remove(&picked.into_iter().collect());
                let at = self.new_list();
                self.lists[at].insert(None, entries);
                self.replan();
            }
            Act::Reveal(path) => {
                let folder = path.parent().unwrap_or(&path);
                let program = if cfg!(windows) { "explorer" } else { "xdg-open" };
                match std::process::Command::new(program).arg(folder).spawn() {
                    Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
                    Err(e) => self.error = Some(format!("Cannot open {}: {e}", folder.display())),
                }
            }
        }
    }

    fn drop_target(&mut self, ui: &mut Ui, area: Rect, shown: &[usize]) {
        let ctx = ui.ctx().clone();
        let Some(carry) = DragAndDrop::payload::<Carry>(&ctx) else { return };
        let Some(at) = ctx.pointer_interact_pos() else { return };
        let layer = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::unique("carry")));
        let n = match &*carry {
            Carry::Rows => self.lists[self.active].selected.len(),
            Carry::Tracks(t) => t.len(),
        };
        let g = layer.layout_no_wrap(count(n), body(13.0), BG);
        let bubble = Rect::from_min_size(at + vec2(14.0, 10.0), g.size() + vec2(16.0, 8.0));
        layer.rect_filled(bubble, 8.0, TEXT);
        layer.galley(bubble.min + vec2(8.0, 4.0), g, BG);
        if !area.contains(at) {
            return;
        }
        let row = (((at.y - area.top() + self.scroll.0) / ROW).round() as usize).min(shown.len());
        let y = (area.top() + row as f32 * ROW - self.scroll.0).clamp(area.top() + 1.0, area.bottom());
        ui.painter().hline(area.x_range(), y, Stroke::new(2.0, accent()));
        let edge = 36.0;
        let pull = if at.y < area.top() + edge {
            area.top() + edge - at.y
        } else if at.y > area.bottom() - edge {
            area.bottom() - edge - at.y
        } else {
            0.0
        };
        if pull != 0.0 {
            let id = shown.get(if pull > 0.0 {
                ((self.scroll.0 / ROW).ceil() as usize).saturating_sub(1)
            } else {
                ((self.scroll.0 + self.scroll.1) / ROW).floor() as usize
            });
            self.reveal = id.map(|&i| self.lists[self.active].entries[i].id);
            ctx.request_repaint_after(std::time::Duration::from_millis(40));
        }
        if ctx.input(|i| i.pointer.any_released()) {
            DragAndDrop::clear_payload(&ctx);
            self.reveal = None;
            let before = shown.get(row).copied().unwrap_or(self.lists[self.active].entries.len());
            self.snapshot(self.active);
            match &*carry {
                Carry::Rows => {
                    let ids = self.lists[self.active].selected.clone();
                    self.lists[self.active].relocate(&ids, before);
                    self.replan();
                }
                Carry::Tracks(tracks) => {
                    self.insert(self.active, Some(before), tracks.clone());
                }
            }
        }
    }

    pub fn footer(&mut self, ui: &mut Ui, rect: Rect) {
        let list = &self.lists[self.active];
        let chosen = list.selected.len();
        let text = match (list.entries.len(), chosen) {
            (0, _) => String::new(),
            (n, 0 | 1) => format!("{}, {}", count(n), clock(list.seconds())),
            (n, _) => {
                let secs = list.entries.iter().filter(|e| list.selected.contains(&e.id)).filter_map(|e| e.track.seconds).sum();
                format!("{chosen} of {} selected, {}", count(n), clock(secs))
            }
        };
        let half = Rect::from_min_max(rect.min, pos2(rect.left() + 240.0, rect.bottom()));
        line(ui.painter(), half, &text, body(13.0), MUTED, Align::Min);
        let message = match (&self.error, &self.notice) {
            (Some(e), _) => Some((e.clone(), ERROR)),
            (_, Some(n)) => Some((n.clone(), SECOND)),
            _ => None,
        };
        if let Some((text, color)) = message {
            let close = Rect::from_min_max(pos2(rect.right() - 32.0, rect.top()), rect.max);
            let r = ui.interact(close, Id::unique("dismiss"), Sense::click());
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Dismiss message"));
            paint_icon(ui.painter(), close.center(), Icon::Close, if r.hovered() { TEXT } else { MUTED });
            let space = Rect::from_min_max(pos2(half.right(), rect.top()), pos2(close.left(), rect.bottom()));
            line(ui.painter(), space, &text, body(13.0), color, Align::Max);
            if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.error = None;
                self.notice = None;
            }
        }
    }
}

enum Act {
    Play(u64),
    Next,
    Queue(bool),
    Split,
    Reveal(PathBuf),
    Blend(Arc<Track>),
    Tags,
    Copy,
    Remove,
}
