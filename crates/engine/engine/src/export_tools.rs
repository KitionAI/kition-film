//! Export mode for every client: export presets (built-in + the user's), building
//! [`ExportSettings`] from a preset plus overrides, and the export queue.
//!
//! - **Presets.** Built-ins come from [`kition_film_export::presets`]; user presets and favourites
//!   persist in `<data dir>/export-presets.json`
//!   (`{"format": "kition-film.export-presets", "version": 1, "presets": […], "favorites": […]}`); the
//!   same format is used to import / export preset files. A user preset shadows a built-in of the
//!   same name. Names compare case- and punctuation-insensitively.
//! - **Settings.** Every export command takes `preset` (a name), `settings` (an
//!   [`ExportSettings`] JSON object in camelCase, merged over the preset) and a few flat
//!   overrides (`format`, `width`/`height`, `fps`, `bitrate`, …), plus `path`, `sequence` and
//!   `timeSpan` (`entire` | `inOut` | `workArea` | `custom` with `start…` / `end…` times), with
//!   `file.export`'s parameter names.
//! - **Queue** (session state, not saved with the project). `export.queue.add` snapshots the
//!   project and resolves the settings; `export.queue.start` encodes the ready items one after
//!   another as ordinary background jobs ([`crate::Job`], visible in `job.list`); the frontend's
//!   per-frame [`Session::poll_persistence`] (or `export.queue.list`) advances it.
//!
//! Commands: `export.presets.{list,get,save,delete,favorite,import,export}`, `export.formats`,
//! `export.resolve`, `export.queue.{add,list,start,stop,cancel,retry,remove,move,clear}`;
//! `file.export` uses the same settings builder for its media formats.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use kition_film_export::presets::{DEFAULT_PRESET, preset_key};
use kition_film_export::{ExportPreset, ExportSettings, Format, HardwareEncoding};
use kition_film_project::{ItemId, Project};
use kition_media_time::{FrameRate, Tick, TimeRange};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::commands::{CommandSpec, always, bad, bool_p, f64_p, has_seq, str_p, time_at, u64_p};
use crate::{EngineError, Event, Result, Session};

pub const FILE_FORMAT: &str = "kition-film.export-presets";
const LIBRARY_FILE: &str = "export-presets.json";

// ---------------------------------------------------------------------------------------------
// preset library
// ---------------------------------------------------------------------------------------------

#[derive(Default, Serialize, Deserialize)]
struct PresetFile {
    format: String,
    version: u32,
    #[serde(default)]
    presets: Vec<ExportPreset>,
    #[serde(default)]
    favorites: Vec<String>,
}

/// User export presets and favourites (+ where they persist).
#[derive(Default)]
pub struct ExportPresetLibrary {
    pub user: Vec<ExportPreset>,
    /// Favourite preset names (built-in or user).
    pub favorites: Vec<String>,
    dir: Option<PathBuf>,
}

impl ExportPresetLibrary {
    /// Persist in `data_dir` (and load what is there).
    pub fn set_dir(&mut self, data_dir: &Path) {
        self.dir = Some(data_dir.to_path_buf());
        let path = data_dir.join(LIBRARY_FILE);
        if let Ok(bytes) = std::fs::read(&path) {
            match parse_file(&bytes) {
                Ok(f) => {
                    self.user = f.presets;
                    self.favorites = f.favorites;
                }
                Err(e) => log::warn!("{}: {e}", path.display()),
            }
        }
    }

    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    fn persist(&self) -> std::result::Result<(), String> {
        let Some(d) = &self.dir else { return Ok(()) };
        let _ = std::fs::create_dir_all(d);
        kition_film_format::atomic_write(&d.join(LIBRARY_FILE), &file_bytes(&self.user, &self.favorites)).map_err(|e| e.to_string())
    }

    /// Built-in and user presets (user presets shadow built-ins of the same name).
    pub fn all(&self) -> Vec<ExportPreset> {
        let mut v: Vec<ExportPreset> = kition_film_export::builtin_presets()
            .into_iter()
            .filter(|b| !self.user.iter().any(|u| preset_key(&u.name) == preset_key(&b.name)))
            .collect();
        v.extend(self.user.iter().cloned());
        v
    }

    pub fn find(&self, name: &str) -> Option<ExportPreset> {
        let k = preset_key(name);
        self.user.iter().find(|p| preset_key(&p.name) == k).cloned().or_else(|| kition_film_export::presets::find_builtin(name))
    }

    pub fn is_favorite(&self, name: &str) -> bool {
        let k = preset_key(name);
        self.favorites.iter().any(|f| preset_key(f) == k)
    }
}

fn file_bytes(presets: &[ExportPreset], favorites: &[String]) -> Vec<u8> {
    let f = PresetFile { format: FILE_FORMAT.into(), version: 1, presets: presets.to_vec(), favorites: favorites.to_vec() };
    serde_json::to_vec_pretty(&f).unwrap_or_default()
}

fn parse_file(bytes: &[u8]) -> std::result::Result<PresetFile, String> {
    let f: PresetFile = serde_json::from_slice(bytes).map_err(|e| format!("not an export preset file: {e}"))?;
    if f.format != FILE_FORMAT {
        return Err(format!("not an export preset file (format `{}`)", f.format));
    }
    if f.version > 1 {
        return Err(format!("export preset file version {} is newer than this build reads (1)", f.version));
    }
    if let Some(p) = f.presets.iter().find(|p| p.name.trim().is_empty()) {
        return Err(format!("a preset has no name ({:?})", p.category));
    }
    Ok(f)
}

// ---------------------------------------------------------------------------------------------
// settings
// ---------------------------------------------------------------------------------------------

/// Deep-merge `patch` into `base` (objects merge, everything else replaces).
fn merge(base: &mut Value, patch: &Value) {
    match (base, patch) {
        (Value::Object(b), Value::Object(p)) => {
            for (k, v) in p {
                merge(b.entry(k.clone()).or_insert(Value::Null), v);
            }
        }
        (b, p) => *b = p.clone(),
    }
}

/// A frame rate from a number of frames per second (29.97 → 30000/1001) or "num/den".
pub fn parse_rate(v: &Value) -> Option<FrameRate> {
    if let Some(s) = v.as_str() {
        if let Some((n, d)) = s.split_once('/') {
            return Some(FrameRate::new(n.trim().parse().ok()?, d.trim().parse().ok()?));
        }
        return parse_rate(&json!(s.trim().parse::<f64>().ok()?));
    }
    let f = v.as_f64().filter(|f| *f > 0.0 && *f <= 1000.0)?;
    let ntsc = [(23.976, FrameRate::FPS_23_976), (29.97, FrameRate::FPS_29_97), (59.94, FrameRate::FPS_59_94), (119.88, FrameRate::FPS_119_88)];
    if let Some((_, r)) = ntsc.iter().find(|(x, _)| (f - x).abs() < 0.01) {
        return Some(*r);
    }
    if (f - f.round()).abs() < 1e-6 { Some(FrameRate::new(f.round() as i64, 1)) } else { Some(FrameRate::new((f * 1000.0).round() as i64, 1000)) }
}

/// The highest bitrate a parameter takes, in bits per second: the encoders count whole kilobits
/// per second in 32 bits.
const MAX_BITRATE: u64 = u32::MAX as u64 * 1000;

/// A bitrate parameter `key`, in bits per second: a whole number from 0 to [`MAX_BITRATE`]
/// (integer-valued floats, as JSON from many clients, are whole numbers).
fn bitrate_p(p: &Value, key: &str, cmd: &str) -> Result<Option<u64>> {
    let Some(value) = p.get(key).filter(|v| !v.is_null()) else { return Ok(None) };
    let exact = value
        .as_u64()
        .or_else(|| value.as_f64().filter(|f| f.is_finite() && f.fract() == 0.0 && *f >= 0.0 && *f <= MAX_BITRATE as f64).map(|f| f as u64))
        .filter(|v| *v <= MAX_BITRATE);
    exact.map(Some).ok_or_else(|| bad(cmd, format!("`{key}` must be a whole number of bits per second from 0 to {MAX_BITRATE}, got {value}")))
}

