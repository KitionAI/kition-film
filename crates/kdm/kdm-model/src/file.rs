//! The `.kfilm` file as a KDM state: the file holds the project's **content** (`content.json`, the
//! `kit.film` KDM state's state with its document id and object ids, kition-sdk data model 7.4), not
//! its history (rule M16b). [`open_file`] loads it as the same document (same docId, same object
//! ids, the engine ids its tool id fields hold); [`save_file`] writes a KDM state's content. The
//! history lives in the host's history store (`snapshot()` of the live KDM state), never in the file.
//!
//! The file holds no bytes (`KitModel` M25, M30): media files (video, audio, pictures) are links to
//! workspace files, and the text of a LUT imported into the project is an asset the host keeps,
//! named by an asset reference. A **package** is the file with the bytes of the assets its content
//! names beside it, as `assets/<sha256>` entries ([`save_package`]): a copy for a process that has
//! no host to keep the assets (a conformance fixture, a case input, a file sent to someone).
//! Opening a package puts those bytes in the session's store, and a project opened from a package
//! saves as one. Any entry this build does not know is written back as it was.
//!
//! The container is kition-sdk's `kition-container`, with the format `kition_film_format::container`
//! declares; this module turns its content into the
//! engine's [`Project`] and back.

use kition_film_format::container::{self, Container, ContainerError, Meta};
use kition_film_project::Project;
use kition_kit::kdm::{ActorId, DocId, KDM_VERSION, KdmError, KdmState, ObjectId};
use kition_kit::session::{BlobSink, BlobSource, KitError, KitModel, MemoryBlobs, Result, sha256_hex};

use crate::{Comments, FilmModel, FilmSession};

/// The kit `meta.json` names.
pub const KIT: &str = "kit.film";
/// The folder of a package's byte entries (a LUT's text), each named by its SHA-256.
pub const ASSETS: &str = "assets/";

/// What a project's file holds besides its content.
#[derive(Clone, Debug, Default)]
pub struct FileBase {
    doc_id: String,
    /// Entries this build does not know, written back as they were.
    extra: Vec<(String, Vec<u8>)>,
    /// The file was a package (it carried `assets/` entries): it saves as one.
    packed: bool,
}

impl FileBase {
    /// The document id the file names.
    pub fn doc_id(&self) -> &str {
        &self.doc_id
    }
}

/// A `.kfilm` file, opened.
pub struct OpenedFile {
    /// The project's KDM state, on a fresh actor.
    pub session: FilmSession,
    /// The project as the engine holds it: the KDM state's view, checked
    /// (`kition_film_format::validate`), with the id counter the first id past every id it holds.
    pub project: Project,
    /// What the file holds besides the content.
    pub base: FileBase,
    /// The `kit.film` schema version of the content.
    pub schema_version: u32,
    /// The checks repaired the project (an audio stream past the limit): the KDM state does not hold
    /// that yet, and the next write to it does.
    pub repaired: bool,
}

/// A project read from a file, for a caller that keeps no KDM state of it.
#[derive(Debug)]
pub struct Loaded {
    pub project: Project,
    /// The `kit.film` schema version of the content.
    pub schema_version: u32,
    /// The document id the file names.
    pub doc_id: String,
}

fn container_error(error: ContainerError) -> KitError {
    KitError::new(error.to_string())
}

fn damaged(error: impl std::fmt::Display) -> KitError {
    KitError::new(format!("damaged: {error}"))
}

