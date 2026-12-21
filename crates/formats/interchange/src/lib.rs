//! Timeline interchange for Kition Film: CMX 3600 EDL, Final Cut Pro 7 XML, FCPXML,
//! OpenTimelineIO, AAF and OMF through the Kition SDK's readers and writers
//! (`kition-media-interchange`), which work on the SDK's neutral timeline; and ALE, which is film's
//! own.
//!
//! This crate is film's side of the exchange: a project as a timeline and a timeline as a project
//! fragment (every id kept), film's effect catalogue for the readers, Kition Film as the producer
//! the documents name, the merge of an imported fragment into the open project ([`merge_into`]),
//! the rebase of EDL source timecode once media is probed ([`rebase_source_timecode`]) and ALE
//! ([`ale`]).
//!
//! Every importer returns a standalone [`Project`] fragment ([`Imported`]) plus a [`Report`] of
//! everything that could not be represented. Exporters take a sequence of a project and never fail
//! on unsupported features either; they record them in the report instead.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable))]

pub mod aaf;
pub mod ale;
pub mod essence;
mod map;
pub mod omf;

use std::collections::{BTreeMap, HashMap};

use kition_film_project::{BinEntry, BinId, ClipId, ItemId, ItemKind, MarkerId, Project, TrackId, TransitionId};
pub use kition_media_interchange::{
    EdlOptions, Error, ExportOptions, FcpxmlVersion, Format, ImportOptions, Level, ReelMode, Report, ReportEntry, Result, detect, wav,
};
use kition_media_time::{FrameRate, Tick};

use crate::map::{FilmCatalog, producer, to_timeline};

/// The result of an import: a standalone project fragment.
#[derive(Clone, Debug, PartialEq)]
pub struct Imported {
    /// Bins, media items and sequences read from the document (ids local to this fragment).
    pub project: Project,
    /// Top-level sequences, in document order (nested sequences are items too but not listed here).
    pub sequences: Vec<ItemId>,
}

pub(crate) fn imported(t: kition_media_timeline::Timeline) -> Imported {
    let (project, sequences) = map::to_project(t);
    Imported { project, sequences }
}

/// Media a document embeds, to be written next to it by the caller (the item's path).
#[derive(Clone, Debug, PartialEq)]
pub struct ExtractedMedia {
    /// The imported media item (fragment-local id) whose path is `path`.
    pub item: ItemId,
    pub path: String,
    /// A complete WAV file.
    pub wav: Vec<u8>,
}

pub(crate) fn extracted(e: kition_media_interchange::ExtractedMedia) -> ExtractedMedia {
    ExtractedMedia { item: ItemId(e.item), path: e.path, wav: e.wav }
}

/// Import a document. `base_dir` resolves relative media paths.
pub fn import(bytes: &[u8], format: Format, base_dir: Option<&str>) -> Result<(Imported, Report)> {
    import_with(bytes, format, &ImportOptions { base_dir: base_dir.map(str::to_string), ..Default::default() })
}

/// Import a document with explicit options.
///
/// AAF and OMF documents may embed audio: [`aaf::import`] / [`omf::import`] also return it.
pub fn import_with(bytes: &[u8], format: Format, opts: &ImportOptions) -> Result<(Imported, Report)> {
    let (t, report) = kition_media_interchange::import_with(bytes, format, opts, &producer(), &FilmCatalog)?;
    Ok((imported(t), report))
}

/// Export `sequence` of `project` (and the media/nested sequences it uses).
pub fn export(project: &Project, sequence: ItemId, format: Format, opts: &ExportOptions) -> Result<(Vec<u8>, Report)> {
    if project.sequence(sequence).is_none() {
        return Err(Error::NoSequence(sequence.0));
    }
    kition_media_interchange::export(&to_timeline(project), sequence.0, format, opts, &producer())
}

/// "Export ▸ EDL" with one list per video track: returns `(suggested suffix, document)`
/// for every non-empty video track (`"V1"`, `"V2"`, …). Audio tracks go in the V1 list.
pub fn export_edl_per_track(project: &Project, sequence: ItemId, opts: &ExportOptions) -> Result<(Vec<(String, Vec<u8>)>, Report)> {
    if project.sequence(sequence).is_none() {
        return Err(Error::NoSequence(sequence.0));
    }
    kition_media_interchange::export_edl_per_track(&to_timeline(project), sequence.0, opts)
}

