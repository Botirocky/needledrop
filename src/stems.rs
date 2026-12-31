use crate::audio::write_flac;
use crate::deck::Reel;
use rodio::Decoder;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

pub const PARTS: usize = 6;
pub const NAMES: [&str; PARTS] = ["Vocals", "Drums", "Bass", "Guitar", "Piano", "Other"];
pub const VOCALS: usize = 0;
pub const DRUMS: usize = 1;
pub const BASS: usize = 2;
pub const RATE: f64 = 44100.0;
pub const LONGEST: f32 = 15.0 * 60.0;
pub const PACK_MB: u64 = 155;
const SOURCE: [usize; PARTS] = [3, 0, 1, 4, 5, 2];
const SIZE: usize = 343_980;
const LAP: usize = SIZE / 4;
const STRIDE: usize = SIZE - LAP;
pub const BLOCK: usize = LAP / 45;
const CACHE_LIMIT: u64 = 6 << 30;

type Frames = Vec<[f32; 2]>;

pub struct Stems {
    parts: [Box<[AtomicU32]>; PARTS],
    peaks: [Box<[AtomicU8]>; PARTS],
    done: Box<[AtomicBool]>,
    len: usize,
    filled: AtomicU32,
}

fn pack(f: [f32; 2]) -> u32 {
    let [l, r] = f.map(|s| (s.clamp(-1.0, 1.0) * 32767.0) as i16 as u16 as u32);
    l << 16 | r
}

fn unpack(v: u32) -> [f32; 2] {
    [(v >> 16) as u16 as i16 as f32 / 32767.0, v as u16 as i16 as f32 / 32767.0]
}

impl Stems {
    pub fn new(len: usize) -> Self {
        let blocks = len.div_ceil(BLOCK);
        Self {
            parts: std::array::from_fn(|_| (0..len).map(|_| AtomicU32::new(0)).collect()),
            peaks: std::array::from_fn(|_| (0..blocks).map(|_| AtomicU8::new(0)).collect()),
            done: (0..blocks).map(|_| AtomicBool::new(false)).collect(),
            len,
            filled: AtomicU32::new(0),
        }
    }

    pub fn fill(&self, part: usize, from: usize, frames: &[[f32; 2]]) {
        for (slot, f) in self.parts[part][from.min(self.len)..].iter().zip(frames) {
            slot.store(pack(*f), Ordering::Relaxed);
        }
        let last = (from + frames.len()).min(self.len);
        for b in from / BLOCK..last.div_ceil(BLOCK) {
            let top = self.parts[part][b * BLOCK..((b + 1) * BLOCK).min(self.len)].iter().step_by(3).map(|v| {
                let [l, r] = unpack(v.load(Ordering::Relaxed));
                l.abs().max(r.abs())
            });
            self.peaks[part][b].store((top.fold(0.0, f32::max) * 255.0) as u8, Ordering::Relaxed);
        }
    }

