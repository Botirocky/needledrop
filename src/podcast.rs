use crate::radio::is_address;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

const AGENT: &str = "Needledrop music player";
const MOST: usize = 300;
const LARGEST: u64 = 2 << 30;

#[derive(Clone, Default, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Show {
    pub title: String,
    pub author: String,
    pub url: String,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Episode {
    pub title: String,
    pub url: String,
    pub date: String,
    pub seconds: Option<f32>,
    kind: String,
}

#[derive(Default)]
pub struct Progress {
    pub percent: AtomicU32,
    pub cancelled: AtomicBool,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(20)))
        .build()
        .into()
}

pub fn search(query: &str) -> Result<Vec<Show>, String> {
    let request = agent().get("https://itunes.apple.com/search").header("User-Agent", AGENT);
    let request = request.query_pairs([("media", "podcast"), ("limit", "40"), ("term", query)]);
    let failed = |e: ureq::Error| format!("Cannot reach the podcast directory: {e}");
    let text = request.call().map_err(failed)?.body_mut().read_to_string().map_err(failed)?;
    read_shows(&text).ok_or("The podcast directory sent an odd answer".into())
}

fn read_shows(json: &str) -> Option<Vec<Show>> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let text = |v: &serde_json::Value, key: &str| v[key].as_str().unwrap_or_default().trim().to_string();
    let all = value["results"].as_array()?.iter();
    Some(all.map(|v| Show { title: text(v, "collectionName"), author: text(v, "artistName"), url: text(v, "feedUrl") }).filter(|s| is_address(&s.url)).collect())
}

pub fn episodes(url: &str) -> Result<(Show, Vec<Episode>), String> {
    let failed = |e: ureq::Error| format!("Cannot reach the podcast: {e}");
    let mut answer = agent().get(url).header("User-Agent", AGENT).call().map_err(failed)?;
    let bytes = answer.body_mut().with_config().limit(32 << 20).read_to_vec().map_err(failed)?;
    read_feed(&String::from_utf8_lossy(&bytes), url).ok_or("This address is not a podcast feed".into())
}

