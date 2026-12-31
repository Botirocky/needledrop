use crate::deck::{DeckShared, Reel, Stop, Stream, Strip};
use crate::dsp::{Master, Shared};
use crate::groove::{Band, Groove};
use crate::radio::Live;
use rodio::cpal::traits::{DeviceTrait, HostTrait};
use rodio::cpal::{self, ErrorKind};
use rodio::{ChannelCount, Decoder, DeviceSinkBuilder, MixerDeviceSink, SampleRate, Source};
use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{channel, sync_channel, Receiver, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

struct Load {
    deck: usize,
    stream: Option<Stream>,
    play: bool,
    queued: bool,
    generation: u32,
}

pub const SLOTS: usize = 8;
const CHUNK: usize = 64;
type Chunk = [[f32; 2]; CHUNK];
type Kept = Arc<Mutex<[Option<(u32, Arc<Reel>)>; 2]>>;

struct Voice {
    reel: Arc<Reel>,
    at: f64,
    fade: f32,
    stopping: bool,
}

pub struct Rack {
    pub level: AtomicU32,
    pub duck: AtomicBool,
    pub blend: AtomicU32,
    pub sounding: [AtomicBool; SLOTS],
}

struct Monitor {
    chunks: Receiver<Chunk>,
    queue: VecDeque<[f32; 2]>,
    from: f64,
    rate: SampleRate,
    at: f64,
    primed: bool,
    right: Option<f32>,
}

impl Monitor {
    fn frame(&mut self) -> [f32; 2] {
        self.queue.extend(self.chunks.try_iter().flatten());
        let target = self.from * 0.04;
        if self.queue.len() as f64 > target * 4.0 {
            let extra = self.queue.len() - target as usize;
            self.queue.drain(..extra);
        }
        self.primed |= self.queue.len() as f64 >= target;
        if !self.primed || self.queue.len() < 2 {
            self.primed = false;
            return [0.0; 2];
        }
        let (a, b, t) = (self.queue[0], self.queue[1], self.at as f32);
        let drift = ((self.queue.len() as f64 - target) / target * 0.004).clamp(-0.004, 0.004);
        self.at += self.from / self.rate.get() as f64 * (1.0 + drift);
        while self.at >= 1.0 && !self.queue.is_empty() {
            self.at -= 1.0;
            self.queue.pop_front();
        }
        std::array::from_fn(|c| a[c] + (b[c] - a[c]) * t)
    }
}

impl Iterator for Monitor {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if let Some(r) = self.right.take() {
            return Some(r);
        }
        let [l, r] = self.frame();
        self.right = Some(r);
        Some(l)
    }
}