/// The preset named in `p` (or None), and the settings: preset ⊕ `settings` ⊕ flat overrides.
pub fn settings_from_params(s: &Session, p: &Value, cmd: &str) -> Result<(Option<ExportPreset>, ExportSettings)> {
    let preset = match str_p(p, "preset") {
        Some(name) => {
            Some(s.export_presets.find(name).ok_or_else(|| bad(cmd, format!("no export preset named `{name}` (see export.presets.list)")))?)
        }
        None => None,
    };
    let mut settings = preset.as_ref().map(|x| x.settings.clone()).unwrap_or_default();
    if preset.is_none()
        && let Some(f) = str_p(p, "format")
    {
        settings.format = Format::from_name(f).ok_or_else(|| bad(cmd, format!("unknown format `{f}`")))?;
    }
    if let Some(patch) = p.get("settings").filter(|v| v.is_object()) {
        let mut v = serde_json::to_value(&settings).map_err(|e| EngineError::Other(e.to_string()))?;
        merge(&mut v, patch);
        settings = serde_json::from_value(v).map_err(|e| bad(cmd, format!("settings: {e}")))?;
    }
    // flat overrides (file.export's media parameters and a few common ones)
    if let Some(f) = str_p(p, "format") {
        settings.format = Format::from_name(f).ok_or_else(|| bad(cmd, format!("unknown format `{f}`")))?;
    }
    if let Some(v) = f64_p(p, "scale") {
        settings.scale = v as f32;
    }
    if let Some(v) = bool_p(p, "audio") {
        settings.include_audio = v;
    }
    if let Some(v) = u64_p(p, "quality") {
        settings.quality = v.min(100) as u8;
    }
    if let Some(v) = bitrate_p(p, "bitrate", cmd)? {
        settings.bitrate = v;
        settings.adaptive_bitrate = None;
    }
    if let Some(v) = bitrate_p(p, "maxBitrate", cmd)? {
        settings.max_bitrate = Some(v);
    }
    if let Some(v) = str_p(p, "bitrateMode") {
        settings.bitrate_mode = serde_json::from_value(json!(v)).map_err(|_| bad(cmd, "bitrateMode: cbr | vbr1Pass | vbr2Pass | quality"))?;
    }
    // H.264 has no quality of its own: a `quality` asked for without a bitrate or a bitrate mode
    // means constant quality (the mapping is `kition_film_export::h264_crf`); without `quality`
    // the bitrate controls apply as before
    if p.get("quality").is_some() && p.get("bitrate").is_none() && p.get("bitrateMode").is_none() && settings.video_format() == Format::H264 {
        settings.bitrate_mode = kition_film_export::BitrateMode::Quality;
    }
    if let Some(v) = crate::commands::checked_u32_p(p, "keyframeDistance", cmd)? {
        settings.keyframe_distance = Some(v);
    }
    if let Some(v) = p.get("hardwareEncoding") {
        settings.hardware_encoding = match v {
            Value::Bool(on) => {
                if *on {
                    HardwareEncoding::Auto
                } else {
                    HardwareEncoding::Off
                }
            }
            other => serde_json::from_value(other.clone()).map_err(|_| bad(cmd, "hardwareEncoding: off | auto"))?,
        };
    }
    if let Some(v) = bool_p(p, "burnCaptions") {
        settings.burn_captions = v;
    }
    if let Some(v) = str_p(p, "proresProfile") {
        settings.prores_profile = v.to_string();
    }
    if let Some(v) = str_p(p, "dnxProfile") {
        settings.dnx_profile = v.to_string();
    }
    if let Some(v) = str_p(p, "apvProfile") {
        settings.apv_profile = v.to_string();
    }
    if let Some(v) = str_p(p, "mxfVideoCodec") {
        settings.mxf_video_codec = serde_json::from_value(json!(v)).map_err(|_| bad(cmd, "mxfVideoCodec: dnxhr | proRes | h264"))?;
    }
    if let Some(v) = bool_p(p, "sdr") {
        settings.sdr = v;
    }
    if let Some(v) = bool_p(p, "alphaChannel") {
        settings.alpha_channel = v;
    }
    match (crate::commands::checked_u32_p(p, "width", cmd)?, crate::commands::checked_u32_p(p, "height", cmd)?) {
        (Some(w), Some(h)) => settings.frame_size = Some((w, h)),
        (None, None) => {}
        _ => return Err(bad(cmd, "provide both width and height")),
    }
    if let Some(v) = p.get("fps") {
        settings.frame_rate = Some(parse_rate(v).ok_or_else(|| bad(cmd, "fps: a number (29.97) or \"num/den\""))?);
    }
    if let Some(v) = str_p(p, "captionSidecar") {
        settings.caption_sidecar = (!v.is_empty() && v != "none").then(|| v.to_ascii_lowercase());
    }
    if let Some(v) = f64_p(p, "loudness") {
        settings.effects.loudness.enabled = true;
        settings.effects.loudness.target = v;
    }
    settings.validate().map_err(|e| bad(cmd, e.to_string()))?;
    Ok((preset, settings))
}

/// The sequence an export command targets (`sequence` param, else the active one).
pub fn sequence_param(s: &Session, p: &Value, cmd: &str) -> Result<ItemId> {
    match u64_p(p, "sequence") {
        Some(id) => {
            let id = ItemId(id);
            s.project.sequence(id).map(|_| id).ok_or_else(|| bad(cmd, "no such sequence"))
        }
        None => s.state.active_sequence.ok_or(EngineError::NoSequence),
    }
}

/// Export ▸ Range, the `timeSpan` parameter: `entire` | `inOut` | `workArea` | `custom` (`start…` /
/// `end…` times). None = the default (In/Out when set, else the whole sequence); bare `start…` /
/// `end…` times without a `timeSpan` mean `custom`. Frames and timecodes are those of `seq`, which
/// need not be the active sequence.
pub fn range_param(s: &Session, project: &Project, seq: ItemId, v: Option<&Value>, p: &Value, cmd: &str) -> Result<Option<TimeRange>> {
    let q = project.sequence(seq).ok_or(EngineError::NoSequence)?;
    q.check_bounds().map_err(|e| bad(cmd, e))?;
    let fd = q.settings.frame_rate.frame_duration();
    let whole = TimeRange::from_bounds(Tick::ZERO, q.duration().max(fd));
    let playhead = s.state.playheads.get(&seq).copied().unwrap_or_default();
    let time = |prefix: &str| time_at(p, prefix, q.settings.frame_rate, q.settings.drop_frame, playhead);
    let mode = match v {
        None | Some(Value::Null) if time("start").is_some() || time("end").is_some() => "custom".to_string(),
        None | Some(Value::Null) => return Ok(None),
        Some(Value::String(m)) => m.to_ascii_lowercase().replace(['-', '_', ' ', '/'], ""),
        Some(o @ Value::Object(_)) => return range_param(s, project, seq, o.get("mode").or(Some(&json!("custom"))), o, cmd),
        Some(other) => return Err(bad(cmd, format!("timeSpan: unexpected {other}"))),
    };
    let range = match mode.as_str() {
        "entire" | "entiresequence" | "sequence" | "all" => whole,
        "inout" | "sequenceinout" => {
            kition_film_export::export_range(project, seq, &ExportSettings::default()).map_err(|e| bad(cmd, e.to_string()))?
        }
        "workarea" => q.work_area.ok_or_else(|| bad(cmd, "the sequence has no work area"))?,
        "custom" => {
            let a = time("start").ok_or_else(|| bad(cmd, "custom range: need `start` (ticks), `startFrame` or `startTimecode`"))?;
            let b = time("end").ok_or_else(|| bad(cmd, "custom range: need `end` (ticks), `endFrame` or `endTimecode`"))?;
            if b <= a {
                return Err(bad(cmd, "custom range: end must be after start"));
            }
            let duration = b.0.checked_sub(a.0).ok_or_else(|| bad(cmd, "custom range: duration overflows"))?;
            TimeRange::new(a, Tick(duration))
        }
        other => return Err(bad(cmd, format!("timeSpan `{other}`: entire | inOut | workArea | custom"))),
    };
    kition_film_export::validate_range(range).map_err(|e| bad(cmd, e.to_string()))?;
    Ok(Some(range))
}

/// Where exports go when no path is given: next to the saved project, else ~/Movies, else the
/// home directory, else the temporary directory.
pub fn default_export_dir(s: &Session) -> PathBuf {
    if let Some(d) = s.path.as_deref().and_then(|p| Path::new(p).parent()).filter(|d| !d.as_os_str().is_empty()) {
        return d.to_path_buf();
    }
    if s.host_files_only {
        // the document's own folder (the host's, in memory until it saves the export)
        return PathBuf::new();
    }
    if cfg!(target_arch = "wasm32") {
        // the web build's virtual file table: written files are offered as downloads
        return PathBuf::from("/exports");
    }
    if let Some(h) = crate::media_browser::std_home_dir() {
        let movies = Path::new(&h).join("Movies");
        return if movies.is_dir() { movies } else { PathBuf::from(h) };
    }
    crate::temp_dir()
}

fn file_safe(n: &str) -> String {
    let s: String = n.chars().map(|c| if c.is_alphanumeric() || " -_().".contains(c) { c } else { '_' }).collect();
    let s = s.trim().to_string();
    if s.is_empty() { "Export".into() } else { s }
}

