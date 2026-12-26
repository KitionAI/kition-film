//! `.kfilm` project files.
//!
//! A project file is the Kition document file of kition-sdk's `kition-container` ([`container`]): a stored `mimetype` entry first
//! (`application/vnd.kition.film+zip`), `meta.json` (the format, the KDM and schema versions and
//! the project's document id) and `content.json`, the project's KDM content (kition-sdk data model
//! 7.4: the `kit.film` KDM state's state, with its document id and object ids, no history). Entries
//! this build does not know are written back unchanged. `kdm_model::file` turns the content into
//! the engine's [`Project`] and back; this crate knows the bytes.
//!
//! - **One version.** [`container::FORMAT_VERSION`] is the one container version this build reads
//!   and writes: a newer one is refused ([`ContainerError::TooNew`]), and a project in the earlier
//!   JSON layout is refused as damaged, never upgraded or half-read.
//! - **Atomic saves.** [`atomic_write`] writes a temp file in the destination directory, fsyncs it,
//!   renames it over the target and fsyncs the directory: a crash or power cut during a save leaves
//!   either the old file or the new one, never a torn mix.
//! - **Auto-save naming/rotation** lives in [`autosave`] (`<name>-YYYY-MM-DD_HH-MM-SS.kfilm` in an
//!   `Auto-Save` folder next to the project, oldest pruned beyond the version limit).
//! - **Content only.** The file holds the project and nothing of one person's view of it (the open
//!   sequence tabs, the Timeline's zoom and scroll): that is the person's view state, which the
//!   host keeps apart from the file (Kit UI protocol 7n). Nor does it name the build that wrote it
//!   or carry a time: the bytes depend on the content alone.
//! - **Checked on load.** [`validate`] refuses values that would overwrite live ids, overflow or
//!   exhaust memory later; structural rules such as overlaps are left to the editor.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable))]

pub mod atomic;
pub mod autosave;
pub mod container;

use kition_film_project::Project;

pub use atomic::atomic_write;
pub use container::{Container, ContainerError, MIME, Meta};

/// Refuses values that would overwrite live ids, overflow or exhaust memory later
/// (`Sequence::check_bounds`); structural rules such as overlaps are left to the editor, so
/// projects that open today still open.
pub fn validate(mut project: Project) -> Result<Project, ContainerError> {
    let minimum = project.minimum_next_id(false).ok_or_else(|| ContainerError::Damaged("project id space exhausted".into()))?;
    // Tool ids travel through JavaScript numbers and must remain exact. A
    // hostile saved counter can otherwise both overflow alloc_id and mint ids
    // that the object-model boundary cannot address.
    if project.next_id > kition_film_project::MAX_TOOL_ID
        || project.minimum_next_id(true).is_none_or(|minimum| minimum > kition_film_project::MAX_TOOL_ID)
    {
        return Err(ContainerError::Damaged("next_id exceeds the exact tool id range".into()));
    }
    if project.next_id < minimum {
        return Err(ContainerError::Damaged(format!("next_id {} would reuse an existing id (minimum {minimum})", project.next_id)));
    }
    repair_audio_streams(&mut project);
    for item in project.items.values() {
        match &item.kind {
            kition_film_project::ItemKind::Sequence(sequence) => {
                sequence.check_bounds().map_err(|e| ContainerError::Damaged(format!("sequence `{}`: {e}", item.name)))?;
            }
            // A generated picture is drawn at the size stored with it, whole.
            kition_film_project::ItemKind::Media(media) if matches!(media.media, kition_film_project::MediaRef::Generator(_)) => {
                if let Some(video) = &media.info.video {
                    kition_film_project::validate_frame_size(video.width, video.height)
                        .map_err(|e| ContainerError::Damaged(format!("item `{}`: {e}", item.name)))?;
                }
            }
            _ => {}
        }
    }
    Ok(project)
}