impl Source for Monitor {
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

pub struct Console {
    strips: [Strip; 2],
    master: Master,
    loads: Receiver<Load>,
    reels: Receiver<(usize, Arc<Reel>, u32)>,
    split: Arc<AtomicBool>,
    rack: Arc<Rack>,
    shots: Receiver<(usize, Option<Arc<Reel>>)>,
    voices: [Option<Voice>; SLOTS],
    duck: f32,
    band: Band,
    monitors: Receiver<Option<SyncSender<Chunk>>>,
    monitor: Option<SyncSender<Chunk>>,
    chunk: Chunk,
    filled: usize,
    trash: Sender<Stream>,
    rate: SampleRate,
    right: Option<f32>,
    tick: u32,
}

impl Iterator for Console {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if let Some(r) = self.right.take() {
            return Some(r);
        }
        if self.tick == 0 {
            while let Ok(l) = self.loads.try_recv() {
                let strip = &mut self.strips[l.deck];
                let waiting = strip.queue(None, 0);
                let old = if l.queued {
                    strip.queue(l.stream, l.generation)
                } else {
                    strip.swap(l.stream, l.play, l.generation)
                };
                for stream in [waiting, old].into_iter().flatten() {
                    let _ = self.trash.send(stream);
                }
            }
            while let Ok((deck, reel, generation)) = self.reels.try_recv() {
                self.strips[deck].give(reel, generation);
            }
            while let Ok((slot, shot)) = self.shots.try_recv() {
                match (shot, &mut self.voices[slot]) {
                    (Some(reel), voice) => *voice = Some(Voice { reel, at: 0.0, fade: 1.0, stopping: false }),
                    (None, Some(voice)) => voice.stopping = true,
                    _ => {}
                }
            }
            while let Ok(monitor) = self.monitors.try_recv() {
                self.monitor = monitor;
            }
            for strip in &mut self.strips {
                if let Some(old) = strip.spent.take() {
                    let _ = self.trash.send(old);
                }
            }
        }
        if self.tick == 0 {
            let strips = &self.strips;
            self.band.follow(|d| strips.get(d).map(|s| s.position()));
        }
        self.tick = (self.tick + 1) % 64;
        let (a, b) = (self.strips[0].run(), self.strips[1].run());
        let goal = if self.rack.duck.load(Ordering::Relaxed) { 0.22 } else { 1.0 };
        self.duck += (goal - self.duck) * 0.0004;
        let shots = self.sample();
        let band = self.band.run();
        let [mut l, mut r] = self.master.run(std::array::from_fn(|c| (a[c] + b[c] + band[c]) * self.duck + shots[c]));
        if self.monitor.is_some() {
            let blend = f32::from_bits(self.rack.blend.load(Ordering::Relaxed));
            let main = [l, r];
            self.chunk[self.filled] = std::array::from_fn(|c| {
                let cue: f32 = self.strips.iter().map(|s| s.phones[c]).sum();
                (cue * (1.0 - blend) * 0.7 + main[c] * blend).clamp(-1.0, 1.0)
            });
            self.filled = (self.filled + 1) % CHUNK;
            if self.filled == 0
                && let Some(out) = &self.monitor
            {
                let _ = out.try_send(self.chunk);
            }
        } else if self.split.load(Ordering::Relaxed) {
            r = (l + r) * 0.5;
            l = (self.strips.iter().flat_map(|s| s.phones).sum::<f32>() * 0.35).clamp(-1.0, 1.0);
        }
        self.right = Some(r);
        Some(l)
    }
}

impl Console {
    fn sample(&mut self) -> [f32; 2] {
        let level = f32::from_bits(self.rack.level.load(Ordering::Relaxed));
        let mut out = [0.0; 2];
        for (slot, lamp) in self.voices.iter_mut().zip(&self.rack.sounding) {
            let Some(voice) = slot else { continue };
            let s = voice.reel.sample(voice.at);
            out = std::array::from_fn(|c| out[c] + s[c] * voice.fade * level);
            voice.at += voice.reel.step(self.rate.get() as f64);
            if voice.stopping {
                voice.fade -= 0.002;
            }
            let on = voice.fade > 0.0 && voice.at < voice.reel.len() as f64;
            lamp.store(on, Ordering::Relaxed);
            if !on {
                *slot = None;
            }
        }
        out
    }
}