/// `path` with the settings' extension (added when missing; image sequences keep theirs).
fn with_extension(path: &str, settings: &ExportSettings) -> String {
    let ext = settings.extension();
    match Path::new(path).extension().and_then(|e| e.to_str()) {
        Some(e) if e.eq_ignore_ascii_case(ext) || (settings.format == Format::TiffSequence && e.eq_ignore_ascii_case("tiff")) => path.to_string(),
        Some(_) if settings.is_image_sequence() || matches!(settings.format, Format::Aiff) => {
            format!("{}.{ext}", path.rsplit_once('.').map_or(path, |x| x.0))
        }
        _ => format!("{path}.{ext}"),
    }
}

/// `~/` expanded to the home directory (`USERPROFILE` on Windows). On Windows `/` becomes `\`:
/// after a `\\?\` prefix (what `canonicalize` returns) `/` is not a separator.
pub fn expand_home(p: &str) -> String {
    let p = match (p.strip_prefix("~/"), crate::media_browser::std_home_dir()) {
        (Some(rest), Some(h)) => format!("{h}/{rest}"),
        _ => p.to_string(),
    };
    if cfg!(windows) { p.replace('/', "\\") } else { p }
}

/// `x` names a folder: it ends in a separator or already exists as one.
fn is_folder(x: &str) -> bool {
    x.ends_with(['/', '\\']) || Path::new(x).is_dir()
}

/// Output path for `seq`: the `path` param (a file, or a directory ending in `/` or existing), else
/// `<default dir>/<sequence name>.<ext>`; `suffix` distinguishes several items.
fn output_path(s: &Session, p: &Value, seq: ItemId, settings: &ExportSettings, suffix: Option<usize>) -> String {
    let name = s.project.item(seq).map(|i| i.name.clone()).unwrap_or_else(|| "Sequence".into());
    // a kit's host owns every file: no home folder, and no folder looked up on disk
    let base = match str_p(p, "path").map(|x| if s.host_files_only { x.to_string() } else { expand_home(x) }) {
        Some(x) if x.ends_with(['/', '\\']) || (!s.host_files_only && is_folder(&x)) => {
            Path::new(&x).join(file_safe(&name)).to_string_lossy().to_string()
        }
        Some(x) => x,
        None => default_export_dir(s).join(file_safe(&name)).to_string_lossy().to_string(),
    };
    let path = with_extension(&base, settings);
    match suffix {
        Some(n) if n > 0 => match path.rsplit_once('.') {
            Some((a, e)) => format!("{a}_{}.{e}", n + 1),
            None => format!("{path}_{}", n + 1),
        },
        _ => path,
    }
}

/// Write the caption sidecar (`settings.caption_sidecar`) next to `path` for `range` of `seq`.
fn write_sidecar(s: &Session, project: &Project, seq: ItemId, settings: &ExportSettings) -> Result<Option<String>> {
    let Some(kind) = settings.caption_sidecar.as_deref() else { return Ok(None) };
    let q = project.sequence(seq).ok_or(EngineError::NoSequence)?;
    let Some(track) = q.caption_tracks.first() else { return Ok(None) };
    let format = kition_film_captions::Format::from_name(kind).ok_or_else(|| bad("export", format!("caption sidecar `{kind}`: srt | vtt")))?;
    let range = kition_film_export::export_range(project, seq, settings).map_err(|e| EngineError::Other(e.to_string()))?;
    let doc = kition_film_captions::document_of_range(track, range);
    let bytes = kition_film_captions::write(
        &doc,
        format,
        kition_film_captions::WriteOptions { drop_frame: q.settings.drop_frame, rate: Some(q.settings.frame_rate) },
    );
    let ext = if format == kition_film_captions::Format::WebVtt { "vtt" } else { kind };
    let path = format!("{}.{ext}", settings.path.rsplit_once('.').map_or(settings.path.as_str(), |x| x.0));
    s.services.write_file(&path, &bytes).map_err(|e| EngineError::Other(format!("{path}: {e}")))?;
    Ok(Some(path))
}

/// Why an export of numbered pictures stops at [`crate::Services::export_room`].
pub const NO_EXPORT_ROOM: &str =
    "the exported pictures are larger together than the editor can hold: choose a shorter time span, a smaller size, or a movie format";

/// The files an export handed to [`crate::Services::write_file`], as they were written, each with the
/// write that made it ([`crate::Services::held_write`]).
pub type Written = Arc<std::sync::Mutex<Vec<(String, u64)>>>;

/// Run an export of `seq` in `project` as a background job (or now, with `wait`); returns the job id.
/// What it hands to the host's [`crate::Services::write_file`] is listed in `written`.
pub fn spawn_export(
    s: &mut Session,
    project: Arc<Project>,
    seq: ItemId,
    mut settings: ExportSettings,
    label: String,
    wait: bool,
    written: &Written,
) -> Result<u64> {
    let format = settings.format;
    if !kition_film_export::available(format) {
        return Err(EngineError::Other(format!("{} export is not available (no encoder registered)", format.label())));
    }
    if s.host_files_only && settings.effects.image_overlay.enabled && !settings.effects.image_overlay.path.is_empty() {
        return Err(crate::host_files_only_error("An export's image overlay (it reads a picture by path)"));
    }
    // Numbered pictures wait together for the end of their export; any other export is one file,
    // already made in memory when it gets here.
    let room = s.services.export_room().filter(|_| settings.is_image_sequence());
    if s.services.export_in_memory() || s.host_files_only {
        let (services, written) = (s.services.clone(), written.clone());
        let made = AtomicU64::new(0);
        settings.sink = Some(kition_film_export::OutputSink(Arc::new(move |path: &str, data: Vec<u8>| {
            // A compressed picture says its size only now; the first is kept whatever its size.
            let bytes = data.len() as u64;
            let before = made.fetch_add(bytes, Ordering::Relaxed);
            if before > 0 && room.is_some_and(|room| before.saturating_add(bytes) > room) {
                return Err(std::io::Error::other(NO_EXPORT_ROOM));
            }
            services.write_file(path, &data)?;
            written.lock().unwrap_or_else(|e| e.into_inner()).push((path.to_owned(), services.held_write(path)));
            Ok(())
        })));
    }
    if let Some(dir) =
        Path::new(&settings.path).parent().filter(|d| !d.as_os_str().is_empty() && !s.services.export_in_memory() && !s.host_files_only)
    {
        let _ = std::fs::create_dir_all(dir);
    }
    // Uncompressed pictures say their size ahead: too many of them are refused before the first.
    if let Some(room) = room
        && kition_film_export::pictures_size(&project, seq, &settings).map_err(|e| EngineError::Other(e.to_string()))?.is_some_and(|size| size > room)
    {
        return Err(EngineError::Other(NO_EXPORT_ROOM.into()));
    }
    let sidecar = write_sidecar(s, &project, seq, &settings)?.map(|path| (path.clone(), s.services.held_write(&path)));
    written.lock().unwrap_or_else(|e| e.into_inner()).extend(sidecar);
    let id = s.jobs.iter().map(|j| j.id).max().unwrap_or(0) + 1;
    let job = crate::Job { id, label, progress: Default::default(), result: Default::default() };
    // Export always renders full-resolution media, whatever the proxy toggle says.
    let provider = s.media.full_res_provider(project.clone(), s.services.clone());
    let (prog, res) = (job.progress.clone(), job.result.clone());
    if cfg!(target_arch = "wasm32") && !wait && kition_film_export::stepped(format) {
        // No threads: the host advances the export between UI frames (`Session::pump_jobs`).
        let mut exporter = kition_film_export::Exporter::new(project, seq, &settings, &prog).map_err(|e| EngineError::Other(e.to_string()))?;
        exporter.set_batch(1);
        s.jobs.push(job);
        s.stepped.push(crate::SteppedJob {
            job: id,
            work: crate::SteppedWork::Export { exporter: Box::new(exporter), provider },
            progress: prog,
            result: res,
        });
        return Ok(id);
    }
    let run = move || {
        let r = kition_film_export::export(&project, seq, &settings, &provider, &prog).map_err(|e| e.to_string());
        if let Err(e) = &r {
            *prog.error.lock().unwrap_or_else(|x| x.into_inner()) = Some(e.clone());
            prog.finished.store(true, Ordering::Relaxed);
        }
        *res.lock().unwrap_or_else(|x| x.into_inner()) = Some(r);
    };
    let run = crate::export_tools::guard_job(job.progress.clone(), job.result.clone(), run);
    s.jobs.push(job);
    if wait || cfg!(target_arch = "wasm32") {
        run();
    } else {
        std::thread::Builder::new().name("kition-film-export".into()).spawn(run).map_err(|e| EngineError::Other(e.to_string()))?;
    }
    Ok(id)
}

/// Last-resort guard for a background job body (export, previews, proxies, …): a panic marks the
/// job failed with an error instead of killing its thread and leaving the job "running" forever.
pub(crate) fn guard_job(
    progress: Arc<kition_film_export::Progress>,
    result: Arc<std::sync::Mutex<Option<std::result::Result<kition_film_export::Report, String>>>>,
    run: impl FnOnce() + Send + 'static,
) -> impl FnOnce() + Send + 'static {
    move || {
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).is_err() {
            fail_job(&progress, &result);
        }
    }
}

