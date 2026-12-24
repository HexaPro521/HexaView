//! Sound and video through the Windows media engine, so every codec Windows knows is available.
use eframe::egui::{self, ColorImage};
use std::path::Path;
use std::sync::{Arc, Mutex};
use windows::{
    Foundation::{TimeSpan, TypedEventHandler},
    Graphics::DirectX::Direct3D11::IDirect3DSurface,
    Media::{Core::MediaSource, Playback::*},
    Storage::StorageFile,
    Win32::{
        Foundation::HMODULE,
        Graphics::{Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP}, Direct3D11::*, Dxgi::{Common::*, IDXGISurface}},
        System::WinRT::Direct3D11::CreateDirect3D11SurfaceFromDXGISurface,
    },
    core::{HSTRING, Interface, Result as WinResult},
};

#[derive(Default)]
struct Shared { frame: Option<ColorImage>, error: Option<String>, opened: bool }

pub struct Player {
    player: MediaPlayer,
    session: MediaPlaybackSession,
    shared: Arc<Mutex<Shared>>,
}

/// Copies video frames out of the graphics card.
struct Grabber { dev: ID3D11Device, dc: ID3D11DeviceContext, size: (u32, u32), tex: Option<(ID3D11Texture2D, ID3D11Texture2D, IDirect3DSurface)> }
// Safety: the device may be used from any thread, and the context, which may not be used by
// two threads at once, only ever sits behind a mutex.
unsafe impl Send for Grabber {}
impl Grabber {
    fn new() -> WinResult<Self> {
        let make = |kind| {
            let (mut dev, mut dc) = (None, None);
            unsafe { D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut dc)) }
                .or_else(|_| unsafe { D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut dc)) })?;
            Ok::<_, windows::core::Error>((dev.unwrap(), dc.unwrap()))
        };
        let (dev, dc) = make(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| make(D3D_DRIVER_TYPE_WARP))?;
        Ok(Self { dev, dc, size: (0, 0), tex: None })
    }
    fn grab(&mut self, p: &MediaPlayer) -> WinResult<ColorImage> {
        let s = p.PlaybackSession()?;
        let (vw, vh) = (s.NaturalVideoWidth()?.max(1), s.NaturalVideoHeight()?.max(1));
        // More than this is not visible in a window and costs a lot to copy.
        let k = (1920.0 / vw.max(vh) as f64).min(1.0);
        let size = (((vw as f64 * k) as u32).max(1), ((vh as f64 * k) as u32).max(1));
        unsafe {
            if self.size != size || self.tex.is_none() {
                let mut d = D3D11_TEXTURE2D_DESC { Width: size.0, Height: size.1, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT, BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32, ..Default::default() };
                let (mut gpu, mut cpu) = (None, None);
                self.dev.CreateTexture2D(&d, None, Some(&mut gpu))?;
                d.Usage = D3D11_USAGE_STAGING;
                d.BindFlags = 0;
                d.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                self.dev.CreateTexture2D(&d, None, Some(&mut cpu))?;
                let (gpu, cpu) = (gpu.unwrap(), cpu.unwrap());
                let surf: IDirect3DSurface = CreateDirect3D11SurfaceFromDXGISurface(&gpu.cast::<IDXGISurface>()?)?.cast()?;
                self.tex = Some((gpu, cpu, surf));
                self.size = size;
            }
            let (gpu, cpu, surf) = self.tex.as_ref().unwrap();
            p.CopyFrameToVideoSurface(surf)?;
            self.dc.CopyResource(cpu, gpu);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.dc.Map(cpu, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            let (w, h) = (size.0 as usize, size.1 as usize);
            let mut px = Vec::with_capacity(w * h);
            for y in 0..h {
                let row = std::slice::from_raw_parts((m.pData as *const u8).add(y * m.RowPitch as usize), w * 4);
                px.extend(row.chunks_exact(4).map(|c| egui::Color32::from_rgb(c[2], c[1], c[0])));
            }
            self.dc.Unmap(cpu, 0);
            Ok(ColorImage::new([w, h], px))
        }
    }
}

