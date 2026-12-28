//! Interchange documents (CMX 3600 EDL, FCP7 XML, FCPXML, OTIO, AAF, OMF) ↔ the session's project.

use std::hash::Hasher as _;

use serde_json::{Value, json};

use kdm_model::kition_kit::kdm::OriginKind;
use kition_film_interchange::{ExportOptions, ExtractedMedia, Format, ImportOptions, Imported, Level, Report};
use kition_film_project::{ItemId, ItemKind, MediaRef};

use crate::{EngineError, Result, Services, Session};

/// The interchange format of a file, if it is one (by content, with the extension as a hint).
pub fn detect(path: &str, bytes: &[u8]) -> Option<Format> {
    let ext = std::path::Path::new(path).extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
    if !matches!(ext.as_deref(), Some("edl" | "xml" | "fcpxml" | "otio" | "aaf" | "omf" | "omfi")) {
        return None;
    }
    kition_film_interchange::detect(bytes, ext.as_deref())
}

fn report_json(r: &Report) -> Vec<String> {
    r.entries.iter().map(|e| if e.count > 1 { format!("{} (×{})", e.message, e.count) } else { e.message.clone() }).collect()
}

/// What a document held that its import dropped or changed.
fn warnings(r: &Report) -> Vec<String> {
    r.entries.iter().filter(|e| e.level == Level::Warning).map(|e| e.message.clone()).collect()
}

fn is_file_media(item: &kition_film_project::ProjectItem) -> bool {
    matches!(&item.kind, ItemKind::Media(m) if matches!(m.media, MediaRef::File { .. }))
}

/// A document read, with the sounds it carries (AAF and OMF may), and what its import could not keep.
fn read(path: &str, bytes: &[u8], format: Format) -> Result<(Imported, Vec<ExtractedMedia>, Report)> {
    let p = std::path::Path::new(path);
    let opts = ImportOptions {
        base_dir: p.parent().map(|d| d.to_string_lossy().to_string()),
        name: p.file_stem().map(|n| n.to_string_lossy().to_string()),
        ..Default::default()
    };
    match format {
        Format::Aaf => kition_film_interchange::aaf::import(bytes, &opts),
        Format::Omf => kition_film_interchange::omf::import(bytes, &opts),
        _ => kition_film_interchange::import_with(bytes, format, &opts).map(|(fragment, report)| (fragment, Vec::new(), report)),
    }
    .map_err(|e| EngineError::Other(format!("{path}: {e}")))
}

/// How much of a long sound is read at once.
const PART: usize = 8 << 20;

/// A sound's length and a digest of every byte of it: two takes may begin and end alike.
type Digest = (u64, u64);

fn digest(bytes: &[u8]) -> Digest {
    let mut hash = std::hash::DefaultHasher::new();
    bytes.chunks(PART).for_each(|part| hash.write(part));
    (bytes.len() as u64, hash.finish())
}

