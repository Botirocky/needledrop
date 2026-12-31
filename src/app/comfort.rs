use super::extras::sheet;
use super::*;
use crate::ledger::{self, Note};
use crate::podcast::safe_name;
use crate::room;
use chrono::{Local, NaiveTime, TimeDelta};
use std::time::Duration;

const RISE: f32 = 40.0;
const LEVEL: f32 = -16.0;
const DIALS: [(usize, &str, &str); 5] = [
    (room::CROSSFEED, "Headphone crossfeed", "Lets each ear hear a little of the other side, like speakers in a room"),
    (room::ORBIT, "Orbit", "The music circles around your head. Made for headphones"),
    (room::WARMTH, "Tape warmth", "Rounds off peaks and softens the top end"),
    (room::CRACKLE, "Vinyl crackle", "Dust and pops of an old record"),
    (room::RAIN, "Rain", "Rain behind the music, fades out when the music stops"),
];

fn unlike(a: &Note, b: &Note) -> f32 {
    let tempo = match (a.bpm, b.bpm) {
        (Some(a), Some(b)) => [0.5, 1.0, 2.0].iter().map(|k| (a * k / b).ln().abs()).fold(f32::MAX, f32::min) * 25.0,
        _ => 6.0,
    };
    let key = match (a.key, b.key) {
        (Some(a), Some(b)) if a.fits(b) => 0.0,
        (Some(a), Some(b)) => {
            let gap = (a.number() as i32 - b.number() as i32).rem_euclid(12);
            gap.min(12 - gap) as f32 * 0.6
        }
        _ => 2.0,
    };
    tempo + key
}

pub fn chain(notes: &[Note]) -> Vec<usize> {
    let mut left: Vec<usize> = (0..notes.len()).collect();
    let mut out = Vec::with_capacity(left.len());
    if left.is_empty() {
        return out;
    }
    out.push(left.remove(0));
    while !left.is_empty() {
        let last = &notes[out[out.len() - 1]];
        let best = (0..left.len()).min_by(|&a, &b| unlike(last, &notes[left[a]]).total_cmp(&unlike(last, &notes[left[b]])));
        out.push(left.remove(best.unwrap_or(0)));
    }
    out
}

pub fn read_time(text: &str) -> Option<NaiveTime> {
    let text = text.trim().replace(['.', ' '], ":");
    let (h, m) = text.split_once(':').unwrap_or((&text, "0"));
    NaiveTime::from_hms_opt(h.parse().ok()?, m.parse().ok()?, 0)
}

fn copy_all(tracks: &[Arc<Track>], to: &Path, mut moved: impl FnMut(usize)) -> Result<(usize, usize), String> {
    let digits = tracks.len().to_string().len().max(2);
    let (mut copied, mut kept) = (0, 0);
    for (i, t) in tracks.iter().enumerate() {
        let name = if t.artist.is_empty() { t.title.clone() } else { format!("{} - {}", t.artist, t.title) };
        let kind = t.path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
        let file = to.join(format!("{:0digits$} {}{kind}", i + 1, safe_name(&name)));
        if file.exists() {
            kept += 1;
            continue;
        }
        let part = file.with_extension("part");
        let done = std::fs::copy(&t.path, &part).and_then(|_| std::fs::rename(&part, &file));
        done.map_err(|e| {
            let _ = std::fs::remove_file(&part);
            format!("Copied {copied} files, then stopped at {}: {e}", t.title)
        })?;
        copied += 1;
        moved(i + 1);
    }
    Ok((copied, kept))
}

impl Needledrop {
    pub fn evenness(&self, track: &Track) -> f32 {
        let measured = || self.ledger.get(&track.path).loud.map(|l| (LEVEL - l).clamp(-12.0, 6.0));
        track.gain.or_else(measured).unwrap_or(0.0)
    }

