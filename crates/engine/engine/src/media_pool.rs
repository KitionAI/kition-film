//! The media pool: one shared [`MediaSource`] per project item, created lazily from its
//! [`MediaRef`], plus the registry of container/codec openers.
//!
//! - Sources are cached per item **and per reference** (the file path, the offline flag), so a
//!   relink, Make Offline or their undo picks up the right file on the next frame.
//! - Media that can't be opened (missing, unreadable) or was made offline renders the offline
//!   slate ([`kition_film_render::offline`]) instead of failing; the reason is kept for the UI.
//! - With proxies enabled ([`MediaPool::set_use_proxies`]) items with an attached proxy are read
//!   from it. Proxy frames are smaller; the source still reports the full-resolution size, and the
//!   compositor derives its pixel scale from the frame it gets, so effects and Motion render the
//!   same picture at lower resolution. Export asks for [`MediaPool::full_res_provider`].

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use kition_film_project::{ItemId, MAX_FRAME_PIXELS, MAX_FRAME_SIDE, MediaClip, MediaRef, Project};
use kition_film_render::offline::OfflineReason;
use kition_film_text::fonts;
use kition_media_frame::{AudioBuffer, VideoFrame};
use kition_media_source::generators::GeneratorSource;
use kition_media_source::{FrameRequest, MediaError, MediaInfo, MediaKind, MediaSource, Opener, SharedSource};

use crate::Services;

/// Why an item renders the offline slate, as last seen by the pool.
#[derive(Clone, Debug, PartialEq)]
pub struct OfflineStatus {
    pub reason: OfflineReason,
    pub path: String,
    pub error: String,
}

pub struct MediaPool {
    /// item → (reference key, source)
    sources: RwLock<HashMap<ItemId, (String, SharedSource)>>,
    proxies: RwLock<HashMap<ItemId, (String, SharedSource)>>,
    offline: RwLock<HashMap<ItemId, OfflineStatus>>,
    use_proxies: AtomicBool,
    /// Openers tried before the built-in ones (MP4/MOV + codecs register here).
    pub openers: RwLock<Vec<Opener>>,
}

impl Default for MediaPool {
    /// A pool with the built-in container/codec openers registered.
    fn default() -> Self {
        Self {
            sources: RwLock::new(HashMap::new()),
            proxies: RwLock::new(HashMap::new()),
            offline: RwLock::new(HashMap::new()),
            use_proxies: AtomicBool::new(false),
            openers: RwLock::new(kition_media_codecs::openers()),
        }
    }
}

/// Largest file [`MediaPool::probe_file`] reads whole when no streaming reader takes it (WAV,
/// MP3 and other byte-opened formats, or an unsupported container such as AVI).
pub const PROBE_WHOLE_FILE_MAX: u64 = 64 * 1024 * 1024;

/// Cache key of a media clip's full-resolution reference ("" matches anything: sources inserted
/// without a key). A generator's key holds its parameters, so a Color Matte whose color changes
/// (or comes back with undo) is generated again.
pub fn media_key(m: &MediaClip) -> String {
    match &m.media {
        MediaRef::File { path } if m.offline => format!("offline:{path}"),
        MediaRef::File { path } => format!("file:{path}"),
        MediaRef::Generator(g) => format!("generator:{g:?}"),
    }
}

/// Open the image sequence that `first` (a numbered still) starts: its frames from that number to
/// the highest present one, played at `rate`. Frames are listed with [`Services::list_dir`], or
/// found by probing consecutive numbers (stopping after 100 missing in a row) when the host cannot
/// list directories.
pub fn open_image_sequence(first: &str, services: &dyn Services, rate: kition_media_time::FrameRate, name: &str) -> Result<SharedSource, MediaError> {
    let frames = image_sequence_frames(first, services)?;
    let loader = match services.file_loader() {
        Some(l) => l,
        None => {
            // no lasting file access: read the (encoded) frames now
            let mut files = HashMap::new();
            for p in frames.iter().flatten() {
                if let Ok(b) = services.read_file(p) {
                    files.insert(p.clone(), Arc::<[u8]>::from(b));
                }
            }
            Arc::new(move |p: &str| files.get(p).map(|b| b.to_vec()).ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, p.to_string())))
        }
    };
    Ok(Arc::new(kition_media_source::sequence::ImageSequenceSource::new(name, frames, rate, loader)?))
}