impl Source for Console {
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

struct Recording {
    path: PathBuf,
    thread: JoinHandle<std::io::Result<()>>,
}

type Failed = Box<dyn FnMut(cpal::Error) + Send>;

fn find(name: &str) -> Result<cpal::Device, String> {
    let same = |d: &cpal::Device| d.description().is_ok_and(|t| t.name() == name);
    let mut all = cpal::default_host().output_devices().map_err(|e| e.to_string())?;
    all.find(same).ok_or(format!("{name} is not connected"))
}

fn standard() -> Option<cpal::Device> {
    #[cfg(target_os = "linux")]
    if let Ok(host) = cpal::host_from_id(cpal::HostId::Alsa) {
        return host.default_output_device();
    }
    cpal::default_host().default_output_device()
}

pub fn outputs() -> Vec<String> {
    let all = cpal::default_host().output_devices().into_iter().flatten();
    let mut names: Vec<String> = all.filter_map(|d| Some(d.description().ok()?.name().to_string())).collect();
    names.sort();
    names.dedup();
    names
}

fn speaker(name: Option<&str>, lost: &Arc<AtomicBool>) -> Result<MixerDeviceSink, String> {
    let device = match name {
        Some(name) => find(name)?,
        None => standard().ok_or("nothing found")?,
    };
    let watch = |lost: Arc<AtomicBool>| -> Failed {
        Box::new(move |e: cpal::Error| {
            if matches!(e.kind(), ErrorKind::DeviceNotAvailable | ErrorKind::StreamInvalidated) {
                lost.store(true, Ordering::Relaxed);
            }
        })
    };
    let build = || DeviceSinkBuilder::from_device(device.clone()).map(|b| b.with_error_callback(watch(lost.clone())));
    let small = name.map(|_| build().and_then(|b| b.with_buffer_size(cpal::BufferSize::Fixed(1024)).open_stream()));
    let mut sink = match small {
        Some(Ok(sink)) => sink,
        _ => build()
            .and_then(|b| b.open_stream())
            .or_else(|_| {
                let flag = lost.clone();
                let note = move |e: cpal::Error| {
                    if matches!(e.kind(), ErrorKind::DeviceNotAvailable | ErrorKind::StreamInvalidated) {
                        flag.store(true, Ordering::Relaxed);
                    }
                };
                DeviceSinkBuilder::from_device(device.clone())?.with_error_callback(note).open_sink_or_fallback()
            })
            .map_err(|e| e.to_string())?,
    };
    sink.log_on_drop(false);
    Ok(sink)
}

pub struct Engine {
    _device: Option<MixerDeviceSink>,
    phones: Option<MixerDeviceSink>,
    phones_lost: Arc<AtomicBool>,
    monitors: Sender<Option<SyncSender<Chunk>>>,
    shots: Sender<(usize, Option<Arc<Reel>>)>,
    pub rack: Arc<Rack>,
    pub groove: Arc<Groove>,
    lost: Arc<AtomicBool>,
    loads: Sender<Load>,
    reels: Sender<(usize, Arc<Reel>, u32)>,
    pub split: Arc<AtomicBool>,
    trash: Receiver<Stream>,
    generation: [u32; 2],
    issued: [u32; 2],
    recording: Option<Recording>,
    kept: Kept,
    pub decks: [Arc<DeckShared>; 2],
    pub shared: Arc<Shared>,
}

impl Engine {
    pub fn new(output: Option<&str>) -> Result<Self, String> {
        let lost = Arc::new(AtomicBool::new(false));
        let device = speaker(output, &lost).map_err(|e| format!("No audio output, connect one and press play ({e})"))?;
        let (mut engine, console) = Self::offline(device.config().sample_rate());
        device.mixer().add(console);
        engine._device = Some(device);
        engine.lost = lost;
        Ok(engine)
    }

    pub fn headphones(&mut self, name: Option<&str>) -> Result<(), String> {
        let _ = self.monitors.send(None);
        self.phones = None;
        self.phones_lost.store(false, Ordering::Relaxed);
        let Some(name) = name else { return Ok(()) };
        let device = speaker(Some(name), &self.phones_lost).map_err(|e| format!("Cannot use the headphone output: {e}"))?;
        let monitor = self.monitor(device.config().sample_rate());
        device.mixer().add(monitor);
        self.phones = Some(device);
        Ok(())
    }

    fn monitor(&self, rate: SampleRate) -> Monitor {
        let (tx, chunks) = sync_channel(256);
        let _ = self.monitors.send(Some(tx));
        let from = self.shared.rate.load(Ordering::Relaxed) as f64;
        Monitor { chunks, queue: VecDeque::with_capacity(32768), from, rate, at: 0.0, primed: false, right: None }
    }