    pub fn skip_silence(&mut self, ctx: &egui::Context) {
        let live = self.live;
        let busy = self.mix.is_some() || self.part.1.is_some() || self.saved.view == View::Mixer;
        if !self.saved.skip_silence || busy || !self.playing(live) || self.live(live) {
            return;
        }
        let Some([start, end]) = self.analysis(live).map(|a| a.sound) else { return };
        let (at, length) = (self.position(live), self.decks[live].duration);
        if start > 1.0 && at < start - 0.3 {
            self.seek(live, start - 0.1);
        } else if end > 1.0
            && at > end + 0.3
            && length - at > 1.0
            && !self.stop_after
            && (self.saved.repeat == Repeat::One || self.upcoming(true).is_some())
        {
            self.next(ctx, true);
        }
    }

    pub fn keep_going(&mut self) {
        let live = self.live;
        let left = self.decks[live].duration - self.position(live);
        if !self.saved.endless
            || self.saved.repeat != Repeat::Off
            || !self.queue.is_empty()
            || !self.playing(live)
            || self.live(live)
            || left > 30.0
        {
            return;
        }
        let Some((list, at)) = self.decks[live].entry.and_then(|id| self.find(id)) else { return };
        let entries = &self.lists[list].entries;
        let over = if self.saved.shuffle { entries.iter().all(|e| self.played.contains(&e.id)) } else { at + 1 == entries.len() };
        if !over {
            return;
        }
        let here = entries[at].track.clone();
        let taken: HashSet<PathBuf> = entries.iter().map(|e| e.track.path.clone()).collect();
        let own = self.note(&here);
        let (genre, artist, today) = (library::fold(&here.genre), here.group().to_string(), ledger::now());
        let fresh: Vec<Arc<Track>> = self.shelf.tracks.iter().filter(|t| !taken.contains(&t.path)).cloned().collect();
        let mut scored = Vec::new();
        for t in fresh {
            let note = self.note(&t);
            let mut score = self.random(1000) as f32 / 500.0 + note.stars as f32 * 0.3;
            score += if !genre.is_empty() && library::fold(&t.genre) == genre { 2.0 } else { 0.0 };
            score += if own.blends(&note) { 2.0 } else { 0.0 };
            score += if t.group() == artist { 1.0 } else { 0.0 };
            score -= if note.last + 6 * 3600 > today { 3.0 } else { 0.0 };
            scored.push((t, score));
        }
        scored.sort_by(|a, b| b.1.total_cmp(&a.1));
        let picked: Vec<Arc<Track>> = scored.into_iter().take(5).map(|s| s.0).collect();
        if !picked.is_empty() {
            self.notice = Some(format!("{} added so the music keeps going", count(picked.len())));
            self.insert(list, None, picked);
        }
    }

    pub fn mixing_order(&mut self) {
        let entries = self.lists[self.active].entries.clone();
        let notes: Vec<Note> = entries.iter().map(|e| self.note(&e.track)).collect();
        if notes.iter().filter(|n| n.bpm.is_some()).count() < 2 {
            self.notice = Some("Measure tempo and key first. It is in the playlist menu".into());
            return;
        }
        self.snapshot(self.active);
        self.lists[self.active].entries.clear();
        let order = chain(&notes).into_iter().map(|i| entries[i].clone()).collect();
        self.lists[self.active].insert(None, order);
        self.replan();
        self.notice = Some("Each track now leads into one with a near tempo and key. Ctrl+Z brings the old order back".into());
    }