/// The frames of the image sequence starting at `first` (see [`open_image_sequence`]).
pub fn image_sequence_frames(first: &str, services: &dyn Services) -> Result<Vec<Option<String>>, MediaError> {
    use kition_media_source::sequence::{Numbered, sequence_frames};
    let n = Numbered::parse(first).ok_or_else(|| MediaError::Unsupported(format!("{first}: not a numbered still image")))?;
    let io = |e: std::io::Error| {
        if e.kind() == std::io::ErrorKind::NotFound { MediaError::Offline(format!("{first}: {e}")) } else { MediaError::Io(format!("{first}: {e}")) }
    };
    services.file_size(first).map_err(io)?;
    match services.list_dir(n.dir.trim_end_matches(['/', '\\'])) {
        Some(list) => Ok(sequence_frames(&n, &list.map_err(io)?)),
        None => {
            let mut names = vec![n.file_name(n.number)];
            let mut misses = 0;
            let mut k = n.number + 1;
            while misses < 100 && names.len() < 1_000_000 {
                if services.file_size(&n.path(k)).is_ok() {
                    names.push(n.file_name(k));
                    misses = 0;
                } else {
                    misses += 1;
                }
                k += 1;
            }
            Ok(sequence_frames(&n, &names))
        }
    }
}

/// Codecs a video is taken with without a try: there is a decoder for each.
const DECODED: [&str; 4] = ["H.264", "HEVC", "VP9", "AV1"];

/// Refuses a video whose picture nothing here decodes, as a VP8 WebM's: it would be black wherever it is
/// placed, with no word of it.
fn picture_decodes(src: SharedSource) -> Result<SharedSource, MediaError> {
    let info = src.info();
    let Some(codec) = info.video.as_ref().map(|v| v.codec.clone()).filter(|c| info.kind == MediaKind::Movie && !DECODED.contains(&c.as_str())) else {
        return Ok(src);
    };
    match src.video_frame(FrameRequest { time: kition_media_time::Tick::ZERO, scale: 0.1 }) {
        Err(MediaError::Unsupported(_)) => Err(MediaError::Unsupported(format!(
            "its {codec} video cannot be decoded here, so its picture would be black: save it as H.264, HEVC, VP9 or AV1 first"
        ))),
        _ => Ok(src),
    }
}

pub(crate) fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

impl MediaPool {
    /// A pool for a scratch session ([`crate::Session::scratch`]): the same opened sources and
    /// proxies (shared `Arc`s, so nothing decodes again), offline statuses, openers, and proxy
    /// switch, in maps of its own, so what the copy opens, evicts, relinks, or marks offline never
    /// reaches this pool.
    pub fn fork(&self) -> Self {
        Self {
            sources: RwLock::new(self.sources.read().unwrap_or_else(|e| e.into_inner()).clone()),
            proxies: RwLock::new(self.proxies.read().unwrap_or_else(|e| e.into_inner()).clone()),
            offline: RwLock::new(self.offline.read().unwrap_or_else(|e| e.into_inner()).clone()),
            use_proxies: AtomicBool::new(self.use_proxies()),
            openers: RwLock::new(self.openers.read().unwrap_or_else(|e| e.into_inner()).clone()),
        }
    }

    pub fn register_opener(&self, o: Opener) {
        self.openers.write().unwrap_or_else(|e| e.into_inner()).push(o);
    }

    /// Cache a source for an item, valid whatever the item's reference (generators).
    pub fn insert(&self, item: ItemId, src: SharedSource) {
        self.sources.write().unwrap_or_else(|e| e.into_inner()).insert(item, (String::new(), src));
    }

    /// Cache a source for an item under its [`media_key`].
    pub fn insert_keyed(&self, item: ItemId, key: String, src: SharedSource) {
        self.sources.write().unwrap_or_else(|e| e.into_inner()).insert(item, (key, src));
    }

    /// Cache a source opened from `path` for an item.
    pub fn insert_file(&self, item: ItemId, path: &str, src: SharedSource) {
        self.sources.write().unwrap_or_else(|e| e.into_inner()).insert(item, (format!("file:{path}"), src));
        self.offline.write().unwrap_or_else(|e| e.into_inner()).remove(&item);
    }