    pub fn phones_open(&self) -> bool {
        self.phones.is_some()
    }

    pub fn phones_lost(&self) -> bool {
        self.phones_lost.swap(false, Ordering::Relaxed)
    }

    pub fn shoot(&self, slot: usize, reel: Option<Arc<Reel>>) {
        let _ = self.shots.send((slot, reel));
    }

    pub fn offline(rate: SampleRate) -> (Self, Console) {
        let shared = Shared::new();
        let decks = [DeckShared::new(), DeckShared::new()];
        let (loads, load_rx) = channel();
        let (reels, reel_rx) = channel();
        let split = Arc::new(AtomicBool::new(false));
        let (trash_tx, trash) = channel();
        let (shots, shot_rx) = channel();
        let (monitors, monitor_rx) = channel();
        let rack = Arc::new(Rack {
            level: AtomicU32::new(0.8f32.to_bits()),
            duck: AtomicBool::new(false),
            blend: AtomicU32::new(0),
            sounding: Default::default(),
        });
        let groove = Arc::new(Groove::default());
        let console = Console {
            strips: decks.clone().map(|d| Strip::new(d, rate.get())),
            master: Master::new(shared.clone(), rate.get()),
            loads: load_rx,
            reels: reel_rx,
            split: split.clone(),
            rack: rack.clone(),
            shots: shot_rx,
            voices: Default::default(),
            duck: 1.0,
            band: Band::new(groove.clone(), rate.get()),
            monitors: monitor_rx,
            monitor: None,
            chunk: [[0.0; 2]; CHUNK],
            filled: 0,
            trash: trash_tx,
            rate,
            right: None,
            tick: 0,
        };
        let engine = Self {
            _device: None,
            phones: None,
            phones_lost: Default::default(),
            monitors,
            shots,
            rack,
            groove,
            lost: Default::default(),
            loads,
            reels,
            split,
            trash,
            generation: [0; 2],
            issued: [0; 2],
            recording: None,
            kept: Default::default(),
            decks,
            shared,
        };
        (engine, console)
    }

    fn open(path: &Path, gain: f32) -> Result<(Stream, Option<Duration>), String> {
        let file = File::open(path).map_err(|e| format!("Cannot open file: {e}"))?;
        let decoder = Decoder::try_from(file).map_err(|e| format!("Cannot play file: {e}"))?;
        let duration = decoder.total_duration();
        Ok((Stream::new(decoder).with_gain(gain), duration))
    }

    pub fn load(&mut self, deck: usize, path: &Path, gain: f32, autoplay: bool) -> Result<Option<Duration>, String> {
        let (stream, duration) = Self::open(path, gain)?;
        self.swap(deck, Some(stream), autoplay);
        Ok(duration)
    }

    pub fn reel(&self, deck: usize, path: PathBuf, wake: impl FnOnce() + Send + 'static) {
        let (reels, kept, generation) = (self.reels.clone(), self.kept.clone(), self.generation[deck]);
        std::thread::spawn(move || {
            let reel = File::open(path).ok().and_then(|f| Decoder::try_from(f).ok()).and_then(Reel::read);
            if let Some(reel) = reel {
                let reel = Arc::new(reel);
                if let Ok(mut kept) = kept.lock()
                    && kept[deck].as_ref().is_none_or(|k| k.0 < generation)
                {
                    kept[deck] = Some((generation, reel.clone()));
                }
                let _ = reels.send((deck, reel, generation));
                wake();
            }
        });
    }

    pub fn grab(&self, deck: usize, from: f32, secs: f32) -> Option<Reel> {
        self.kept(deck)?.cut(from, secs, self.decks[deck].levels())
    }

    pub fn kept(&self, deck: usize) -> Option<Arc<Reel>> {
        Some(self.kept.lock().ok()?[deck].as_ref().filter(|k| k.0 == self.generation[deck])?.1.clone())
    }

