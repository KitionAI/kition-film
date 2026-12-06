//! The `.kfilm` container: the Kition document file of kition-sdk's `KitModel` (M25 to M27), read
//! and written by kition-sdk's `kition-container` for Film's format ([`FILM`]). A ZIP whose entries
//! are, in this order,
//!
//! | Entry | Compression | Content |
//! | --- | --- | --- |
//! | `mimetype` | STORE, first, no extra field | the ASCII bytes `application/vnd.kition.film+zip` |
//! | `meta.json` | DEFLATE | [`Meta`] |
//! | `content.json` | DEFLATE (level 6) | the project's content: the KDM content encoding (kition-sdk data model 7.4), its state and nothing else |
//!
//! The file holds no media: a video, audio or picture file the project uses is a link to a
//! workspace file (a path relative to the project, with its size and a fingerprint), read through
//! the host's lent files. The file holds no history (kition-sdk data model 7.3, rule M16b): no
//! change log, no deleted content, no person's or agent's origin, and no person's view.
//! Any other entry with a safe name is kept byte for byte and written back ([`Container::extra`]).
//! This module knows bytes only: what `content.json` holds is the KDM's business
//! (`kdm_model::file` opens it).
//!
//! The reader refuses, opening nothing and never panicking, what `kition-container` refuses
//! (`not-a-film`, [`ContainerError::NotOurs`]: no stored `mimetype` first entry naming the film's
//! media type, or a `meta.json` naming another format; `damaged`, [`ContainerError::Damaged`]: a
//! missing `meta.json` or `content.json`, an unsafe or duplicate entry name, encryption, ZIP64, a
//! limit broken; `newer-version`, [`ContainerError::TooNew`]: a newer `formatVersion`) and, on top
//! of it, a project in the earlier JSON layout (`damaged`).

pub use kition_container::{Container, ContainerError, FORMAT_VERSION, Format, MAX_ENTRIES, MAX_ENTRY_BYTES, MAX_META_RATIO, MAX_TOTAL_BYTES, Meta};

/// The `.kfilm` file's MIME (its stored `mimetype` entry).
pub const MIME: &str = "application/vnd.kition.film+zip";
/// `meta.json`'s `format`.
pub const FORMAT: &str = "kition.film";
/// `meta.json`'s `kit`.
pub const KIT: &str = "kit.film";

/// Kition Film's file format.
pub const FILM: Format =
    Format { media_type: MIME, name: FORMAT, kit: KIT, product: "Kition Film", not_ours: "not-a-film", too_new: "newer-version" };

/// Whether `bytes` start like a `.kfilm` container: a ZIP whose first local entry is a stored
/// `mimetype` holding the film MIME (the ODF/EPUB check, without unzipping).
pub fn is_container(bytes: &[u8]) -> bool {
    FILM.is_container(bytes)
}

/// Whether `bytes` are a project in the earlier JSON layout (`{"format": "kition-film.project", …}`),
/// which is refused as damaged rather than read.
fn is_json_layout(bytes: &[u8]) -> bool {
    let start = bytes.iter().position(|b| !b.is_ascii_whitespace());
    start.is_some_and(|start| bytes.get(start) == Some(&b'{'))
        && serde_json::from_slice::<serde_json::Value>(bytes)
            .ok()
            .is_some_and(|value| value.get("format").and_then(serde_json::Value::as_str) == Some("kition-film.project"))
}

/// Reads a `.kfilm` file's parts. Never writes, never panics on bad input.
pub fn read(bytes: &[u8]) -> Result<Container, ContainerError> {
    if is_json_layout(bytes) {
        return Err(ContainerError::Damaged("a project in the earlier JSON layout is not read; this build reads the ZIP layout only".into()));
    }
    FILM.read(bytes)
}

/// Writes a `.kfilm` file: the entries in the order of the module docs, unknown entries last.
/// `meta.format`, `meta.formatVersion` and `meta.kit` are set here. The same parts give the same
/// bytes (no entry carries a time).
pub fn write(container: &Container) -> Result<Vec<u8>, ContainerError> {
    FILM.write(container)
}

#[cfg(test)]
#[path = "container_tests.rs"]
mod tests;