    pub fn remove(&self, item: ItemId) {
        self.sources.write().unwrap_or_else(|e| e.into_inner()).remove(&item);
        self.proxies.write().unwrap_or_else(|e| e.into_inner()).remove(&item);
        self.offline.write().unwrap_or_else(|e| e.into_inner()).remove(&item);
    }

    /// Forget every opened source (files are re-read on next use).
    pub fn clear(&self) {
        self.sources.write().unwrap_or_else(|e| e.into_inner()).clear();
        self.proxies.write().unwrap_or_else(|e| e.into_inner()).clear();
        self.offline.write().unwrap_or_else(|e| e.into_inner()).clear();
    }

    pub fn cached(&self, item: ItemId) -> Option<SharedSource> {
        self.sources.read().unwrap_or_else(|e| e.into_inner()).get(&item).map(|(_, s)| s.clone())
    }

    /// Sources opened so far (originals and proxies; `perf.stats`).
    pub fn open_sources(&self) -> usize {
        self.sources.read().unwrap_or_else(|e| e.into_inner()).len() + self.proxies.read().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn use_proxies(&self) -> bool {
        self.use_proxies.load(Ordering::Relaxed)
    }

    pub fn set_use_proxies(&self, on: bool) {
        self.use_proxies.store(on, Ordering::Relaxed);
    }

    /// Why an item last rendered offline (None = online or not opened yet).
    pub fn offline_status(&self, item: ItemId) -> Option<OfflineStatus> {
        self.offline.read().unwrap_or_else(|e| e.into_inner()).get(&item).cloned()
    }

    /// How many items last rendered offline.
    pub fn offline_count(&self) -> usize {
        self.offline.read().unwrap_or_else(|e| e.into_inner()).len()
    }

    /// Open a file through the registered openers. A video whose picture nothing here decodes is refused.
    pub fn open_bytes(&self, name: &str, bytes: Arc<[u8]>) -> Result<SharedSource, MediaError> {
        self.read_bytes(name, bytes).and_then(picture_decodes)
    }

    /// Read and open a file through `services`, as [`Self::read_file`] does. A video whose picture nothing
    /// here decodes is refused.
    pub fn open_file(&self, path: &str, services: &dyn Services) -> Result<SharedSource, MediaError> {
        self.read_file(path, services).and_then(picture_decodes)
    }

    fn read_bytes(&self, name: &str, bytes: Arc<[u8]>) -> Result<SharedSource, MediaError> {
        let openers = self.openers.read().unwrap_or_else(|e| e.into_inner()).clone();
        kition_media_source::open_bytes(name, bytes, &openers)
    }

    /// Read and open a file through `services` (through its random-access reader when the host
    /// has one: containers then read only their index now and samples on demand). What a project already
    /// holds is read this way, whatever its picture: its sound still plays.
    fn read_file(&self, path: &str, services: &dyn Services) -> Result<SharedSource, MediaError> {
        let io = |e: std::io::Error| {
            if e.kind() == std::io::ErrorKind::NotFound { MediaError::Offline(e.to_string()) } else { MediaError::Io(e.to_string()) }
        };
        if let Some(r) = services.reader(path) {
            let openers = self.openers.read().unwrap_or_else(|e| e.into_inner()).clone();
            return kition_media_source::reader::open_reader(&file_name(path), r.map_err(io)?, &kition_media_codecs::reader_openers(), &openers);
        }
        let bytes = services.read_file(path).map_err(io)?;
        self.read_bytes(&file_name(path), bytes.into())
    }

    /// Open a file to look at it (Media Browser properties and thumbnails), not to import it: a
    /// format without a streaming reader is read whole only up to [`PROBE_WHOLE_FILE_MAX`] bytes.
    /// Hosts without random-access readers open the file as [`Self::read_file`] does.
    pub fn probe_file(&self, path: &str, services: &dyn Services) -> Result<SharedSource, MediaError> {
        let Some(r) = services.reader(path) else { return self.read_file(path, services) };
        let r =
            r.map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { MediaError::Offline(e.to_string()) } else { MediaError::Io(e.to_string()) })?;
        let openers = self.openers.read().unwrap_or_else(|e| e.into_inner()).clone();
        kition_media_source::reader::open_reader_within(&file_name(path), r, &kition_media_codecs::reader_openers(), &openers, PROBE_WHOLE_FILE_MAX)
    }