fn read_feed(xml: &str, url: &str) -> Option<(Show, Vec<Episode>)> {
    let page = roxmltree::Document::parse(xml.trim_start_matches('\u{feff}').trim_start()).ok()?;
    let channel = page.root_element().children().find(|n| n.has_tag_name("channel"))?;
    let text = |node: roxmltree::Node, name: &str| {
        let hit = node.children().find(|n| n.is_element() && n.tag_name().name() == name && n.text().is_some_and(|t| !t.trim().is_empty()));
        hit.and_then(|n| n.text()).map(|t| t.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default()
    };
    let show = Show { title: text(channel, "title"), author: text(channel, "author"), url: url.into() };
    let read = |item: roxmltree::Node| {
        let sound = item.children().find(|n| n.has_tag_name("enclosure"))?;
        let url = sound.attribute("url").map(str::trim).filter(|u| is_address(u))?.to_string();
        let kind = sound.attribute("type").unwrap_or_default().to_lowercase();
        if kind.starts_with("video") {
            return None;
        }
        let date = chrono::DateTime::parse_from_rfc2822(&text(item, "pubDate")).map(|d| d.format("%Y-%m-%d").to_string());
        let title = Some(text(item, "title")).filter(|t| !t.is_empty()).unwrap_or("Episode".into());
        Some(Episode { title, url, date: date.unwrap_or_default(), seconds: length(&text(item, "duration")), kind })
    };
    Some((show, channel.children().filter(|n| n.has_tag_name("item")).filter_map(read).take(MOST).collect()))
}

fn length(text: &str) -> Option<f32> {
    let parts: Option<Vec<f32>> = text.split(':').map(|p| p.trim().parse().ok()).collect();
    parts.map(|p| p.iter().fold(0.0, |sum, v| sum * 60.0 + v)).filter(|s| *s > 0.0)
}

pub fn safe_name(text: &str) -> String {
    let clean: String = text.chars().map(|c| if c.is_control() || r#"/\:*?"<>|"#.contains(c) { ' ' } else { c }).collect();
    let short: String = clean.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(90).collect();
    let name = short.trim_matches(['.', ' ']);
    if name.is_empty() { "Untitled".into() } else { name.into() }
}

impl Episode {
    fn ending(&self) -> &'static str {
        let path = self.url.split(['?', '#']).next().unwrap_or_default().to_lowercase();
        let known = ["mp3", "m4a", "aac", "ogg", "flac", "wav"].into_iter().find(|e| path.ends_with(&format!(".{e}")));
        let typed = [("mp4", "m4a"), ("m4a", "m4a"), ("aac", "aac"), ("ogg", "ogg")].into_iter().find(|t| self.kind.contains(t.0));
        known.or(typed.map(|t| t.1)).unwrap_or("mp3")
    }

    pub fn file(&self, home: &Path, show: &Show) -> PathBuf {
        let name = safe_name(&format!("{} {}", self.date, self.title));
        home.join(safe_name(&show.title)).join(format!("{name}.{}", self.ending()))
    }
}

pub fn home() -> Option<PathBuf> {
    Some(eframe::storage_dir("needledrop")?.join("podcasts"))
}

pub fn download(episode: &Episode, to: &Path, progress: &Progress, moved: impl Fn()) -> Result<(), String> {
    let failed = |e: String| format!("Cannot download {}: {e}", episode.title);
    let answer = agent().get(&episode.url).header("User-Agent", AGENT).call().map_err(|e| failed(e.to_string()))?;
    let total = answer.headers().get("content-length").and_then(|v| v.to_str().ok()?.parse::<u64>().ok()).unwrap_or(0);
    let part = to.with_extension("part");
    let work = || -> std::io::Result<()> {
        to.parent().map_or(Ok(()), std::fs::create_dir_all)?;
        let mut out = std::fs::File::create(&part)?;
        let mut from = answer.into_body().into_reader();
        let (mut buf, mut done) = (vec![0u8; 65536], 0u64);
        loop {
            let n = from.read(&mut buf)?;
            if n == 0 {
                break;
            }
            done += n as u64;
            if done > LARGEST {
                return Err(std::io::Error::other("the file is too large"));
            }
            if progress.cancelled.load(Ordering::Relaxed) {
                return Err(std::io::Error::other("cancelled"));
            }
            out.write_all(&buf[..n])?;
            let percent = (done * 100).checked_div(total).unwrap_or(0).min(100) as u32;
            if progress.percent.swap(percent, Ordering::Relaxed) != percent {
                moved();
            }
        }
        if done < total {
            return Err(std::io::Error::other("the connection broke"));
        }
        out.sync_all()?;
        std::fs::rename(&part, to)
    };
    work().map_err(|e| {
        let _ = std::fs::remove_file(&part);
        failed(e.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEED: &str = r#"<?xml version="1.0"?><rss xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd"><channel>
        <title>Night &amp; Day</title><itunes:author>Anna</itunes:author>
        <item><title>One: <![CDATA[start]]></title><itunes:title>x</itunes:title><pubDate>Wed, 30 Dec 2026 06:00:00 GMT</pubDate>
        <enclosure url="https://a.b/1.mp3?x=1" type="audio/mpeg" length="5"/><itunes:duration>1:02:03</itunes:duration></item>
        <item><title>No sound</title></item>
        <item><title>Film</title><enclosure url="https://a.b/2.mp4" type="video/mp4"/></item>
        <item><title>Bad</title><enclosure url="file:///etc/passwd" type="audio/mpeg"/></item>
        <item><enclosure url="https://a.b/3" type="audio/x-m4a"/></item></channel></rss>"#;

    #[test]
    fn feeds_are_read_and_odd_items_left_out() {
        let (show, all) = read_feed(FEED, "https://a.b/feed").unwrap();
        assert_eq!((show.title.as_str(), show.author.as_str()), ("Night & Day", "Anna"));
        assert_eq!(all.len(), 2);
        assert_eq!((all[0].date.as_str(), all[0].seconds), ("2026-12-30", Some(3723.0)));
        assert!(all[0].title.starts_with("One:"));
        assert_eq!((all[1].title.as_str(), all[1].seconds, all[1].ending()), ("Episode", None, "m4a"));
        assert!(read_feed("<html></html>", "x").is_none() && read_feed("no", "x").is_none());
    }

    #[test]
    fn file_names_cannot_leave_the_folder() {
        let show = Show { title: "../..".into(), ..Default::default() };
        let episode = Episode { title: "/etc/a: b?".into(), url: "https://x/y.ogg".into(), ..Default::default() };
        assert_eq!(episode.file(Path::new("/home"), &show), Path::new("/home/Untitled/etc a b.ogg"));
        assert!(safe_name(&"é".repeat(300)).chars().count() == 90);
    }

    #[test]
    fn a_broken_download_leaves_nothing_behind() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/a.mp3", server.local_addr().unwrap());
        std::thread::spawn(move || {
            for (link, size) in server.incoming().zip([4, 9]) {
                let mut link = link.unwrap();
                let mut buf = [0u8; 2048];
                let _ = link.read(&mut buf);
                write!(link, "HTTP/1.1 200 OK\r\nContent-Length: {size}\r\nConnection: close\r\n\r\nabcd").unwrap();
            }
        });
        let dir = std::env::temp_dir().join(format!("needledrop-cast-{}", std::process::id()));
        let episode = Episode { title: "A".into(), url, ..Default::default() };
        let (one, two) = (dir.join("one.mp3"), dir.join("two.mp3"));
        let progress = Progress::default();
        download(&episode, &one, &progress, || {}).unwrap();
        assert_eq!((std::fs::read(&one).unwrap(), progress.percent.load(Ordering::Relaxed)), (b"abcd".to_vec(), 100));
        assert!(download(&episode, &two, &Progress::default(), || {}).is_err());
        assert!(!two.exists() && !two.with_extension("part").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
