//! AAF and OMF export (`file.export` with `format` `aaf` or `omf`) and File ▸ Import of AAF / OMF documents.
//!
//! The interchange crate writes the documents; this module prepares their audio essence the way
//! the AAF and OMF export dialogs offer it: embedded in the document or written as separate
//! WAV / AIFF files next to it, at a chosen sample rate and bit depth, trimmed to the used ranges
//! plus handles (or whole), with clip effects rendered in, broken out to mono; and for AAF an
//! optional video mixdown rendered to one file.
//!
//! `file.export {format: "aaf", path?, sequence?, mixdownVideo?, mixdownFormat?, breakoutToMono?,
//! audioMedia?: "embedded"|"separate"|"linked", audioFormat?: "wav"|"aiff"|"mxf" (OP-Atom, AAF only),
//! sampleRate?, bitDepth?, trimAudio?, handles? (frames), renderAudioEffects?, smallSectors?}`
//!
//! `file.export {format: "omf", path?, sequence?, title?, audioMedia?: "embedded"|"separate",
//! audioFormat?, sampleRate?, bitDepth?, trimAudio? (default on), handles?, renderAudioEffects?,
//! breakoutToMono?}`
//!
//! `file.importAaf {path}` (also `file.import` of `.aaf` / `.omf` files).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use kition_film_interchange::essence::{
    AudioEssence, AudioNeed, EssenceData, EssenceKey, MediaOptions, MixdownVideo, NeedOptions, NestNeeds, audio_needs,
};
use kition_film_project::{ClipId, ItemId, MediaRef, Project, Sequence, SequenceSettings, Track, TrackItem};
use kition_media_time::{Tick, TimeRange};

use crate::commands::{bad, bool_p, str_p, u64_p};
use crate::{EngineError, Result, Session};
use kition_media_source::pcm::{AudioFormat, planar_bytes};

/// Where exported audio goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioMode {
    /// Inside the document.
    Embedded,
    /// Separate WAV / AIFF files next to the document.
    Separate,
    /// The original media files (AAF only; untrimmed, unrendered).
    Linked,
}

/// The audio settings of the AAF / OMF export dialogs.
#[derive(Clone, Debug)]
pub struct AudioPlan {
    pub mode: AudioMode,
    pub aiff: bool,
    /// Separate files as OP-Atom MXF (AAF only; Avid-style consolidated media).
    pub mxf: bool,
    pub sample_rate: u32,
    pub bits: u16,
    pub trim: bool,
    pub handles: Tick,
    pub render_effects: bool,
    pub breakout: bool,
    /// Nested sequences on the audio tracks. OMF: their sound is rendered into the export.
    /// AAF: they are written as compositions, so the media of the clips inside
    /// them is prepared like the rest.
    pub nests: NestNeeds,
}

fn plan_from(s: &Session, p: &Value, seq: ItemId, cmd: &str, omf: bool) -> Result<AudioPlan> {
    let q = s.project.sequence(seq).ok_or(EngineError::NoSequence)?;
    let mode = match str_p(p, "audioMedia").unwrap_or("embedded") {
        "embedded" => AudioMode::Embedded,
        "separate" => AudioMode::Separate,
        "linked" if !omf => AudioMode::Linked,
        other => return Err(bad(cmd, format!("unknown audio mode {other:?} (embedded, separate{})", if omf { "" } else { " or linked" }))),
    };
    let (aiff, mxf) = match str_p(p, "audioFormat").unwrap_or("wav") {
        "wav" => (false, false),
        "aiff" => (true, false),
        "mxf" if !omf => (false, true),
        other => return Err(bad(cmd, format!("unknown audio format {other:?} (wav, aiff{})", if omf { "" } else { " or mxf" }))),
    };
    let sample_rate = u64_p(p, "sampleRate").map(|r| r as u32).unwrap_or(q.settings.sample_rate.max(1));
    if !(8_000..=192_000).contains(&sample_rate) {
        return Err(bad(cmd, "sampleRate must be 8000–192000"));
    }
    let bits = u64_p(p, "bitDepth").unwrap_or(16) as u16;
    if bits != 16 && bits != 24 {
        return Err(bad(cmd, "bitDepth must be 16 or 24"));
    }
    let frames = u64_p(p, "handles").unwrap_or(if omf { 30 } else { 0 }) as i64;
    Ok(AudioPlan {
        mode,
        aiff,
        mxf,
        sample_rate,
        bits,
        trim: bool_p(p, "trimAudio").unwrap_or(omf),
        handles: q.settings.frame_rate.tick_of(frames),
        render_effects: bool_p(p, "renderAudioEffects").unwrap_or(false),
        breakout: bool_p(p, "breakoutToMono").unwrap_or(false),
        nests: if omf { NestNeeds::Render } else { NestNeeds::Inside },
    })
}