impl Player {
    pub fn open(path: &Path, ctx: egui::Context, volume: f64) -> Result<Self, String> {
        crate::sys::com();
        Self::build(path, ctx, volume).map_err(|e| format!("Windows could not open this file ({})", e.message()))
    }
    fn build(path: &Path, ctx: egui::Context, volume: f64) -> WinResult<Self> {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let player = MediaPlayer::new()?;
        player.CommandManager()?.SetIsEnabled(false)?;
        player.SetVolume(volume)?;
        player.SetIsVideoFrameServerEnabled(true)?;
        let (s, c) = (shared.clone(), ctx.clone());
        let grab = Mutex::new(Grabber::new()?);
        player.VideoFrameAvailable(&TypedEventHandler::new(move |p: windows::core::Ref<MediaPlayer>, _| {
            if let (Some(p), Ok(mut g)) = (p.as_ref(), grab.lock()) && let Ok(img) = g.grab(p) {
                s.lock().unwrap().frame = Some(img);
                c.request_repaint();
            }
            Ok(())
        }))?;
        let (s, c) = (shared.clone(), ctx.clone());
        player.MediaOpened(&TypedEventHandler::new(move |_, _| { s.lock().unwrap().opened = true; c.request_repaint(); Ok(()) }))?;
        let (s, c) = (shared.clone(), ctx);
        player.MediaFailed(&TypedEventHandler::new(move |_, a: windows::core::Ref<MediaPlayerFailedEventArgs>| {
            let why = a.as_ref().and_then(|a| a.Error().ok()).map_or("", |e| match e {
                MediaPlayerError::SourceNotSupported => "the format or codec is not installed in Windows",
                MediaPlayerError::DecodingError => "the file is damaged",
                _ => "playback stopped unexpectedly",
            });
            s.lock().unwrap().error = Some(format!("This file cannot be played: {why}."));
            c.request_repaint();
            Ok(())
        }))?;
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?;
        player.SetSource(&MediaSource::CreateFromStorageFile(&file)?)?;
        Ok(Self { session: player.PlaybackSession()?, player, shared })
    }
    pub fn take_frame(&self) -> Option<ColorImage> { self.shared.lock().unwrap().frame.take() }
    pub fn error(&self) -> Option<String> { self.shared.lock().unwrap().error.clone() }
    pub fn opened(&self) -> bool { self.shared.lock().unwrap().opened }
    pub fn playing(&self) -> bool { self.session.PlaybackState().is_ok_and(|s| s == MediaPlaybackState::Playing) }
    pub fn toggle(&self) {
        if self.playing() { let _ = self.player.Pause(); return }
        if self.duration() > 0.0 && self.position() >= self.duration() - 0.05 { self.seek(0.0) }
        let _ = self.player.Play();
    }
    pub fn position(&self) -> f64 { self.session.Position().map_or(0.0, |t| t.Duration as f64 / 1e7) }
    pub fn duration(&self) -> f64 { self.session.NaturalDuration().map_or(0.0, |t| t.Duration as f64 / 1e7) }
    pub fn seek(&self, s: f64) { let _ = self.session.SetPosition(TimeSpan { Duration: (s.clamp(0.0, self.duration()) * 1e7) as i64 }); }
    pub fn set_volume(&self, v: f64) { let _ = self.player.SetVolume(v); }
    pub fn set_rate(&self, r: f64) { let _ = self.session.SetPlaybackRate(r); }
    pub fn set_loop(&self, on: bool) { let _ = self.player.SetIsLoopingEnabled(on); }
    pub fn video_size(&self) -> (u32, u32) { (self.session.NaturalVideoWidth().unwrap_or(0), self.session.NaturalVideoHeight().unwrap_or(0)) }
}
impl Drop for Player {
    fn drop(&mut self) { let _ = self.player.Close(); }
}

/// Title, artist and so on, as Windows reads them.
pub fn tags(path: &Path) -> Vec<(String, String)> {
    crate::sys::com();
    let run = || -> WinResult<Vec<(String, String)>> {
        let p = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?.Properties()?.GetMusicPropertiesAsync()?.join()?;
        let mut v = vec![];
        for (k, s) in [("Title", p.Title()), ("Artist", p.Artist()), ("Album", p.Album())] {
            if let Ok(s) = s && !s.is_empty() { v.push((k.to_string(), s.to_string())) }
        }
        if let Ok(y) = p.Year() && y > 0 { v.push(("Year".into(), y.to_string())) }
        if let Ok(b) = p.Bitrate() && b > 0 { v.push(("Audio bitrate".into(), format!("{} kbit/s", b / 1000))) }
        Ok(v)
    };
    run().unwrap_or_default()
}