    /// Resolve (and cache) the source for a project item, using proxies when they are enabled.
    pub fn source_for(&self, p: &Project, item: ItemId, services: &dyn Services) -> Option<SharedSource> {
        self.resolve(p, item, services, self.use_proxies())
    }

    /// Resolve the full-resolution source for an item (never a proxy).
    pub fn full_res_source(&self, p: &Project, item: ItemId, services: &dyn Services) -> Option<SharedSource> {
        self.resolve(p, item, services, false)
    }

    fn resolve(&self, p: &Project, item: ItemId, services: &dyn Services, proxies: bool) -> Option<SharedSource> {
        let (item, m, _) = p.resolve_media(item)?;
        let it = p.item(item)?;
        if proxies
            && !m.offline
            && let Some(MediaRef::File { path }) = &m.proxy
            && let Some(s) = self.proxy_source(item, path, m, services)
        {
            return Some(s);
        }
        let key = media_key(m);
        if let Some((k, s)) = self.sources.read().unwrap_or_else(|e| e.into_inner()).get(&item)
            && (k.is_empty() || *k == key)
        {
            return Some(s.clone());
        }
        let src: SharedSource = match &m.media {
            MediaRef::Generator(g) => {
                let v = m.info.video.as_ref();
                let (w, h, r) = v.map(|v| (v.width, v.height, v.frame_rate)).unwrap_or((1920, 1080, Default::default()));
                let sized = |w: u32, h: u32| GeneratorSource::new(g.clone(), w, h, r, m.info.duration).with_name(&it.name);
                let part = drawn_part(w, h);
                if part < 1.0 {
                    let side = |full: u32| ((f64::from(full) * part) as u32).max(1);
                    Arc::new(ReducedGenerator { picture: sized(side(w), side(h)), info: sized(w, h).info().clone(), part: part as f32 })
                } else {
                    Arc::new(sized(w, h))
                }
            }
            MediaRef::File { path } if m.offline => {
                self.set_offline(item, OfflineReason::MadeOffline, path, "made offline");
                Arc::new(SlateSource::new(m.info.clone(), &file_name(path), OfflineReason::MadeOffline))
            }
            MediaRef::File { path } => match if m.info.kind == kition_media_source::MediaKind::ImageSequence {
                open_image_sequence(path, services, m.info.frame_rate(), &it.name)
            } else {
                self.read_file(path, services)
            } {
                Ok(s) => {
                    self.offline.write().unwrap_or_else(|e| e.into_inner()).remove(&item);
                    s
                }
                Err(_) if kition_media_source::pending::is_set() => {
                    // the host is still fetching the file's bytes: show the slate for now, retry later
                    return Some(Arc::new(SlateSource::new(m.info.clone(), &file_name(path), OfflineReason::Missing)));
                }
                Err(e) => {
                    log::warn!("media offline: {path}: {e}");
                    let reason = if matches!(e, MediaError::Offline(_)) { OfflineReason::Missing } else { OfflineReason::Unreadable };
                    self.set_offline(item, reason, path, &e.to_string());
                    Arc::new(SlateSource::new(m.info.clone(), &file_name(path), reason))
                }
            },
        };
        self.sources.write().unwrap_or_else(|e| e.into_inner()).insert(item, (key, src.clone()));
        Some(src)
    }

    pub(crate) fn set_offline(&self, item: ItemId, reason: OfflineReason, path: &str, error: &str) {
        self.offline
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(item, OfflineStatus { reason, path: path.to_string(), error: error.to_string() });
    }

