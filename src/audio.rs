use crate::dsp::{Dsp, Shared};
use rodio::cpal::ErrorKind;
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source};
use std::fs::File;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub struct Engine {
    device: MixerDeviceSink,
    player: Option<Player>,
    volume: f32,
    lost: Arc<AtomicBool>,
    pub shared: Arc<Shared>,
}

impl Engine {
    pub fn new() -> Result<Self, String> {
        let lost = Arc::new(AtomicBool::new(false));
        let flag = lost.clone();
        let mut device = DeviceSinkBuilder::from_default_device()
            .and_then(|b| {
                b.with_error_callback(move |e: rodio::cpal::Error| {
                    if matches!(e.kind(), ErrorKind::DeviceNotAvailable | ErrorKind::StreamInvalidated) {
                        flag.store(true, Ordering::Relaxed);
                    }
                })
                .open_sink_or_fallback()
            })
            .map_err(|e| format!("Nem érhető el hangkimenet, csatlakoztass egyet, és nyomd meg a lejátszást ({e})"))?;
        device.log_on_drop(false);
        Ok(Self { device, player: None, volume: 0.8, lost, shared: Shared::new() })
    }

    pub fn load(&mut self, path: &Path, autoplay: bool) -> Result<Option<Duration>, String> {
        self.player = None;
        let file = File::open(path).map_err(|e| format!("Nem nyitható meg: {e}"))?;
        let decoder = Decoder::try_from(file).map_err(|e| format!("Nem játszható le: {e}"))?;
        let duration = decoder.total_duration();
        let player = Player::connect_new(self.device.mixer());
        player.set_volume(self.volume * self.volume);
        if !autoplay {
            player.pause();
        }
        player.append(Dsp::new(decoder, self.shared.clone()));
        self.player = Some(player);
        Ok(duration)
    }

    pub fn lost(&self) -> bool {
        self.lost.load(Ordering::Relaxed)
    }

    pub fn stop(&mut self) {
        self.player = None;
        self.shared.clear_tap();
    }

    pub fn toggle(&self) {
        if let Some(p) = &self.player {
            if p.is_paused() { p.play() } else { p.pause() }
        }
    }

    pub fn playing(&self) -> bool {
        self.player.as_ref().is_some_and(|p| !p.is_paused() && !p.empty())
    }

    pub fn loaded(&self) -> bool {
        self.player.is_some()
    }

    pub fn finished(&self) -> bool {
        self.player.as_ref().is_some_and(|p| p.empty())
    }

    pub fn position(&self) -> f32 {
        self.player.as_ref().map_or(0.0, |p| p.get_pos().as_secs_f32())
    }

    pub fn seek(&self, secs: f32) -> Result<(), String> {
        match &self.player {
            Some(p) => p
                .try_seek(Duration::from_secs_f32(secs.max(0.0)))
                .map_err(|e| format!("Ebben a fájlban nem lehet tekerni: {e}")),
            None => Ok(()),
        }
    }


    pub fn set_volume(&mut self, v: f32) {
        self.volume = v.clamp(0.0, 1.0);
        if let Some(p) = &self.player {
            p.set_volume(self.volume * self.volume);
        }
    }
}
#[cfg(test)]
mod ideiglenes {
    use super::*;
    #[test]
    fn tekeres() {
        for f in crate::library::collect(vec!["/tmp/claude-1000/s/436102258683/scratchpad/zene".into()]) {
            let t = crate::library::Track::read(f.clone());
            let d = Decoder::try_from(File::open(&f).unwrap()).unwrap();
            let (ch, r) = (d.channels().get() as f32, d.sample_rate().get() as f32);
            let mut s = Dsp::new(d, Shared::new());
            s.by_ref().take(1000).count();
            let a = s.try_seek(Duration::from_secs_f32(2.0));
            let n = s.by_ref().count() as f32 / ch / r;
            let b = s.try_seek(Duration::from_secs_f32(1.0));
            println!("TEK {:?} hossz {:?} elore {a:?} maradt {n:.2}s vissza-a-vegerol {b:?}", f.file_name().unwrap(), t.seconds);
        }
    }
}