    pub fn look_for_missing(&self, ctx: &egui::Context) {
        let list = &self.lists[self.active];
        let (id, all): (u64, Vec<(u64, PathBuf)>) = (list.id, list.entries.iter().map(|e| (e.id, e.track.path.clone())).collect());
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let gone = all.into_iter().filter(|(_, p)| crate::tube::id_of(p).is_none() && p.try_exists().is_ok_and(|there| !there)).map(|e| e.0).collect();
            let _ = tx.send(Msg::Gone(id, gone));
            ctx.request_repaint();
        });
    }

    pub fn missing_found(&mut self, list: u64, gone: HashSet<u64>) {
        let Some(at) = self.lists.iter().position(|l| l.id == list) else { return };
        self.notice = Some(match gone.len() {
            0 => "Every file is in its place".into(),
            n => format!("{} with no file removed. Press Ctrl+Z to bring them back", count(n)),
        });
        self.active = at;
        self.remove(&gone);
    }

    pub fn copy_files(&self, ctx: &egui::Context, picked: bool) {
        let list = &self.lists[self.active];
        let chosen = list.entries.iter().filter(|e| (!picked || list.selected.contains(&e.id)) && crate::tube::id_of(&e.track.path).is_none());
        let tracks: Vec<Arc<Track>> = chosen.map(|e| e.track.clone()).collect();
        if tracks.is_empty() {
            return;
        }
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let title = format!("Copy {} to", count(tracks.len()));
            let Some(to) = rfd::FileDialog::new().set_title(title).pick_folder() else { return };
            let send = |msg| {
                let _ = tx.send(msg);
                ctx.request_repaint();
            };
            let all = tracks.len();
            let done = copy_all(&tracks, &to, |n| send(Msg::Notice(format!("Copying, {n} of {all}"))));
            send(match done {
                Ok((n, 0)) => Msg::Notice(format!("{} copied to {}", count(n), to.display())),
                Ok((n, kept)) => Msg::Notice(format!("{} copied, {kept} already there", count(n))),
                Err(e) => Msg::Failed(e),
            });
        });
    }

    pub fn plan_alarm(&mut self) {
        self.alarm = self.saved.alarm.as_deref().and_then(read_time).map(|time| {
            let now = Local::now().naive_local();
            let today = now.date().and_time(time);
            if today > now { today } else { today + TimeDelta::days(1) }
        });
    }

    pub fn rouse(&mut self, ctx: &egui::Context) {
        if let Some(since) = self.waking {
            self.hush = (since.elapsed().as_secs_f32() / RISE).clamp(0.02, 1.0);
            if self.hush >= 1.0 || !self.playing(self.live) || self.sleep.is_some() {
                self.waking = None;
                self.hush = 1.0;
            }
        }
        let Some(at) = self.alarm else { return };
        let left = (at - Local::now().naive_local()).num_milliseconds();
        if left > 0 {
            ctx.request_repaint_after(Duration::from_millis((left as u64).min(20_000)));
            return;
        }
        self.plan_alarm();
        if left < -600_000 || self.playing(0) || self.playing(1) {
            return;
        }
        self.sleep = None;
        self.stop_after = false;
        self.toggle_live(ctx);
        self.waking = Some(Instant::now());
        self.notice = Some("Good morning. The volume rises slowly".into());
    }

    pub fn alarm_row(&mut self, ui: &mut Ui) {
        let before = (self.saved.alarm_text.clone(), self.saved.alarm.is_some());
        let mut on = before.1;
        ui.horizontal(|ui| {
            switch(ui, &mut on, "Wake me at", "Starts the music every day at this time, while Needledrop is open");
            let edit = egui::TextEdit::singleline(&mut self.saved.alarm_text).font(mono(13.0)).margin(Margin::symmetric(10, 7));
            ui.add_sized(vec2(64.0, 32.0), edit);
        });
        let time = read_time(&self.saved.alarm_text);
        if (self.saved.alarm_text.clone(), on) != before {
            self.saved.alarm = time.filter(|_| on).map(|t| t.format("%H:%M").to_string());
            self.plan_alarm();
        }
        let text = match (time, self.alarm) {
            (None, _) => "Write a time like 07:00".into(),
            (_, Some(at)) => {
                let minutes = (at - Local::now().naive_local()).num_minutes() + 1;
                format!("In {} h {} min, if the computer is awake", minutes / 60, minutes % 60)
            }
            _ => return,
        };
        ui.add(egui::Label::new(RichText::new(text).font(body(13.0)).color(MUTED)).extend());
    }

    pub fn room_window(&mut self, ctx: &egui::Context) {
        if !self.room_open || self.saved.view == View::Mixer {
            return;
        }
        egui::Window::new("Sound effects")
            .id(Id::unique("room window"))
            .title_bar(false)
            .resizable(false)
            .default_pos(ctx.content_rect().center() - vec2(220.0, 190.0))
            .fixed_size(vec2(440.0, 340.0))
            .frame(sheet())
            .show(ctx, |ui| {
                ui.set_width(440.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Sound effects").font(medium(20.0)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, Icon::Close, "Close", false).clicked() {
                            self.room_open = false;
                        }
                        if text_button(ui, None, "Reset", false).clicked() {
                            self.saved.mood = Default::default();
                            self.karaoke = false;
                        }
                    });
                });
                for (i, name, hint) in DIALS {
                    ui.horizontal(|ui| {
                        let value = &mut self.saved.mood[i];
                        let (rect, r) = ui.allocate_exact_size(vec2(168.0, 32.0), Sense::hover());
                        line(ui.painter(), rect, name, body(14.0), if *value > 0.0 { TEXT } else { SECOND }, Align::Min);
                        r.on_hover_text(hint);
                        let fader = Fader { label: name, min: 0.0, max: 1.0, rest: Some(0.0), step: 0.05, ticks: 11, width: 208.0 };
                        fader.show(ui, value).on_hover_text(hint);
                        let (rect, _) = ui.allocate_exact_size(vec2(44.0, 32.0), Sense::hover());
                        let text = if *value > 0.0 { format!("{:.0}%", *value * 100.0) } else { "off".into() };
                        line(ui.painter(), rect, &text, mono(12.0), if *value > 0.0 { TEXT } else { MUTED }, Align::Max);
                    });
                }
                ui.add_space(4.0);
                switch(ui, &mut self.karaoke, "Turn down the vocals", "Removes what sits in the middle of a stereo recording. Sing along");
                if self.bypass {
                    ui.label(RichText::new("Original sound is on, so effects are silent. Press B to hear them.").font(body(13.0)).color(accent()));
                }
            });
        if ctx.input(|i| i.key_pressed(Key::Escape)) && ctx.memory(|m| m.focused().is_none()) {
            self.room_open = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::Tone;

    #[test]
    fn a_chain_walks_through_near_tempos_and_keys() {
        let note = |bpm: f32, root| Note { bpm: Some(bpm), key: Some(Tone { root, minor: true }), ..Default::default() };
        let notes = [note(120.0, 9), note(150.0, 9), Note::default(), note(121.0, 3), note(121.0, 4), note(148.0, 4)];
        let order = chain(&notes);
        assert_eq!(order[..2], [0, 4]);
        let place = |i| order.iter().position(|o| *o == i).unwrap() as i32;
        assert_eq!((place(1) - place(5)).abs(), 1);
        let mut all = order.clone();
        all.sort();
        assert_eq!(all, [0, 1, 2, 3, 4, 5]);
        assert!(chain(&[]).is_empty());
    }

    #[test]
    fn times_are_read_the_way_people_write_them() {
        let at = |h, m| NaiveTime::from_hms_opt(h, m, 0);
        assert_eq!([" 7:05 ", "7", "18.30", "24:00", "x", ""].map(read_time), [at(7, 5), at(7, 0), at(18, 30), None, None, None]);
    }

    #[test]
    fn copies_are_numbered_and_never_overwrite() {
        let dir = std::env::temp_dir().join(format!("needledrop-copy-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("to")).unwrap();
        std::fs::write(dir.join("a.mp3"), "new").unwrap();
        let track = |title: &str| Arc::new(Track { path: dir.join("a.mp3"), title: title.into(), artist: "AC/DC".into(), ..Default::default() });
        std::fs::write(dir.join("to/02 AC DC - Two.mp3"), "old").unwrap();
        let tracks = [track("One"), track("Two")];
        assert_eq!(copy_all(&tracks, &dir.join("to"), |_| {}), Ok((1, 1)));
        assert_eq!(std::fs::read(dir.join("to/01 AC DC - One.mp3")).unwrap(), b"new");
        assert_eq!(std::fs::read(dir.join("to/02 AC DC - Two.mp3")).unwrap(), b"old");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