    fn proxy_source(&self, item: ItemId, path: &str, m: &MediaClip, services: &dyn Services) -> Option<SharedSource> {
        let key = format!("proxy:{path}");
        if let Some((k, s)) = self.proxies.read().unwrap_or_else(|e| e.into_inner()).get(&item)
            && *k == key
        {
            return Some(s.clone());
        }
        match self.read_file(path, services) {
            Ok(s) => {
                // a proxy with fewer audio streams than the original (say one track of an OBS
                // recording's seven) still stands in for the picture; the audio comes from the
                // original, so every clip keeps the stream it plays
                let audio_from = if s.info().audio_streams.len() < m.info.audio_streams.len() {
                    log::warn!("proxy has fewer audio streams than the original: {path}; audio from full-resolution media");
                    match &m.media {
                        MediaRef::File { path: original } if !m.offline => self.read_file(original, services).ok(),
                        _ => None,
                    }
                } else {
                    None
                };
                let src: SharedSource = Arc::new(ProxySource { proxy: s, info: m.info.clone(), audio_from });
                self.proxies.write().unwrap_or_else(|e| e.into_inner()).insert(item, (key, src.clone()));
                Some(src)
            }
            Err(e) => {
                // a missing proxy falls back to the full-resolution media
                log::warn!("proxy offline: {path}: {e}");
                None
            }
        }
    }

    /// A render-side provider bound to a project snapshot (proxies when enabled).
    pub fn provider(self: &Arc<Self>, project: Arc<Project>, services: Arc<dyn Services>) -> PoolProvider {
        PoolProvider { pool: self.clone(), project, services, full_res: false }
    }

    /// A provider that always reads full-resolution media (export).
    pub fn full_res_provider(self: &Arc<Self>, project: Arc<Project>, services: Arc<dyn Services>) -> PoolProvider {
        PoolProvider { pool: self.clone(), project, services, full_res: true }
    }
}

/// Implements [`kition_film_render::SourceProvider`] over the pool for one project snapshot.
pub struct PoolProvider {
    pub pool: Arc<MediaPool>,
    pub project: Arc<Project>,
    pub services: Arc<dyn Services>,
    /// Ignore proxies (export always renders full resolution).
    pub full_res: bool,
}

impl kition_film_render::SourceProvider for PoolProvider {
    fn source(&self, item: ItemId) -> Option<SharedSource> {
        if self.full_res {
            self.pool.full_res_source(&self.project, item, &*self.services)
        } else {
            self.pool.source_for(&self.project, item, &*self.services)
        }
    }
}

/// The part of its size a picture made here is drawn at: the whole of it within the limits of a frame,
/// else as much as gives an 8K picture. New items are within the limits; an older version could make
/// larger ones, and a frame of 100000 x 100000 pixels takes 40 GB.
fn drawn_part(width: u32, height: u32) -> f64 {
    const PIXELS_8K: f64 = 7680.0 * 4320.0;
    let (w, h, side) = (f64::from(width), f64::from(height), f64::from(MAX_FRAME_SIDE));
    if w.max(h) <= side && w * h <= MAX_FRAME_PIXELS as f64 { 1.0 } else { (side / w.max(h)).min((PIXELS_8K / (w * h)).sqrt()) }
}

/// A generated picture larger than a frame may be: reports the item's size and hands out frames of
/// [`drawn_part`] of it, as a [`ProxySource`] does.
struct ReducedGenerator {
    picture: GeneratorSource,
    info: MediaInfo,
    part: f32,
}

impl MediaSource for ReducedGenerator {
    fn info(&self) -> &MediaInfo {
        &self.info
    }
    fn video_frame(&self, req: FrameRequest) -> kition_media_source::Result<Arc<VideoFrame>> {
        self.picture.video_frame(FrameRequest { time: req.time, scale: (req.scale / self.part).min(1.0) })
    }
    fn audio(&self, start: i64, frames: usize, sample_rate: u32) -> kition_media_source::Result<AudioBuffer> {
        self.picture.audio(start, frames, sample_rate)
    }
}

/// The offline slate as a media source: video frames are the slate at the requested scale of the
/// item's frame size ([`drawn_part`] of it at most); audio is silence.
pub struct SlateSource {
    info: MediaInfo,
    name: String,
    reason: OfflineReason,
    /// The last slate drawn, with the fonts there were ([`fonts::revision`]).
    last: Mutex<Option<(usize, Arc<VideoFrame>)>>,
}