/// The audio clips of a sequence and of the sequences nested in it, each with its sequence and track.
type AudioClips<'a> = BTreeMap<ClipId, (&'a Sequence, &'a Track, &'a TrackItem)>;

fn audio_clips(p: &Project, seq: ItemId) -> AudioClips<'_> {
    let mut clips = AudioClips::new();
    let (mut open, mut seen) = (vec![seq], BTreeSet::from([seq]));
    while let Some(q) = open.pop().and_then(|id| p.sequence(id)) {
        for t in &q.audio_tracks {
            for c in &t.items {
                if p.sequence(c.item).is_some() && seen.insert(c.item) {
                    open.push(c.item);
                }
                clips.entry(c.id).or_insert((q, t, c));
            }
        }
    }
    clips
}

/// The ranges an export of `clips` ([`audio_clips`]) supplies, each with the sound stream of its media
/// it is read from. The clips of one media item share a range of the stream they play; where they play
/// several, a clip of another stream than the first of them gets a range of its own, which its document
/// plays.
fn stream_needs(p: &Project, seq: ItemId, opts: &NeedOptions, clips: &AudioClips<'_>) -> Vec<(AudioNeed, usize)> {
    let needs = audio_needs(p, seq, opts);
    if clips.values().all(|(_, _, clip)| clip.audio_stream == 0) {
        return needs.into_iter().map(|need| (need, 0)).collect();
    }
    let with_stream = |need: AudioNeed| {
        let stream = match need.key {
            EssenceKey::Clip(clip) => clips.get(&clip).map_or(0, |(_, _, clip)| clip.audio_stream),
            EssenceKey::Media(_) => 0,
        };
        (need, stream)
    };
    if opts.per_clip {
        return needs.into_iter().map(with_stream).collect();
    }
    let mut of_item: BTreeMap<ItemId, Vec<(AudioNeed, usize)>> = BTreeMap::new();
    for need in audio_needs(p, seq, &NeedOptions { per_clip: true, ..*opts }) {
        of_item.entry(need.item).or_default().push(with_stream(need));
    }
    let mut out = Vec::new();
    for need in needs {
        if matches!(need.key, EssenceKey::Clip(_)) {
            out.push((need, 0)); // a nested sequence's sound, for one clip
            continue;
        }
        let of_clips = of_item.remove(&need.item).unwrap_or_default();
        let Some(first) = of_clips.iter().map(|(_, stream)| *stream).min() else { continue };
        out.push((need, first));
        out.extend(of_clips.into_iter().filter(|(_, stream)| *stream != first));
    }
    out
}

/// The most channels a sound is exported with, more than recordings have: a damaged file can claim any
/// number, and memory is taken for each.
const MAX_CHANNELS: usize = 256;