/// [`digest`] of the file at `path`, read in parts.
fn digest_of(services: &dyn Services, path: &str) -> std::io::Result<Digest> {
    let size = services.file_size(path)?;
    let (mut hash, mut at) = (std::hash::DefaultHasher::new(), 0);
    while at < size {
        let part = services.read_range(path, at, PART)?;
        if part.is_empty() {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        hash.write(&part);
        at = at.saturating_add(part.len() as u64);
    }
    Ok((size, hash.finish()))
}

/// A document as it was read for the sounds it carries ([`carried_sounds`]). The import that takes
/// the files written for them takes this reading: another edit saved under the same name meanwhile
/// would refuse it, and leave those files beside the project for nothing. It is one import's: the
/// next begins with [`carried_sounds`] again.
pub struct CarriedDocument {
    /// Of the document's bytes.
    digest: Digest,
    format: Format,
    fragment: Imported,
    report: Report,
    sounds: Vec<(ItemId, Digest)>,
}

impl CarriedDocument {
    /// Whether `files` hold the document's sounds, each its own.
    fn sounds_in(&self, services: &dyn Services, files: &[String]) -> bool {
        files.len() == self.sounds.len()
            && self.sounds.iter().zip(files).all(|((_, sound), file)| digest_of(services, file).is_ok_and(|found| found == *sound))
    }
}

/// Gives up the import that was begun for the document at `path` ([`carried_sounds`]).
pub fn drop_carried(s: &mut Session, path: &str) {
    s.carried_documents.remove(path);
    s.written_sounds.remove(path);
}

/// The sounds the AAF or OMF document at `path` carries, each a name for its file and a whole WAV
/// file, in the order [`Session::written_sounds`] names them; none for any other file, nor for a
/// document whose sounds are written already, for an import that did not come through.
pub fn carried_sounds(s: &mut Session, path: &str, bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>> {
    let this = digest(bytes);
    if let (Some(document), Some(files)) = (s.carried_documents.get(path), s.written_sounds.get(path))
        && document.digest == this
        && document.sounds_in(&*s.services, files)
    {
        return Ok(Vec::new());
    }
    drop_carried(s, path);
    let Some(format) = detect(path, bytes).filter(|format| matches!(format, Format::Aaf | Format::Omf)) else { return Ok(Vec::new()) };
    let stem = std::path::Path::new(path).file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
    let (fragment, sounds, report) = read(path, bytes, format)?;
    if !sounds.is_empty() {
        let digests = sounds.iter().map(|sound| (sound.item, digest(&sound.wav))).collect();
        let document = CarriedDocument { digest: this, format, fragment, report, sounds: digests };
        s.carried_documents.insert(path.to_owned(), std::sync::Arc::new(document));
    }
    Ok(sounds
        .into_iter()
        .map(|sound| {
            let file = std::path::Path::new(&sound.path).file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            (format!("{stem} {file}"), sound.wav)
        })
        .collect())
}

/// Whether the file at `path` holds exactly `bytes`; it is read in parts, as it may be long.
fn holds(services: &dyn Services, path: &str, bytes: &[u8]) -> std::io::Result<bool> {
    if services.file_size(path)? != bytes.len() as u64 {
        return Ok(false);
    }
    for (index, part) in bytes.chunks(PART).enumerate() {
        if services.read_range(path, (index * PART) as u64, part.len())? != part {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Why a document is not imported whose sounds are not those the files hold.
fn other_sounds() -> EngineError {
    EngineError::Other(
        "the sound file(s) it carries are not those written beside the project: it changed while it was imported, so nothing of it was imported. Import it again".into(),
    )
}

/// The media `item` of a document plays the file the host wrote for it.
fn plays(fragment: &mut Imported, item: ItemId, file: String) {
    if let Some(ItemKind::Media(media)) = fragment.project.items.get_mut(&item).map(|item| &mut item.kind) {
        media.media = MediaRef::File { path: file };
    }
}

/// Imports the document at `path` as it was read for the sounds the host has written since
/// ([`carried_sounds`], [`Session::written_sounds`]); `None` when no such import is under way. It is
/// the person's in the editor: another's command imports what the file holds.
pub fn import_carried(s: &mut Session, path: &str) -> Option<Result<Value>> {
    if !s.written_sounds.contains_key(path) || s.origin().kind != OriginKind::Person {
        return None;
    }
    let document = s.carried_documents.remove(path)?;
    let files = s.written_sounds.remove(path)?;
    if !document.sounds_in(&*s.services, &files) {
        return Some(Err(other_sounds()));
    }
    let mut fragment = document.fragment.clone();
    for ((item, _), file) in document.sounds.iter().zip(files) {
        plays(&mut fragment, *item, file);
    }
    Some(import(s, path, document.format, fragment, &document.report))
}

/// Reads a document and imports it ([`import`]).
///
/// The sounds a document carries become files its items name: written beside the document, or,
/// where the host owns every file, those it wrote before ([`Session::written_sounds`]), each
/// compared with the sound it is for. Without them nothing is imported: the clips would have no
/// sound, or another document's, once the project is open again.
pub fn import_file(s: &mut Session, path: &str, bytes: &[u8], format: Format) -> Result<Value> {
    let (mut fragment, sounds, report) = read(path, bytes, format)?;
    let written = s.written_sounds.remove(path).filter(|files| !files.is_empty());
    s.carried_documents.remove(path);
    if s.host_files_only && !sounds.is_empty() {
        let written = written.ok_or_else(|| {
            EngineError::Other(format!(
                "the {} sound file(s) it carries were not written beside the project, so nothing of it was imported: import it with File > Import in the editor, which writes them there first, or save it again with its sound in separate files",
                sounds.len()
            ))
        })?;
        // The document may be another one than the sounds were taken out of, under the same name.
        let mut its_own = written.len() == sounds.len();
        for (sound, file) in sounds.iter().zip(&written) {
            its_own = its_own && holds(&*s.services, file, &sound.wav).map_err(|e| EngineError::Other(format!("{file}: {e}")))?;
        }
        if !its_own {
            return Err(other_sounds());
        }
        for (sound, file) in sounds.iter().zip(written) {
            plays(&mut fragment, sound.item, file);
        }
    } else {
        for m in sounds {
            if let Some(dir) = std::path::Path::new(&m.path).parent().filter(|_| !s.services.export_in_memory()) {
                let _ = std::fs::create_dir_all(dir);
            }
            s.services.write_file(&m.path, &m.wav).map_err(|e| EngineError::Other(format!("{}: {e}", m.path)))?;
        }
    }
    import(s, path, format, fragment, &report)
}

/// Import a document: merge its bins, media and sequences into the project (one undo step), then
/// link each media file that exists on disk. Returns the new sequences.
fn import(s: &mut Session, path: &str, format: Format, fragment: Imported, report: &Report) -> Result<Value> {
    let before: std::collections::HashSet<ItemId> = s.project.items.keys().copied().collect();
    let name = std::path::Path::new(path).file_stem().map_or_else(|| format.name().to_string(), |n| n.to_string_lossy().to_string());
    let seqs = s.edit(&format!("Import {name}"), |proj, _| {
        let seqs = kition_film_interchange::merge_into(proj, fragment, None);
        // A document that sets only some Motion parameters leaves the others at their "auto"
        // (NaN) defaults. Resolve them as placing a clip does, for every format. A media file's
        // picture size is only what the document says so far (an EDL says nothing: the importer
        // assumes the sequence size), so its clips' anchors wait for Link Media below.
        proj.resolve_placed_auto_points(|seq| !before.contains(&seq), |source| !is_file_media(source));
        Ok(seqs)
    })?;
    // Link media: probe each new file-backed item that exists.
    let new_media: Vec<(ItemId, String)> = s
        .project
        .items
        .values()
        .filter(|i| !before.contains(&i.id))
        .filter_map(|i| match &i.kind {
            ItemKind::Media(m) => match &m.media {
                MediaRef::File { path } => Some((i.id, path.clone())),
                _ => None,
            },
            _ => None,
        })
        .collect();
    let mut linked = 0;
    let mut offline = Vec::new();
    for (id, mpath) in new_media {
        let opened = s.services.read_file(&mpath).ok().and_then(|b| {
            let fname = std::path::Path::new(&mpath).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            s.media.open_bytes(&fname, b.into()).ok()
        });
        match opened {
            Some(src) => {
                let info = src.info().clone();
                let identity = crate::relink::identity_of(&*s.services, &mpath).ok();
                let rebase = (format == Format::Edl).then_some(info.start_timecode).flatten();
                s.edit("Link Media", |proj, _| {
                    if let Some(item) = proj.items.get_mut(&id)
                        && let ItemKind::Media(m) = &mut item.kind
                    {
                        let rate = info.video.as_ref().map(|v| v.frame_rate);
                        m.info = info.clone();
                        m.offline = false;
                        m.identity = identity;
                        if let (Some(tc), Some(rate)) = (rebase, rate) {
                            kition_film_interchange::rebase_source_timecode(proj, id, tc, rate);
                        }
                    }
                    // the picture size is now the file's own: centre the anchors of its clips in it
                    proj.resolve_placed_auto_points(|seq| !before.contains(&seq), |source| source.id == id);
                    Ok(())
                })?;
                s.media.insert_file(id, &mpath, src);
                linked += 1;
            }
            None => offline.push(mpath),
        }
    }
    if let Some(&first) = seqs.first() {
        s.state.active_sequence = Some(first);
        if !s.state.open_sequences.contains(&first) {
            s.state.open_sequences.push(first);
        }
    }
    Ok(json!({
        "format": format.name(),
        "sequences": seqs.iter().map(|i| i.0).collect::<Vec<_>>(),
        "linkedMedia": linked,
        "offlineMedia": offline,
        "report": report_json(report),
        "warnings": warnings(report),
    }))
}

/// `file.export` of a timeline interchange document (EDL, FCP7 XML, FCPXML, OTIO; AAF and OMF
/// with their audio options are [`crate::aaf_omf`]): the active (or `sequence`) sequence written
/// as `format` at `path`.
pub fn export(s: &mut Session, p: &Value, format: Format, path: String) -> Result<Value> {
    let seq = p.get("sequence").and_then(Value::as_u64).map(ItemId).or(s.state.active_sequence).ok_or(EngineError::NoSequence)?;
    let opts = ExportOptions {
        relative_to: std::path::Path::new(&path).parent().map(|d| d.to_string_lossy().to_string()),
        name: s.project.item(seq).map(|i| i.name.clone()),
        ..Default::default()
    };
    let (bytes, report) = kition_film_interchange::export(&s.project, seq, format, &opts).map_err(|e| EngineError::Other(e.to_string()))?;
    s.services.write_file(&path, &bytes).map_err(|e| EngineError::Other(e.to_string()))?;
    Ok(json!({"path": path, "bytes": bytes.len(), "report": report_json(&report)}))
}