impl SlateSource {
    pub fn new(info: MediaInfo, name: &str, reason: OfflineReason) -> Self {
        Self { info, name: name.to_string(), reason, last: Mutex::new(None) }
    }
    pub fn reason(&self) -> OfflineReason {
        self.reason
    }
}

impl MediaSource for SlateSource {
    fn info(&self) -> &MediaInfo {
        &self.info
    }
    fn video_frame(&self, req: FrameRequest) -> kition_media_source::Result<Arc<VideoFrame>> {
        let v = self.info.video.as_ref().ok_or(MediaError::NoStream("video"))?;
        let s = req.scale.clamp(1.0 / 64.0, 1.0).min(drawn_part(v.width, v.height) as f32);
        let (w, h) = (((v.width as f32 * s).round() as u32).max(2), ((v.height as f32 * s).round() as u32).max(2));
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        let fonts = fonts::revision();
        if let Some((drawn, f)) = last.as_ref()
            && *drawn == fonts
            && f.width == w
            && f.height == h
        {
            return Ok(Arc::new((**f).clone().with_pts(req.time)));
        }
        let px = kition_film_render::offline::slate_rgba8(w as usize, h as usize, &self.name, self.reason);
        let f = Arc::new(VideoFrame::rgba8(w, h, px));
        *last = Some((fonts, f.clone()));
        Ok(Arc::new((*f).clone().with_pts(req.time)))
    }
    fn audio(&self, _start: i64, frames: usize, sample_rate: u32) -> kition_media_source::Result<AudioBuffer> {
        Ok(AudioBuffer::silence(sample_rate, self.info.audio().map_or(2, |a| a.channels as usize), frames))
    }
}

/// A proxy standing in for its full-resolution media: reports the full-resolution info and hands
/// out the proxy's (smaller) frames. A proxy whose aspect ratio differs from the original is
/// resampled to the original's aspect so it lines up exactly.
pub struct ProxySource {
    pub proxy: SharedSource,
    pub info: MediaInfo,
    /// Where audio comes from when the proxy has fewer audio streams than the original.
    pub audio_from: Option<SharedSource>,
}

