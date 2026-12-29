use rodio::{ChannelCount, Decoder, SampleRate, Source};
use std::collections::VecDeque;
use std::io::{BufReader, Error, ErrorKind, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const PART: usize = 512;
const AGENT: &str = "Needledrop music player";
type Part = [[f32; 2]; PART];

#[derive(Clone, Default, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Station {
    pub name: String,
    pub url: String,
    pub about: String,
}

#[derive(Default)]
pub struct Air {
    pub song: Mutex<String>,
    pub waiting: AtomicBool,
}

struct Pipe {
    inner: Mutex<Box<dyn Read + Send>>,
    every: usize,
    left: usize,
    at: u64,
    air: Arc<Air>,
}

impl Read for Pipe {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let inner = self.inner.get_mut().map_err(|_| Error::other("broken pipe"))?;
        let mut most = buf.len();
        if self.every > 0 {
            if self.left == 0 {
                let mut size = [0u8];
                inner.read_exact(&mut size)?;
                let mut note = vec![0u8; size[0] as usize * 16];
                inner.read_exact(&mut note)?;
                if let (Some(song), Ok(mut now)) = (song(&note), self.air.song.lock()) {
                    *now = song;
                }
                self.left = self.every;
            }
            most = most.min(self.left);
        }
        let n = inner.read(&mut buf[..most])?;
        self.left = self.left.saturating_sub(n);
        self.at += n as u64;
        Ok(n)
    }
}

impl Seek for Pipe {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        match to {
            SeekFrom::Current(0) => Ok(self.at),
            _ => Err(Error::from(ErrorKind::Unsupported)),
        }
    }
}

fn song(note: &[u8]) -> Option<String> {
    let text = match std::str::from_utf8(note) {
        Ok(t) => t.to_string(),
        Err(_) => note.iter().map(|b| *b as char).collect(),
    };
    let (_, rest) = text.split_once("StreamTitle='")?;
    let end = rest.find("';").or_else(|| rest.rfind('\''))?;
    Some(rest[..end].trim().to_string())
}

fn first_address(list: &str) -> Option<&str> {
    list.lines().map(|l| l.split_once('=').filter(|p| p.0.starts_with("File")).map_or(l, |p| p.1).trim()).find(|l| is_address(l))
}

pub fn is_address(text: &str) -> bool {
    text.starts_with("http://") || text.starts_with("https://")
}

fn connect(url: &str, air: &Arc<Air>) -> Result<Decoder<BufReader<Pipe>>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(12)))
        .build()
        .into();
    let mut url = url.to_string();
    for _ in 0..4 {
        let answer = agent.get(&url).header("User-Agent", AGENT).header("Icy-MetaData", "1").call();
        let mut answer = answer.map_err(|e| format!("Cannot reach the station: {e}"))?;
        let header = |name: &str| answer.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or_default().to_lowercase();
        let kind = header("content-type");
        let every = header("icy-metaint").parse().unwrap_or(0);
        if kind.contains("mpegurl") || kind.contains("scpls") {
            let list = answer.body_mut().with_config().limit(65536).read_to_string().map_err(|e| e.to_string())?;
            if list.contains("#EXT-X-") {
                return Err("This station uses HLS, which Needledrop cannot play".into());
            }
            url = first_address(&list).ok_or("The station list is empty")?.to_string();
            continue;
        }
        let hint = [("mpeg", "mp3"), ("aac", "aac"), ("ogg", "ogg"), ("flac", "flac")].into_iter().find(|h| kind.contains(h.0));
        let inner: Box<dyn Read + Send> = Box::new(answer.into_body().into_reader());
        let pipe = Pipe { inner: Mutex::new(inner), every, left: every, at: 0, air: air.clone() };
        let mut builder = Decoder::builder().with_data(BufReader::new(pipe)).with_seekable(false).with_gapless(false);
        if let Some((_, hint)) = hint {
            builder = builder.with_hint(hint);
        }
        return builder.build().map_err(|e| format!("Cannot play this station: {e}"));
    }
    Err("The station address leads nowhere".into())
}

