use super::*;
use crate::censor;

const SOUNDS: [&str; 4] = ["Beep", "Buzzer", "Scratch", "Silence"];

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Bleeper {
    pub on: bool,
    pub sound: usize,
    pub whole_line: bool,
    pub look_up: bool,
    pub words: String,
}

impl Needledrop {
    pub fn cover_up(&mut self) {
        let b = &self.saved.bleep;
        let own = censor::own_words(&b.words);
        for (d, deck) in self.decks.iter_mut().enumerate() {
            let fits = b.on && deck.lyrics.synced && deck.duration < tools::LONG;
            let spans = if fits { censor::spans(&deck.lyrics, b.whole_line, &own) } else { Vec::new() };
            deck.covered = spans.len();
            if let Some(e) = &self.engine {
                e.decks[d].cover(spans);
            }
        }
    }

    pub fn bleep_kind(&self) -> f32 {
        if self.saved.bleep.on && !self.bypass { self.saved.bleep.sound as f32 + 1.0 } else { 0.0 }
    }

    pub fn toggle_bleep(&mut self, ctx: &egui::Context) {
        self.saved.bleep.on = !self.saved.bleep.on;
        self.bleep_changed(ctx);
        self.notice = Some(if self.saved.bleep.on { format!("Bleep is on. {}", self.bleep_state()) } else { "Bleep is off".into() });
    }

    fn bleep_changed(&mut self, ctx: &egui::Context) {
        self.cover_up();
        (0..2).for_each(|d| self.look_up_words(ctx, d));
    }

    pub fn look_up_words(&mut self, ctx: &egui::Context, d: usize) {
        let deck = &self.decks[d];
        if !(self.saved.bleep.on && self.saved.bleep.look_up) || deck.lyrics.synced {
            return;
        }
        let Some(track) = deck.track.clone().filter(|t| !t.live() && !t.title.is_empty()) else { return };
        if !self.looked_up.insert(track.path.clone()) {
            return;
        }
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            if let Ok(lyrics) = library::find_lyrics(&track)
                && lyrics.synced
            {
                let _ = tx.send(Msg::Lyrics(track.path.clone(), Ok(lyrics)));
                ctx.request_repaint();
            }
        });
    }

    fn bleep_state(&self) -> String {
        let deck = &self.decks[self.live];
        match deck.covered {
            _ if deck.track.is_none() => "Nothing is playing".into(),
            _ if !deck.lyrics.synced => "This track has no timed lyrics, so nothing is covered".into(),
            0 => "No explicit words in the lyrics of this track".into(),
            1 => "1 place to cover in this track".into(),
            n => format!("{n} places to cover in this track"),
        }
    }

    pub fn bleep_settings(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        ui.label(RichText::new("Explicit words").font(medium(15.0)));
        let b = &mut self.saved.bleep;
        let hint = "Finds explicit words in the timed lyrics and covers them with a sound (X)";
        let mut changed = switch(ui, &mut b.on, "Bleep explicit words", hint).changed();
        if b.on {
            ui.horizontal(|ui| {
                for (i, name) in SOUNDS.iter().enumerate() {
                    if text_button(ui, None, name, b.sound == i).clicked() {
                        b.sound = i;
                    }
                }
            });
            changed |= switch(ui, &mut b.whole_line, "Cover the whole line", "Safer. The place of a single word is worked out from the start of its line").changed();
            changed |= switch(ui, &mut b.look_up, "Look up missing lyrics", "Sends title, artist, album and length to lrclib.net for each track without timed lyrics").changed();
            let edit = egui::TextEdit::singleline(&mut b.words).hint_text("More words, separated by commas").margin(Margin::symmetric(10, 7));
            changed |= ui.add_sized(vec2(440.0, 34.0), edit).changed();
        }
        if changed {
            self.bleep_changed(&ctx);
        }
        if self.saved.bleep.on {
            ui.label(RichText::new(self.bleep_state()).font(body(13.0)).color(SECOND));
        }
    }
}
