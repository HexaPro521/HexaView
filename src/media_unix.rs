//! Sound and video on Linux and macOS. FFmpeg decodes if it is installed; without it, common
//! audio formats are still played by a built-in decoder.
//!
//! One thread per player starts the decoders and starts them again after a seek. They fill short
//! queues. The sound card empties the audio queue and so drives the clock that pictures follow.
//! Without a sound card or without sound, a timer does the same.
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use eframe::egui::{self, ColorImage};
use image::RgbaImage;
use std::collections::VecDeque;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub const INSTALL: &str = if cfg!(target_os = "macos") { "Install it with: brew install ffmpeg" } else { "Install the package \"ffmpeg\" with your package manager." };

// ---------------------------------------------------------------- FFmpeg
fn tool(name: &str) -> Option<Command> {
    // Apps started from Finder do not see the folder that Homebrew installs to.
    let path = std::env::var_os("PATH").unwrap_or_default();
    let exe = std::env::split_paths(&path).chain(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from)).filter(|d| d.is_absolute()).map(|d| d.join(name)).find(|p| p.is_file())?;
    let mut c = Command::new(exe);
    c.args(["-v", "error"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    Some(c)
}
pub fn available() -> bool { tool("ffmpeg").is_some() && tool("ffprobe").is_some() }
/// Names the input so that a playlist posing as a video cannot reach the network.
fn input(c: &mut Command, path: &Path) {
    let mut p = std::ffi::OsString::from("file:");
    p.push(path);
    c.args(["-protocol_whitelist", "file,pipe", "-i"]).arg(p);
}
#[derive(Default, Clone)]
struct Probe { duration: f64, video: Option<((u32, u32), f64)>, audio: bool, cover: bool, tags: Vec<(String, String)> }
fn probe(path: &Path) -> Option<Probe> {
    let mut c = tool("ffprobe")?;
    c.args(["-show_format", "-show_streams", "-of", "json"]);
    input(&mut c, path);
    let j: serde_json::Value = serde_json::from_slice(&c.output().ok()?.stdout).ok()?;
    let f = &j["format"];
    let number = |v: &serde_json::Value| v.as_str().and_then(|s| s.parse::<f64>().ok());
    let mut p = Probe { duration: number(&f["duration"]).unwrap_or(0.0), ..Default::default() };
    // Ogg keeps its tags on the stream.
    let mut tags = vec![&f["tags"]];
    for s in j["streams"].as_array()? {
        match s["codec_type"].as_str() {
            Some("audio") => { if !p.audio { tags.push(&s["tags"]) } p.audio = true }
            Some("video") if s["disposition"]["attached_pic"] == 1 => p.cover = true,
            Some("video") if p.video.is_none() => {
                let ratio = |k: &str, by: char| s[k].as_str().and_then(|r| { let (a, b) = r.split_once(by)?; let v = a.parse::<f64>().ok()? / b.parse::<f64>().ok()?; (v.is_finite() && v > 0.0).then_some(v) });
                let (w, h) = (s["width"].as_f64()? * ratio("sample_aspect_ratio", ':').unwrap_or(1.0), s["height"].as_f64()?);
                let turn = s["side_data_list"].as_array().and_then(|l| l.iter().find_map(|d| d["rotation"].as_f64())).unwrap_or(0.0);
                let (w, h) = if turn.abs() as i64 % 180 == 90 { (h, w) } else { (w, h) };
                if w < 1.0 || h < 1.0 { continue }
                p.video = Some(((w.round() as u32, h.round() as u32), ratio("avg_frame_rate", '/').or(ratio("r_frame_rate", '/')).unwrap_or(25.0).clamp(1.0, 60.0)));
            }
            _ => {}
        }
    }
    let tag = |k: &str| tags.iter().filter_map(|t| t.as_object()).flatten().find(|(n, _)| n.eq_ignore_ascii_case(k)).and_then(|(_, v)| v.as_str()).filter(|s| !s.trim().is_empty());
    for (k, label) in [("title", "Title"), ("artist", "Artist"), ("album", "Album"), ("date", "Year")] { if let Some(v) = tag(k) { p.tags.push((label.into(), v.into())) } }
    if let Some(b) = number(&f["bit_rate"]) { p.tags.push(("Total bitrate".into(), format!("{:.0} kbit/s", b / 1000.0))) }
    Some(p)
}
/// Title, artist and so on.
pub fn tags(path: &Path) -> Vec<(String, String)> { probe(path).map(|p| p.tags).unwrap_or_default() }
fn grab(path: &Path, before: &[&str], after: &[&str]) -> Option<RgbaImage> {
    let mut c = tool("ffmpeg")?;
    c.args(before);
    input(&mut c, path);
    let o = c.args(after).args(["-frames:v", "1", "-c:v", "png", "-f", "image2pipe", "-"]).output().ok()?;
    image::load_from_memory(&o.stdout).ok().map(|i| i.into_rgba8())
}
/// The first good picture of a video, or a still picture in a format FFmpeg knows. 0 keeps the size.
pub fn still(path: &Path, size: u32) -> Option<RgbaImage> {
    if size == 0 { return grab(path, &[], &[]) }
    let fit = format!("scale={size}:{size}:force_original_aspect_ratio=decrease");
    grab(path, &["-ss", "1"], &["-vf", &fit]).or_else(|| grab(path, &[], &["-vf", &fit]))
}
/// The cover inside an audio file.
pub fn cover(path: &Path) -> Option<RgbaImage> { if probe(path)?.cover { grab(path, &[], &["-map", "0:v:0"]) } else { None } }

// ---------------------------------------------------------------- the built-in decoder
struct Simple { format: Box<dyn symphonia::core::formats::FormatReader>, dec: Box<dyn symphonia::core::codecs::audio::AudioDecoder>, id: u32, duration: f64 }
fn simple(path: &Path) -> Result<Simple, String> {
    use symphonia::core::{formats::{TrackType, probe::Hint}, io::MediaSourceStream};
    let mut hint = Hint::new();
    hint.with_extension(&crate::doc::ext(path));
    let s = MediaSourceStream::new(Box::new(std::fs::File::open(path).map_err(|e| e.to_string())?), Default::default());
    let format = symphonia::default::get_probe().probe(&hint, s, Default::default(), Default::default()).map_err(|e| e.to_string())?;
    let t = format.default_track(TrackType::Audio).ok_or("no sound found")?;
    let codec = t.codec_params.as_ref().and_then(|c| c.audio()).ok_or("no sound found")?;
    let dec = symphonia::default::get_codecs().make_audio_decoder(codec, &Default::default()).map_err(|e| e.to_string())?;
    let (id, duration) = (t.id, t.time_base.zip(t.duration).and_then(|(b, d)| b.calc_duration(d)).map_or(0.0, |t| t.as_secs_f64()));
    Ok(Simple { format, dec, id, duration })
}

// ---------------------------------------------------------------- the player
#[derive(Default)]
struct State {
    /// Counts seeks. Decoders of an earlier count stop.
    turn: u64, started: u64,
    /// Which sound output (or timer) may move the clock.
    driver: u64,
    playing: bool, looped: bool, again: bool, closed: bool, lost: bool,
    error: Option<String>,
    pos: f64, rate: f64, volume: f32, duration: f64,
    video: Option<((u32, u32), f64)>, sound: bool, ffmpeg: bool,
    audio: VecDeque<f32>, audio_done: bool, audio_rate: u32,
    frames: VecDeque<(f64, ColorImage)>, video_done: bool, arrived: bool, shown: bool,
}
struct Core { state: Mutex<State>, bell: Condvar, path: PathBuf, ctx: egui::Context }
pub struct Player(Arc<Core>);

impl State {
    fn seek(&mut self, to: f64) {
        self.pos = if self.duration > 0.0 { to.clamp(0.0, self.duration) } else { to.max(0.0) };
        self.turn += 1;
        self.audio.clear();
        self.frames.clear();
        (self.audio_done, self.video_done) = (!self.sound, self.video.is_none());
        (self.arrived, self.shown) = (false, false);
    }
    /// Fills `out` (stereo) and moves the clock by its length.
    fn fill(&mut self, out: &mut [f32], rate: u32) {
        out.fill(0.0);
        if !self.playing || !self.arrived && !self.video_done { return }
        if !self.audio_done && self.audio.len() < out.len() { return }
        let n = self.audio.len().min(out.len());
        for (o, a) in out.iter_mut().zip(self.audio.drain(..n)) { *o = a * self.volume }
        self.pos += out.len() as f64 / 2.0 / rate as f64 * self.rate;
        let empty = self.audio_done && self.audio.is_empty() && self.video_done && self.frames.is_empty();
        if self.duration > 0.0 && self.pos >= self.duration || self.duration <= 0.0 && empty {
            if self.duration <= 0.0 { self.duration = self.pos }
            self.pos = self.duration;
            self.playing = false;
            self.again = self.looped;
        }
    }
}
impl Core {
    fn lock(&self) -> MutexGuard<'_, State> { self.state.lock().unwrap_or_else(|e| e.into_inner()) }
    /// Waits until a queue has room. False if this decoder is no longer wanted.
    fn room(&self, turn: u64, full: impl Fn(&State) -> bool) -> Option<MutexGuard<'_, State>> {
        let s = self.bell.wait_while(self.lock(), |s| !s.closed && s.turn == turn && full(s)).unwrap_or_else(|e| e.into_inner());
        (!s.closed && s.turn == turn).then_some(s)
    }
    fn push_audio(&self, turn: u64, a: impl Iterator<Item = f32>) -> bool {
        self.room(turn, |s| s.audio.len() > s.audio_rate as usize).map(|mut s| s.audio.extend(a)).is_some()
    }
    /// A sound card or timer asks for the next piece.
    fn pull(&self, driver: u64, out: &mut [f32], rate: u32) -> bool {
        let mut s = self.lock();
        if s.closed || s.driver != driver { out.fill(0.0); return false }
        let was = s.playing;
        s.fill(out, rate);
        if was && !s.playing { self.ctx.request_repaint() }
        self.bell.notify_all();
        true
    }
    fn audio(&self, turn: u64) {
        let (pos, rate, out, ffmpeg) = { let s = self.lock(); (s.pos, s.rate, s.audio_rate, s.ffmpeg) };
        let r = if ffmpeg { self.audio_ffmpeg(turn, pos, rate, out) } else { self.audio_simple(turn, pos, rate, out) };
        let mut s = self.lock();
        if s.turn != turn { return }
        s.audio_done = true;
        if r == Some(0) && pos == 0.0 && s.video.is_none() { s.error = Some("This file cannot be played: it is damaged or its codec is not supported.".into()); self.ctx.request_repaint() }
        self.bell.notify_all();
    }
    /// Returns how much was decoded, or None if it was told to stop.
    fn audio_ffmpeg(&self, turn: u64, pos: f64, rate: f64, out: u32) -> Option<usize> {
        let mut c = tool("ffmpeg")?;
        c.args(["-ss", &pos.to_string()]);
        input(&mut c, &self.path);
        // One tempo filter goes down to half speed only.
        let tempo = if rate < 0.5 { format!("atempo=0.5,atempo={}", rate * 2.0) } else { format!("atempo={rate}") };
        c.args(["-map", "0:a:0", "-vn", "-af", &tempo, "-f", "f32le", "-ac", "2", "-ar", &out.to_string(), "-"]);
        let mut child = c.spawn().ok()?;
        let mut pipe = child.stdout.take().unwrap();
        let (mut b, mut n, mut on) = (vec![0u8; 16384], 0, true);
        while on {
            let k = read_full(&mut pipe, &mut b);
            if k < 8 { break }
            n += k;
            on = self.push_audio(turn, b[..k & !7].chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())));
        }
        let _ = child.kill();
        let _ = child.wait();
        on.then_some(n)
    }
    fn audio_simple(&self, turn: u64, pos: f64, rate: f64, out: u32) -> Option<usize> {
        use symphonia::core::{errors::Error, formats::{SeekMode, SeekTo}, units::Time};
        let Ok(mut d) = simple(&self.path) else { return Some(0) };
        // Seeking stops at the packet before the wanted time; `early` is the rest of the way.
        let mut early = 0.0;
        if pos > 0.0 && let Some(time) = Time::try_from_secs_f64(pos) {
            let Ok(to) = d.format.seek(SeekMode::Accurate, SeekTo::Time { time, track_id: Some(d.id) }) else { return Some(1) };
            d.dec.reset();
            let base = d.format.tracks().iter().find(|t| t.id == d.id).and_then(|t| t.time_base);
            if let Some(t) = base.and_then(|b| b.calc_time(to.actual_ts)) { early = (pos - t.as_secs_f64()).max(0.0) }
        }
        // `at` is the place of the next output sample, counted from `last`, the sample before `buf`.
        let (mut buf, mut last, mut at, mut n) = (Vec::<f32>::new(), [0f32; 2], 1.0f64, 0);
        loop {
            let p = match d.format.next_packet() { Ok(Some(p)) => p, _ => return Some(n) };
            if p.track_id != d.id { continue }
            let (step, ch) = match d.dec.decode(&p) {
                Ok(b) => { buf.clear(); b.copy_to_vec_interleaved(&mut buf); at += std::mem::take(&mut early) * b.spec().rate() as f64; (b.spec().rate() as f64 * rate / out as f64, b.num_planes().max(1)) }
                Err(Error::DecodeError(_) | Error::IoError(_)) => continue,
                Err(_) => return Some(n),
            };
            let frames = buf.len() / ch;
            let get = |i: usize| if i == 0 { last } else { let f = &buf[(i - 1) * ch..]; [f[0], f[(ch > 1) as usize]] };
            let mut v = vec![];
            while at < frames as f64 {
                let (i, k) = (at as usize, at.fract() as f32);
                let (a, b) = (get(i), get(i + 1));
                v.extend([a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]);
                at += step;
            }
            if frames > 0 { at -= frames as f64; last = get(frames) }
            n += v.len();
            if !self.push_audio(turn, v.into_iter()) { return None }
        }
    }
    fn video(&self, turn: u64) {
        let (pos, Some(((w, h), fps))) = ({ let s = self.lock(); (s.pos, s.video) }) else { return };
        // More than this is not visible in a window and costs a lot to copy.
        let k = (1920.0 / w.max(h) as f64).min(1.0);
        let (w, h) = (((w as f64 * k) as usize).max(1), ((h as f64 * k) as usize).max(1));
        let mut n = 0;
        if let Some(mut c) = tool("ffmpeg") {
            c.args(["-ss", &pos.to_string()]);
            input(&mut c, &self.path);
            c.args(["-map", "0:V:0", "-an", "-vf", &format!("fps={fps},scale={w}:{h}"), "-f", "rawvideo", "-pix_fmt", "rgba", "-"]);
            if let Ok(mut child) = c.spawn() {
                let mut pipe = child.stdout.take().unwrap();
                let mut b = vec![0u8; w * h * 4];
                while read_full(&mut pipe, &mut b) == b.len() {
                    let img = ColorImage::from_rgba_unmultiplied([w, h], &b);
                    let Some(mut s) = self.room(turn, |s| s.frames.len() >= 8) else { break };
                    s.frames.push_back((pos + n as f64 / fps, img));
                    s.arrived = true;
                    drop(s);
                    if n == 0 { self.ctx.request_repaint() }
                    n += 1;
                }
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        let mut s = self.lock();
        if s.turn != turn { return }
        s.video_done = true;
        if n == 0 && pos == 0.0 { s.error = Some("This file cannot be played: it is damaged or its codec is not supported.".into()); self.ctx.request_repaint() }
        self.bell.notify_all();
    }
}
fn read_full(r: &mut impl Read, b: &mut [u8]) -> usize {
    let mut n = 0;
    while n < b.len() { match r.read(&mut b[n..]) { Ok(0) => break, Ok(k) => n += k, Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {} Err(_) => break } }
    n
}

/// Starts the sound output, or a timer in its place.
fn output(core: &Arc<Core>) -> Option<cpal::Stream> {
    let (driver, sound) = { let mut s = core.lock(); s.driver += 1; s.lost = false; s.audio_rate = 48000; (s.driver, s.sound) };
    if sound && let Some(s) = sound_card(core, driver) { return Some(s) }
    let c = core.clone();
    std::thread::spawn(move || {
        let (mut last, mut b) = (Instant::now(), vec![]);
        loop {
            std::thread::sleep(Duration::from_millis(8));
            let n = (last.elapsed().as_secs_f64() * 48000.0) as usize;
            last += Duration::from_secs_f64(n as f64 / 48000.0);
            // After sleep mode, continue where it stopped.
            b.resize(n.min(9600) * 2, 0.0);
            if !c.pull(driver, &mut b, 48000) { return }
        }
    });
    None
}
fn sound_card(core: &Arc<Core>, driver: u64) -> Option<cpal::Stream> {
    let dev = cpal::default_host().default_output_device()?;
    let cfg = dev.default_output_config().ok()?;
    core.lock().audio_rate = cfg.sample_rate();
    let c = cfg.config();
    let s = match cfg.sample_format() {
        cpal::SampleFormat::F32 => stream::<f32>(&dev, c, core, driver),
        cpal::SampleFormat::I16 => stream::<i16>(&dev, c, core, driver),
        cpal::SampleFormat::I32 => stream::<i32>(&dev, c, core, driver),
        cpal::SampleFormat::U8 => stream::<u8>(&dev, c, core, driver),
        _ => None,
    };
    let s = s.filter(|s| s.play().is_ok());
    if s.is_none() { core.lock().audio_rate = 48000 }
    s
}
fn stream<T: cpal::SizedSample + cpal::FromSample<f32>>(dev: &cpal::Device, cfg: cpal::StreamConfig, core: &Arc<Core>, driver: u64) -> Option<cpal::Stream> {
    let (ch, rate, c, e, mut b) = (cfg.channels as usize, cfg.sample_rate, core.clone(), core.clone(), vec![]);
    let run = move |out: &mut [T], _: &cpal::OutputCallbackInfo| {
        b.resize(out.len() / ch * 2, 0.0);
        c.pull(driver, &mut b, rate);
        for (o, s) in out.chunks_exact_mut(ch).zip(b.chunks_exact(2)) {
            for (i, o) in o.iter_mut().enumerate() { *o = T::from_sample(if ch == 1 { (s[0] + s[1]) / 2.0 } else { s.get(i).copied().unwrap_or(0.0) }) }
        }
    };
    let failed = move |x: cpal::Error| if !matches!(x.kind(), cpal::ErrorKind::DeviceChanged | cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied) { e.lock().lost = true; e.bell.notify_all() };
    dev.build_output_stream(cfg, run, failed, None).ok()
}
fn manage(core: Arc<Core>) {
    let mut out = output(&core);
    loop {
        let mut s = core.bell.wait_while(core.lock(), |s| !(s.closed || s.lost || s.again || s.turn != s.started)).unwrap_or_else(|e| e.into_inner());
        if s.closed { return }
        if s.lost {
            // The headphones were unplugged, for example. Go on with the new default.
            drop(s);
            drop(out.take());
            out = output(&core);
            let mut s = core.lock();
            let p = s.pos;
            s.seek(p);
            continue;
        }
        if std::mem::take(&mut s.again) { s.seek(0.0); s.playing = true }
        s.started = s.turn;
        let (turn, sound, video) = (s.turn, s.sound, s.video.is_some());
        drop(s);
        // Wakes the decoders of the last turn, which then end.
        core.bell.notify_all();
        if sound { let c = core.clone(); std::thread::spawn(move || c.audio(turn)); }
        if video { let c = core.clone(); std::thread::spawn(move || c.video(turn)); }
    }
}

impl Player {
    pub fn open(path: &Path, ctx: egui::Context, volume: f64) -> Result<Self, String> {
        let mut s = State { rate: 1.0, volume: volume as f32, ..Default::default() };
        if available() && let Some(p) = probe(path) {
            if p.video.is_none() && !p.audio { return Err("This file cannot be played: no sound or video was found in it.".into()) }
            (s.ffmpeg, s.duration, s.video, s.sound) = (true, p.duration, p.video, p.audio);
        } else if crate::doc::by_name(path) == crate::doc::Kind::Video {
            return Err(format!("Playing video needs FFmpeg. {INSTALL}"));
        } else {
            s.duration = simple(path).map_err(|e| format!("This file cannot be played without FFmpeg ({e}). {INSTALL}"))?.duration;
            s.sound = true;
        }
        s.seek(0.0);
        let core = Arc::new(Core { state: Mutex::new(s), bell: Condvar::new(), path: path.into(), ctx });
        let c = core.clone();
        std::thread::spawn(move || manage(c));
        Ok(Self(core))
    }
    fn with(&self, f: impl FnOnce(&mut State)) { f(&mut self.0.lock()); self.0.bell.notify_all() }
    /// The picture that is due now, if it is not the one already taken.
    pub fn take_frame(&self) -> Option<ColorImage> {
        let mut s = self.0.lock();
        let mut f = None;
        while s.frames.front().is_some_and(|x| x.0 <= s.pos || !s.shown) { f = s.frames.pop_front(); s.shown = true }
        if s.playing && s.video.is_some() {
            let wait = s.frames.front().map_or(0.01, |x| (x.0 - s.pos) / s.rate).clamp(0.001, 0.1);
            self.0.ctx.request_repaint_after(Duration::from_secs_f64(wait));
        }
        self.0.bell.notify_all();
        f.map(|x| x.1)
    }
    pub fn error(&self) -> Option<String> { self.0.lock().error.clone() }
    pub fn opened(&self) -> bool { true }
    pub fn playing(&self) -> bool { self.0.lock().playing }
    pub fn toggle(&self) { self.with(|s| { if !s.playing && s.duration > 0.0 && s.pos >= s.duration - 0.05 { s.seek(0.0) } s.playing = !s.playing }) }
    pub fn position(&self) -> f64 { self.0.lock().pos }
    pub fn duration(&self) -> f64 { self.0.lock().duration }
    pub fn seek(&self, to: f64) { self.with(|s| s.seek(to)) }
    pub fn set_volume(&self, v: f64) { self.0.lock().volume = v as f32 }
    pub fn set_rate(&self, r: f64) { self.with(|s| { s.rate = r; let p = s.pos; s.seek(p) }) }
    pub fn set_loop(&self, on: bool) { self.0.lock().looped = on }
    pub fn video_size(&self) -> (u32, u32) { self.0.lock().video.map_or((0, 0), |v| v.0) }
}
impl Drop for Player { fn drop(&mut self) { self.with(|s| s.closed = true) } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn built_in_decoder() {
        // Two seconds of a rising ramp, so that every sample tells its own time.
        let p = std::env::temp_dir().join(format!("hexaview-test-{}.wav", std::process::id()));
        let mut w = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data".to_vec();
        w.extend(32000u32.to_le_bytes());
        for i in 0..16000i32 { w.extend(((i * 2) as i16).to_le_bytes()) }
        let n = w.len() as u32 - 8;
        w[4..8].copy_from_slice(&n.to_le_bytes());
        std::fs::write(&p, w).unwrap();
        assert!((simple(&p).unwrap().duration - 2.0).abs() < 0.01);
        for (pos, rate, want) in [(0.0, 1.0, 2.0), (1.0, 1.0, 1.0), (0.0, 2.0, 1.0)] {
            let mut s = State { rate, sound: true, duration: 2.0, playing: true, volume: 1.0, audio_rate: 48000, ..Default::default() };
            s.seek(pos);
            let turn = s.turn;
            let c = Arc::new(Core { state: Mutex::new(s), bell: Condvar::new(), path: p.clone(), ctx: Default::default() });
            let d = c.clone();
            let t = std::thread::spawn(move || d.audio(turn));
            let (mut all, mut b) = (vec![], vec![0f32; 960]);
            for _ in 0..2000 {
                { let mut s = c.lock(); if s.audio_done && s.audio.is_empty() { break } let k = s.audio.len().min(960); if k == 0 { drop(s); std::thread::sleep(Duration::from_millis(1)); continue } s.fill(&mut b[..k], 48000); all.extend_from_slice(&b[..k]) }
                c.bell.notify_all();
            }
            t.join().unwrap();
            let secs = all.len() as f64 / 2.0 / 48000.0;
            assert!((secs - want).abs() < 0.03, "{pos} {rate}: {secs}");
            // The value halfway through must match the time it stands for.
            let mid = pos + secs / 2.0 * rate;
            assert!((all[all.len() / 4 * 2] as f64 - mid * 16000.0 / 32768.0).abs() < 0.02, "{pos} {rate}");
        }
        std::fs::remove_file(&p).unwrap();
    }
}
