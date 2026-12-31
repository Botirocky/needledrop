use crate::app::credits;
use crate::library::{fold, keep_cover, Track};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

const MOST: usize = 500;
const CACHE_LIMIT: u64 = 2 << 30;
const HELPER_LIMIT: u64 = 120 << 20;
const RELEASES: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download";

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const HELPER: Option<&str> = Some("yt-dlp_linux");
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
const HELPER: Option<&str> = Some("yt-dlp_linux_aarch64");
#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
const HELPER: Option<&str> = Some("yt-dlp.exe");
#[cfg(not(any(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")), all(target_os = "windows", target_arch = "x86_64"))))]
const HELPER: Option<&str> = None;

#[derive(Clone, PartialEq, Debug)]
pub enum Ask {
    Search(String),
    Track(String),
    List(String),
}

pub struct Found {
    pub name: String,
    pub tracks: Vec<Track>,
}

pub fn home() -> Option<&'static Path> {
    static HOME: OnceLock<Option<PathBuf>> = OnceLock::new();
    HOME.get_or_init(|| {
        if cfg!(test) {
            return Some(std::env::temp_dir().join(format!("needledrop-tube-{}", std::process::id())));
        }
        crate::media::art_dir().or_else(|| eframe::storage_dir("needledrop")).map(|d| d.join("youtube"))
    })
    .as_deref()
}

fn is_id(text: &str) -> bool {
    text.len() == 11 && is_plain(text)
}

fn is_plain(text: &str) -> bool {
    !text.is_empty() && text.len() <= 100 && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub fn id_of(path: &Path) -> Option<&str> {
    path.file_stem()?.to_str().filter(|id| is_id(id) && path.parent() == home())
}

pub fn missing(path: &Path) -> bool {
    id_of(path).is_some() && !path.is_file()
}

pub fn address(id: &str) -> String {
    format!("https://www.youtube.com/watch?v={id}")
}

pub fn read_address(text: &str) -> Vec<Ask> {
    let text = text.trim();
    let text = text.strip_prefix("https://").or_else(|| text.strip_prefix("http://")).unwrap_or(text);
    let (host, rest) = text.split_once('/').unwrap_or((text, ""));
    let host = host.to_lowercase();
    let host = ["www.", "m.", "music."].iter().find_map(|p| host.strip_prefix(p)).unwrap_or(&host);
    if host != "youtube.com" && host != "youtu.be" {
        return Vec::new();
    }
    let rest = rest.split('#').next().unwrap_or_default();
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let value = |name: &str| query.split('&').filter_map(|p| p.split_once('=')).find(|p| p.0 == name).map(|p| p.1);
    let mut parts = path.split('/');
    let first = parts.next().unwrap_or_default();
    let id = match first {
        _ if host == "youtu.be" => Some(first),
        "shorts" | "live" | "embed" => parts.next(),
        _ => value("v"),
    };
    let id = id.filter(|i| is_id(i));
    let list = value("list").filter(|l| is_plain(l)).map(|l| match id {
        Some(id) => format!("{}&list={l}", address(id)),
        None => format!("https://www.youtube.com/playlist?list={l}"),
    });
    id.map(|i| Ask::Track(i.into())).into_iter().chain(list.map(Ask::List)).collect()
}

fn own_helper() -> Option<PathBuf> {
    Some(eframe::storage_dir("needledrop")?.join("tools").join(if cfg!(windows) { "yt-dlp.exe" } else { "yt-dlp" }))
}

pub fn helper() -> Option<PathBuf> {
    let name = if cfg!(windows) { "yt-dlp.exe" } else { "yt-dlp" };
    let path = std::env::var_os("PATH").unwrap_or_default();
    let known = std::env::split_paths(&path).filter(|d| d.is_absolute()).map(|d| d.join(name));
    own_helper().into_iter().chain(known).find(|p| p.is_file())
}

pub fn get_helper() -> Result<(), String> {
    let name = HELPER.ok_or("Install yt-dlp by hand to use YouTube on this kind of computer")?;
    let to = own_helper().ok_or("There is no folder for the YouTube helper")?;
    let failed = |e: String| format!("Cannot download the YouTube helper: {e}");
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(300))).build().into();
    let get = |file: &str| -> Result<Vec<u8>, String> {
        let mut answer = agent.get(format!("{RELEASES}/{file}")).header("User-Agent", "Needledrop").call().map_err(|e| failed(e.to_string()))?;
        answer.body_mut().with_config().limit(HELPER_LIMIT).read_to_vec().map_err(|e| failed(e.to_string()))
    };
    let sums = String::from_utf8_lossy(&get("SHA2-256SUMS")?).into_owned();
    let bytes = get(name)?;
    let own: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    if !listed(&sums, name, &own) {
        return Err(failed("the file arrived damaged, try again".into()));
    }
    let work = || -> std::io::Result<()> {
        to.parent().map_or(Ok(()), std::fs::create_dir_all)?;
        let part = to.with_extension("part");
        std::fs::write(&part, &bytes)?;
        #[cfg(unix)]
        std::fs::set_permissions(&part, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
        std::fs::rename(part, &to)
    };
    work().map_err(|e| failed(e.to_string()))
}