    pub fn double(&self, from: usize) -> bool {
        let Some(reel) = self.kept(from) else { return false };
        let (to, generation) = (1 - from, self.generation[1 - from]);
        if let Ok(mut kept) = self.kept.lock() {
            kept[to] = Some((generation, reel.clone()));
        }
        self.reels.send((to, reel, generation)).is_ok()
    }

    pub fn broadcast(&mut self, deck: usize, live: Live) {
        self.swap(deck, Some(Stream::new(live)), true);
    }

    pub fn scratchable(&self, deck: usize) -> bool {
        self.ready(deck) && self.decks[deck].ready.load(Ordering::Acquire)
    }

    pub fn stop(&self, deck: usize, how: Stop) {
        if self.scratchable(deck) {
            self.decks[deck].stop(Some(how));
        } else {
            self.play(deck, false);
        }
    }

    pub fn preload(&mut self, deck: usize, path: &Path, gain: f32) -> Result<u32, String> {
        let (stream, _) = Self::open(path, gain)?;
        Ok(self.enqueue(deck, Some(stream)))
    }

    pub fn cancel_preload(&mut self, deck: usize) {
        self.enqueue(deck, None);
    }

    fn enqueue(&mut self, deck: usize, stream: Option<Stream>) -> u32 {
        self.trash.try_iter().for_each(drop);
        self.issued[deck] += 1;
        let generation = self.issued[deck];
        let _ = self.loads.send(Load { deck, stream, play: false, queued: true, generation });
        generation
    }

    pub fn adopt(&mut self, deck: usize, generation: u32) -> bool {
        let moved = self.decks[deck].generation.load(Ordering::Acquire) == generation;
        if moved {
            self.generation[deck] = generation;
        }
        moved
    }

    pub fn eject(&mut self, deck: usize) {
        self.swap(deck, None, false);
    }

    fn swap(&mut self, deck: usize, stream: Option<Stream>, play: bool) {
        self.trash.try_iter().for_each(drop);
        self.issued[deck] += 1;
        self.generation[deck] = self.issued[deck];
        if let Ok(mut kept) = self.kept.lock() {
            kept[deck] = None;
        }
        self.decks[deck].cancel_seek();
        self.decks[deck].playing.store(false, Ordering::Relaxed);
        let _ = self.loads.send(Load { deck, stream, play, queued: false, generation: self.generation[deck] });
    }

    fn ready(&self, deck: usize) -> bool {
        self.decks[deck].generation.load(Ordering::Acquire) == self.generation[deck]
    }

    pub fn playing(&self, deck: usize) -> bool {
        self.decks[deck].playing.load(Ordering::Relaxed)
    }

    pub fn play(&self, deck: usize, on: bool) {
        if on && self.finished(deck) {
            self.seek(deck, 0.0);
        }
        self.decks[deck].stop(None);
        self.decks[deck].playing.store(on, Ordering::Relaxed);
    }

    pub fn finished(&self, deck: usize) -> bool {
        self.ready(deck) && self.decks[deck].ended.load(Ordering::Acquire)
    }

    pub fn position(&self, deck: usize) -> f32 {
        if self.ready(deck) { self.decks[deck].position() } else { 0.0 }
    }

    pub fn seek(&self, deck: usize, secs: f32) {
        self.decks[deck].ended.store(false, Ordering::Relaxed);
        self.decks[deck].request_seek(secs);
    }

    pub fn lost(&self) -> bool {
        self.lost.load(Ordering::Relaxed)
    }

    pub fn recording(&self) -> bool {
        self.recording.is_some()
    }

    pub fn record(&mut self, path: PathBuf) -> Result<(), String> {
        let file = File::create(&path).map_err(|e| format!("Cannot record to {}: {e}", path.display()))?;
        let rate = self.shared.rate.load(Ordering::Relaxed);
        let (tx, rx) = channel();
        let flac = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("flac"));
        let thread = std::thread::spawn(move || if flac { write_flac(file, rate, rx) } else { write_wav(file, rate, rx) });
        *self.shared.recorder.lock().unwrap() = Some(tx);
        self.recording = Some(Recording { path, thread });
        Ok(())
    }

