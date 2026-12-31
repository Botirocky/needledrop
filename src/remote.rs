use eframe::egui;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const PORT: u16 = 4141;
const PAGE: &str = include_str!("../assets/remote.html");
const FONT: &[u8] = include_bytes!("../assets/fonts/Barlow-Medium.ttf");
const CROWD: usize = 24;

pub enum Ask {
    Do(String, String),
    Find(String, Sender<String>),
}

#[derive(Default)]
pub struct Board {
    pub state: String,
    pub track: Option<PathBuf>,
    pub asked: Option<Instant>,
}

pub struct Desk {
    pub asks: Receiver<Ask>,
    pub board: Arc<Mutex<Board>>,
    pub address: String,
    closing: Arc<AtomicBool>,
    port: u16,
}

pub fn fresh_key() -> String {
    let bits = (0..2).fold(0u128, |sum, _| sum << 64 | RandomState::new().build_hasher().finish() as u128);
    (0..20).map(|i| b"abcdefghijkmnpqrstuvwxyz23456789"[(bits >> (i * 5)) as usize & 31] as char).collect()
}

fn own_address() -> Option<IpAddr> {
    ["192.168.1.1:9", "192.0.2.1:9"].into_iter().find_map(|far| {
        let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
        socket.connect(far).ok()?;
        Some(socket.local_addr().ok()?.ip()).filter(|ip| !ip.is_loopback() && !ip.is_unspecified())
    })
}

impl Desk {
    pub fn open(ctx: &egui::Context, key: &str) -> Result<Self, String> {
        let listener = TcpListener::bind(("0.0.0.0", PORT)).or_else(|_| TcpListener::bind("0.0.0.0:0"));
        let host = own_address().ok_or("Connect to a network first, then turn the phone remote on")?;
        Self::serve(listener.map_err(|e| format!("Cannot start the phone remote: {e}"))?, host, ctx, key)
    }

    fn serve(listener: TcpListener, host: IpAddr, ctx: &egui::Context, key: &str) -> Result<Self, String> {
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let (tx, asks) = channel();
        let (board, closing) = (Arc::new(Mutex::new(Board::default())), Arc::new(AtomicBool::new(false)));
        let desk = Self { asks, board: board.clone(), address: format!("http://{host}:{port}/{key}/"), closing: closing.clone(), port };
        let (ctx, key, crowd) = (ctx.clone(), key.to_string(), Arc::new(AtomicUsize::new(0)));
        std::thread::spawn(move || {
            for link in listener.incoming() {
                if closing.load(Ordering::Relaxed) {
                    return;
                }
                let Ok(link) = link else {
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                };
                if crowd.load(Ordering::Relaxed) >= CROWD {
                    continue;
                }
                crowd.fetch_add(1, Ordering::Relaxed);
                let (ctx, key, tx, board, crowd) = (ctx.clone(), key.clone(), tx.clone(), board.clone(), crowd.clone());
                std::thread::spawn(move || {
                    let _ = answer(link, &key, &tx, &board, &ctx);
                    crowd.fetch_sub(1, Ordering::Relaxed);
                });
            }
        });
        Ok(desk)
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        self.closing.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect_timeout(&([127, 0, 0, 1], self.port).into(), Duration::from_millis(200));
    }
}

