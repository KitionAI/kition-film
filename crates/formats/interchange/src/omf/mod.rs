//! OMF export (and import of the same structures) of Kition Film projects, through the SDK's OMF
//! reader and writer (`kition_media_interchange::omf`).

use kition_film_project::{ItemId, Project};
pub use kition_media_interchange::omf::bento;
use serde::{Deserialize, Serialize};

use crate::essence::MediaOptions;
use crate::map::{FilmCatalog, producer, to_timeline};
use crate::{ExtractedMedia, ImportOptions, Imported, Report, Result};

/// OMF export options (the OMF export dialog: the engine renders / consolidates the audio and
/// passes it in [`MediaOptions::essence`]).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct OmfOptions {
    /// Composition name (default: the sequence name).
    pub name: Option<String>,
    pub media: MediaOptions,
}

/// Export the audio of `sequence` as an OMF 2.0 file.
pub fn export(project: &Project, sequence: ItemId, opts: &OmfOptions) -> Result<(Vec<u8>, Report)> {
    let o = kition_media_interchange::omf::OmfOptions { name: opts.name.clone(), media: opts.media.to_sdk() };
    kition_media_interchange::omf::export(&to_timeline(project), sequence.0, &o, &producer())
}

/// Import an OMF 2.0 file. Embedded audio is returned as WAV files.
pub fn import(bytes: &[u8], opts: &ImportOptions) -> Result<(Imported, Vec<ExtractedMedia>, Report)> {
    let (t, extracted, report) = kition_media_interchange::omf::import(bytes, opts, &producer(), &FilmCatalog)?;
    Ok((crate::imported(t), extracted.into_iter().map(crate::extracted).collect(), report))
}

/// Whether `bytes` end with a Bento container label (OMF files do).
pub fn sniff(bytes: &[u8]) -> bool {
    kition_media_interchange::omf::sniff(bytes)
}

#[cfg(test)]
mod tests;
