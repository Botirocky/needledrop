use crate::library::Track;
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

pub enum Remote {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Stop,
    SeekBy(f32),
    SeekTo(f32),
    Volume(f32),
    Raise,
    Quit,
}

#[cfg(target_os = "linux")]
pub struct Media {
    controls: souvlaki::MediaControls,
    shown: Option<(PathBuf, String, Option<PathBuf>, u32)>,
    state: Option<(bool, bool)>,
    reported: (f32, std::time::Instant),
    volume: f32,
}

#[cfg(target_os = "linux")]
impl Media {
    pub fn new(ctx: &egui::Context, send: Sender<Remote>) -> Option<Self> {
        use souvlaki::{MediaControlEvent as E, SeekDirection};
        let config = souvlaki::PlatformConfig { display_name: "Needledrop", dbus_name: "needledrop", hwnd: None };
        let mut controls = souvlaki::MediaControls::new(config).ok()?;
        let ctx = ctx.clone();
        let sign = |d: SeekDirection| if matches!(d, SeekDirection::Forward) { 1.0 } else { -1.0 };
        controls
            .attach(move |event| {
                let remote = match event {
                    E::Play => Remote::Play,
                    E::Pause => Remote::Pause,
                    E::Toggle => Remote::Toggle,
                    E::Next => Remote::Next,
                    E::Previous => Remote::Previous,
                    E::Stop => Remote::Stop,
                    E::Seek(d) => Remote::SeekBy(5.0 * sign(d)),
                    E::SeekBy(d, by) => Remote::SeekBy(by.as_secs_f32() * sign(d)),
                    E::SetPosition(p) => Remote::SeekTo(p.0.as_secs_f32()),
                    E::SetVolume(v) => Remote::Volume(v as f32),
                    E::Raise => Remote::Raise,
                    E::Quit => Remote::Quit,
                    _ => return,
                };
                let _ = send.send(remote);
                ctx.request_repaint();
            })
            .ok()?;
        Some(Self { controls, shown: None, state: None, reported: (0.0, std::time::Instant::now()), volume: -1.0 })
    }

    pub fn update(&mut self, track: Option<&Track>, seconds: f32, art: Option<&Path>, playing: bool, at: f32, volume: f32) {
        use souvlaki::{MediaMetadata, MediaPlayback, MediaPosition};
        use std::time::Duration;
        let key = track.map(|t| (t.path.clone(), t.title.clone(), art.map(Path::to_path_buf), seconds as u32));
        if key != self.shown {
            self.shown = key;
            self.state = None;
            let url = art.map(file_url);
            let some = |s: &'_ str| (!s.is_empty()).then(|| s.to_string());
            let (title, artist, album) =
                track.map_or((None, None, None), |t| (some(&t.title), some(&t.artist), some(&t.album)));
            let _ = self.controls.set_metadata(MediaMetadata {
                title: title.as_deref(),
                artist: artist.as_deref(),
                album: album.as_deref(),
                cover_url: url.as_deref(),
                duration: (seconds > 0.0).then(|| Duration::from_secs_f32(seconds)),
            });
        }
        let expected = self.reported.0 + if playing { self.reported.1.elapsed().as_secs_f32() } else { 0.0 };
        let state = (track.is_some(), playing);
        let stale = playing && self.reported.1.elapsed() > Duration::from_secs(1);
        if self.state != Some(state) || stale || (expected - at).abs() > 1.0 {
            self.state = Some(state);
            self.reported = (at, std::time::Instant::now());
            let progress = Some(MediaPosition(Duration::from_secs_f32(at.max(0.0))));
            let _ = self.controls.set_playback(match state {
                (false, _) => MediaPlayback::Stopped,
                (_, true) => MediaPlayback::Playing { progress },
                _ => MediaPlayback::Paused { progress },
            });
        }
        if volume != self.volume {
            self.volume = volume;
            let _ = self.controls.set_volume(volume as f64);
        }
    }
}

#[cfg(target_os = "linux")]
fn file_url(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut url = String::from("file://");
    for &b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            url.push(b as char);
        } else {
            url += &format!("%{b:02X}");
        }
    }
    url
}

#[cfg(not(target_os = "linux"))]
pub struct Media;

#[cfg(not(target_os = "linux"))]
impl Media {
    pub fn new(_: &egui::Context, _: Sender<Remote>) -> Option<Self> {
        None
    }

    pub fn update(&mut self, _: Option<&Track>, _: f32, _: Option<&Path>, _: bool, _: f32, _: f32) {}
}

pub fn art_dir() -> Option<PathBuf> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let cache = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).or_else(|| Some(std::env::home_dir()?.join(".cache")))?;
    Some(cache.join("needledrop"))
}