fn listed(sums: &str, name: &str, own: &str) -> bool {
    sums.lines().filter_map(|l| l.split_once(char::is_whitespace)).any(|(sum, file)| file.trim() == name && sum == own)
}

fn run(program: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let mut command = Command::new(program);
    command.args(["--ignore-config", "--no-warnings", "--no-progress", "--socket-timeout", "15", "--retries", "3"]);
    command.args(args).stdin(Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    let out = command.output().map_err(|e| format!("Cannot start yt-dlp: {e}"))?;
    if out.status.success() {
        return Ok(out.stdout);
    }
    Err(complaint(&String::from_utf8_lossy(&out.stderr)))
}

fn complaint(text: &str) -> String {
    let line = text.lines().rev().find_map(|l| l.strip_prefix("ERROR: ")).unwrap_or("no answer");
    let line = line.strip_prefix('[').and_then(|l| l.split_once("] ")).map_or(line, |l| l.1);
    let line = line.split_once(": ").filter(|l| is_id(l.0)).map_or(line, |l| l.1);
    let short = line.split("; please report").next().unwrap_or(line).split(". Use --").next().unwrap_or(line);
    format!("YouTube: {}", short.chars().take(200).collect::<String>())
}

fn tidy(title: &str) -> String {
    let noise = |inside: &str| {
        let inside = fold(inside);
        ["official", "lyric", "visuali"].iter().any(|w| inside.contains(w)) || ["audio", "video", "hd", "hq", "4k", "mv", "m/v"].contains(&inside.trim())
    };
    let mut out = String::new();
    let mut rest = title;
    while let Some(from) = rest.find(['(', '[']) {
        let close = if rest[from..].starts_with('(') { ')' } else { ']' };
        let Some(to) = rest[from..].find(close).map(|n| from + n) else { break };
        out += if noise(&rest[from + 1..to]) { &rest[..from] } else { &rest[..=to] };
        rest = &rest[to + 1..];
    }
    let clean = (out + rest).split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.is_empty() { title.trim().into() } else { clean }
}

fn read_track(v: &serde_json::Value) -> Option<Track> {
    let id = v["id"].as_str().filter(|i| is_id(i))?;
    let text = |keys: &[&str]| keys.iter().find_map(|k| v[*k].as_str()).map(str::trim).filter(|t| !t.is_empty()).map(str::to_string);
    let whole = text(&["title"])?;
    let air = v["live_status"].as_str().is_some_and(|s| s == "is_live" || s == "is_upcoming");
    if air || ["[Private video]", "[Deleted video]"].contains(&whole.as_str()) {
        return None;
    }
    let channel = text(&["channel", "uploader"]).unwrap_or_default();
    let (title, artist) = match (text(&["track"]), text(&["artist"]), channel.strip_suffix(" - Topic")) {
        (Some(title), Some(artist), _) => (title, artist),
        (_, _, Some(artist)) => (whole, artist.to_string()),
        _ => match credits(&tidy(&whole), &channel) {
            (title, artist) if artist.is_empty() => (title, channel),
            both => both,
        },
    };
    let seconds = v["duration"].as_f64().map(|s| s as f32).filter(|s| *s > 0.0);
    Some(Track { path: home()?.join(format!("{id}.m4a")), title, artist, seconds, ..Default::default() })
}

fn read_answer(json: &[u8]) -> Option<Found> {
    let value: serde_json::Value = serde_json::from_slice(json).ok()?;
    let name = value["title"].as_str().unwrap_or("YouTube").to_string();
    let tracks = match value["entries"].as_array() {
        Some(all) => all.iter().filter_map(read_track).collect(),
        None => vec![read_track(&value)?],
    };
    Some(Found { name, tracks })
}

pub fn look(program: &Path, ask: &Ask) -> Result<Found, String> {
    let most = format!("1:{MOST}");
    let mut args = vec!["-J", "--flat-playlist", "--ignore-no-formats-error", "-I", &most];
    let target = match ask {
        Ask::Search(text) => format!("ytsearch30:{text}"),
        Ask::Track(id) => address(id),
        Ask::List(url) => url.clone(),
    };
    args.push(if matches!(ask, Ask::List(_)) { "--yes-playlist" } else { "--no-playlist" });
    args.extend(["--", &target]);
    let found = read_answer(&run(program, &args)?).ok_or("YouTube sent nothing that can be played")?;
    if found.tracks.is_empty() && !matches!(ask, Ask::Search(_)) {
        return Err("This playlist is empty or private".into());
    }
    Ok(found)
}

pub fn fetch(program: &Path, path: &Path) -> Result<(), String> {
    static TURN: AtomicU32 = AtomicU32::new(0);
    let (Some(id), Some(home)) = (id_of(path), home()) else { return Err("This is not a YouTube track".into()) };
    if path.is_file() {
        return Ok(());
    }
    let desk = home.join(format!("part-{}-{}", std::process::id(), TURN.fetch_add(1, Ordering::Relaxed)));
    let work = || -> Result<(), String> {
        std::fs::create_dir_all(&desk).map_err(|e| format!("Cannot create {}: {e}", desk.display()))?;
        let part = desk.join("sound.m4a");
        let to = part.to_string_lossy().replace('%', "%%");
        run(program, &["-f", "ba[ext=m4a]", "--no-playlist", "--no-mtime", "-o", &to, "--", &address(id)])?;
        std::fs::rename(&part, path).map_err(|e| format!("Cannot keep the YouTube track: {e}"))
    };
    let done = work();
    let _ = std::fs::remove_dir_all(&desk);
    if done.is_ok() {
        trim(home, path, CACHE_LIMIT);
        if !cfg!(test) {
            picture(id, path);
        }
    }
    done
}

fn picture(id: &str, path: &Path) {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(8))).build().into();
    for size in ["maxresdefault", "mqdefault"] {
        let answer = agent.get(format!("https://i.ytimg.com/vi/{id}/{size}.jpg")).header("User-Agent", "Needledrop").call();
        if let Some(bytes) = answer.ok().and_then(|mut a| a.body_mut().read_to_vec().ok())
            && keep_cover(path, &bytes).is_ok()
        {
            return;
        }
    }
}