/// Marks a job whose body panicked failed, with [`guard_job`]'s message.
pub(crate) fn fail_job(
    progress: &kition_film_export::Progress,
    result: &std::sync::Mutex<Option<std::result::Result<kition_film_export::Report, String>>>,
) {
    let msg = "internal error; the job was stopped".to_string();
    *progress.error.lock().unwrap_or_else(|x| x.into_inner()) = Some(msg.clone());
    progress.finished.store(true, Ordering::Relaxed);
    *result.lock().unwrap_or_else(|x| x.into_inner()) = Some(Err(msg));
}

fn file_name(path: &str) -> String {
    Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| path.to_string())
}

// ---------------------------------------------------------------------------------------------
// file.export
// ---------------------------------------------------------------------------------------------

/// The formats `file.export` writes, by extension: the manifest's `exports`, in its order.
pub const EXPORT_FORMATS: &[&str] =
    &["mp4", "mov", "mxf", "png", "tif", "bmp", "gif", "wav", "aif", "edl", "xml", "fcpxml", "otio", "aaf", "omf", "ale"];

/// The formats the encoder writes (a movie, numbered stills, a picture loop or a sound file).
const MEDIA: &[&str] = &["mp4", "mov", "mxf", "png", "tif", "bmp", "gif", "wav", "aif"];
/// Movies: a video codec with its rate controls, and sound beside the picture.
const MOVIES: &[&str] = &["mp4", "mov", "mxf"];
/// The media formats with a picture.
const PICTURES: &[&str] = &["mp4", "mov", "mxf", "png", "tif", "bmp", "gif"];
/// The media formats with sound.
const SOUND: &[&str] = &["mp4", "mov", "mxf", "wav", "aif"];
/// Every format written from a sequence (all but the media log).
const SEQUENCES: &[&str] = &["mp4", "mov", "mxf", "png", "tif", "bmp", "gif", "wav", "aif", "edl", "xml", "fcpxml", "otio", "aaf", "omf"];
const AAF_OMF: &[&str] = &["aaf", "omf"];

/// Every parameter of `file.export` and the formats it applies to (CM-F3: a parameter given for
/// another format is refused, not ignored).
const EXPORT_PARAM_FORMATS: &[(&str, &[&str])] = &[
    ("format", EXPORT_FORMATS),
    ("path", EXPORT_FORMATS),
    ("sequence", SEQUENCES),
    ("preset", MEDIA),
    ("settings", MEDIA),
    ("timeSpan", MEDIA),
    ("start", MEDIA),
    ("startFrame", MEDIA),
    ("startTimecode", MEDIA),
    ("end", MEDIA),
    ("endFrame", MEDIA),
    ("endTimecode", MEDIA),
    ("wait", MEDIA),
    ("captionSidecar", MEDIA),
    ("codec", MOVIES),
    ("opAtom", &["mxf"]),
    ("width", PICTURES),
    ("height", PICTURES),
    ("fps", PICTURES),
    ("scale", PICTURES),
    ("burnCaptions", PICTURES),
    ("quality", MOVIES),
    ("bitrate", MOVIES),
    ("bitrateMode", MOVIES),
    ("maxBitrate", MOVIES),
    ("keyframeDistance", MOVIES),
    ("hardwareEncoding", MOVIES),
    ("audio", MOVIES),
    ("sdr", MOVIES),
    ("proresProfile", &["mov", "mxf"]),
    ("dnxProfile", &["mov", "mxf"]),
    ("apvProfile", &["mov"]),
    ("alphaChannel", &["png", "tif"]),
    ("loudness", SOUND),
    ("mixdownVideo", &["aaf"]),
    ("mixdownFormat", &["aaf"]),
    ("smallSectors", &["aaf"]),
    ("title", &["omf"]),
    ("audioMedia", AAF_OMF),
    ("audioFormat", AAF_OMF),
    ("sampleRate", AAF_OMF),
    ("bitDepth", AAF_OMF),
    ("trimAudio", AAF_OMF),
    ("handles", AAF_OMF),
    ("renderAudioEffects", AAF_OMF),
    ("breakoutToMono", AAF_OMF),
    ("ids", &["ale"]),
];

/// `file.export`'s parameters in kit command notation. The formats each applies to are
/// [`EXPORT_PARAM_FORMATS`]'s: the kit's binding writes them into each description as the sentence
/// `Formats: mp4, mov.` (KitCommon 1.0 CM-F3), so the notes here say only what the value is.
pub const EXPORT_PARAMS: &str = concat!(
    // `format` has no note: a key with a note is not required (kit command notation); the
    // command's description names what each format is.
    r#"{"format":"mp4|mov|mxf|png|tif|bmp|gif|wav|aif|edl|xml|fcpxml|otio|aaf|omf|ale","#,
    r#""path":str (the file to write; absent: the export's default name beside the project, which the result names, and the bytes stay with the caller's host)?,"#,
    r#""sequence":id (the sequence to export; default the active one)?,"#,
    r#""preset":str (an export preset whose container is the format)?,"#,
    r#""settings":ExportSettings (export settings merged over the preset)?,"#,
    r#""timeSpan":"entire|inOut|workArea|custom" (the part of the sequence; default In to Out when both are set, else all)?,"#,
    r#""start":ticks? (start of a custom time span),"startFrame":i64?,"startTimecode":str?,"end":ticks? (end of a custom time span),"endFrame":i64?,"endTimecode":str?,"#,
    r#""wait":bool=false (encode before answering instead of as a background job)?,"#,
    r#""captionSidecar":"srt|vtt" (a caption file beside the export)?,"#,
    r#""codec":"h264|prores|dnxhr|apv|mjpeg" (the video codec: mp4 h264; mov prores, dnxhr, apv, mjpeg or h264, default prores; mxf dnxhr, prores or h264, default dnxhr)?,"#,
    r#""opAtom":bool=false (OP-Atom, picture and each sound channel in files of their own, instead of OP1a)?,"#,
    r#""width":u32 (frame width, with height)?,"height":u32 (frame height, with width)?,"#,
    r#""fps":f64 (frame rate; default the sequence's)?,"scale":f32=1 (frame size as a factor of the sequence's)?,"#,
    r#""burnCaptions":bool=false (draw the captions into the picture)?,"#,
    r#""quality":0..100 (H.264 constant quality unless a bitrate is given; Motion JPEG quality)?,"#,
    r#""bitrate":u64 (H.264 average bitrate, bits per second)?,"bitrateMode":"cbr|vbr1Pass|vbr2Pass|quality" (H.264 rate control)?,"#,
    r#""maxBitrate":u64 (H.264 maximum bitrate, bits per second)?,"keyframeDistance":u32 (frames between key frames)?,"#,
    r#""hardwareEncoding":"off|auto" (a platform encoder when there is one)?,"audio":bool=true (sound beside the picture)?,"#,
    r#""sdr":bool (tone-map an HDR sequence to SDR)?,"#,
    r#""proresProfile":"proxy|lt|standard|hq" (ProRes flavour)?,"dnxProfile":"lb|sq|hq|hqx" (DNxHR profile)?,"#,
    r#""apvProfile":"422-10|422-12|444-10|444-12" (APV profile)?,"alphaChannel":bool=false (keep transparency)?,"#,
    r#""loudness":f64 (normalize the mix to this integrated loudness, LUFS)?,"#,
    r#""mixdownVideo":bool=false (render the picture to one file beside the document)?,"mixdownFormat":"mov|mxf" (the video mixdown's file type)?,"#,
    r#""smallSectors":bool=false (512-byte sectors)?,"title":str (the composition's name; default the sequence's)?,"#,
    r#""audioMedia":"embedded|separate|linked" (where the sound goes; linked for aaf only; default embedded)?,"#,
    r#""audioFormat":"wav|aiff|mxf" (separate sound files; mxf for aaf only)?,"sampleRate":int (default the sequence's)?,"#,
    r#""bitDepth":"16|24" (the sound's bits per sample)?,"trimAudio":bool (only the used ranges plus handles; default on for omf)?,"#,
    r#""handles":frames (frames kept around each used range)?,"renderAudioEffects":bool=false (clip effects rendered in)?,"#,
    r#""breakoutToMono":bool=false (one mono file per channel)?,"#,
    r#""ids":[id] (the media items to log; default the Project panel selection, else every clip)?}"#
);

/// The formats `file.export`'s parameter `name` applies to; `None` for one it does not have.
pub fn export_param_formats(name: &str) -> Option<&'static [&'static str]> {
    EXPORT_PARAM_FORMATS.iter().find(|(param, _)| *param == name).map(|(_, formats)| *formats)
}

/// `file.export` runs while there is a sequence to export or media to log.
pub fn can_export(s: &Session) -> std::result::Result<(), String> {
    if has_seq(s).is_ok() || crate::project_tools::has_loggable(s).is_ok() { Ok(()) } else { has_seq(s) }
}

