//! How loud a sound is from start to end, to be drawn as a wave.
use std::{path::Path, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}}};

/// More parts than this are joined in pairs, so that long files need no more room.
const MOST: usize = 4096;

/// The loudest value of each part, and how many seconds a part has.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Parts { pub high: Vec<f32>, pub each: f64 }
impl Parts {
    /// The loudest value between two times. None: not known yet.
    pub fn between(&self, from: f64, to: f64) -> Option<f32> {
        if self.each <= 0.0 { return None }
        let a = (from.max(0.0) / self.each) as usize;
        let b = ((to / self.each).ceil() as usize).clamp(a + 1, self.high.len().max(a + 1));
        self.high.get(a..b)?.iter().copied().reduce(f32::max)
    }
}

/// Read on a thread of its own, which ends when this is dropped.
pub struct Wave { parts: Arc<Mutex<Parts>>, stop: Arc<AtomicBool> }
impl Wave {
    pub fn new(path: &Path, changed: impl Fn() + Send + 'static) -> Self {
        let w = Wave { parts: Default::default(), stop: Default::default() };
        let (path, parts, stop) = (path.to_path_buf(), w.parts.clone(), w.stop.clone());
        crate::task::spawn(move || {
            // What cannot be read here simply has no wave.
            let _ = read(&path, &stop, |p| { *parts.lock().unwrap_or_else(|e| e.into_inner()) = p.clone(); changed() });
        });
        w
    }
    pub fn parts(&self) -> Parts { self.parts.lock().unwrap_or_else(|e| e.into_inner()).clone() }
}
impl Drop for Wave { fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed) } }

fn read(path: &Path, stop: &AtomicBool, mut show: impl FnMut(&Parts)) -> Option<()> {
    use symphonia::core::{errors::Error, formats::{TrackType, probe::Hint}, io::MediaSourceStream};
    let mut hint = Hint::new();
    hint.with_extension(&crate::doc::ext(path));
    let s = MediaSourceStream::new(Box::new(std::fs::File::open(path).ok()?), Default::default());
    let mut format = symphonia::default::get_probe().probe(&hint, s, Default::default(), Default::default()).ok()?;
    let t = format.default_track(TrackType::Audio)?;
    let id = t.id;
    let mut dec = symphonia::default::get_codecs().make_audio_decoder(t.codec_params.as_ref()?.audio()?, &Default::default()).ok()?;
    let (mut buf, mut p, mut size) = (Vec::<f32>::new(), Parts::default(), 256usize);
    // The part that is being filled, and how many samples it has.
    let (mut now, mut n) = (0f32, 0);
    let mut last = std::time::Instant::now();
    while let Ok(Some(packet)) = format.next_packet() {
        if stop.load(Ordering::Relaxed) { return None }
        if packet.track_id != id { continue }
        let (rate, ch) = match dec.decode(&packet) {
            Ok(b) => { buf.clear(); b.copy_to_vec_interleaved(&mut buf); (b.spec().rate(), b.num_planes().max(1)) }
            Err(Error::DecodeError(_) | Error::IoError(_)) => continue,
            Err(_) => break,
        };
        for f in buf.chunks_exact(ch) {
            now = f.iter().fold(now, |a, v| a.max(v.abs()));
            n += 1;
            if n < size { continue }
            p.high.push(std::mem::take(&mut now));
            n = 0;
            if p.high.len() >= MOST {
                p.high = p.high.chunks(2).map(|c| c[0].max(c[1])).collect();
                size *= 2;
            }
        }
        p.each = size as f64 / rate.max(1) as f64;
        if last.elapsed().as_millis() > 150 { last = std::time::Instant::now(); show(&p) }
    }
    if n > 0 { p.high.push(now) }
    show(&p);
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_loud_middle_is_seen() {
        // Ten seconds: silence, loud from 4 to 6, and quiet afterwards.
        let v: Vec<i16> = (0..80_000).map(|i| match i / 8000 { 0..4 => 0, 4..6 => if i % 20 < 10 { 30000 } else { -30000 }, _ => if i % 20 < 10 { 3000 } else { -3000 } }).collect();
        let mut w = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data".to_vec();
        w.extend(160_000u32.to_le_bytes());
        w.extend(v.iter().flat_map(|v| v.to_le_bytes()));
        let n = w.len() as u32 - 8;
        w[4..8].copy_from_slice(&n.to_le_bytes());
        let f = std::env::temp_dir().join(format!("hexaview-wave-{}.wav", std::process::id()));
        std::fs::write(&f, w).unwrap();
        let mut p = Parts::default();
        read(&f, &AtomicBool::new(false), |q| p = q.clone()).unwrap();
        assert!(read(&f, &AtomicBool::new(true), |_| panic!()).is_none());
        std::fs::remove_file(&f).unwrap();
        assert!((p.high.len() as f64 * p.each - 10.0).abs() < 0.05);
        assert_eq!(p.between(0.0, 3.9), Some(0.0));
        assert!(p.between(4.1, 4.2).unwrap() > 0.9 && (p.between(7.0, 8.0).unwrap() - 0.09).abs() < 0.01);
        assert_eq!(p.between(11.0, 12.0), None);
        assert_eq!(Parts::default().between(0.0, 1.0), None);
    }
}