/// Decode a range of sound stream `stream` of a media item at `sample_rate` (planar): the channels its
/// decoder finds in the file, whatever the project noted of them.
fn decode(s: &Session, need: &AudioNeed, stream: usize, sample_rate: u32) -> Result<Vec<Vec<f32>>> {
    let name = || need.path.as_deref().unwrap_or("?");
    let src =
        s.media.full_res_source(&s.project, need.item, &*s.services).ok_or_else(|| EngineError::Other(format!("media {} is offline", name())))?;
    let Some(info) = src.info().audio_streams.get(stream) else {
        return Err(EngineError::Other(format!("{} has no sound stream {}", name(), stream + 1)));
    };
    let channels = usize::try_from(info.channels).unwrap_or(usize::MAX).max(1);
    if channels > MAX_CHANNELS {
        return Err(EngineError::Other(format!("{}: a sound of {channels} channels is damaged (at most {MAX_CHANNELS} are exported)", name())));
    }
    let start = need.start.to_units_floor(sample_rate as i64);
    let frames = (need.end.to_units_floor(sample_rate as i64) - start).max(0) as usize;
    let mut out: Vec<Vec<f32>> = vec![Vec::new(); channels];
    for plane in &mut out {
        plane.try_reserve_exact(frames).map_err(|_| EngineError::Other(format!("{}: its sound does not fit in memory: trim the audio", name())))?;
    }
    let chunk = sample_rate as usize * 10;
    let mut done = 0usize;
    while done < frames {
        let n = chunk.min(frames - done);
        let b = src.audio_stream(stream, start + done as i64, n, sample_rate).map_err(|e| EngineError::Other(e.to_string()))?;
        for (c, o) in out.iter_mut().enumerate() {
            match b.channels.get(c).or(b.channels.first()) {
                Some(x) => o.extend(x.iter().copied().chain(std::iter::repeat(0.0)).take(n)),
                None => o.extend(std::iter::repeat_n(0.0, n)),
            }
        }
        done += n;
    }
    Ok(out)
}

/// Render one clip (with its effects, gain and volume) over a media range, through the export
/// pipeline's audio mixer.
fn render_clip(s: &Session, clips: &AudioClips<'_>, need: &AudioNeed, stream: usize, sample_rate: u32, bits: u16) -> Result<Vec<Vec<f32>>> {
    let EssenceKey::Clip(clip_id) = need.key else { return decode(s, need, stream, sample_rate) };
    let (q, track, c) = *clips.get(&clip_id).ok_or_else(|| EngineError::Other("clip not found".into()))?;
    let c = c.clone();
    let mut p: Project = (*s.project).clone();
    let settings = SequenceSettings { sample_rate, ..q.settings.clone() };
    let rs = p.new_sequence("AAF audio render", settings, 0, 1, None);
    let dur = need.end - need.start;
    let mut c = c;
    c.start = Tick::ZERO;
    c.source_in = need.start;
    c.duration = dur;
    c.speed = 1.0;
    c.reverse = false;
    c.link = None;
    let channels = match track.channels {
        kition_film_project::AudioChannels::Mono => 1,
        kition_film_project::AudioChannels::Surround51 => 6,
        _ => 2,
    };
    if let Some(t) = p.sequence_mut(rs).and_then(|r| r.audio_tracks.first_mut()) {
        t.channels = track.channels;
        t.items = vec![c];
    }
    let buf: Arc<Mutex<Vec<u8>>> = Arc::default();
    let sink_buf = buf.clone();
    let mut settings = kition_film_export::ExportSettings {
        format: kition_film_export::Format::Wav,
        path: "render.wav".into(),
        range: Some(TimeRange::new(Tick::ZERO, dur)),
        part_of_batch: true,
        sink: Some(kition_film_export::OutputSink(Arc::new(move |_: &str, d: Vec<u8>| {
            *sink_buf.lock().unwrap_or_else(|e| e.into_inner()) = d;
            Ok(())
        }))),
        ..Default::default()
    };
    settings.audio.sample_rate = Some(sample_rate);
    settings.audio.channels = channels;
    settings.audio.bits = bits;
    let project = Arc::new(p);
    let provider = s.media.full_res_provider(project.clone(), s.services.clone());
    kition_film_export::export(&project, rs, &settings, &provider, &Default::default()).map_err(|e| EngineError::Other(e.to_string()))?;
    let wav = std::mem::take(&mut *buf.lock().unwrap_or_else(|e| e.into_inner()));
    let (pcm, ch, _, b) =
        kition_film_interchange::wav::parse_wav(&wav).ok_or_else(|| EngineError::Other("audio render produced no WAVE data".into()))?;
    kition_media_source::pcm::integer_planes(&pcm, usize::from(ch), b).ok_or_else(|| EngineError::Other("invalid integer PCM layout".into()))
}

