use crate::stems::{NAMES, PARTS};
use eframe::egui;
use midir::{Ignore, MidiInput, MidiInputConnection};
use std::sync::mpsc::{channel, Receiver, Sender};

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Action {
    Play(usize),
    Cue(usize),
    Sync(usize),
    Loop(usize),
    Listen(usize),
    Hot(usize, usize),
    Jog(usize),
    Tempo(usize),
    Volume(usize),
    Trim(usize),
    High(usize),
    Mid(usize),
    Low(usize),
    Filter(usize),
    Echo(usize),
    Reverb(usize),
    Effect(usize),
    Cross,
    Master,
    Mix,
    Sample(usize),
    Talk,
    Stem(usize, usize),
    StemLevel(usize, usize),
    Double,
    VocalsOver(usize),
    Drums,
    Pad(usize),
}

impl Action {
    pub fn all() -> Vec<Self> {
        use Action::*;
        let mut out = vec![Cross, Master, Mix, Talk, Double, Drums];
        for d in 0..2 {
            let single = [Play, Cue, Sync, Loop, Listen, Jog, Tempo, Volume, Trim, High, Mid, Low, Filter, Echo, Reverb, Effect];
            out.extend(single.map(|a| a(d)));
            out.extend((0..8).map(|i| Hot(d, i)));
            out.push(VocalsOver(d));
            out.extend((0..PARTS).flat_map(|p| [Stem(d, p), StemLevel(d, p)]));
        }
        out.extend((0..8).map(Sample));
        out.extend((0..16).map(Pad));
        out
    }

    pub fn name(self) -> String {
        use Action::*;
        let deck = |text: &str, d: usize| format!("Deck {}: {text}", ["A", "B"][d]);
        match self {
            Play(d) => deck("play, pause", d),
            Cue(d) => deck("cue", d),
            Sync(d) => deck("sync", d),
            Loop(d) => deck("loop on, off", d),
            Listen(d) => deck("headphones", d),
            Hot(d, i) => deck(&format!("hot cue {}", i + 1), d),
            Jog(d) => deck("jog wheel", d),
            Tempo(d) => deck("tempo", d),
            Volume(d) => deck("channel fader", d),
            Trim(d) => deck("trim", d),
            High(d) => deck("high", d),
            Mid(d) => deck("mid", d),
            Low(d) => deck("low", d),
            Filter(d) => deck("filter", d),
            Echo(d) => deck("echo", d),
            Reverb(d) => deck("reverb", d),
            Effect(d) => deck("effect amount", d),
            Cross => "Crossfader".into(),
            Master => "Master volume".into(),
            Mix => "Mix now".into(),
            Sample(i) => format!("Sample {}", i + 1),
            Talk => "Talkover".into(),
            Stem(d, p) => deck(&format!("{} on, off", NAMES[p].to_lowercase()), d),
            StemLevel(d, p) => deck(&format!("{} level", NAMES[p].to_lowercase()), d),
            Double => "Same track on both decks".into(),
            VocalsOver(d) => deck("vocals over the other deck", d),
            Drums => "Drum machine on, off".into(),
            Pad(i) => format!("Synth pad {}", i + 1),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Signal {
    pub key: (u8, u8),
    pub value: f32,
    pub turn: i32,
}

pub fn decode(message: &[u8]) -> Option<Signal> {
    let &[status, a, b] = message else { return None };
    let part = b as f32 / 127.0;
    let turn = if b < 64 { b as i32 } else { b as i32 - 128 };
    match status & 0xF0 {
        0x80 => Some(Signal { key: (status | 0x10, a), value: 0.0, turn: 0 }),
        0x90 | 0xB0 => Some(Signal { key: (status, a), value: part, turn }),
        0xE0 => Some(Signal { key: (status, 0), value: (a as f32 + b as f32 * 128.0) / 16383.0, turn: 0 }),
        _ => None,
    }
}

pub struct Midi {
    ports: Vec<(String, MidiInputConnection<()>)>,
    tx: Sender<Signal>,
    pub signals: Receiver<Signal>,
}

impl Midi {
    pub fn new() -> Self {
        let (tx, signals) = channel();
        Self { ports: Vec::new(), tx, signals }
    }

    pub fn scan(&mut self, ctx: &egui::Context) -> Result<(), String> {
        let probe = MidiInput::new("Needledrop").map_err(|e| format!("MIDI is not available: {e}"))?;
        let found: Vec<_> = probe
            .ports()
            .into_iter()
            .filter_map(|p| Some((probe.port_name(&p).ok()?, p)))
            .filter(|(name, _)| !name.contains("Midi Through") && !name.contains("Needledrop"))
            .collect();
        self.ports.retain(|(name, _)| found.iter().any(|f| f.0 == *name));
        for (name, port) in found {
            if self.ports.iter().any(|p| p.0 == name) {
                continue;
            }
            let mut input = MidiInput::new("Needledrop").map_err(|e| e.to_string())?;
            input.ignore(Ignore::All);
            let (tx, ctx) = (self.tx.clone(), ctx.clone());
            let link = input.connect(
                &port,
                "control",
                move |_, message, _| {
                    if let Some(signal) = decode(message)
                        && tx.send(signal).is_ok()
                    {
                        ctx.request_repaint();
                    }
                },
                (),
            );
            self.ports.push((name.clone(), link.map_err(|e| format!("Cannot open {name}: {e}"))?));
        }
        Ok(())
    }

    pub fn names(&self) -> Vec<&str> {
        self.ports.iter().map(|p| p.0.split(':').next().unwrap_or(&p.0)).collect()
    }

    #[cfg(test)]
    pub fn feed(&self, message: &[u8]) {
        self.tx.send(decode(message).unwrap()).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_become_signals() {
        assert_eq!(decode(&[0x91, 60, 127]).unwrap(), Signal { key: (0x91, 60), value: 1.0, turn: -1 });
        assert_eq!(decode(&[0x81, 60, 64]).unwrap(), Signal { key: (0x91, 60), value: 0.0, turn: 0 });
        assert_eq!(decode(&[0xB0, 7, 65]).unwrap().turn, -63);
        assert_eq!(decode(&[0xE0, 0x7F, 0x7F]).unwrap().value, 1.0);
        assert!(decode(&[0xF8]).is_none() && decode(&[0xC0, 1]).is_none());
        let all = Action::all();
        assert!(all.iter().enumerate().all(|(i, a)| all[..i].iter().all(|b| a.name() != b.name())));
    }
}