    pub fn mark(&self, from: usize, to: usize) {
        let last = if to >= self.len { self.done.len() } else { to / BLOCK };
        for b in from.div_ceil(BLOCK)..last {
            if !self.done[b].swap(true, Ordering::Release) {
                self.filled.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    pub fn share(&self) -> f32 {
        self.filled.load(Ordering::Relaxed) as f32 / self.done.len().max(1) as f32
    }

    pub fn complete(&self) -> bool {
        self.filled.load(Ordering::Relaxed) as usize >= self.done.len()
    }

    pub fn ready(&self, frame: f64) -> bool {
        self.done.get((frame.max(0.0) / BLOCK as f64) as usize).is_some_and(|d| d.load(Ordering::Acquire))
    }

    pub fn frame(&self, part: usize, i: i64) -> [f32; 2] {
        usize::try_from(i).ok().and_then(|i| self.parts[part].get(i)).map_or([0.0; 2], |v| unpack(v.load(Ordering::Relaxed)))
    }

    pub fn peak(&self, part: usize, from: f32, to: f32) -> Option<f32> {
        let at = |t: f32| (t.max(0.0) as f64 * RATE / BLOCK as f64) as usize;
        let (a, b) = (at(from), at(to).max(at(from) + 1));
        self.done.get(a).filter(|d| d.load(Ordering::Relaxed))?;
        let top = self.peaks[part][a..b.min(self.done.len())].iter().map(|p| p.load(Ordering::Relaxed)).max();
        top.map(|t| t as f32 / 255.0)
    }
}

struct Need {
    url: &'static str,
    sum: &'static str,
    size: u64,
    file: &'static str,
}

const MODEL: Need = Need {
    url: "https://huggingface.co/StemSplitio/htdemucs-6s-onnx/resolve/49df9b6989cf2150840ea65b0bef77a2e471b678/htdemucs_6s_fp16weights.onnx",
    sum: "7ce55792e2231c93fbf92de95f5fd5b3a5e6c89f7db690dfd693e8f1dce56869",
    size: 136_428_532,
    file: "htdemucs_6s.onnx",
};

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const RUNTIME: Option<Need> = Some(Need {
    url: "https://files.pythonhosted.org/packages/ac/62/6f2851cf3237a91bc04cdb35434293a623d4f6369f79836929600da574ba/onnxruntime-1.24.2-cp313-cp313-manylinux_2_27_x86_64.manylinux_2_28_x86_64.whl",
    sum: "e92b46cc6d8be4286436a05382a881c88d85a2ae1ea9cfe5e6fab89f2c3e89cc",
    size: 17_106_308,
    file: "libonnxruntime-1.24.2.so",
});
#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
const RUNTIME: Option<Need> = Some(Need {
    url: "https://files.pythonhosted.org/packages/62/5a/1e2b874daf24f26e98af14281fdbdd6ae1ed548ba471c01ea2a3084c55bb/onnxruntime-1.24.2-cp313-cp313-win_amd64.whl",
    sum: "1fd824ee4f6fb811bc47ffec2b25f129f31a087214ca91c8b4f6fda32962b78f",
    size: 12_506_095,
    file: "onnxruntime-1.24.2.dll",
});
#[cfg(not(all(any(target_os = "linux", target_os = "windows"), target_arch = "x86_64")))]
const RUNTIME: Option<Need> = None;

pub fn home() -> Option<PathBuf> {
    Some(eframe::storage_dir("needledrop")?.join("stems"))
}

pub fn installed(home: &Path) -> bool {
    RUNTIME.is_some_and(|r| home.join(r.file).is_file()) && home.join(MODEL.file).is_file()
}

fn fetch(need: &Need, to: &Path, before: u64, moved: &dyn Fn(u32)) -> Result<(), String> {
    let part = to.with_extension("part");
    let failed = |e: String| format!("Cannot download the stem separation files: {e}");
    let work = || -> Result<(), String> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .build()
            .into();
        let answer = agent.get(need.url).header("User-Agent", "Needledrop").call().map_err(|e| e.to_string())?;
        let mut from = answer.into_body().into_reader();
        let mut out = File::create(&part).map_err(|e| e.to_string())?;
        let (mut buf, mut done, mut hash) = (vec![0u8; 1 << 17], 0u64, Sha256::new());
        let total = MODEL.size + RUNTIME.map_or(0, |r| r.size);
        loop {
            let n = from.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            done += n as u64;
            if done > need.size {
                return Err("the file is larger than expected".into());
            }
            hash.update(&buf[..n]);
            out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            moved(((before + done) * 100 / total) as u32);
        }
        out.sync_all().map_err(|e| e.to_string())?;
        let sum: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if sum != need.sum {
            return Err("the file arrived damaged, try again".into());
        }
        std::fs::rename(&part, to).map_err(|e| e.to_string())
    };
    work().map_err(|e| {
        let _ = std::fs::remove_file(&part);
        failed(e)
    })
}

fn unzip_library(from: &Path, to: &Path) -> Result<(), String> {
    let work = || -> std::io::Result<bool> {
        let mut zip = zip::ZipArchive::new(File::open(from)?)?;
        let ours = |n: &str| n.starts_with("onnxruntime/capi/libonnxruntime.so") || n == "onnxruntime/capi/onnxruntime.dll";
        let names: Vec<String> = zip.file_names().flatten().map(|n| n.into_owned()).collect();
        let Some(name) = names.into_iter().find(|n| ours(n)) else { return Ok(false) };
        let part = to.with_extension("part");
        std::io::copy(&mut zip.by_name(&name)?, &mut File::create(&part)?)?;
        std::fs::rename(part, to)?;
        Ok(true)
    };
    match work() {
        Ok(true) => Ok(()),
        Ok(false) => Err("The stem separation files are not what was expected".into()),
        Err(e) => Err(format!("Cannot unpack the stem separation files: {e}")),
    }
}

pub fn install(home: &Path, moved: &dyn Fn(u32)) -> Result<(), String> {
    let runtime = RUNTIME.ok_or("Stem separation is not available for this kind of computer")?;
    std::fs::create_dir_all(home).map_err(|e| format!("Cannot create {}: {e}", home.display()))?;
    let library = home.join(runtime.file);
    if !library.is_file() {
        let wheel = home.join("runtime.zip");
        fetch(&runtime, &wheel, 0, moved)?;
        let done = unzip_library(&wheel, &library);
        let _ = std::fs::remove_file(&wheel);
        done?;
    }
    let model = home.join(MODEL.file);
    if !model.is_file() {
        fetch(&MODEL, &model, runtime.size, moved)?;
    }
    Ok(())
}

pub trait Splitter {
    fn split(&mut self, mix: &[[f32; 2]]) -> Result<[Frames; PARTS], String>;
}

static ENVIRONMENT: OnceLock<ort::environment::Environment> = OnceLock::new();

fn environment(library: &Path) -> Result<&'static ort::environment::Environment, String> {
    if let Some(e) = ENVIRONMENT.get() {
        return Ok(e);
    }
    let plan = ort::init_from(library).map_err(|e| e.to_string())?.with_telemetry(false);
    let made = plan.build().map_err(|e| e.to_string())?;
    Ok(ENVIRONMENT.get_or_init(|| made))
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn give_memory_back() {
    unsafe extern "C" {
        fn mallopt(param: i32, value: i32) -> i32;
    }
    const M_MMAP_THRESHOLD: i32 = -3;
    unsafe { mallopt(M_MMAP_THRESHOLD, 1 << 20) };
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
fn give_memory_back() {}

struct Network(ort::session::Session);

impl Network {
    fn open(home: &Path) -> Result<Self, String> {
        let failed = |e: String| format!("Cannot start stem separation: {e}");
        let library = home.join(RUNTIME.ok_or_else(|| failed("not available here".into()))?.file);
        let environment = environment(&library).map_err(failed)?;
        give_memory_back();
        let threads = std::thread::available_parallelism().map_or(2, |n| (n.get() * 2 / 5).clamp(1, 8));
        let work = || -> Result<_, String> {
            let builder = ort::session::Session::builder(environment).map_err(|e| e.to_string())?;
            let plain = ort::session::builder::GraphOptimizationLevel::Disable;
            let builder = builder.with_optimization_level(plain).map_err(|e| e.to_string())?;
            let builder = builder.with_intra_threads(threads).map_err(|e| e.to_string())?;
            let cpu = ort::ep::CPU::default().with_arena_allocator(false).build();
            let builder = builder.with_execution_providers([cpu]).map_err(|e| e.to_string())?;
            let builder = builder.with_memory_pattern(false).map_err(|e| e.to_string())?;
            let mut builder = builder.with_config_entry("session.intra_op.allow_spinning", "0").map_err(|e| e.to_string())?;
            builder.commit_from_file(home.join(MODEL.file)).map_err(|e| e.to_string())
        };
        work().map(Self).map_err(failed)
    }
}

impl Splitter for Network {
    fn split(&mut self, mix: &[[f32; 2]]) -> Result<[Frames; PARTS], String> {
        let failed = |e: ort::Error| format!("Stem separation failed: {e}");
        let mut flat = vec![0.0f32; SIZE * 2];
        for (i, f) in mix.iter().enumerate().take(SIZE) {
            flat[i] = f[0];
            flat[SIZE + i] = f[1];
        }
        let input = ort::value::Tensor::from_array(([1usize, 2, SIZE], flat)).map_err(failed)?;
        let out = self.0.run(ort::inputs!["mix" => input]).map_err(failed)?;
        let (_, data) = out[0].try_extract_tensor::<f32>().map_err(failed)?;
        if data.len() != SIZE * 2 * PARTS {
            return Err("Stem separation gave an unexpected answer".into());
        }
        Ok(std::array::from_fn(|p| {
            let own = &data[SOURCE[p] * SIZE * 2..][..SIZE * 2];
            (0..mix.len().min(SIZE)).map(|i| [own[i], own[SIZE + i]]).collect()
        }))
    }
}

type Edge = [Frames; PARTS];

struct Work {
    order: Vec<usize>,
    heads: HashMap<usize, Edge>,
    tails: HashMap<usize, Edge>,
}

impl Work {
    fn new(len: usize, from: usize) -> Self {
        let n = len.saturating_sub(LAP).div_ceil(STRIDE).max(1);
        let first = (from / STRIDE).min(n - 1);
        let mut order: Vec<usize> = (first..n).chain(0..first).collect();
        order.reverse();
        Self { order, heads: HashMap::new(), tails: HashMap::new() }
    }

    fn step(&mut self, reel: &Reel, stems: &Stems, splitter: &mut dyn Splitter) -> Result<bool, String> {
        let Some(chunk) = self.order.pop() else { return Ok(false) };
        let from = chunk * STRIDE;
        let to = (from + SIZE).min(stems.len);
        let mix: Frames = (from..to).map(|i| reel.at_rate(i, RATE)).collect();
        let found = splitter.split(&mix)?;
        let last = to >= stems.len;
        for (p, part) in found.iter().enumerate() {
            stems.fill(p, from, part);
        }
        let blend = |a: &Edge, b: &Edge, at: usize| {
            for p in 0..PARTS {
                let n = a[p].len().min(b[p].len());
                let mid: Frames = (0..n)
                    .map(|i| {
                        let t = i as f32 / LAP as f32;
                        std::array::from_fn(|c| a[p][i][c] * (1.0 - t) + b[p][i][c] * t)
                    })
                    .collect();
                stems.fill(p, at, &mid);
            }
        };
        let cut = |a: usize, b: usize| -> Edge { std::array::from_fn(|p| found[p][a.min(found[p].len())..b.min(found[p].len())].to_vec()) };
        if chunk > 0 {
            let head = cut(0, LAP);
            match self.tails.remove(&(chunk - 1)) {
                Some(tail) => blend(&tail, &head, from),
                None => drop(self.heads.insert(chunk, head)),
            }
        }
        if !last {
            let tail = cut(STRIDE, SIZE);
            match self.heads.remove(&(chunk + 1)) {
                Some(head) => blend(&tail, &head, from + STRIDE),
                None => drop(self.tails.insert(chunk, tail)),
            }
        }
        stems.mark(from, to);
        Ok(!self.order.is_empty())
    }
}

pub fn cache_dir() -> Option<PathBuf> {
    crate::media::art_dir().map(|d| d.join("stems")).or_else(|| Some(home()?.join("cache")))
}

fn folder(track: &Path) -> Option<PathBuf> {
    let meta = track.metadata().ok()?;
    let when = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    let mut hash = Sha256::new();
    hash.update(track.to_string_lossy().as_bytes());
    hash.update(meta.len().to_le_bytes());
    hash.update(when.to_le_bytes());
    let name: String = hash.finalize().iter().take(12).map(|b| format!("{b:02x}")).collect();
    Some(cache_dir()?.join(name))
}

pub fn cached(track: &Path) -> bool {
    folder(track).is_some_and(|f| f.is_dir())
}

fn recall(dir: &Path, stems: &Stems) -> bool {
    let whole = std::thread::scope(|s| {
        let all: Vec<_> = NAMES
            .iter()
            .enumerate()
            .map(|(p, name)| {
                s.spawn(move || {
                    let file = File::open(dir.join(format!("{name}.flac"))).ok()?;
                    let reel = Reel::read(Decoder::try_from(file).ok()?)?;
                    if reel.len().abs_diff(stems.len) > 64 {
                        return None;
                    }
                    let frames: Frames = (0..reel.len().min(stems.len)).map(|i| reel.at_rate(i, RATE)).collect();
                    stems.fill(p, 0, &frames);
                    Some(())
                })
            })
            .collect();
        all.into_iter().all(|t| t.join().ok().flatten().is_some())
    });
    if whole {
        stems.mark(0, stems.len);
        if let Ok(f) = File::open(dir) {
            let _ = f.set_modified(std::time::SystemTime::now());
        }
    }
    whole
}

fn save_mix(stems: &Stems, wanted: impl Fn(usize) -> bool, to: &Path) -> std::io::Result<()> {
    let (tx, rx) = channel();
    let file = File::create(to)?;
    std::thread::scope(|s| {
        let writer = s.spawn(move || write_flac(file, RATE as u32, rx));
        for from in (0..stems.len).step_by(65536) {
            let block = (from..(from + 65536).min(stems.len))
                .map(|i| {
                    (0..PARTS).filter(|p| wanted(*p)).fold([0.0; 2], |sum: [f32; 2], p| {
                        let f = stems.frame(p, i as i64);
                        [sum[0] + f[0], sum[1] + f[1]]
                    })
                })
                .collect();
            if tx.send(block).is_err() {
                break;
            }
        }
        drop(tx);
        writer.join().unwrap_or_else(|_| Err(std::io::Error::other("the encoder stopped")))
    })
}

pub fn export(stems: &Stems, dir: &Path, title: &str) -> Result<(), String> {
    let work = || -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        std::thread::scope(|s| {
            let mut all: Vec<_> = (0..PARTS)
                .map(|p| s.spawn(move || save_mix(stems, |q| q == p, &dir.join(format!("{title} - {}.flac", NAMES[p])))))
                .collect();
            all.push(s.spawn(|| save_mix(stems, |q| q != VOCALS, &dir.join(format!("{title} - Instrumental.flac")))));
            all.into_iter().try_for_each(|t| t.join().unwrap_or_else(|_| Err(std::io::Error::other("the encoder stopped"))))
        })
    };
    work().map_err(|e| format!("Cannot save the stems to {}: {e}", dir.display()))
}

fn store(dir: &Path, stems: &Stems) {
    let part = dir.with_extension("part");
    let work = || -> std::io::Result<()> {
        let _ = std::fs::remove_dir_all(&part);
        std::fs::create_dir_all(&part)?;
        std::thread::scope(|s| {
            let all: Vec<_> = (0..PARTS)
                .map(|p| {
                    let to = part.join(format!("{}.flac", NAMES[p]));
                    s.spawn(move || save_mix(stems, |q| q == p, &to))
                })
                .collect();
            all.into_iter().try_for_each(|t| t.join().unwrap_or_else(|_| Err(std::io::Error::other("the encoder stopped"))))
        })?;
        std::fs::rename(&part, dir)
    };
    if work().is_err() {
        let _ = std::fs::remove_dir_all(&part);
    }
    if let Some(home) = dir.parent() {
        trim(home, CACHE_LIMIT);
    }
}

fn weight(dir: &Path) -> u64 {
    std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()
}

fn trim(home: &Path, limit: u64) {
    let mut all: Vec<_> = std::fs::read_dir(home)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, weight(&e.path()), e.path())))
        .collect();
    all.sort();
    let mut sum: u64 = all.iter().map(|a| a.1).sum();
    for (_, size, path) in all.iter().take(all.len().saturating_sub(1)) {
        if sum <= limit {
            break;
        }
        if std::fs::remove_dir_all(path).is_ok() {
            sum -= size;
        }
    }
}