fn safe_name(s: &str) -> String {
    let n: String = s.chars().map(|c| if c.is_alphanumeric() || " -_.".contains(c) { c } else { '_' }).collect();
    let n = n.trim().trim_matches('.').to_string();
    if n.is_empty() { "audio".into() } else { n }
}

fn ensure_dir(s: &Session, dir: &str) {
    if !s.services.export_in_memory() && !s.host_files_only && !dir.is_empty() {
        let _ = std::fs::create_dir_all(dir);
    }
}

/// Prepare the audio essence of an export; returns the essence and the files written.
pub fn prepare_audio(s: &Session, seq: ItemId, plan: &AudioPlan, media_dir: &str) -> Result<(Vec<AudioEssence>, Vec<String>)> {
    let clips = audio_clips(&s.project, seq);
    if plan.mode == AudioMode::Linked && !plan.trim && !plan.render_effects {
        // The document names the media files themselves, and such a name is of a file's first sound.
        for (_, _, clip) in clips.values().filter(|(_, _, clip)| clip.audio_stream > 0) {
            let Some(media) = s.project.item(clip.item).and_then(|item| item.as_media()).filter(|media| media.info.has_audio()) else { continue };
            return Err(EngineError::Other(format!(
                "a clip plays another sound than the first of {}, which linked sound media cannot say: choose embedded or separate files",
                if let MediaRef::File { path } = &media.media { path.as_str() } else { "its media" }
            )));
        }
        return Ok((Vec::new(), Vec::new()));
    }
    let needs = stream_needs(
        &s.project,
        seq,
        &NeedOptions { handles: plan.handles, per_clip: plan.render_effects, whole_media: !plan.trim && !plan.render_effects, nests: plan.nests },
        &clips,
    );
    let mut essence = Vec::new();
    let mut files = Vec::new();
    let mut used = std::collections::HashSet::new();
    for (need, stream) in &needs {
        // a nested sequence has no file to read: its sound is mixed, with what is on the clip
        let nest = s.project.sequence(need.item).is_some();
        let planar = if plan.render_effects || nest {
            render_clip(s, &clips, need, *stream, plan.sample_rate, plan.bits)?
        } else {
            decode(s, need, *stream, plan.sample_rate)?
        };
        let frames = planar.first().map_or(0, Vec::len) as u64;
        let groups: Vec<(Option<u32>, Vec<&Vec<f32>>)> = if plan.breakout {
            planar.iter().enumerate().map(|(c, x)| (Some(c as u32), vec![x])).collect()
        } else {
            vec![(None, planar.iter().collect())]
        };
        let base = match need.key {
            EssenceKey::Clip(c) => {
                let name = clips.get(&c).map(|(_, _, ti)| ti.name.clone()).unwrap_or_default();
                format!("{} {}", safe_name(&name), c.0)
            }
            EssenceKey::Media(_) => safe_name(
                need.path
                    .as_deref()
                    .map(|p| std::path::Path::new(p).file_stem().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default())
                    .as_deref()
                    .unwrap_or("audio"),
            ),
        };
        for (ch, chans) in groups {
            let pcm = planar_bytes(&chans, AudioFormat::signed(plan.bits), false)
                .ok_or_else(|| EngineError::Other("PCM channels differ in length".into()))?;
            let n = chans.len() as u32;
            let data = match plan.mode {
                AudioMode::Embedded => EssenceData::Embedded(pcm),
                AudioMode::Separate | AudioMode::Linked => {
                    let ext = if plan.mxf {
                        "mxf"
                    } else if plan.aiff {
                        "aif"
                    } else {
                        "wav"
                    };
                    let stem = match ch {
                        Some(c) => format!("{base}_A{}", c + 1),
                        None => base.clone(),
                    };
                    let mut name = format!("{stem}.{ext}");
                    let mut k = 1;
                    while !used.insert(name.to_ascii_lowercase()) {
                        k += 1;
                        name = format!("{stem} ({k}).{ext}");
                    }
                    let path = if media_dir.is_empty() { name.clone() } else { format!("{media_dir}/{name}") };
                    let bytes = if plan.mxf {
                        let bps = plan.bits.div_ceil(8) as usize;
                        let samples: Vec<i32> = pcm
                            .chunks_exact(bps)
                            .map(|b| if bps == 3 { i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8 } else { i16::from_le_bytes([b[0], b[1]]) as i32 })
                            .collect();
                        let opts = kition_media_mxf::OpAtomPcm {
                            sample_rate: plan.sample_rate,
                            bits: plan.bits as u32,
                            channels: n,
                            edit_rate: None,
                            ids: kition_media_mxf::PackageIds::from_seed(&path, &name),
                            timecode: None,
                        };
                        kition_media_mxf::write_opatom_pcm(&opts, &samples).map_err(|e| EngineError::Other(format!("{path}: {e}")))?
                    } else if plan.aiff {
                        kition_film_interchange::wav::aiff_file(&pcm, n as u16, plan.sample_rate, plan.bits)
                    } else {
                        kition_film_interchange::wav::wav_file(&pcm, n as u16, plan.sample_rate, plan.bits)
                    };
                    s.services.write_file(&path, &bytes).map_err(|e| EngineError::Other(format!("{path}: {e}")))?;
                    files.push(path.clone());
                    EssenceData::File { path }
                }
            };
            essence.push(AudioEssence {
                key: need.key,
                channel: ch,
                start: need.start,
                frames,
                sample_rate: plan.sample_rate,
                bits: plan.bits,
                channels: n,
                data,
                effects_rendered: plan.render_effects || nest,
            });
        }
    }
    Ok((essence, files))
}