/// `file.export`: writes the project's content as `format` (an extension of [`EXPORT_FORMATS`]).
/// Media formats encode the sequence (a background job unless `wait`); the timeline interchange
/// formats write the sequence's edit; `ale` logs media. Without `path` the file gets its default
/// name beside the project (the host's own folder when the host owns every file) and the result
/// names it.
pub fn export(s: &mut Session, p: &Value) -> Result<Value> {
    let format = export_format(p)?;
    refuse_other_params(p, format)?;
    match format {
        "edl" | "xml" | "fcpxml" | "otio" => {
            let kind = kition_film_interchange::Format::ALL
                .into_iter()
                .find(|f| f.extension() == format)
                .ok_or_else(|| EngineError::Other(format!("{format} is not an interchange format")))?;
            let seq = sequence_param(s, p, EXPORT)?;
            let path = target_path(s, p, &sequence_name(s, seq), format);
            crate::interchange::export(s, p, kind, path)
        }
        "aaf" => {
            let seq = sequence_param(s, p, EXPORT)?;
            let path = target_path(s, p, &sequence_name(s, seq), format);
            crate::aaf_omf::export_aaf(s, p, path)
        }
        "omf" => {
            let seq = sequence_param(s, p, EXPORT)?;
            let path = target_path(s, p, &sequence_name(s, seq), format);
            crate::aaf_omf::export_omf(s, p, path)
        }
        "ale" => {
            let name = if s.project.name.trim().is_empty() { "Media".to_string() } else { s.project.name.clone() };
            let path = target_path(s, p, &name, format);
            crate::project_tools::export_ale(s, p, path)
        }
        _ => export_media(s, p, format),
    }
}

const EXPORT: &str = "file.export";

/// The `format` of a `file.export` call: one of [`EXPORT_FORMATS`], in either case.
fn export_format(p: &Value) -> Result<&'static str> {
    let names = EXPORT_FORMATS.join(", ");
    match p.get("format") {
        None | Some(Value::Null) => Err(bad(EXPORT, format!("need `format`: one of {names}"))),
        Some(v) => v
            .as_str()
            .and_then(|name| EXPORT_FORMATS.iter().copied().find(|f| f.eq_ignore_ascii_case(name)))
            .ok_or_else(|| bad(EXPORT, format!("unknown format {v}: use one of {names}"))),
    }
}

/// Refuses a parameter `file.export` does not have, and one that does not apply to `format`.
fn refuse_other_params(p: &Value, format: &str) -> Result<()> {
    let Some(params) = p.as_object() else { return Ok(()) };
    for key in params.keys() {
        match EXPORT_PARAM_FORMATS.iter().find(|(name, _)| name == key) {
            None => return Err(bad(EXPORT, format!("`{key}` is not a parameter of file.export"))),
            Some((_, formats)) if !formats.contains(&format) => {
                return Err(bad(EXPORT, format!("`{key}` does not apply to {format}: it is for {}", formats.join(", "))));
            }
            Some(_) => {}
        }
    }
    Ok(())
}

fn sequence_name(s: &Session, seq: ItemId) -> String {
    s.project.item(seq).map(|i| i.name.clone()).unwrap_or_else(|| "Sequence".into())
}

/// The `path` given, else `<default dir>/<name>.<ext>`.
fn target_path(s: &Session, p: &Value, name: &str, ext: &str) -> String {
    match str_p(p, "path") {
        Some(path) => path.to_string(),
        None => default_export_dir(s).join(format!("{}.{ext}", file_safe(name))).to_string_lossy().to_string(),
    }
}

/// The encoder's settings for the media `format` (an extension) and its `codec` / `opAtom`.
fn media_codec(p: &Value, format: &str) -> Result<(Format, Option<kition_film_export::Multiplexer>, Option<kition_film_export::MxfVideoCodec>)> {
    use kition_film_export::{Multiplexer, MxfVideoCodec};
    let codec = match p.get("codec") {
        None | Some(Value::Null) => None,
        Some(v) => Some(v.as_str().ok_or_else(|| bad(EXPORT, "codec must be a string"))?.to_ascii_lowercase()),
    };
    let wrong = |c: &str, offered: &str| bad(EXPORT, format!("{format} has no codec `{c}`: use {offered}"));
    Ok(match (format, codec.as_deref()) {
        ("mp4", None | Some("h264")) => (Format::H264, Some(Multiplexer::Mp4), None),
        // H.265 has no encoder of ours; one the host registered is taken, though no parameter lists it.
        ("mp4", Some("hevc")) if kition_film_export::available(Format::Hevc) => (Format::Hevc, Some(Multiplexer::Mp4), None),
        ("mp4", Some(c)) => return Err(wrong(c, "h264")),
        ("mov", None | Some("prores")) => (Format::ProRes, None, None),
        ("mov", Some("dnxhr")) => (Format::DnxHr, None, None),
        ("mov", Some("apv")) => (Format::Apv, None, None),
        ("mov", Some("mjpeg")) => (Format::Mjpeg, None, None),
        ("mov", Some("h264")) => (Format::H264, Some(Multiplexer::Mov), None),
        ("mov", Some("hevc")) if kition_film_export::available(Format::Hevc) => (Format::Hevc, Some(Multiplexer::Mov), None),
        ("mov", Some(c)) => return Err(wrong(c, "prores, dnxhr, apv, mjpeg or h264")),
        ("mxf", c) => {
            let video = match c {
                None => None,
                Some("dnxhr") => Some(MxfVideoCodec::Dnxhr),
                Some("prores") => Some(MxfVideoCodec::ProRes),
                Some("h264") => Some(MxfVideoCodec::H264),
                Some(c) => return Err(wrong(c, "dnxhr, prores or h264")),
            };
            let atom = match p.get("opAtom") {
                None | Some(Value::Null) => false,
                Some(v) => v.as_bool().ok_or_else(|| bad(EXPORT, "opAtom must be true or false"))?,
            };
            (if atom { Format::MxfOpAtom } else { Format::MxfOp1a }, None, video)
        }
        ("png", _) => (Format::PngSequence, None, None),
        ("tif", _) => (Format::TiffSequence, None, None),
        ("bmp", _) => (Format::BmpSequence, None, None),
        ("gif", _) => (Format::Gif, None, None),
        ("wav", _) => (Format::Wav, None, None),
        ("aif", _) => (Format::Aiff, None, None),
        _ => return Err(bad(EXPORT, format!("{format} is not a media format"))),
    })
}