pub enum Order {
    Deck(usize, PathBuf, Arc<Reel>, f32),
    Ahead(Vec<PathBuf>),
    Leave(usize),
    Stop,
}

pub enum News {
    Failed(String),
    Ahead(usize),
}

struct Job {
    deck: Option<usize>,
    dir: Option<PathBuf>,
    reel: Arc<Reel>,
    stems: Arc<Stems>,
    work: Work,
}

fn begin(deck: Option<usize>, path: &Path, reel: Arc<Reel>, at: f32) -> Option<Job> {
    let len = reel.length(RATE);
    let stems = Arc::new(Stems::new(len));
    let dir = folder(path);
    if dir.as_ref().is_some_and(|d| d.is_dir() && recall(d, &stems)) {
        reel.adopt(stems);
        return None;
    }
    let work = Work::new(len, (at as f64 * RATE) as usize);
    Some(Job { deck, dir, reel, stems, work })
}

fn labour(home: PathBuf, orders: Receiver<Order>, tell: impl Fn(News)) {
    let mut jobs: Vec<Job> = Vec::new();
    let mut ahead: Vec<PathBuf> = Vec::new();
    let mut network: Option<Network> = None;
    let mut turn = 0;
    loop {
        let idle = jobs.is_empty() && ahead.is_empty();
        let order = if idle { orders.recv_timeout(Duration::from_secs(120)) } else { orders.try_recv().map_err(|e| match e {
            std::sync::mpsc::TryRecvError::Empty => RecvTimeoutError::Timeout,
            std::sync::mpsc::TryRecvError::Disconnected => RecvTimeoutError::Disconnected,
        }) };
        match order {
            Ok(Order::Deck(d, path, reel, at)) => {
                jobs.retain(|j| j.deck != Some(d));
                if reel.stems().is_none() {
                    jobs.extend(begin(Some(d), &path, reel, at));
                    tell(News::Ahead(ahead.len()));
                }
                continue;
            }
            Ok(Order::Ahead(paths)) => {
                ahead.extend(paths);
                ahead.dedup();
                tell(News::Ahead(ahead.len()));
                continue;
            }
            Ok(Order::Leave(d)) => {
                jobs.retain(|j| j.deck != Some(d));
                continue;
            }
            Ok(Order::Stop) => {
                ahead.clear();
                jobs.retain(|j| j.deck.is_some());
                tell(News::Ahead(0));
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) if idle => {
                network = None;
                continue;
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        if jobs.is_empty() {
            let path = ahead.remove(0);
            let reel = (!cached(&path)).then(|| Decoder::try_from(File::open(&path).ok()?).ok()).flatten().and_then(Reel::read);
            if let Some(reel) = reel.filter(|r| r.seconds() < LONGEST) {
                jobs.extend(begin(None, &path, Arc::new(reel), 0.0));
            }
            tell(News::Ahead(ahead.len() + jobs.len()));
            continue;
        }
        if network.is_none() {
            match Network::open(&home) {
                Ok(n) => network = Some(n),
                Err(e) => {
                    jobs.clear();
                    ahead.clear();
                    tell(News::Failed(e));
                    continue;
                }
            }
        }
        let busy: Vec<usize> = (0..jobs.len()).filter(|&i| jobs[i].deck.is_some()).collect();
        turn += 1;
        let i = if busy.is_empty() { 0 } else { busy[turn % busy.len()] };
        let job = &mut jobs[i];
        match job.work.step(&job.reel, &job.stems, network.as_mut().unwrap()) {
            Ok(more) => {
                if job.deck.is_some() {
                    job.reel.adopt(job.stems.clone());
                }
                if !more {
                    let job = jobs.remove(i);
                    if let Some(dir) = job.dir {
                        store(&dir, &job.stems);
                    }
                }
                tell(News::Ahead(ahead.len() + jobs.iter().filter(|j| j.deck.is_none()).count()));
            }
            Err(e) => {
                jobs.remove(i);
                tell(News::Failed(e));
            }
        }
    }
}

pub fn hire(home: PathBuf, tell: impl Fn(News) + Send + 'static) -> Sender<Order> {
    let (tx, rx) = channel();
    std::thread::spawn(move || labour(home, rx, tell));
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Halves;

    impl Splitter for Halves {
        fn split(&mut self, mix: &[[f32; 2]]) -> Result<[Frames; PARTS], String> {
            let share = |k: f32| mix.iter().map(|f| f.map(|s| s * k)).collect::<Frames>();
            Ok([share(0.5), share(0.25), share(0.125), share(0.0), share(0.0), share(0.125)])
        }
    }

    fn wave(secs: f32, rate: u32) -> Reel {
        let n = (secs * rate as f32) as usize;
        Reel::synth((0..n).map(|i| [(i as f32 / rate as f32 * 700.0).sin() * 0.8, 0.1]).collect(), rate)
    }

    #[test]
    fn a_track_is_split_from_the_playhead_without_seams() {
        let reel = wave(21.0, 48000);
        let stems = Stems::new(reel.length(RATE));
        let mut work = Work::new(stems.len, (8.0 * RATE) as usize);
        assert!(work.step(&reel, &stems, &mut Halves).unwrap());
        assert!(stems.ready(8.0 * RATE) && !stems.ready(2.0 * RATE) && !stems.complete());
        while work.step(&reel, &stems, &mut Halves).unwrap() {}
        assert!(stems.complete() && work.heads.is_empty() && work.tails.is_empty());
        for i in (0..stems.len).step_by(997) {
            let want = reel.at_rate(i, RATE);
            let (vocals, drums) = (stems.frame(VOCALS, i as i64), stems.frame(DRUMS, i as i64));
            assert!((vocals[0] - want[0] * 0.5).abs() < 1e-3 && (drums[1] - 0.025).abs() < 1e-3, "{i}");
        }
        assert!((stems.peak(VOCALS, 1.0, 1.2).unwrap() - 0.4).abs() < 0.02);
    }

    #[test]
    fn stems_come_back_from_the_cache_and_old_ones_go() {
        let home = std::env::temp_dir().join(format!("needledrop-stems-{}", std::process::id()));
        let reel = wave(4.0, 44100);
        let stems = Stems::new(reel.length(RATE));
        while Work::new(stems.len, 0).step(&reel, &stems, &mut Halves).unwrap() {}
        store(&home.join("one"), &stems);
        let again = Stems::new(stems.len);
        assert!(recall(&home.join("one"), &again) && again.complete());
        let i = 100_000;
        assert!((again.frame(VOCALS, i)[0] - stems.frame(VOCALS, i)[0]).abs() < 1e-3);
        assert!(!recall(&home.join("none"), &Stems::new(stems.len)));
        std::thread::sleep(Duration::from_millis(20));
        store(&home.join("two"), &stems);
        trim(&home, 1);
        assert!(!home.join("one").exists() && home.join("two").exists());
        export(&stems, &home.join("out"), "Song").unwrap();
        assert!(home.join("out/Song - Instrumental.flac").is_file());
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_damaged_download_is_refused() {
        use std::net::TcpListener;
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let url: &'static str = format!("http://{}/x", door.local_addr().unwrap()).leak();
        std::thread::spawn(move || {
            let (mut s, _) = door.accept().unwrap();
            let _ = s.read(&mut [0; 2048]);
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nnope");
        });
        let to = std::env::temp_dir().join(format!("needledrop-need-{}", std::process::id()));
        let need = Need { url, sum: MODEL.sum, size: 4, file: "x" };
        assert!(fetch(&need, &to, 0, &|_| {}).unwrap_err().contains("damaged"));
        assert!(!to.exists() && !to.with_extension("part").exists());
    }

    #[test]
    #[ignore = "needs the downloaded model"]
    fn the_real_network_finds_the_bass() {
        let home = PathBuf::from(std::env::var("NEEDLEDROP_STEMS").unwrap());
        let mut network = Network::open(&home).unwrap();
        let mix: Frames = (0..SIZE).map(|i| [(i as f32 / 44100.0 * 60.0 * std::f32::consts::TAU).sin() * 0.4; 2]).collect();
        let started = std::time::Instant::now();
        (0..6).for_each(|_| drop(network.split(&mix).unwrap()));
        let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
        let lines: Vec<&str> = status.lines().filter(|l| l.starts_with("VmHWM") || l.starts_with("VmRSS")).collect();
        println!("memory {lines:?} {:.1} s", started.elapsed().as_secs_f32() / 6.0);
        let out = network.split(&mix).unwrap();
        let power = |f: &Frames| f.iter().map(|x| x[0] * x[0]).sum::<f32>();
        let all: Vec<f32> = out.iter().map(power).collect();
        println!("{all:?}");
        assert!(all[BASS] > all[VOCALS] * 10.0);
    }
}