    pub fn stop_recording(&mut self) -> Option<Result<PathBuf, String>> {
        let rec = self.recording.take()?;
        *self.shared.recorder.lock().unwrap() = None;
        Some(match rec.thread.join() {
            Ok(Ok(())) => Ok(rec.path),
            Ok(Err(e)) => Err(format!("Recording failed: {e}")),
            Err(_) => Err("Recording failed".into()),
        })
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop_recording();
    }
}

pub fn write_flac(file: File, rate: u32, rx: Receiver<Vec<[f32; 2]>>) -> std::io::Result<()> {
    use flacenc::bitsink::ByteSink;
    use flacenc::component::{BitRepr, StreamInfo};
    use flacenc::error::Verify;
    use flacenc::source::{Fill, FrameBuf};
    const BLOCK: usize = 4096;
    let odd = |e: String| std::io::Error::other(e);
    let config = flacenc::config::Encoder::default().into_verified().map_err(|e| odd(e.1.to_string()))?;
    let mut info = StreamInfo::new(rate as usize, 2, 16).map_err(|e| odd(e.to_string()))?;
    let mut out = BufWriter::new(file);
    let header = |info: &StreamInfo| {
        let mut sink = ByteSink::new();
        info.write(&mut sink).map_err(|e| odd(e.to_string()))?;
        let mut bytes = [b"fLaC\x80\0\0\x22", sink.as_slice()].concat();
        bytes.copy_within(10..12, 8);
        Ok::<_, std::io::Error>(bytes)
    };
    out.write_all(&header(&info)?)?;
    let mut waiting: Vec<i32> = Vec::new();
    let mut number = 0;
    let mut write = |samples: &[i32], out: &mut BufWriter<File>| -> std::io::Result<()> {
        let mut block = FrameBuf::with_size(2, samples.len() / 2).map_err(|e| odd(e.to_string()))?;
        block.fill_interleaved(samples).map_err(|e| odd(e.to_string()))?;
        let frame = flacenc::encode_fixed_size_frame(&config, &block, number, &info).map_err(|e| odd(e.to_string()))?;
        info.update_frame_info(&frame);
        number += 1;
        let mut sink = ByteSink::new();
        frame.write(&mut sink).map_err(|e| odd(e.to_string()))?;
        out.write_all(sink.as_slice())
    };
    for part in rx {
        waiting.extend(part.iter().flatten().map(|s| (s.clamp(-1.0, 1.0) * 32767.0) as i32));
        while waiting.len() >= BLOCK * 2 {
            let rest = waiting.split_off(BLOCK * 2);
            write(&waiting, &mut out)?;
            waiting = rest;
        }
    }
    if waiting.len() >= 64 {
        write(&waiting, &mut out)?;
    }
    out.seek(SeekFrom::Start(0))?;
    out.write_all(&header(&info)?)?;
    out.flush()
}