/// Whether `name` is an `assets/<sha256>` entry.
fn asset_hash(name: &str) -> Option<&str> {
    name.strip_prefix(ASSETS).filter(|hash| hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
}

/// A document's snapshot loaded as a KDM state of a fresh actor, for `file.fork` ([`unreadable`]).
fn load(snapshot: &[u8]) -> Result<KdmState> {
    KdmState::load(FilmModel::schema(), snapshot, ActorId::random()).map_err(unreadable)
}

/// A file's content loaded as a KDM state of `actor` ([`unreadable`]). A host's snapshot (the
/// content with its `version`) in the content's place is refused as `damaged`.
fn load_content(content: &[u8], actor: ActorId) -> Result<KdmState> {
    KdmState::load_content(FilmModel::schema(), content, actor).map_err(unreadable)
}

/// Why a KDM state does not load: `newer-version: …`, `not-a-film: …` or `damaged: …`.
fn unreadable(error: KdmError) -> KitError {
    match error {
        KdmError::NewerSchema { .. } => KitError::new(format!("newer-version: {error}")),
        KdmError::Schema(_) => KitError::new(format!("not-a-film: {error}")),
        other => damaged(other),
    }
}

/// The container's parts, a package's byte entries apart, checked against `meta.json`.
fn read(bytes: &[u8]) -> Result<(Container, MemoryBlobs, KdmState)> {
    let mut parts = container::read(bytes).map_err(container_error)?;
    let mut blobs = MemoryBlobs::default();
    let mut extra = Vec::new();
    for (name, data) in std::mem::take(&mut parts.extra) {
        match asset_hash(&name) {
            Some(hash) if sha256_hex(&data) == hash => {
                blobs.0.insert(hash.to_owned(), data.into());
            }
            Some(_) => return Err(damaged(format!("{name} does not hold the bytes its name names"))),
            None => extra.push((name, data)),
        }
    }
    parts.extra = extra;
    let kdm_state = load_content(&parts.content, ActorId::random())?;
    let doc_id = kdm_state.doc_id().to_string();
    if parts.meta.doc_id != doc_id {
        return Err(damaged(format!("meta.json names document {}, the content {doc_id}", parts.meta.doc_id)));
    }
    Ok((parts, blobs, kdm_state))
}

/// Opens a `.kfilm` file: the document it holds, with its docId and object ids, on a new line of
/// changes. Answers `not-a-film: …`, `damaged: …` (a project in the earlier JSON layout too) or
/// `newer-version: …` for files it does not open. Never writes, never repairs.
pub fn open_file(bytes: &[u8]) -> Result<OpenedFile> {
    opened(bytes).map(|(_, file)| file)
}

/// [`open_file`], with the content the file holds.
fn opened(bytes: &[u8]) -> Result<(Vec<u8>, OpenedFile)> {
    let (parts, blobs, kdm_state) = read(bytes)?;
    let packed = !blobs.0.is_empty();
    let schema_version = kdm_state.schema().schema_version;
    let session = FilmSession::open_snapshot(&parts.content, blobs)?;
    let mut read = session.project().clone();
    read.next_id = read.minimum_next_id(true).ok_or_else(|| damaged("project id space exhausted"))?;
    let project = kition_film_format::validate(read.clone()).map_err(container_error)?;
    let repaired = project != read;
    let base = FileBase { doc_id: parts.meta.doc_id, extra: parts.extra, packed };
    Ok((parts.content, OpenedFile { session, project, base, schema_version, repaired }))
}

/// The project a `.kfilm` file holds, for a caller that keeps no KDM state of it ([`open_file`]).
pub fn decode(bytes: &[u8]) -> Result<Loaded> {
    let opened = open_file(bytes)?;
    Ok(Loaded { doc_id: opened.base.doc_id, project: opened.project, schema_version: opened.schema_version })
}

/// The file `session` saves to, with `base` (what its file holds, when it is the same document,
/// for the entries this build does not know). The content depends on the state alone, so an
/// unchanged project saves to the same bytes. The file holds no asset bytes, unless it was opened
/// from a package ([`save_package`]).
pub fn save_file(session: &FilmSession, base: Option<&FileBase>) -> Result<Vec<u8>> {
    save_kdm_state(session.kdm_state(), session.blob_source(), base)
}

/// `session` as a package: its file ([`save_file`]) with the text of every LUT it names that the
/// session holds beside the content, as `assets/<sha256>` entries.
pub fn save_package(session: &FilmSession, base: Option<&FileBase>) -> Result<Vec<u8>> {
    write_parts(session.kdm_state(), Some(session.blob_source()), base)
}

/// [`save_file`] for a KDM state and the blobs its LUTs' text is in.
pub fn save_kdm_state(kdm_state: &KdmState, source: &dyn BlobSource, base: Option<&FileBase>) -> Result<Vec<u8>> {
    let same = base.filter(|base| base.doc_id == kdm_state.doc_id().to_string());
    write_parts(kdm_state, same.filter(|base| base.packed).map(|_| source), base)
}

/// The file of `kdm_state`, a package of the assets `packed` holds when it is given.
fn write_parts(kdm_state: &KdmState, packed: Option<&dyn BlobSource>, base: Option<&FileBase>) -> Result<Vec<u8>> {
    let doc_id = kdm_state.doc_id().to_string();
    let mut blobs: Vec<(String, Vec<u8>)> = match packed {
        Some(source) => crate::objects::lut_hashes(kdm_state)
            .into_iter()
            .filter_map(|hash| source.get(&hash).map(|bytes| (format!("{ASSETS}{hash}"), bytes.to_vec())))
            .collect(),
        None => Vec::new(),
    };
    blobs.sort();
    blobs.dedup_by(|a, b| a.0 == b.0);
    let kept = base.filter(|base| base.doc_id == doc_id).map(|base| base.extra.clone()).unwrap_or_default();
    let parts = Container {
        meta: Meta { kit: KIT.to_owned(), kdm: KDM_VERSION, schema_version: kdm_state.schema().schema_version, doc_id, ..Default::default() },
        content: kdm_state.content_snapshot()?,
        extra: blobs.into_iter().chain(kept).collect(),
    };
    container::write(&parts).map_err(container_error)
}

/// `project` as the file of a new document (a new docId), for a caller that keeps no KDM state of
/// it (a project exported or copied to a file of its own).
pub fn encode_project(project: &Project) -> Result<Vec<u8>> {
    encode_as(project, None, None)
}

/// [`encode_project`] under the document id `doc_id` (a new one when `None`) and with `comments`
/// ([`FilmSession::comments`]).
pub fn encode_as(project: &Project, doc_id: Option<&str>, comments: Option<&Comments>) -> Result<Vec<u8>> {
    encode_backup(project, doc_id, comments, None)
}

/// [`encode_as`] for a backup of a project written apart from its KDM state (the engine's auto-save):
/// it keeps the project's identity, what people wrote on it, and what else its file holds (`base`, as
/// [`save_file`] takes it).
pub fn encode_backup(project: &Project, doc_id: Option<&str>, comments: Option<&Comments>, base: Option<&FileBase>) -> Result<Vec<u8>> {
    let doc = match doc_id {
        Some(id) => DocId::parse(id)?,
        None => DocId::new(),
    };
    let mut project = project.clone();
    kition_film_format::repair_audio_streams(&mut project);
    let mut session = FilmSession::create_as(&project, doc, ActorId::random())?;
    if let Some(comments) = comments {
        session.take_kept_comments(comments)?;
    }
    save_file(&session, base)
}

/// `project` as the package of a document whose id and object ids follow from the content alone,
/// so the same project always encodes to the same bytes: for tests, fixtures and for comparing two
/// projects' content as their files hold it. A package ([`save_package`]), so the text of its LUTs
/// reads back. Empty bytes (which no reader opens) for a project no KDM state can hold. A file a
/// person gets is written by [`save_file`] or [`encode_project`].
pub fn encode(project: &Project) -> Vec<u8> {
    let mut project = project.clone();
    kition_film_format::repair_audio_streams(&mut project);
    let project = &project;
    let content = serde_json::to_vec(project).unwrap_or_default();
    let hash = sha256_hex(&content);
    let uuid = format!("{}-{}-8{}-8{}-{}", &hash[0..8], &hash[8..12], &hash[13..16], &hash[17..20], &hash[20..32]);
    let made = DocId::parse(&uuid).and_then(|doc| Ok((doc, ActorId::from_u64(1)?)));
    made.map_err(KitError::from)
        .and_then(|(doc, actor)| FilmSession::create_as(project, doc, actor))
        .and_then(|session| save_package(&session, None))
        .and_then(|bytes| {
            let mut parts = container::read(&bytes).map_err(container_error)?;
            parts.content = counted_object_ids(&parts.content, &hash);
            container::write(&parts).map_err(container_error)
        })
        .unwrap_or_default()
}

/// `content` with each object id the KDM state minted (a UUID v7 of the clock, as 22 base-62
/// digits) replaced by one counted from `hash` in the ids' own order, so [`encode`] writes the same
/// bytes for the same project at any time. The ids keep their order; fixed ids (`project`,
/// `rootBin`) stay.
fn counted_object_ids(content: &[u8], hash: &str) -> Vec<u8> {
    let Ok(text) = std::str::from_utf8(content) else { return content.to_vec() };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else { return content.to_vec() };
    let Some(objects) = value.get("objects").and_then(serde_json::Value::as_object) else { return content.to_vec() };
    let mut minted: Vec<&String> = objects.keys().filter(|id| ObjectId::is_minted_form(id)).collect();
    minted.sort();
    let mut text = text.to_owned();
    for (index, id) in minted.into_iter().enumerate() {
        let value = u128::from_str_radix(&format!("{}{}7{}8{}{index:012x}", &hash[32..40], &hash[40..44], &hash[44..47], &hash[47..50]), 16);
        let counted = ObjectId::from_u128(value.unwrap_or_default());
        text = text.replace(&format!("\"{id}\""), &format!("\"{}\"", counted.as_str()));
    }
    text.into_bytes()
}

/// The `docId` a `.kfilm` file's `meta.json` names, without loading its content.
pub fn doc_id_of(bytes: &[u8]) -> Option<String> {
    container::read(bytes).ok().map(|parts| parts.meta.doc_id).filter(|id| !id.is_empty())
}

/// The KDM state a `.kfilm` file embeds (`file.identity` and `file.fork`, KitModel M7a): its
/// content, or `None` for an empty file (one made for the kit before it saved a project there).
/// The file is read as [`open_file`] reads it, so a file that does not open (a stored form the
/// reader refuses too) is answered with the same error and is not forked; never writes.
pub fn embedded_kdm_state(bytes: &[u8]) -> Result<Option<Vec<u8>>> {
    if bytes.is_empty() {
        return Ok(None);
    }
    opened(bytes).map(|(content, _)| Some(content))
}

/// `bytes` (a `.kfilm` file) holding the document `snapshot` instead of its own (`file.fork`,
/// KitModel M7a): `content.json` is the snapshot's content and `meta.json`'s docId the snapshot's,
/// so no earlier identity stays in the file. Every other entry is kept.
pub fn replace_kdm_state(bytes: &[u8], snapshot: &[u8]) -> Result<Vec<u8>> {
    let mut parts = container::read(bytes).map_err(container_error)?;
    let kdm_state = load(snapshot)?;
    parts.meta.doc_id = kdm_state.doc_id().to_string();
    parts.content = kdm_state.content_snapshot()?;
    container::write(&parts).map_err(container_error)
}

/// A `.kfilm` file as a KDM state of `actor` (`model.import`): the document the file holds, with its
/// docId and object ids; the text of the LUTs a package carries goes to `sink`.
pub fn import_file(bytes: &[u8], sink: &mut dyn BlobSink, actor: ActorId) -> Result<KdmState> {
    let (parts, blobs, _) = read(bytes)?;
    for data in blobs.0.values() {
        sink.put(data, crate::objects::LUT_MIME);
    }
    load_content(&parts.content, actor)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    /// A counted object id is always 22 base-62 digits: no id is counted in the hyphenated UUID
    /// form ids once took (an id in that form is not counted into a new one of its form).
    #[test]
    fn counted_object_ids_are_compact() {
        let hash = "0123456789abcdef".repeat(4);
        let uuid = "0190a8c4-5b6e-7c3d-8e9f-0a1b2c3d4e5f";
        let content = format!(r#"{{"objects":{{"{uuid}":{{}},"project":{{}}}}}}"#);
        let counted: serde_json::Value = serde_json::from_slice(&counted_object_ids(content.as_bytes(), &hash)).unwrap();
        let ids: Vec<&String> = counted["objects"].as_object().unwrap().keys().collect();
        assert_eq!(ids.len(), 2, "{ids:?}");
        assert!(ids.iter().any(|id| *id == "project"), "{ids:?}");
        assert!(ids.iter().all(|id| *id == "project" || *id == uuid || (id.len() == 22 && ObjectId::is_minted_form(id))), "{ids:?}");
        // the hyphenated id is not an id the KDM state minted: it stays as it is
        assert!(ids.iter().any(|id| *id == uuid), "{ids:?}");
        // a minted id (22 digits) is replaced by the one counted from the hash, in the same form,
        // whenever it is counted
        let minted = ObjectId::new();
        let content = format!(r#"{{"objects":{{"{}":{{}},"project":{{}}}}}}"#, minted.as_str());
        let once = counted_object_ids(content.as_bytes(), &hash);
        assert_eq!(once, counted_object_ids(content.as_bytes(), &hash));
        let counted: serde_json::Value = serde_json::from_slice(&once).unwrap();
        let ids: Vec<&String> = counted["objects"].as_object().unwrap().keys().collect();
        assert_eq!(ids.len(), 2, "{ids:?}");
        let id = ids.into_iter().find(|id| *id != "project").unwrap();
        assert_ne!(id, minted.as_str());
        assert!(id.len() == 22 && ObjectId::is_minted_form(id), "{id}");
        let want = u128::from_str_radix(&format!("{}{}7{}8{}{:012x}", &hash[32..40], &hash[40..44], &hash[44..47], &hash[47..50], 0), 16).unwrap();
        assert_eq!(id, ObjectId::from_u128(want).as_str());
    }
}