fn plain(text: &str) -> String {
    let (bytes, mut out, mut i) = (text.as_bytes(), Vec::new(), 0);
    while i < bytes.len() {
        let hex = |b: Option<&u8>| (*b? as char).to_digit(16);
        match (bytes[i], hex(bytes.get(i + 1)).zip(hex(bytes.get(i + 2)))) {
            (b'%', Some((high, low))) => {
                out.push((high * 16 + low) as u8);
                i += 2;
            }
            (b'+', _) => out.push(b' '),
            (b, _) => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn request(link: &mut TcpStream) -> std::io::Result<String> {
    let start = Instant::now();
    let (mut seen, mut buf) = (Vec::new(), [0u8; 1024]);
    while !seen.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = link.read(&mut buf)?;
        if n == 0 || seen.len() > 16384 || start.elapsed() > Duration::from_secs(10) {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        seen.extend(&buf[..n]);
    }
    Ok(String::from_utf8_lossy(&seen).lines().next().unwrap_or_default().to_string())
}

fn answer(mut link: TcpStream, key: &str, tx: &Sender<Ask>, board: &Mutex<Board>, ctx: &egui::Context) -> std::io::Result<()> {
    link.set_read_timeout(Some(Duration::from_secs(5)))?;
    link.set_write_timeout(Some(Duration::from_secs(10)))?;
    let line = request(&mut link)?;
    let mut words = line.split(' ');
    let (method, target) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let value = plain(query.strip_prefix("v=").unwrap_or_default());
    let mut send = |status: &str, kind: &str, body: &[u8]| -> std::io::Result<()> {
        let cache = if kind.starts_with("font") || kind.starts_with("image") { "private, max-age=86400" } else { "no-store" };
        write!(
            link,
            "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: {cache}\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nConnection: close\r\n\r\n",
            body.len()
        )?;
        link.write_all(body)
    };
    let rest = path.strip_prefix('/').and_then(|p| p.split_once('/')).filter(|p| p.0 == key).map(|p| p.1);
    let Some(rest) = rest else {
        std::thread::sleep(Duration::from_millis(300));
        return send("404 Not Found", "text/plain", b"Scan the code in Needledrop again");
    };
    let missing = ("404 Not Found", "text/plain");
    match (method, rest) {
        ("GET", "") => send("200 OK", "text/html; charset=utf-8", PAGE.as_bytes()),
        ("GET", "font") => send("200 OK", "font/ttf", FONT),
        ("GET", "state") => {
            let state = board.lock().map(|mut b| {
                b.asked = Some(Instant::now());
                b.state.clone()
            });
            ctx.request_repaint();
            let state = state.ok().filter(|s| !s.is_empty()).unwrap_or("{}".into());
            send("200 OK", "application/json", state.as_bytes())
        }
        ("GET", "cover") => {
            let track = board.lock().ok().and_then(|b| b.track.clone());
            let image = track.and_then(|t| crate::library::cover(&t)).and_then(|i| {
                let mut out = std::io::Cursor::new(Vec::new());
                i.thumbnail(640, 640).into_rgb8().write_to(&mut out, image::ImageFormat::Jpeg).ok()?;
                Some(out.into_inner())
            });
            match image {
                Some(bytes) => send("200 OK", "image/jpeg", &bytes),
                None => send(missing.0, missing.1, b""),
            }
        }
        ("GET", "find") => {
            let (back, found) = channel();
            let _ = tx.send(Ask::Find(value, back));
            ctx.request_repaint();
            let found = found.recv_timeout(Duration::from_secs(4)).unwrap_or("[]".into());
            send("200 OK", "application/json", found.as_bytes())
        }
        ("POST", what) if what.starts_with("do/") => {
            let _ = tx.send(Ask::Do(what[3..].to_string(), value));
            ctx.request_repaint();
            send("200 OK", "application/json", b"{}")
        }
        _ => send(missing.0, missing.1, b""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(desk: &Desk, line: &str) -> String {
        let mut link = TcpStream::connect(("127.0.0.1", desk.port)).unwrap();
        write!(link, "{line} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        let mut out = Vec::new();
        link.read_to_end(&mut out).unwrap();
        String::from_utf8_lossy(&out).into_owned()
    }

    #[test]
    fn only_the_right_key_gets_in() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let desk = Desk::serve(listener, [127, 0, 0, 1].into(), &egui::Context::default(), "secret").unwrap();
        desk.board.lock().unwrap().state = r#"{"title":"Hi"}"#.into();
        for bad in ["GET /", "GET /state", "GET /wrong/state", "POST /secre/do/next", "GET /secret", "GET /secret/../x"] {
            assert!(call(&desk, bad).starts_with("HTTP/1.1 404"), "{bad}");
        }
        assert!(desk.asks.try_recv().is_err());
        assert!(call(&desk, "GET /secret/state").ends_with(r#"{"title":"Hi"}"#));
        assert!(call(&desk, "GET /secret/").contains("<title>Needledrop</title>"));
        assert!(call(&desk, "GET /secret/do/next").starts_with("HTTP/1.1 404"));
        call(&desk, "POST /secret/do/volume?v=0.5");
        assert!(matches!(desk.asks.try_recv(), Ok(Ask::Do(what, v)) if what == "volume" && v == "0.5"));
        let port = desk.port;
        drop(desk);
        std::thread::sleep(Duration::from_millis(100));
        assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
    }

    #[test]
    fn keys_are_long_and_different_and_words_are_decoded() {
        let (a, b) = (fresh_key(), fresh_key());
        assert!(a.len() == 20 && a != b && a.chars().all(|c| c.is_ascii_alphanumeric()));
        assert_eq!(plain("T%C5%B1z+%26%2"), "Tűz &%2");
    }
}