/// Render the video of `seq` to one file for an AAF video mixdown.
fn mixdown(s: &Session, seq: ItemId, path: &str) -> Result<MixdownVideo> {
    let q = s.project.sequence(seq).ok_or(EngineError::NoSequence)?;
    let dur = q.duration();
    if dur <= Tick::ZERO {
        return Err(EngineError::Other("the sequence is empty".into()));
    }
    let format = if path.to_ascii_lowercase().ends_with(".mxf") {
        kition_film_export::Format::from_name("mxf-opatom").unwrap_or(kition_film_export::Format::DnxHr)
    } else {
        kition_film_export::Format::DnxHr
    };
    let mut settings = kition_film_export::ExportSettings {
        format,
        path: path.to_string(),
        range: Some(TimeRange::new(Tick::ZERO, dur)),
        include_audio: false,
        part_of_batch: true,
        dnx_profile: "hq".into(),
        ..Default::default()
    };
    if s.services.export_in_memory() {
        let services = s.services.clone();
        settings.sink = Some(kition_film_export::OutputSink(Arc::new(move |p: &str, d: Vec<u8>| services.write_file(p, &d))));
    }
    let project = s.project.clone();
    let provider = s.media.full_res_provider(project.clone(), s.services.clone());
    kition_film_export::export(&project, seq, &settings, &provider, &Default::default())
        .map_err(|e| EngineError::Other(format!("video mixdown: {e}")))?;
    Ok(MixdownVideo { path: path.to_string(), start: Tick::ZERO, duration: dur, width: q.settings.width, height: q.settings.height })
}

fn report_json(r: &kition_film_interchange::Report) -> Vec<String> {
    r.entries.iter().map(|e| if e.count > 1 { format!("{} (×{})", e.message, e.count) } else { e.message.clone() }).collect()
}

fn split(path: &str) -> (String, String) {
    let p = std::path::Path::new(path);
    let dir = p.parent().map(|d| d.to_string_lossy().to_string()).unwrap_or_default();
    let stem = p.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Export".into());
    (dir, stem)
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() { name.to_string() } else { format!("{dir}/{name}") }
}