/// Merge an imported fragment into `target`, re-allocating every id so nothing collides. The
/// fragment's root children go into `bin` (or the root). Returns the new ids of the fragment's
/// top-level sequences.
pub fn merge_into(target: &mut Project, fragment: Imported, bin: Option<BinId>) -> Vec<ItemId> {
    let Imported { project: frag, sequences } = fragment;
    let mut items: HashMap<ItemId, ItemId> = HashMap::new();
    for id in frag.items.keys() {
        items.insert(*id, ItemId(target.alloc_id()));
    }
    let mut map_u64: HashMap<u64, u64> = HashMap::new();
    let mut fresh = |target: &mut Project, old: u64| *map_u64.entry(old).or_insert_with(|| target.alloc_id());

    let mut new_items: BTreeMap<ItemId, kition_film_project::ProjectItem> = BTreeMap::new();
    for (old, mut it) in frag.items {
        it.id = items[&old];
        it.import_order = it.id.0;
        match &mut it.kind {
            ItemKind::Sequence(seq) => {
                for m in &mut seq.markers {
                    m.id = MarkerId(target.alloc_id());
                }
                for t in seq.all_tracks_mut() {
                    t.id = TrackId(target.alloc_id());
                    let mut clips: HashMap<ClipId, ClipId> = HashMap::new();
                    for ti in &mut t.items {
                        let n = ClipId(target.alloc_id());
                        clips.insert(ti.id, n);
                        ti.id = n;
                        if let Some(i) = items.get(&ti.item) {
                            ti.item = *i;
                        }
                        ti.link = ti.link.map(|l| fresh(target, l | (1 << 62)));
                        ti.group = ti.group.map(|g| fresh(target, g | (1 << 61)));
                        for m in &mut ti.markers {
                            m.id = MarkerId(target.alloc_id());
                        }
                    }
                    for tr in &mut t.transitions {
                        tr.id = TransitionId(target.alloc_id());
                        tr.from = tr.from.and_then(|c| clips.get(&c).copied());
                        tr.to = tr.to.and_then(|c| clips.get(&c).copied());
                    }
                }
            }
            ItemKind::Subclip { parent, .. } => {
                if let Some(p) = items.get(parent) {
                    *parent = *p;
                }
            }
            ItemKind::Media(m) => {
                for mk in &mut m.markers {
                    mk.id = MarkerId(target.alloc_id());
                }
            }
            ItemKind::AdjustmentLayer { .. } | ItemKind::Graphic { .. } => {}
        }
        new_items.insert(it.id, it);
    }
    fn remap_bin(b: &mut kition_film_project::Bin, items: &HashMap<ItemId, ItemId>, target: &mut Project) {
        for c in &mut b.children {
            match c {
                BinEntry::Item(i) => *i = items[i],
                BinEntry::Bin(sub) => {
                    sub.id = BinId(target.alloc_id());
                    remap_bin(sub, items, target);
                }
            }
        }
    }
    let mut root = frag.root;
    remap_bin(&mut root, &items, target);
    target.items.extend(new_items);
    let dest = match bin.and_then(|b| target.root.find_bin_mut(b)) {
        Some(b) => b,
        None => &mut target.root,
    };
    dest.children.extend(root.children);
    sequences.iter().filter_map(|s| items.get(s).copied()).collect()
}

/// After probing a media file imported from an EDL (whose source times are absolute timecode),
/// shift every use of `item` so source times become media-relative: subtracts the media's start
/// timecode (`start_tc_frames` at `rate`) from `source_in`, frame holds and keyframes.
pub fn rebase_source_timecode(project: &mut Project, item: ItemId, start_tc_frames: i64, rate: FrameRate) {
    let off = rate.tick_of(start_tc_frames);
    if off == Tick::ZERO {
        return;
    }
    for it in project.items.values_mut() {
        if let ItemKind::Sequence(seq) = &mut it.kind {
            for t in seq.all_tracks_mut() {
                for ti in t.items.iter_mut().filter(|ti| ti.item == item) {
                    ti.source_in -= off;
                    if let Some(h) = &mut ti.frame_hold {
                        *h -= off;
                    }
                    for e in &mut ti.effects {
                        for p in e.params.values_mut() {
                            for k in &mut p.keyframes {
                                k.time -= off;
                            }
                        }
                    }
                }
            }
        }
    }
    if let Some(m) = project.item_mut(item).and_then(|i| i.as_media_mut()) {
        m.info.start_timecode = Some(start_tc_frames);
        m.markers.iter_mut().for_each(|mk| mk.start -= off);
    }
}
