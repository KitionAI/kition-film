//! AAF import and export of Kition Film projects, through the SDK's AAF reader and writer
//! (`kition_media_interchange::aaf`).

use kition_film_project::{ItemId, Project};
pub use kition_media_interchange::aaf::{ids, store};
use serde::{Deserialize, Serialize};

use crate::essence::MediaOptions;
use crate::map::{FilmCatalog, producer, to_timeline};
use crate::{ExtractedMedia, ImportOptions, Imported, Report, Result};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AafOptions {
    /// Composition name (default: the sequence name).
    pub name: Option<String>,
    pub media: MediaOptions,
    /// Write a version 3 compound file (512-byte sectors) instead of version 4.
    pub small_sectors: bool,
}

/// Export `sequence` of `project` as an AAF file.
pub fn export(project: &Project, sequence: ItemId, opts: &AafOptions) -> Result<(Vec<u8>, Report)> {
    let o = kition_media_interchange::aaf::AafOptions { name: opts.name.clone(), media: opts.media.to_sdk(), small_sectors: opts.small_sectors };
    kition_media_interchange::aaf::export(&to_timeline(project), sequence.0, &o, &producer())
}

/// Import an AAF file. Embedded audio is returned as WAV files.
pub fn import(bytes: &[u8], opts: &ImportOptions) -> Result<(Imported, Vec<ExtractedMedia>, Report)> {
    let (t, extracted, report) = kition_media_interchange::aaf::import(bytes, opts, &producer(), &FilmCatalog)?;
    Ok((crate::imported(t), extracted.into_iter().map(crate::extracted).collect(), report))
}

pub fn sniff(bytes: &[u8]) -> bool {
    kition_media_interchange::aaf::sniff(bytes)
}

#[cfg(test)]
mod tests;