/// Repairs out-of-range audio stream data in place (never a reason to refuse a project: failing
/// the load would lose the whole project over one bad index). A media item keeps its first
/// `MAX_AUDIO_STREAMS` streams; a clip pointing past that plays stream 0.
pub fn repair_audio_streams(project: &mut Project) {
    let max = kition_media_source::MAX_AUDIO_STREAMS;
    for item in project.items.values_mut() {
        let name = item.name.clone();
        match &mut item.kind {
            kition_film_project::ItemKind::Media(m) if m.info.audio_streams.len() > max => {
                log::warn!("media `{name}`: {} audio streams, keeping the first {max}", m.info.audio_streams.len());
                m.info.audio_streams.truncate(max);
            }
            kition_film_project::ItemKind::Sequence(sequence) => {
                for clip in sequence.audio_tracks.iter_mut().flat_map(|t| t.items.iter_mut()) {
                    if clip.audio_stream >= max {
                        log::warn!("sequence `{name}`: clip `{}` uses audio stream {}, reset to 0", clip.name, clip.audio_stream);
                        clip.audio_stream = 0;
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damaged_sequence_settings_are_rejected_before_rendering() {
        let mut p = Project::new("Invalid sequence");
        let id = p.new_sequence("Bad", kition_film_project::SequenceSettings::default(), 1, 1, None);
        for (width, height, sample_rate) in [(0, 90, 48000), (160, 0, 48000), (160, 90, 0), (65536, 90, 48000), (32768, 16384, 48000)] {
            let settings = &mut p.sequence_mut(id).unwrap().settings;
            (settings.width, settings.height, settings.sample_rate) = (width, height, sample_rate);
            assert!(matches!(validate(p.clone()), Err(ContainerError::Damaged(_))));
        }
    }

    /// A generated picture is drawn whole at its stored size, so that size is bounded as a
    /// sequence's is; media in a file is bounded by what reads the file.
    #[test]
    fn a_generated_picture_too_large_to_draw_is_refused() {
        use kition_film_project::{ItemKind, Label, MediaClip, MediaRef};
        use kition_media_source::MediaSource;
        use kition_media_source::generators::{Generator, GeneratorSource};
        use kition_media_time::{FrameRate, Tick};
        let project = |width: u32, height: u32| {
            let mut p = Project::new("Mattes");
            let media = Generator::ColorMatte { color: [1.0; 4] };
            let info = GeneratorSource::new(media.clone(), width, height, FrameRate::FPS_24, Tick::from_units(5, 1)).info().clone();
            let clip = MediaClip {
                media: MediaRef::Generator(media),
                info,
                interpret: Default::default(),
                mark_in: None,
                mark_out: None,
                markers: vec![],
                offline: false,
                proxy: None,
                identity: None,
            };
            p.add_item("Matte", Label::Lavender, ItemKind::Media(clip), None);
            p
        };
        assert!(validate(project(15360, 8640)).is_ok());
        let refused = validate(project(100_000, 100_000)).unwrap_err().to_string();
        assert!(refused.contains("`Matte`") && refused.contains("frame size"), "{refused}");
    }

    /// Load-time validation refuses only overflowing values. A project that breaks a
    /// structural rule (overlapping or zero-length clips) still opens; and 16K sequences are not
    /// "too large".
    #[test]
    fn structural_rule_breaks_still_open() {
        use kition_film_project::{ItemKind, SequenceSettings, TrackKind};
        use kition_media_time::{FrameRate, Tick, TimeRange};
        let mut p = Project::new("Legacy");
        let rate = FrameRate::FPS_24;
        let layer = p.add_item(
            "Layer",
            kition_film_project::Label::Iris,
            ItemKind::AdjustmentLayer { width: 1920, height: 1080, rate, duration: rate.tick_of(48) },
            None,
        );
        let settings = SequenceSettings { width: 15360, height: 8640, ..Default::default() };
        let seq = p.new_sequence("Sequence 01", settings, 1, 1, None);
        let range = TimeRange::new(Tick::ZERO, rate.tick_of(48));
        let a = p.make_track_item(layer, TrackKind::Video, Tick::ZERO, range, rate).unwrap();
        let b = p.make_track_item(layer, TrackKind::Video, rate.tick_of(24), range, rate).unwrap();
        let mut c = p.make_track_item(layer, TrackKind::Video, rate.tick_of(200), range, rate).unwrap();
        c.duration = Tick::ZERO;
        p.sequence_mut(seq).unwrap().video_tracks[0].items = vec![a, b, c];
        assert!(p.sequence(seq).unwrap().check().is_err(), "the sequence breaks the editor's invariants");
        let project = validate(p).unwrap_or_else(|e| panic!("a project that opened before is refused: {e}"));
        assert_eq!(project.sequence(seq).unwrap().video_tracks[0].items.len(), 3);
    }

    /// A counter that would reuse an id the project holds, or pass the exact tool id range, is a
    /// damaged project.
    #[test]
    fn a_counter_that_reuses_or_overflows_ids_is_damaged() {
        let mut p = Project::new("Ids");
        p.new_sequence("Sequence 01", kition_film_project::SequenceSettings::default(), 1, 1, None);
        let mut low = p.clone();
        low.next_id = 0;
        assert!(matches!(validate(low), Err(ContainerError::Damaged(_))));
        let mut high = p.clone();
        high.next_id = kition_film_project::MAX_TOOL_ID + 1;
        assert!(matches!(validate(high), Err(ContainerError::Damaged(_))));
        assert!(validate(p).is_ok());
    }
}