fn feed(mut source: Decoder<BufReader<Pipe>>, url: String, air: Arc<Air>, out: SyncSender<Part>) {
    let rate = source.sample_rate();
    loop {
        let channels = source.channels().get() as usize;
        let mut part = [[0.0f32; 2]; PART];
        let mut whole = true;
        for frame in &mut part {
            let Some(l) = source.next() else {
                whole = false;
                break;
            };
            *frame = [l, l];
            for c in 1..channels {
                let s = source.next().unwrap_or(0.0);
                if c == 1 {
                    frame[1] = s;
                }
            }
        }
        if out.send(part).is_err() {
            return;
        }
        if whole {
            continue;
        }
        let again = [1u64, 2, 4, 8, 15].into_iter().find_map(|wait| {
            std::thread::sleep(Duration::from_secs(wait));
            connect(&url, &air).ok().filter(|s| s.sample_rate() == rate)
        });
        match again {
            Some(fresh) => source = fresh,
            None => return,
        }
    }
}

pub struct Live {
    parts: Receiver<Part>,
    queue: VecDeque<Part>,
    now: Part,
    at: usize,
    primed: bool,
    start: usize,
    rate: SampleRate,
    air: Arc<Air>,
}

pub fn tune(url: &str, air: Arc<Air>) -> Result<Live, String> {
    let source = connect(url, &air)?;
    let rate = source.sample_rate();
    let second = rate.get() as usize / PART + 1;
    let (tx, parts) = sync_channel(second * 6);
    let (address, status) = (url.to_string(), air.clone());
    std::thread::spawn(move || feed(source, address, status, tx));
    Ok(Live::new(parts, rate, second, air))
}

impl Live {
    fn new(parts: Receiver<Part>, rate: SampleRate, start: usize, air: Arc<Air>) -> Self {
        air.waiting.store(true, Ordering::Relaxed);
        Self { parts, queue: VecDeque::with_capacity(start * 2), now: [[0.0; 2]; PART], at: PART * 2, primed: false, start, rate, air }
    }

    fn advance(&mut self) -> bool {
        let mut over = false;
        while self.queue.len() < self.start * 2 {
            match self.parts.try_recv() {
                Ok(part) => self.queue.push_back(part),
                Err(e) => {
                    over = e == TryRecvError::Disconnected;
                    break;
                }
            }
        }
        if over && self.queue.is_empty() {
            return false;
        }
        self.primed = (self.primed && !self.queue.is_empty()) || self.queue.len() >= self.start || over;
        self.air.waiting.store(!self.primed, Ordering::Relaxed);
        self.now = self.queue.pop_front_if(|_| self.primed).unwrap_or([[0.0; 2]; PART]);
        self.at = 0;
        true
    }
}

impl Iterator for Live {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.at >= PART * 2 && !self.advance() {
            return None;
        }
        let s = self.now[self.at / 2][self.at % 2];
        self.at += 1;
        Some(s)
    }
}