/// `file.export {format: "aaf"}`: the document at `path`, its media beside it.
pub fn export_aaf(s: &mut Session, p: &Value, path: String) -> Result<Value> {
    let cmd = "file.export";
    let seq = crate::export_tools::sequence_param(s, p, cmd)?;
    let plan = plan_from(s, p, seq, cmd, false)?;
    let (dir, stem) = split(&path);
    let media_dir = join(&dir, &format!("{stem} Media"));
    let mut files = Vec::new();
    if plan.mode != AudioMode::Embedded || bool_p(p, "mixdownVideo").unwrap_or(false) {
        ensure_dir(s, &media_dir);
    }
    let (essence, written) = prepare_audio(s, seq, &plan, &media_dir)?;
    files.extend(written);
    let mixdown_video = if bool_p(p, "mixdownVideo").unwrap_or(false) {
        let ext = if str_p(p, "mixdownFormat") == Some("mxf") { "mxf" } else { "mov" };
        let m = mixdown(s, seq, &join(&media_dir, &format!("{} Video Mixdown.{ext}", safe_name(&stem))))?;
        files.push(m.path.clone());
        Some(m)
    } else {
        None
    };
    let opts = kition_film_interchange::aaf::AafOptions {
        name: s.project.item(seq).map(|i| i.name.clone()),
        media: MediaOptions { breakout_to_mono: plan.breakout, audio_only: false, essence, mixdown_video },
        small_sectors: bool_p(p, "smallSectors").unwrap_or(false),
    };
    let (bytes, report) = kition_film_interchange::aaf::export(&s.project, seq, &opts).map_err(|e| EngineError::Other(e.to_string()))?;
    s.services.write_file(&path, &bytes).map_err(|e| EngineError::Other(format!("{path}: {e}")))?;
    Ok(json!({"path": path, "bytes": bytes.len(), "mediaFiles": files, "report": report_json(&report)}))
}

/// `file.export {format: "omf"}`: the document at `path`, separate audio files beside it.
pub fn export_omf(s: &mut Session, p: &Value, path: String) -> Result<Value> {
    let cmd = "file.export";
    let seq = crate::export_tools::sequence_param(s, p, cmd)?;
    let plan = plan_from(s, p, seq, cmd, true)?;
    let (dir, stem) = split(&path);
    let media_dir = join(&dir, &format!("{stem} Audio Files"));
    if plan.mode == AudioMode::Separate {
        ensure_dir(s, &media_dir);
    }
    let (essence, files) = prepare_audio(s, seq, &plan, &media_dir)?;
    let opts = kition_film_interchange::omf::OmfOptions {
        name: str_p(p, "title").map(str::to_string).or_else(|| s.project.item(seq).map(|i| i.name.clone())),
        media: MediaOptions { breakout_to_mono: plan.breakout, audio_only: true, essence, mixdown_video: None },
    };
    let (bytes, report) = kition_film_interchange::omf::export(&s.project, seq, &opts).map_err(|e| EngineError::Other(e.to_string()))?;
    if bytes.len() as u64 > i32::MAX as u64 {
        return Err(EngineError::Other("the OMF file would exceed 2 GB; use separate audio files or trim the audio".into()));
    }
    s.services.write_file(&path, &bytes).map_err(|e| EngineError::Other(format!("{path}: {e}")))?;
    Ok(json!({"path": path, "bytes": bytes.len(), "mediaFiles": files, "report": report_json(&report)}))
}

/// `file.importAaf` (and OMF): import a document as sequences.
pub fn import_document(s: &mut Session, p: &Value, cmd: &str) -> Result<Value> {
    let path = str_p(p, "path").ok_or_else(|| bad(cmd, "need `path`"))?.to_string();
    if let Some(imported) = crate::interchange::import_carried(s, &path) {
        return imported;
    }
    let bytes = s.services.read_file(&path).map_err(|e| EngineError::Other(format!("{path}: {e}")))?;
    let format = crate::interchange::detect(&path, &bytes)
        .filter(|f| matches!(f, kition_film_interchange::Format::Aaf | kition_film_interchange::Format::Omf));
    let format = format.ok_or_else(|| bad(cmd, format!("{path} is not an AAF or OMF file")))?;
    crate::interchange::import_file(s, &path, &bytes, format)
}