fn trim(home: &Path, fresh: &Path, limit: u64) {
    let files = std::fs::read_dir(home).into_iter().flatten().flatten().filter(|e| id_of(&e.path()).is_some());
    let mut all: Vec<_> = files.filter_map(|e| e.metadata().ok().and_then(|m| Some((m.modified().ok()?, m.len(), e.path())))).collect();
    all.sort();
    let mut sum: u64 = all.iter().map(|a| a.1).sum();
    for (_, size, path) in all.iter().filter(|a| a.2 != fresh) {
        if sum <= limit {
            break;
        }
        if std::fs::remove_file(path).is_ok() {
            sum -= size;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_told_apart() {
        let id = "jNQXAC9IVRw";
        let track = Ask::Track(id.into());
        for text in ["https://www.youtube.com/watch?v=jNQXAC9IVRw&t=5s", "youtu.be/jNQXAC9IVRw?si=abc", " https://music.youtube.com/watch?v=jNQXAC9IVRw", "http://m.youtube.com/shorts/jNQXAC9IVRw#x"] {
            assert_eq!(read_address(text), [track.clone()], "{text}");
        }
        let list = |url: &str| Ask::List(url.into());
        assert_eq!(read_address("https://youtube.com/playlist?list=PL_a-1"), [list("https://www.youtube.com/playlist?list=PL_a-1")]);
        let both = read_address("https://www.youtube.com/watch?v=jNQXAC9IVRw&list=RDx1");
        assert_eq!(both, [track, list("https://www.youtube.com/watch?v=jNQXAC9IVRw&list=RDx1")]);
        for text in ["daft punk", "https://example.com/watch?v=jNQXAC9IVRw", "https://youtube.com.evil.com/watch?v=jNQXAC9IVRw", "youtube.com/watch?v=--exec=rm%20x", "youtube.com/playlist?list=a%2Fb"] {
            assert!(read_address(text).is_empty(), "{text}");
        }
    }

    #[test]
    fn answers_become_tracks() {
        let json = r#"{"title":"Mix","entries":[
            {"id":"aaaaaaaaaaa","title":"Anna - Night (Official Video) [HD]","channel":"AnnaTV","duration":200},
            {"id":"bbbbbbbbbbb","title":"Day (Live)","channel":"Anna - Topic","duration":null},
            {"id":"ccccccccccc","title":"[Private video]"},
            {"id":"ddddddddddd","title":"News","live_status":"is_live"},
            {"id":"../../../et","title":"Bad"}]}"#;
        let found = read_answer(json.as_bytes()).unwrap();
        let seen: Vec<_> = found.tracks.iter().map(|t| (t.title.as_str(), t.artist.as_str(), t.seconds)).collect();
        assert_eq!((found.name.as_str(), seen), ("Mix", vec![("Night", "Anna", Some(200.0)), ("Day (Live)", "Anna", None)]));
        assert_eq!(id_of(&found.tracks[0].path), Some("aaaaaaaaaaa"));
        assert!(id_of(Path::new("/music/aaaaaaaaaaa.m4a")).is_none());
        let one = read_answer(br#"{"id":"aaaaaaaaaaa","title":"x","track":"T","artist":"A","duration":3.5}"#).unwrap();
        assert_eq!((one.tracks[0].title.as_str(), one.tracks[0].artist.as_str()), ("T", "A"));
        assert!(read_answer(b"no").is_none());
    }

    #[test]
    fn complaints_are_short_and_sums_must_match() {
        let text = "x\nERROR: [youtube] jNQXAC9IVRw: Video unavailable. This video is private\n";
        assert_eq!(complaint(text), "YouTube: Video unavailable. This video is private");
        assert_eq!(complaint(""), "YouTube: no answer");
        assert!(listed("ab  yt-dlp\ncd  yt-dlp_linux\n", "yt-dlp_linux", "cd"));
        assert!(!listed("ab  yt-dlp\ncd  yt-dlp_linux\n", "yt-dlp_linux", "ab"));
    }

    #[test]
    #[ignore = "downloads the helper, run with XDG_DATA_HOME set to an empty folder"]
    fn the_helper_can_be_downloaded() {
        get_helper().unwrap();
        let own = own_helper().unwrap();
        assert_eq!(helper(), Some(own.clone()));
        assert!(!run(&own, &["--version"]).unwrap().is_empty());
    }

    #[test]
    #[ignore = "needs YouTube"]
    fn the_real_site_answers() {
        let program = helper().unwrap();
        let found = look(&program, &Ask::Track("jNQXAC9IVRw".into())).unwrap();
        assert_eq!(found.tracks[0].seconds, Some(19.0));
        fetch(&program, &found.tracks[0].path).unwrap();
        assert!(Track::read(found.tracks[0].path.clone()).seconds.is_some_and(|s| (s - 19.0).abs() < 1.0));
        let list = look(&program, &read_address("https://www.youtube.com/playlist?list=PLjOMARSniXRB9eHJiRNejnWvRykS28TyC")[0]).unwrap();
        println!("{}: {:?}", list.name, list.tracks.iter().map(|t| (&t.artist, &t.title, t.seconds)).take(4).collect::<Vec<_>>());
        assert!(list.tracks.len() > 3);
        let mix = look(&program, &read_address("https://www.youtube.com/watch?v=6hBDh3dRvLc&list=RD6hBDh3dRvLc")[1]).unwrap();
        println!("{}: {}", mix.name, mix.tracks.len());
        assert!(mix.tracks.len() > 3);
        assert!(!look(&program, &Ask::Search("lofi".into())).unwrap().tracks.is_empty());
    }
}