/// `file.export` of a media format: encodes the active (or `sequence`) sequence now.
fn export_media(s: &mut Session, p: &Value, format: &str) -> Result<Value> {
    let seq = sequence_param(s, p, EXPORT)?;
    let (codec, multiplexer, mxf_video) = media_codec(p, format)?;
    // The settings builder's own `format` is the encoder's; a preset keeps its codec unless a
    // codec is asked for.
    let chosen = p.get("codec").is_some_and(|v| !v.is_null()) || p.get("opAtom").is_some_and(|v| !v.is_null());
    let mut q = p.clone();
    if let Some(o) = q.as_object_mut() {
        o.remove("codec");
        o.remove("opAtom");
        if p.get("preset").is_some() && !chosen {
            o.remove("format");
        } else {
            o.insert("format".into(), json!(codec.id()));
        }
    }
    let (preset, mut settings) = settings_from_params(s, &q, EXPORT)?;
    if p.get("preset").is_none() || chosen {
        if let Some(m) = multiplexer {
            settings.multiplexer = m;
        }
        if let Some(v) = mxf_video {
            settings.mxf_video_codec = v;
        }
    }
    if settings.extension() != format {
        let what = preset.as_ref().map_or_else(|| "these settings write".to_string(), |pr| format!("the preset `{}` writes", pr.name));
        return Err(bad(EXPORT, format!("{what} .{}, not .{format}", settings.extension())));
    }
    let project = s.project.clone();
    settings.range = range_param(s, &project, seq, p.get("timeSpan"), p, EXPORT)?;
    settings.path = output_path(s, p, seq, &settings, None);
    let wait = bool_p(p, "wait").unwrap_or(false);
    let path = settings.path.clone();
    let id = spawn_export(s, project, seq, settings, format!("Export {}", file_name(&path)), wait, &Written::default())?;
    let mut out = json!({"job": id, "path": path});
    if let Some(pr) = preset {
        out["preset"] = json!(pr.name);
    }
    if wait && let Some(j) = s.jobs.iter().find(|j| j.id == id) {
        let v = j.to_json();
        if let Some(e) = v["result"]["error"].as_str() {
            return Err(EngineError::Other(format!("export failed: {e}")));
        }
        out["result"] = v["result"].clone();
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// queue
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum QueueStatus {
    Ready,
    Encoding,
    Done,
    Failed,
    Cancelled,
}

/// One queued export.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueItem {
    pub id: u64,
    pub sequence: ItemId,
    pub sequence_name: String,
    /// Preset the settings came from ("" = custom).
    pub preset: String,
    pub settings: ExportSettings,
    pub status: QueueStatus,
    /// The background job while encoding / after it ran.
    pub job: Option<u64>,
    pub error: Option<String>,
    /// The project as it was when the item was queued.
    #[serde(skip)]
    pub project: Arc<Project>,
    /// The files it left with the host, which waits in memory for them to be taken.
    #[serde(skip)]
    written: Written,
}

impl QueueItem {
    /// Lets go of the files it left with the host: of an export that failed or was cancelled nobody
    /// takes them, nor of one that is no longer in the queue. What another export wrote over them
    /// since is that one's.
    fn discard_files(&self, services: &dyn crate::Services) {
        for (path, write) in std::mem::take(&mut *self.written.lock().unwrap_or_else(|e| e.into_inner())) {
            services.discard_file(&path, write);
        }
    }
}

/// The export queue (session state).
#[derive(Default)]
pub struct ExportQueue {
    pub items: Vec<QueueItem>,
    /// Started: ready items are encoded one after another.
    pub running: bool,
    next_id: u64,
}

impl ExportQueue {
    pub fn is_active(&self) -> bool {
        self.items.iter().any(|i| i.status == QueueStatus::Encoding) || (self.running && self.items.iter().any(|i| i.status == QueueStatus::Ready))
    }
}

fn item_json(s: &Session, it: &QueueItem) -> Value {
    let job = it.job.and_then(|id| s.jobs.iter().find(|j| j.id == id));
    let (progress, status_text) = match job {
        Some(j) => (j.progress.fraction() as f64, j.progress.status.lock().unwrap_or_else(|e| e.into_inner()).clone()),
        None => (if it.status == QueueStatus::Done { 1.0 } else { 0.0 }, String::new()),
    };
    json!({
        "id": it.id,
        "sequence": it.sequence.0,
        "sequenceName": it.sequence_name,
        "preset": it.preset,
        "format": it.settings.format.id(),
        "path": it.settings.path,
        "range": it.settings.range,
        "status": it.status,
        "progress": progress,
        "eta": job.filter(|_| it.status == QueueStatus::Encoding).and_then(|j| j.progress.eta()).map(|d| d.as_millis() as u64),
        "statusText": status_text,
        "job": it.job,
        "error": it.error,
    })
}

/// Advance the queue: settle finished encodes, start the next ready item. `wait` encodes all of
/// them now (blocking).
pub fn pump_queue(s: &mut Session, wait: bool) {
    loop {
        // settle
        let mut finished_any = false;
        for i in 0..s.export_queue.items.len() {
            let it = &s.export_queue.items[i];
            if it.status != QueueStatus::Encoding {
                continue;
            }
            let Some(j) = it.job.and_then(|id| s.jobs.iter().find(|j| j.id == id)) else { continue };
            let res = j.result.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let Some(r) = res else { continue };
            let it = &mut s.export_queue.items[i];
            match r {
                Ok(_) => it.status = QueueStatus::Done,
                Err(e) if e == "cancelled" => it.status = QueueStatus::Cancelled,
                Err(e) => {
                    it.status = QueueStatus::Failed;
                    it.error = Some(e);
                }
            }
            if it.status != QueueStatus::Done {
                it.discard_files(&*s.services);
            }
            finished_any = true;
        }
        if s.export_queue.items.iter().any(|i| i.status == QueueStatus::Encoding) || !s.export_queue.running {
            return;
        }
        let Some(i) = s.export_queue.items.iter().position(|i| i.status == QueueStatus::Ready) else {
            s.export_queue.running = false;
            if finished_any || !wait {
                let failed = s.export_queue.items.iter().filter(|i| i.status == QueueStatus::Failed).count();
                let message = if failed > 0 { format!("Export queue finished ({failed} failed)") } else { "Export queue finished".into() };
                s.events.push(Event::Toast { message, error: failed > 0 });
            }
            return;
        };
        let it = s.export_queue.items[i].clone();
        let label = format!("Queue: {} → {}", it.sequence_name, file_name(&it.settings.path));
        match spawn_export(s, it.project.clone(), it.sequence, it.settings.clone(), label, wait, &it.written) {
            Ok(job) => {
                let x = &mut s.export_queue.items[i];
                x.status = QueueStatus::Encoding;
                x.job = Some(job);
                x.error = None;
            }
            Err(e) => {
                let x = &mut s.export_queue.items[i];
                x.status = QueueStatus::Failed;
                x.error = Some(e.to_string());
                x.discard_files(&*s.services);
            }
        }
        if !wait {
            return;
        }
    }
}

fn queue_item_p(s: &Session, p: &Value, cmd: &str) -> Result<usize> {
    let id = u64_p(p, "id").ok_or_else(|| bad(cmd, "need `id` (see export.queue.list)"))?;
    s.export_queue.items.iter().position(|i| i.id == id).ok_or_else(|| bad(cmd, format!("no queued export {id}")))
}

fn queue_add(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "export.queue.add";
    let (preset, settings) = settings_from_params(s, p, cmd)?;
    let seqs: Vec<ItemId> = match p.get("sequences").and_then(Value::as_array) {
        Some(a) => a.iter().filter_map(Value::as_u64).map(ItemId).collect(),
        None => vec![sequence_param(s, p, cmd)?],
    };
    if seqs.is_empty() {
        return Err(bad(cmd, "no sequences"));
    }
    for q in &seqs {
        if s.project.sequence(*q).is_none() {
            return Err(bad(cmd, format!("{} is not a sequence", q.0)));
        }
    }
    let ranges: Vec<Option<&Value>> = match p.get("timeSpans").and_then(Value::as_array) {
        Some(a) if !a.is_empty() => a.iter().map(Some).collect(),
        _ => vec![p.get("timeSpan")],
    };
    let project = s.project.clone();
    let many = seqs.len() * ranges.len() > 1;
    let mut ids = Vec::new();
    let mut n = 0usize;
    let mut items = Vec::new();
    for &seq in &seqs {
        for r in &ranges {
            let mut st = settings.clone();
            let times = match r {
                Some(v) if v.is_object() => *v,
                _ => p,
            };
            st.range = range_param(s, &project, seq, *r, times, cmd)?;
            // several ranges of one sequence get numbered names; several sequences their own names
            let suffix = if many && (ranges.len() > 1 || str_p(p, "path").is_some_and(|x| !is_folder(&expand_home(x)))) { Some(n) } else { None };
            st.path = output_path(s, p, seq, &st, suffix);
            n += 1;
            items.push((seq, st));
        }
    }
    for (seq, st) in items {
        s.export_queue.next_id += 1;
        let id = s.export_queue.next_id;
        let name = s.project.item(seq).map(|i| i.name.clone()).unwrap_or_default();
        s.export_queue.items.push(QueueItem {
            id,
            sequence: seq,
            sequence_name: name,
            preset: preset.as_ref().map(|x| x.name.clone()).unwrap_or_default(),
            settings: st,
            status: QueueStatus::Ready,
            job: None,
            error: None,
            project: project.clone(),
            written: Written::default(),
        });
        ids.push(id);
    }
    if bool_p(p, "start").unwrap_or(false) {
        s.export_queue.running = true;
        pump_queue(s, bool_p(p, "wait").unwrap_or(false));
    }
    Ok(json!({"added": ids, "items": queue_list_json(s)}))
}

fn queue_list_json(s: &Session) -> Value {
    Value::Array(s.export_queue.items.iter().map(|i| item_json(s, i)).collect())
}

fn queue_list(s: &mut Session, _: &Value) -> Result<Value> {
    pump_queue(s, false);
    Ok(json!({"running": s.export_queue.running, "items": queue_list_json(s)}))
}

fn queue_start(s: &mut Session, p: &Value) -> Result<Value> {
    if !s.export_queue.items.iter().any(|i| matches!(i.status, QueueStatus::Ready | QueueStatus::Encoding)) {
        return Err(bad("export.queue.start", "nothing to export: the queue has no ready items"));
    }
    s.export_queue.running = true;
    pump_queue(s, bool_p(p, "wait").unwrap_or(false));
    Ok(json!({"running": s.export_queue.running, "items": queue_list_json(s)}))
}

fn queue_stop(s: &mut Session, _: &Value) -> Result<Value> {
    // the encode in progress finishes; nothing new starts
    s.export_queue.running = false;
    Ok(json!({"running": false, "items": queue_list_json(s)}))
}

fn cancel_item(s: &mut Session, i: usize) {
    let it = &mut s.export_queue.items[i];
    match it.status {
        QueueStatus::Encoding => {
            if let Some(j) = it.job.and_then(|id| s.jobs.iter().find(|j| j.id == id)) {
                j.progress.cancel.store(true, Ordering::Relaxed);
            }
            // settled to Cancelled by `pump_queue` when the job stops
        }
        QueueStatus::Ready => it.status = QueueStatus::Cancelled,
        _ => {}
    }
}

fn queue_cancel(s: &mut Session, p: &Value) -> Result<Value> {
    if p.get("id").is_some() {
        let i = queue_item_p(s, p, "export.queue.cancel")?;
        cancel_item(s, i);
    } else {
        s.export_queue.running = false;
        for i in 0..s.export_queue.items.len() {
            cancel_item(s, i);
        }
    }
    // wait for a cancelled encode to stop (there is no encode thread, clock or sleep on wasm32)
    if bool_p(p, "wait").unwrap_or(false) && !cfg!(target_arch = "wasm32") {
        let t0 = web_time::Instant::now();
        while s.export_queue.items.iter().any(|i| i.status == QueueStatus::Encoding) && t0.elapsed() < std::time::Duration::from_secs(60) {
            let running = s.export_queue.running;
            s.export_queue.running = false;
            pump_queue(s, false);
            s.export_queue.running = running;
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    Ok(json!({"items": queue_list_json(s)}))
}

fn queue_retry(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "export.queue.retry";
    let i = queue_item_p(s, p, cmd)?;
    let it = &mut s.export_queue.items[i];
    if matches!(it.status, QueueStatus::Encoding | QueueStatus::Ready) {
        return Err(bad(cmd, "only finished, failed or cancelled exports can be retried"));
    }
    it.status = QueueStatus::Ready;
    it.error = None;
    it.job = None;
    it.discard_files(&*s.services);
    if bool_p(p, "start").unwrap_or(false) {
        s.export_queue.running = true;
        pump_queue(s, bool_p(p, "wait").unwrap_or(false));
    }
    Ok(json!({"items": queue_list_json(s)}))
}

fn queue_remove(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "export.queue.remove";
    let i = queue_item_p(s, p, cmd)?;
    if s.export_queue.items[i].status == QueueStatus::Encoding {
        return Err(bad(cmd, "cancel the export before removing it"));
    }
    s.export_queue.items.remove(i).discard_files(&*s.services);
    Ok(json!({"items": queue_list_json(s)}))
}

fn queue_move(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "export.queue.move";
    let i = queue_item_p(s, p, cmd)?;
    let n = s.export_queue.items.len() as i64;
    let to = match (p.get("to").and_then(Value::as_i64), p.get("by").and_then(Value::as_i64)) {
        (Some(t), _) => t,
        (None, Some(b)) => i as i64 + b,
        _ => return Err(bad(cmd, "need `to` (index) or `by` (±n)")),
    }
    .clamp(0, n - 1) as usize;
    let it = s.export_queue.items.remove(i);
    s.export_queue.items.insert(to, it);
    Ok(json!({"items": queue_list_json(s)}))
}

fn queue_clear(s: &mut Session, p: &Value) -> Result<Value> {
    let all = bool_p(p, "all").unwrap_or(false);
    if all && s.export_queue.items.iter().any(|i| i.status == QueueStatus::Encoding) {
        return Err(bad("export.queue.clear", "an export is encoding; cancel it first"));
    }
    let stays = |i: &QueueItem| !all && matches!(i.status, QueueStatus::Ready | QueueStatus::Encoding);
    s.export_queue.items.iter().filter(|i| !stays(i)).for_each(|i| i.discard_files(&*s.services));
    s.export_queue.items.retain(stays);
    Ok(json!({"items": queue_list_json(s)}))
}

// ---------------------------------------------------------------------------------------------
// resolve, presets commands
// ---------------------------------------------------------------------------------------------

fn resolve(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "export.resolve";
    let seq = sequence_param(s, p, cmd)?;
    let (preset, mut settings) = settings_from_params(s, p, cmd)?;
    let project = s.project.clone();
    settings.range = range_param(s, &project, seq, p.get("timeSpan"), p, cmd)?;
    settings.path = output_path(s, p, seq, &settings, None);
    let q = project.sequence(seq).ok_or(EngineError::NoSequence)?;
    let range = kition_film_export::export_range(&project, seq, &settings).map_err(|e| EngineError::Other(e.to_string()))?;
    let (w, h, rate, sr) = (q.settings.width, q.settings.height, q.settings.frame_rate, q.settings.sample_rate);
    let r = settings.resolve(w, h, rate, sr);
    let (f0, f1) = kition_film_export::frame_span(r.rate, range);
    let summary = settings.summary(w, h, rate, sr, range.duration);
    Ok(json!({
        "preset": preset.map(|x| x.name),
        "settings": settings,
        "range": {"start": range.start.0, "duration": range.duration.0},
        "frames": f1 - f0,
        "output": {"width": r.width, "height": r.height, "fps": r.rate.label(), "sampleRate": r.sample_rate, "channels": r.channels,
                   "bitrate": u64::from(r.target_kbps) * 1000, "maxBitrate": u64::from(r.max_kbps) * 1000, "keyframeDistance": r.keyint},
        "summary": summary,
        "source": format!("Sequence, {}x{}, {} fps, {} Hz", w, h, rate.label(), sr),
    }))
}

fn preset_json(s: &Session, pr: &ExportPreset, full: bool) -> Value {
    let mut v = json!({
        "name": pr.name,
        "category": pr.category,
        "description": pr.description,
        "builtin": pr.builtin,
        "favorite": s.export_presets.is_favorite(&pr.name),
        "format": pr.settings.format.id(),
        "formatLabel": pr.settings.format.label(),
        "extension": pr.settings.extension(),
        "frameSize": pr.settings.frame_size,
    });
    if full {
        v["settings"] = serde_json::to_value(&pr.settings).unwrap_or_default();
    }
    v
}

fn presets_list(s: &mut Session, p: &Value) -> Result<Value> {
    let query = str_p(p, "query").unwrap_or("").to_ascii_lowercase();
    let cat = str_p(p, "category").map(str::to_ascii_lowercase);
    let fav = bool_p(p, "favorites").unwrap_or(false);
    let fmt = str_p(p, "format").and_then(Format::from_name);
    let v: Vec<Value> = s
        .export_presets
        .all()
        .iter()
        .filter(|x| {
            query.is_empty()
                || x.name.to_ascii_lowercase().contains(&query)
                || x.description.to_ascii_lowercase().contains(&query)
                || x.category.to_ascii_lowercase().contains(&query)
        })
        .filter(|x| cat.as_ref().is_none_or(|c| x.category.to_ascii_lowercase() == *c))
        .filter(|x| !fav || s.export_presets.is_favorite(&x.name))
        .filter(|x| fmt.is_none_or(|f| x.settings.format == f))
        .map(|x| preset_json(s, x, false))
        .collect();
    Ok(json!({"presets": v, "default": DEFAULT_PRESET}))
}

fn presets_get(s: &mut Session, p: &Value) -> Result<Value> {
    let name = str_p(p, "name").ok_or_else(|| bad("export.presets.get", "need `name`"))?;
    let pr = s.export_presets.find(name).ok_or_else(|| bad("export.presets.get", format!("no export preset named `{name}`")))?;
    Ok(preset_json(s, &pr, true))
}

fn presets_save(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "export.presets.save";
    let name = str_p(p, "name").map(str::trim).filter(|n| !n.is_empty()).ok_or_else(|| bad(cmd, "need a `name`"))?.to_string();
    if kition_film_export::presets::find_builtin(&name).is_some() {
        return Err(bad(cmd, format!("`{name}` is a built-in preset; choose another name")));
    }
    // the settings: `settings` (over `from`, a preset to start from), plus flat overrides
    let mut q = p.clone();
    if let Some(from) = str_p(p, "from") {
        q["preset"] = json!(from);
    } else if let Some(o) = q.as_object_mut() {
        o.remove("preset");
    }
    let (_, mut settings) = settings_from_params(s, &q, cmd)?;
    settings.path.clear();
    settings.range = None;
    let k = preset_key(&name);
    let existing = s.export_presets.user.iter().position(|x| preset_key(&x.name) == k);
    if existing.is_some() && !bool_p(p, "overwrite").unwrap_or(true) {
        return Err(bad(cmd, format!("a preset named `{name}` exists")));
    }
    let pr = ExportPreset {
        name: name.clone(),
        category: str_p(p, "category").unwrap_or("User").to_string(),
        description: str_p(p, "description").map(str::to_string).unwrap_or_else(|| format!("{} (custom)", settings.format.label())),
        settings,
        builtin: false,
    };
    match existing {
        Some(i) => s.export_presets.user[i] = pr,
        None => s.export_presets.user.push(pr),
    }
    s.export_presets.persist().map_err(EngineError::Other)?;
    Ok(json!({"name": name}))
}

fn presets_delete(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "export.presets.delete";
    let name = str_p(p, "name").ok_or_else(|| bad(cmd, "need `name`"))?;
    let k = preset_key(name);
    let n = s.export_presets.user.len();
    s.export_presets.user.retain(|x| preset_key(&x.name) != k);
    if s.export_presets.user.len() == n {
        return Err(bad(
            cmd,
            if kition_film_export::presets::find_builtin(name).is_some() {
                format!("`{name}` is built in and cannot be deleted")
            } else {
                format!("no user preset named `{name}`")
            },
        ));
    }
    s.export_presets.favorites.retain(|f| preset_key(f) != k);
    s.export_presets.persist().map_err(EngineError::Other)?;
    Ok(json!({"deleted": name}))
}

fn presets_favorite(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "export.presets.favorite";
    let name = str_p(p, "name").ok_or_else(|| bad(cmd, "need `name`"))?;
    let pr = s.export_presets.find(name).ok_or_else(|| bad(cmd, format!("no export preset named `{name}`")))?;
    let on = bool_p(p, "favorite").unwrap_or(!s.export_presets.is_favorite(&pr.name));
    let k = preset_key(&pr.name);
    s.export_presets.favorites.retain(|f| preset_key(f) != k);
    if on {
        s.export_presets.favorites.push(pr.name.clone());
    }
    s.export_presets.persist().map_err(EngineError::Other)?;
    Ok(json!({"name": pr.name, "favorite": on}))
}

fn presets_import(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "export.presets.import";
    let path = str_p(p, "path").ok_or_else(|| bad(cmd, "need `path`"))?;
    let bytes = s.services.read_file(path).map_err(|e| EngineError::Other(format!("{path}: {e}")))?;
    let f = parse_file(&bytes).map_err(|e| EngineError::Other(format!("{path}: {e}")))?;
    let mut names = Vec::new();
    for mut pr in f.presets {
        if kition_film_export::presets::find_builtin(&pr.name).is_some() {
            pr.name = format!("{} (imported)", pr.name);
        }
        pr.builtin = false;
        let k = preset_key(&pr.name);
        s.export_presets.user.retain(|x| preset_key(&x.name) != k);
        names.push(pr.name.clone());
        s.export_presets.user.push(pr);
    }
    s.export_presets.persist().map_err(EngineError::Other)?;
    Ok(json!({"imported": names}))
}

fn presets_export(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "export.presets.export";
    let path = str_p(p, "path").ok_or_else(|| bad(cmd, "need `path`"))?;
    let list: Vec<ExportPreset> = match p.get("names").and_then(Value::as_array) {
        Some(names) => names
            .iter()
            .filter_map(Value::as_str)
            .map(|n| s.export_presets.find(n).ok_or_else(|| bad(cmd, format!("no export preset named `{n}`"))))
            .collect::<Result<_>>()?,
        None => s.export_presets.user.clone(),
    };
    let favs: Vec<String> =
        s.export_presets.favorites.iter().filter(|f| list.iter().any(|x| preset_key(&x.name) == preset_key(f))).cloned().collect();
    s.services.write_file(path, &file_bytes(&list, &favs)).map_err(|e| EngineError::Other(format!("{path}: {e}")))?;
    Ok(json!({"path": path, "presets": list.len()}))
}

fn formats(_: &mut Session, _: &Value) -> Result<Value> {
    Ok(Value::Array(
        Format::ALL
            .iter()
            .map(|f| {
                let st = ExportSettings { format: *f, ..Default::default() };
                json!({"id": f.id(), "label": f.label(), "extension": f.extension(), "video": st.has_video(), "audio": st.has_audio() || !st.has_video(),
                       "imageSequence": st.is_image_sequence(), "available": kition_film_export::available(*f)})
            })
            .collect(),
    ))
}

type Run = fn(&mut Session, &Value) -> Result<Value>;

/// The export settings `settings_from_params` reads, flat, as kit command notation: every command
/// that takes them names them (engine rule E7a), instead of `…settings params`.
macro_rules! settings_notation {
    () => {
        r#""settings":ExportSettings?,"format":"h264|prores|dnxhr|apv|mjpeg|mxf-op1a|mxf-opatom|png|tiff|bmp|gif|wav|aiff"?,"width":u32?,"height":u32?,"fps":f64?,"bitrate":u64?,"bitrateMode":"cbr|vbr1Pass|vbr2Pass|quality"?,"maxBitrate":u64?,"keyframeDistance":u32?,"hardwareEncoding":"off|auto"?,"scale":f32?,"audio":bool?,"quality":0..100?,"burnCaptions":bool?,"alphaChannel":bool?,"sdr":bool?,"captionSidecar":"srt|vtt"?,"loudness":f64?,"proresProfile":"proxy|lt|standard|hq"?,"dnxProfile":"lb|sq|hq|hqx"?,"apvProfile":"422-10|422-12|444-10|444-12"?,"mxfVideoCodec":"dnxhr|proRes|h264"?"#
    };
}

/// The sequence and time span keys `sequence_param` and `range_param` read.
macro_rules! range_notation {
    () => {
        r#""sequence":id?,"timeSpan":"entire|inOut|workArea|custom"|{mode,start…,end…}?,"start":ticks?,"startFrame":i64?,"startTimecode":str?,"end":ticks?,"endFrame":i64?,"endTimecode":str?"#
    };
}

fn spec(
    id: &'static str,
    label: &'static str,
    params: &'static str,
    enabled: fn(&Session) -> std::result::Result<(), String>,
    run: Run,
    journal: bool,
) -> CommandSpec {
    CommandSpec { id, label, menu: &[], shortcut: None, params, enabled, run, journal }
}

pub(crate) fn commands() -> Vec<CommandSpec> {
    vec![
        spec(
            "export.presets.list",
            "List Export Presets",
            r#"{"query":str?,"category":str?,"format":str?,"favorites":bool?}"#,
            always,
            presets_list,
            false,
        ),
        spec("export.presets.get", "Get Export Preset", r#"{"name":str}"#, always, presets_get, false),
        spec(
            "export.presets.save",
            "Save Export Preset",
            concat!(r#"{"name":str,"from":str?,"category":str?,"description":str?,"overwrite":bool=true,"#, settings_notation!(), "}"),
            always,
            presets_save,
            true,
        ),
        spec("export.presets.delete", "Delete Export Preset", r#"{"name":str}"#, always, presets_delete, true),
        spec("export.presets.favorite", "Favorite Export Preset", r#"{"name":str,"favorite":bool?}"#, always, presets_favorite, true),
        spec("export.presets.import", "Import Export Presets", r#"{"path":str}"#, always, presets_import, true),
        spec("export.presets.export", "Export Export Presets", r#"{"path":str,"names":[str]?}"#, always, presets_export, false),
        spec("export.formats", "List Export Formats", "{}", always, formats, false),
        spec(
            "export.resolve",
            "Resolve Export Settings",
            concat!(r#"{"preset":str?,"path":str?,"#, settings_notation!(), ",", range_notation!(), "}"),
            has_seq,
            resolve,
            false,
        ),
        spec(
            "export.queue.add",
            "Send to Export Queue",
            concat!(
                r#"{"preset":str?,"path":str|dir?,"sequence":id?,"sequences":[id]?,"timeSpan":"entire|inOut|workArea|custom"?,"timeSpans":[range]?,"start":bool?,"wait":bool?,"#,
                settings_notation!(),
                "}"
            ),
            has_seq,
            queue_add,
            true,
        ),
        spec("export.queue.list", "List Export Queue", "{}", always, queue_list, false),
        spec("export.queue.start", "Start Export Queue", r#"{"wait":bool=false}"#, always, queue_start, true),
        spec("export.queue.stop", "Stop Export Queue", "{}", always, queue_stop, true),
        spec("export.queue.cancel", "Cancel Queued Export", r#"{"id":id?,"wait":bool?}"#, always, queue_cancel, true),
        spec("export.queue.retry", "Retry Queued Export", r#"{"id":id,"start":bool?,"wait":bool?}"#, always, queue_retry, true),
        spec("export.queue.remove", "Remove Queued Export", r#"{"id":id}"#, always, queue_remove, true),
        spec("export.queue.move", "Reorder Queued Export", r#"{"id":id,"to":index?,"by":int?}"#, always, queue_move, true),
        spec("export.queue.clear", "Clear Finished Exports", r#"{"all":bool=false}"#, always, queue_clear, true),
    ]
}

#[cfg(test)]
mod guard_tests {
    use super::*;

    /// A panicking job body must leave the job finished with an error, not "running" forever.
    #[test]
    fn panicking_job_is_reported_as_failed() {
        let progress: Arc<kition_film_export::Progress> = Arc::default();
        let result: Arc<std::sync::Mutex<Option<std::result::Result<kition_film_export::Report, String>>>> = Arc::default();
        let run = guard_job(progress.clone(), result.clone(), || panic!("job bug"));
        std::thread::spawn(run).join().expect("the guard catches the panic");
        assert!(progress.finished.load(Ordering::Relaxed));
        assert!(progress.error.lock().unwrap().is_some());
        assert!(matches!(&*result.lock().unwrap(), Some(Err(_))));
    }
}