impl Source for Live {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        ChannelCount::new(2).unwrap()
    }

    fn sample_rate(&self) -> SampleRate {
        self.rate
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

fn read_stations(json: &str) -> Option<Vec<Station>> {
    let all: serde_json::Value = serde_json::from_str(json).ok()?;
    let mut out: Vec<Station> = Vec::new();
    for v in all.as_array()? {
        let text = |key: &str| v[key].as_str().unwrap_or_default().trim().to_string();
        let codec = text("codec");
        let playable = ["MP3", "AAC", "AAC+", "OGG", "FLAC"].contains(&codec.as_str()) && v["hls"].as_i64() != Some(1);
        let url = if text("url_resolved").is_empty() { text("url") } else { text("url_resolved") };
        if !playable || !is_address(&url) || out.iter().any(|s| s.url == url) {
            continue;
        }
        let speed = v["bitrate"].as_u64().filter(|b| *b > 0).map(|b| format!("{codec} {b} kbps")).unwrap_or(codec);
        let about = [text("country"), speed].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
        let name = if text("name").is_empty() { url.clone() } else { text("name") };
        out.push(Station { name, url, about });
    }
    Some(out)
}

pub fn search(query: &str) -> Result<Vec<Station>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(15))).build().into();
    let ask = |by: &str| -> Result<Vec<Station>, String> {
        let request = agent
            .get("https://all.api.radio-browser.info/json/stations/search")
            .header("User-Agent", AGENT)
            .query_pairs([("limit", "100"), ("hidebroken", "true"), ("order", "clickcount"), ("reverse", "true")])
            .query_pairs((!query.is_empty()).then_some((by, query)));
        let mut answer = request.call().map_err(|e| format!("Cannot reach the station directory: {e}"))?;
        let text = answer.body_mut().read_to_string().map_err(|e| e.to_string())?;
        read_stations(&text).ok_or("The station directory sent an odd answer".into())
    };
    let mut found = ask("name")?;
    if !query.is_empty() && found.len() < 30 {
        for by in ["tag", "country"] {
            for station in ask(by).unwrap_or_default() {
                if !found.iter().any(|s| s.url == station.url) {
                    found.push(station);
                }
            }
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn song_names_are_cut_out_of_the_sound() {
        let mut bytes = b"abcd".to_vec();
        let mut note = b"StreamTitle='It's Me - Hi';StreamUrl='';".to_vec();
        note.resize(48, 0);
        bytes.push(3);
        bytes.extend(&note);
        bytes.extend(b"efgh\0ij");
        let air = Arc::new(Air::default());
        let mut pipe = Pipe { inner: Mutex::new(Box::new(std::io::Cursor::new(bytes))), every: 4, left: 4, at: 0, air: air.clone() };
        let mut out = Vec::new();
        pipe.read_to_end(&mut out).unwrap();
        assert_eq!(out, b"abcdefghij");
        assert_eq!(*air.song.lock().unwrap(), "It's Me - Hi");
        assert_eq!(song(b"StreamTitle='K\xf6r';").unwrap(), "Kör");
    }

    #[test]
    fn station_lists_and_the_directory_are_read() {
        assert_eq!(first_address("[playlist]\nFile1=http://a.b/c\nTitle1=x"), Some("http://a.b/c"));
        assert_eq!(first_address("#EXTM3U\n#EXTINF:-1,x\nhttps://a.b/d\n"), Some("https://a.b/d"));
        let json = r#"[{"name":" One ","url":"http://x/1","url_resolved":"","codec":"MP3","bitrate":128,"country":"Hungary","hls":0},
            {"name":"Two","url":"http://x/2","codec":"MP3","hls":1},{"name":"Three","url":"http://x/3","codec":"UNKNOWN"}]"#;
        let found = read_stations(json).unwrap();
        assert_eq!(found, [Station { name: "One".into(), url: "http://x/1".into(), about: "Hungary, MP3 128 kbps".into() }]);
        assert!(read_stations("{}").is_none());
    }

    #[test]
    fn sound_waits_for_a_buffer_and_ends_with_the_station() {
        let (tx, rx) = sync_channel(10);
        let air = Arc::new(Air::default());
        let mut live = Live::new(rx, SampleRate::new(48000).unwrap(), 2, air.clone());
        let pull = |live: &mut Live| (0..PART * 2).map_while(|_| live.next()).collect::<Vec<_>>();
        tx.send([[0.5; 2]; PART]).unwrap();
        assert!(pull(&mut live).iter().all(|s| *s == 0.0) && air.waiting.load(Ordering::Relaxed));
        tx.send([[0.5; 2]; PART]).unwrap();
        assert!(pull(&mut live).iter().all(|s| *s == 0.5) && !air.waiting.load(Ordering::Relaxed));
        drop(tx);
        assert_eq!(pull(&mut live).len(), PART * 2);
        assert!(pull(&mut live).is_empty());
    }

    #[test]
    fn a_station_can_be_played_over_http() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", server.local_addr().unwrap());
        std::thread::spawn(move || {
            for (n, link) in server.incoming().take(2).enumerate() {
                let mut link = link.unwrap();
                let mut seen = Vec::new();
                while !seen.ends_with(b"\r\n\r\n") {
                    let mut b = [0u8];
                    link.read_exact(&mut b).unwrap();
                    seen.push(b[0]);
                }
                if n == 0 {
                    let list = format!("http://{}/live\n", server.local_addr().unwrap());
                    write!(link, "HTTP/1.1 200 OK\r\nContent-Type: audio/x-mpegurl\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{list}", list.len()).unwrap();
                    continue;
                }
                write!(link, "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nConnection: close\r\n\r\n").unwrap();
                let mut wav = b"RIFF\xff\xff\xff\x7fWAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data\xdb\xff\xff\x7f".to_vec();
                wav.extend((0..40000).flat_map(|_| 8192i16.to_le_bytes()));
                let _ = link.write_all(&wav);
                std::thread::sleep(Duration::from_secs(3));
            }
        });
        let mut live = tune(&url, Arc::new(Air::default())).unwrap();
        assert_eq!(live.sample_rate().get(), 8000);
        std::thread::sleep(Duration::from_millis(300));
        let heard = live.by_ref().take(8000).skip(4000).collect::<Vec<_>>();
        assert!(heard.iter().all(|s| (s - 0.25).abs() < 0.01));
    }
}