fn write_wav(file: File, rate: u32, rx: Receiver<Vec<[f32; 2]>>) -> std::io::Result<()> {
    let mut out = BufWriter::new(file);
    let header = |bytes: u32| {
        let mut h = Vec::with_capacity(44);
        h.extend(b"RIFF");
        h.extend((36 + bytes).to_le_bytes());
        h.extend(b"WAVEfmt ");
        h.extend(16u32.to_le_bytes());
        h.extend(1u16.to_le_bytes());
        h.extend(2u16.to_le_bytes());
        h.extend(rate.to_le_bytes());
        h.extend((rate * 4).to_le_bytes());
        h.extend(4u16.to_le_bytes());
        h.extend(16u16.to_le_bytes());
        h.extend(b"data");
        h.extend(bytes.to_le_bytes());
        h
    };
    out.write_all(&header(0))?;
    let mut bytes = 0u32;
    for block in rx {
        if bytes > u32::MAX - 100_000 {
            break;
        }
        for s in block.iter().flatten() {
            out.write_all(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes())?;
            bytes += 2;
        }
    }
    out.seek(SeekFrom::Start(0))?;
    out.write_all(&header(bytes))?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deck::Param;

    fn tone(path: &Path, hz: f32, secs: f32) {
        let (tx, rx) = channel();
        let block = (0..(48000.0 * secs) as usize)
            .map(|i| [(std::f32::consts::TAU * hz * i as f32 / 48000.0).sin() * 0.3; 2])
            .collect();
        tx.send(block).unwrap();
        drop(tx);
        write_wav(File::create(path).unwrap(), 48000, rx).unwrap();
    }

    fn strength(out: &[f32], hz: f32) -> f32 {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, s) in out.iter().step_by(2).enumerate() {
            let (sin, cos) = (std::f32::consts::TAU * hz * i as f32 / 48000.0).sin_cos();
            re += s * cos;
            im += s * sin;
        }
        (re * re + im * im).sqrt() * 4.0 / out.len() as f32
    }

    #[test]
    fn queued_track_follows_without_a_gap() {
        let dir = std::env::temp_dir().join(format!("needledrop-gap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.wav"), dir.join("b.wav"));
        tone(&a, 500.0, 1.0);
        tone(&b, 500.0, 1.0);
        let (mut engine, mut console) = Engine::offline(SampleRate::new(48000).unwrap());
        engine.shared.set_volume(1.0);
        engine.decks[0].set(Param::ReplayGain, 1.0);
        engine.load(0, &a, 0.0, true).unwrap();
        let next = engine.preload(0, &b, -6.0206).unwrap();
        let mut pull = |n: usize| console.by_ref().take(n * 2).collect::<Vec<f32>>();
        pull(24000);
        assert!(!engine.adopt(0, next));
        let seam = pull(24480);
        let longest = seam.iter().step_by(2).fold((0, 0), |(run, top): (usize, usize), s| {
            let run = if s.abs() < 1e-4 { run + 1 } else { 0 };
            (run, top.max(run))
        });
        assert!(longest.1 < 12, "{}", longest.1);
        assert!(engine.adopt(0, next) && engine.playing(0) && engine.position(0) < 0.05);
        pull(4800);
        assert!((strength(&pull(9600), 500.0) - 0.15).abs() < 0.01);

        let next = engine.preload(0, &a, 0.0).unwrap();
        engine.cancel_preload(0);
        pull(48000);
        assert!(!engine.adopt(0, next) && engine.finished(0));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn flac_recordings_hold_the_same_sound() {
        let path = std::env::temp_dir().join(format!("needledrop-{}.flac", std::process::id()));
        let (tx, rx) = channel();
        let wave = |i: usize| (std::f32::consts::TAU * 500.0 * i as f32 / 48000.0).sin() * 0.3;
        for from in (0..100_000).step_by(1000) {
            tx.send((from..from + 1000).map(|i| [wave(i), -wave(i)]).collect()).unwrap();
        }
        drop(tx);
        write_flac(File::create(&path).unwrap(), 48000, rx).unwrap();
        let back = Decoder::try_from(File::open(&path).unwrap()).unwrap();
        assert!((back.total_duration().unwrap().as_secs_f32() - 100_000.0 / 48000.0).abs() < 0.001);
        let back: Vec<f32> = back.collect();
        assert_eq!(back.len(), 200_000);
        assert!(back.chunks(2).enumerate().all(|(i, f)| (f[0] - wave(i)).abs() < 1e-4 && (f[1] + wave(i)).abs() < 1e-4));
        assert!(std::fs::metadata(&path).unwrap().len() < 300_000);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn samples_ducking_and_headphones_are_separate_paths() {
        let dir = std::env::temp_dir().join(format!("needledrop-rack-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.wav");
        tone(&a, 500.0, 6.0);
        let (mut engine, mut console) = Engine::offline(SampleRate::new(48000).unwrap());
        engine.shared.set_volume(1.0);
        engine.load(0, &a, 0.0, true).unwrap();
        engine.decks[0].set(Param::Fader, 0.0);
        engine.decks[0].set(Param::Listen, 1.0);
        let mut phones = engine.monitor(SampleRate::new(44100).unwrap());
        let mut heard = Vec::new();
        let mut main = Vec::new();
        for _ in 0..100 {
            main.extend(console.by_ref().take(960));
            heard.extend(phones.by_ref().take(882));
        }
        assert!(strength(&main[48000..], 500.0) < 0.001);
        let tail = &heard[44100..];
        let gaps = tail.chunks(200).filter(|c| c.iter().all(|s| s.abs() < 1e-3)).count();
        assert!(gaps == 0 && tail.iter().any(|s| s.abs() > 0.18), "{gaps}");

        engine.decks[0].set(Param::Fader, 1.0);
        engine.rack.duck.store(true, Ordering::Relaxed);
        let mut pull = |n: usize| console.by_ref().take(n * 2).collect::<Vec<f32>>();
        pull(48000);
        assert!((strength(&pull(9600), 500.0) - 0.3 * 0.22).abs() < 0.01);
        let beep = (0..96000).map(|i| [(std::f32::consts::TAU * 2000.0 * i as f32 / 48000.0).sin() * 0.5; 2]).collect();
        engine.shoot(3, Some(Arc::new(Reel::synth(beep, 48000))));
        pull(960);
        assert!((strength(&pull(9600), 2000.0) - 0.4).abs() < 0.02);
        assert!(engine.rack.sounding[3].load(Ordering::Relaxed));
        engine.shoot(3, None);
        pull(4800);
        assert!(!engine.rack.sounding[3].load(Ordering::Relaxed) && strength(&pull(9600), 2000.0) < 0.001);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn two_decks_mix_seek_end_and_record() {
        let dir = std::env::temp_dir().join(format!("needledrop-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b, mix) = (dir.join("a.wav"), dir.join("b.wav"), dir.join("mix.wav"));
        tone(&a, 500.0, 3.0);
        tone(&b, 2000.0, 3.0);
        let (mut engine, mut console) = Engine::offline(SampleRate::new(48000).unwrap());
        engine.shared.set_volume(1.0);
        engine.load(0, &a, 0.0, true).unwrap();
        engine.load(1, &b, 0.0, true).unwrap();
        engine.record(mix.clone()).unwrap();
        let mut pull = |n: usize| console.by_ref().take(n * 2).collect::<Vec<f32>>();
        pull(24000);
        let both = pull(9600);
        assert!((strength(&both, 500.0) - 0.3).abs() < 0.02 && (strength(&both, 2000.0) - 0.3).abs() < 0.02);
        assert!((engine.position(0) - 0.7).abs() < 0.01, "{}", engine.position(0));

        engine.decks[1].set(Param::Cross, 0.0);
        pull(9600);
        let only = pull(9600);
        assert!(strength(&only, 2000.0) < 0.001 && strength(&only, 500.0) > 0.28);

        engine.seek(0, 2.8);
        assert!((engine.position(0) - 2.8).abs() < 0.001);
        pull(48000 * 3);
        assert!(engine.finished(0) && !engine.playing(0));
        engine.play(0, true);
        pull(4800);
        assert!(engine.position(0) < 0.2 && engine.playing(0));

        assert_eq!(engine.stop_recording().unwrap().unwrap(), mix);
        let taped = Decoder::try_from(File::open(&mix).unwrap()).unwrap().count() / 2;
        assert!(taped > 48000 * 3 && taped < 48000 * 5, "{taped}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