impl MediaSource for ProxySource {
    fn info(&self) -> &MediaInfo {
        &self.info
    }
    fn video_frame(&self, req: FrameRequest) -> kition_media_source::Result<Arc<VideoFrame>> {
        let full = self.info.video.as_ref().ok_or(MediaError::NoStream("video"))?;
        let pv = self.proxy.info().video.as_ref().map(|v| (v.width, v.height)).unwrap_or((full.width, full.height));
        // ask the proxy for the scale relative to its own size
        let k = (full.width as f32 / pv.0.max(1) as f32).max(1.0);
        let f = self.proxy.video_frame(FrameRequest { time: req.time, scale: (req.scale * k).min(1.0) })?;
        let want_h = (f.width as f64 * full.height as f64 / full.width.max(1) as f64).round() as u32;
        if want_h.abs_diff(f.height) <= 1 {
            return Ok(f);
        }
        // different aspect: resample (nearest) to the original's aspect at the proxy's width
        let src = f.to_rgba8();
        let (w, h) = (f.width as usize, want_h.max(1) as usize);
        let mut out = vec![0u8; w * h * 4];
        for y in 0..h {
            let sy = ((y as f64 + 0.5) * f.height as f64 / h as f64) as usize;
            let row = &src[sy.min(f.height as usize - 1) * w * 4..][..w * 4];
            out[y * w * 4..(y + 1) * w * 4].copy_from_slice(row);
        }
        Ok(Arc::new(VideoFrame::rgba8(w as u32, h as u32, out).with_pts(f.pts)))
    }
    fn audio(&self, start: i64, frames: usize, sample_rate: u32) -> kition_media_source::Result<AudioBuffer> {
        self.audio_from.as_ref().unwrap_or(&self.proxy).audio(start, frames, sample_rate)
    }
    fn audio_stream(&self, stream: usize, start: i64, frames: usize, sample_rate: u32) -> kition_media_source::Result<AudioBuffer> {
        self.audio_from.as_ref().unwrap_or(&self.proxy).audio_stream(stream, start, frames, sample_rate)
    }
    fn music(&self) -> Option<&kition_media_source::music::MusicTag> {
        self.audio_from.as_ref().unwrap_or(&self.proxy).music()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kition_film_project::ItemKind;

    /// A host whose whole-file read fails: opening must go through the reader.
    struct ReaderOnly(Arc<[u8]>);
    impl Services for ReaderOnly {
        fn read_file(&self, path: &str) -> std::io::Result<Vec<u8>> {
            Err(std::io::Error::other(format!("{path}: read whole")))
        }
        fn write_file(&self, _path: &str, _data: &[u8]) -> std::io::Result<()> {
            Ok(())
        }
        fn reader(&self, _path: &str) -> Option<std::io::Result<kition_media_source::SharedReader>> {
            Some(Ok(Arc::new(kition_media_source::reader::MemReader(self.0.clone()))))
        }
    }

    #[test]
    fn cyclic_subclips_do_not_recurse_in_media_or_rendering() {
        let mut project = Project::new("damaged references");
        let a = project.add_item(
            "A",
            kition_film_project::Label::Iris,
            ItemKind::Subclip {
                parent: ItemId(999),
                range: kition_media_time::TimeRange::new(kition_media_time::Tick::ZERO, kition_media_time::Tick(1000)),
                restrict_trims: false,
            },
            None,
        );
        let b = project.add_item(
            "B",
            kition_film_project::Label::Iris,
            ItemKind::Subclip {
                parent: a,
                range: kition_media_time::TimeRange::new(kition_media_time::Tick::ZERO, kition_media_time::Tick(1000)),
                restrict_trims: false,
            },
            None,
        );
        let pool = MediaPool::default();
        for parent in [a, b] {
            let ItemKind::Subclip { parent: reference, .. } = &mut project.item_mut(a).unwrap().kind else { panic!() };
            *reference = parent;
            assert!(pool.source_for(&project, a, &crate::FsServices).is_none());
            assert!(pool.full_res_source(&project, a, &crate::FsServices).is_none());
            assert!(crate::media_duration(&project, &pool, a).is_none());
            assert!(kition_film_render::source_size(&project, a).is_none());
            assert!(project.resolve_media(a).is_none());
            assert!(kition_film_render::colorman::override_of(&project, a).is_none());
            assert!(kition_film_render::colorman::source_peak_nits(&project, a).is_none());
            assert!(crate::sync::project_clip(&project, a).is_none());
            let mut session = crate::Session { project: Arc::new(project.clone()), ..Default::default() };
            session.state.project_selection = vec![a];
            assert!(!session.is_enabled("file.mediaProperties"));
            assert!(session.execute("transcript.generate", serde_json::json!({"items":[a.0]})).is_err());
        }
    }

    /// A dialog's preview (Link Media, Make Offline) runs on a scratch session whose pool
    /// is a fork: what the fork opens, relinks, evicts, or marks offline never reaches the
    /// document's pool, whose decoded sources stay the same `Arc`s.
    #[test]
    fn a_fork_keeps_what_it_opens_relinks_and_marks_offline_to_itself() {
        let wav = kition_media_source::wav::write_wav16(&[0.0, 0.5, -0.5, 0.25], 2, 48_000);
        let pool = MediaPool::default();
        let source = pool.open_file("a.wav", &ReaderOnly(wav.clone().into())).unwrap();
        let (kept, lost) = (ItemId(1), ItemId(2));
        pool.insert_file(kept, "a.wav", source.clone());
        pool.set_offline(lost, kition_film_render::offline::OfflineReason::Missing, "lost.wav", "not found");
        let fork = pool.fork();
        assert!(Arc::ptr_eq(&fork.cached(kept).unwrap(), &source), "the fork shares the decoded source");
        // the fork relinks the lost item, marks the kept one offline, then forgets it
        let relinked = fork.open_file("b.wav", &ReaderOnly(wav.into())).unwrap();
        fork.insert_file(lost, "b.wav", relinked);
        fork.set_offline(kept, kition_film_render::offline::OfflineReason::Unreadable, "a.wav", "bad data");
        assert!(fork.offline_status(lost).is_none());
        assert!(fork.offline_status(kept).is_some());
        fork.remove(kept);
        fork.set_use_proxies(!pool.use_proxies());
        // the document's pool is as it was
        assert!(Arc::ptr_eq(&pool.cached(kept).unwrap(), &source));
        assert!(pool.cached(lost).is_none());
        assert!(pool.offline_status(kept).is_none());
        assert_eq!(pool.offline_status(lost).map(|status| status.path), Some("lost.wav".to_string()));
        assert_ne!(pool.use_proxies(), fork.use_proxies());
        assert_eq!(pool.open_sources(), 1);
        fork.clear();
        assert!(Arc::ptr_eq(&pool.cached(kept).unwrap(), &source));
    }

    /// A matte, and an offline file, larger than any frame, as an older version could make them: they are
    /// drawn at a size that fits in memory, and stand for the size they have. A frame was drawn whole at
    /// the stored size, 40 GB of it for the first.
    #[test]
    fn a_picture_larger_than_a_frame_is_drawn_at_a_size_that_fits() {
        use kition_media_source::Generator;
        use kition_media_time::{FrameRate, Tick};
        let mut project = Project::new("Mattes");
        let pool = MediaPool::default();
        let sizes = [
            (100_000, 100_000, false),
            (32_769, 2, false),
            (200_000, 1000, false),
            (3, 4_000_000_000, false),
            (1920, 1080, false),
            (200_000, 1000, true),
            (1920, 1080, true),
        ];
        for (width, height, offline) in sizes {
            let label = format!("{width}x{height} offline={offline}");
            let red = Generator::ColorMatte { color: [1.0, 0.0, 0.0, 1.0] };
            let info = GeneratorSource::new(red.clone(), width, height, FrameRate::FPS_24, Tick::from_units(5, 1)).info().clone();
            let clip = MediaClip {
                media: if offline { MediaRef::File { path: "gone.mov".into() } } else { MediaRef::Generator(red) },
                info,
                interpret: Default::default(),
                mark_in: None,
                mark_out: None,
                markers: vec![],
                offline,
                proxy: None,
                identity: None,
            };
            let item = project.add_item(&label, kition_film_project::Label::Iris, ItemKind::Media(clip), None);
            let source = pool.source_for(&project, item, &crate::FsServices).unwrap();
            let video = source.info().video.as_ref().unwrap();
            assert_eq!((video.width, video.height), (width, height), "{label}: the size it stands for");
            // The scale asked for is of that size: a small picture is as small as of any other item. (A
            // generator draws at 64 scales.)
            for scale in [1.0_f32, 0.05] {
                let frame = source.video_frame(FrameRequest { time: Tick::ZERO, scale }).unwrap();
                assert!(u64::from(frame.width) * u64::from(frame.height) <= 7680 * 4320, "{label}: {}x{}", frame.width, frame.height);
                let drawn = (width as f32 * scale.min(drawn_part(width, height) as f32)).max(2.0);
                assert!((frame.width as f32 - drawn).abs() <= drawn * 0.08 + 1.0, "{label} at {scale}: {} for {drawn}", frame.width);
            }
        }
    }

    #[test]
    fn open_file_prefers_the_hosts_reader() {
        let wav = kition_media_source::wav::write_wav16(&[0.0, 0.5, -0.5, 0.25], 2, 48_000);
        let s = MediaPool::default().open_file("a.wav", &ReaderOnly(wav.into())).unwrap();
        assert!(s.info().has_audio());
    }

    /// A native host reads media in place instead of loading every clip into memory.
    #[cfg(any(unix, windows))]
    #[test]
    fn fs_services_open_media_through_a_file_reader() {
        let dir = std::env::temp_dir().join(format!("kition-film-pool-reader-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.wav");
        let wav = kition_media_source::wav::write_wav16(&[0.0, 0.5, -0.5, 0.25], 2, 48_000);
        std::fs::write(&path, &wav).unwrap();
        let p = path.to_string_lossy().to_string();
        let r = crate::FsServices.reader(&p).expect("a reader").unwrap();
        assert_eq!(r.len(), wav.len() as u64);
        assert!(MediaPool::default().open_file(&p, &crate::FsServices).unwrap().info().has_audio());
        let missing = dir.join("missing.wav").to_string_lossy().to_string();
        assert!(matches!(MediaPool::default().open_file(&missing, &crate::FsServices), Err(MediaError::Offline(_))));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
