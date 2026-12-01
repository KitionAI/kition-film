//! Reviewed machine projections of the committed core/caption paths, pinned after review.
//! This is a verified lower-bound inventory, not an exhaustive declaration equivalence.
use super::effects_compare::BaselineGroup;

// Pinned after reviewing the transition branch: commands.rs::apply_transition
// reads targeting and transition preferences; core.rs retains its blind row.
// source placement: commands.rs (source_range to edit_at_source), place_item_on reads Source,
// target tracks, sequences_as_clips, media scaling and ripple-marker preferences.
// ReviewCorrection: the previous projection omitted timeline.place even though
// both original blind paths already list Mode/Active (the timeline.place rows of core.rs).
// commands.rs (build: timeline.place) reads patching/free-track choices; place_item_on
// reads nest/scaling choices and still defaults in build (timeline.place).
// commands.rs (build: clip.enable to clip.link) -> with_links and build (sequence.linkedSelection to sequence.addTracks) read these
// timeline modes. The setters' unwrap_or expressions read the previous switch.
// ReviewCorrection: sequence.new reads label/scaling/nest modes,
// but creates the destination before targeting, so its blind Active reading
// overstated old editor input. Its fromItem settings inheritance is direct media
// only, while placement follows the media parent (place_item_on).
pub const MODE_COMMANDS: &[&str] = &[
    "sequence.new",
    "sequence.newFromClip",
    "effect.apply",
    "source.insert",
    "source.overwrite",
    "timeline.place",
    "clip.enable",
    "sequence.snap",
    "sequence.linkedSelection",
    "sequence.nestSequences",
];
// Pinned from the linked-selection source scan after declaration review; the
// blind rows remain unchanged. Direct roots: commands.rs (with_links to default_seq_settings_for) with callers in
// build (edit.cut to edit.rippleDelete, clip.speedDuration, clip.enable, timeline.select, timeline.trim, timeline.slip to
// timeline.razor), copy_selection and nest; clip_ops.rs (paste_attributes, remove_attributes, replace_with); mixer.rs (gain_targets); audio_mixing.rs
// (targets); keyboard.rs (select_step, extend_edit, nudge_track, slip_selection,
// set_targeting, adjust_clip_volume). Session::set_playhead (lib.rs (active_sequence to set_playhead)) conditionally delegates to
// sequence_tools.rs (select_under_playhead to timeline_time_of), so its callers also read the linked-selection mode.
// The scanner follows the remaining helper/command edges mechanically and fails
// if a new command reaches this mode without declaring it.
pub const LINKED_MODE_COMMANDS: &[&str] = &[
    "edit.cut",
    "edit.copy",
    "edit.paste",
    "edit.pasteInsert",
    "edit.pasteAttributes",
    "edit.removeAttributes",
    "edit.delete",
    "edit.rippleDelete",
    "project.findNext",
    "clip.audioGain",
    "clip.speedDuration",
    "clip.audioPeak",
    "clip.nest",
    "sequence.reverseMatchFrame",
    "sequence.extract",
    "sequence.goToNextGap",
    "sequence.goToPrevGap",
    "sequence.goToNextGapInTrack",
    "sequence.goToPrevGapInTrack",
    "marker.goToIn",
    "marker.goToOut",
    "marker.goToSplitVideoIn",
    "marker.goToSplitVideoOut",
    "marker.goToSplitAudioIn",
    "marker.goToSplitAudioOut",
    "marker.goNext",
    "marker.goPrev",
    "playhead.set",
    "playhead.step",
    "playhead.stepForward",
    "playhead.stepBack",
    "playhead.stepForward5",
    "playhead.stepBack5",
    "playhead.nextEdit",
    "playhead.prevEdit",
    "playhead.start",
    "playhead.end",
    "clip.replaceFromSource",
    "clip.replaceFromSourceMatchFrame",
    "clip.replaceFromBin",
    "timeline.select",
    "timeline.move",
    "timeline.trim",
    "trim.tick",
    "timeline.slip",
    "timeline.slide",
    "timeline.rateStretch",
    "timeline.razor",
    "caption.goTo",
    "caption.next",
    "caption.previous",
    "audioMixing.inspect",
    "audioMixing.setType",
    "audioMixing.clearType",
    "audioMixing.set",
    "audioMixing.applyPreset",
    "audioMixing.savePreset",
    "audioMixing.autoMatch",
    "audioMixing.generateDucking",
    "graphics.selectNextGraphic",
    "graphics.selectPreviousGraphic",
    "transcript.select",
    "transcript.extract",
    "transcript.lift",
    "audio.bed",
    "playhead.nextEditAnyTrack",
    "playhead.prevEditAnyTrack",
    "playhead.selectedClipStart",
    "playhead.selectedClipEnd",
    "sequence.revealNested",
    "timeline.selectClipAtPlayhead",
    "timeline.selectNextClip",
    "timeline.selectPrevClip",
    "timeline.nudgeLeft",
    "timeline.nudgeRight",
    "timeline.nudgeLeft5",
    "timeline.nudgeRight5",
    "timeline.slipLeft",
    "timeline.slipRight",
    "timeline.slipLeft5",
    "timeline.slipRight5",
    "timeline.slideLeft",
    "timeline.slideRight",
    "timeline.slideLeft5",
    "timeline.slideRight5",
    "clip.volumeUp",
    "clip.volumeDown",
    "clip.volumeUpMany",
    "clip.volumeDownMany",
    "clip.nudgeVolumeUp1",
    "clip.nudgeVolumeUp3",
    "clip.nudgeVolumeDown1",
    "clip.nudgeVolumeDown3",
];

// Pinned from source tracing after declaration review, not blind rows.
// lib.rs (set_playhead to targeting) reads targeting; keyboard.rs (select_step to extend_edit, extend_edit, adjust_clip_volume to
// frame_export_target) and
// sequence_tools.rs (timeline_time_of, reverse_match_frame, go_to_gap, make_subsequence) consume it. Session::set_playhead delegates
// to targeted selection (lib.rs (active_sequence to set_playhead)), so navigation callers read Active.
// Direct consumers include clip_ops.rs (add_frame_hold, insert_frame_hold_segment), voiceover.rs (record_track),
// transcript.rs (extract_or_lift) and project_tools.rs (automation_plan). Fresh destinations are excluded:
// commands.rs (build: sequence.new) and clip_ops.rs (sequence_from_clip) create/open before targeting.
pub const TRACK_TARGET_ACTIVE_COMMANDS: &[&str] = &[
    "edit.paste",
    "edit.pasteInsert",
    "project.findNext",
    "clip.frameHold",
    "clip.insertFrameHoldSegment",
    "clip.revealInProject",
    "sequence.addEdit",
    "sequence.applyVideoTransition",
    "sequence.applyAudioTransition",
    "sequence.lift",
    "sequence.extract",
    "sequence.goToNextGap",
    "sequence.goToPrevGap",
    "sequence.deleteTracks",
    "marker.markClip",
    "playhead.set",
    "playhead.step",
    "playhead.stepForward",
    "playhead.stepBack",
    "playhead.stepForward5",
    "playhead.stepBack5",
    "playhead.nextEdit",
    "playhead.prevEdit",
    "playhead.start",
    "playhead.end",
    "clip.automateToSequence",
    "trim.shuttle",
    "trim.shuttleStop",
    "trim.cancelDynamic",
    "trim.playAround",
    "trim.tick",
    "timeline.setTargeting",
    "caption.goTo",
    "caption.next",
    "caption.previous",
    "multicam.grid",
    "multicam.inspect",
    "graphics.selectNextGraphic",
    "graphics.selectPreviousGraphic",
    "transcript.select",
    "transcript.extract",
    "transcript.lift",
    "audio.voiceover.start",
    "playhead.nextEditAnyTrack",
    "playhead.prevEditAnyTrack",
    "playhead.selectedClipStart",
    "playhead.selectedClipEnd",
    "sequence.revealNested",
    "timeline.selectClipAtPlayhead",
    "timeline.selectNextClip",
    "timeline.selectPrevClip",
    "trim.extendPreviousEdit",
    "trim.extendNextEdit",
    "timeline.toggleAllVideoTargets",
    "timeline.toggleAllAudioTargets",
    "timeline.toggleAllSourceVideo",
    "timeline.toggleAllSourceAudio",
    "timeline.moveVideoTargetsUp",
    "timeline.moveVideoTargetsDown",
    "timeline.moveAudioTargetsUp",
    "timeline.moveAudioTargetsDown",
    "timeline.toggleMuteTargetedAudio",
    "timeline.toggleSoloTargetedAudio",
    "timeline.toggleOutputTargetedVideo",
    "timeline.toggleTargetV1",
    "timeline.toggleTargetV2",
    "timeline.toggleTargetV3",
    "timeline.toggleTargetV4",
    "timeline.toggleTargetV5",
    "timeline.toggleTargetV6",
    "timeline.toggleTargetV7",
    "timeline.toggleTargetV8",
    "timeline.toggleTargetA1",
    "timeline.toggleTargetA2",
    "timeline.toggleTargetA3",
    "timeline.toggleTargetA4",
    "timeline.toggleTargetA5",
    "timeline.toggleTargetA6",
    "timeline.toggleTargetA7",
    "timeline.toggleTargetA8",
];

pub const ACTIVE_COMMANDS: &[&str] = &["effect.apply", "source.insert", "source.overwrite", "timeline.place"];

pub const BASELINE_GROUPS: &[BaselineGroup] = &[
    BaselineGroup {
        side: "less",
        kind: "declaration",
        class: "clip field patches omit owning-sequence eligibility",
        commands: &["edit.label", "clip.rename", "clip.enable"],
        proof: "commands.rs (build: edit.deselectAll to edit.label)(clip.speedDuration) resolves clips only in the active sequence. The original position-independent defaults and leaf profiles suppressed relocation when a clip departed that scope. issue-read-label-owners proves missing guard conflicts for explicit on/id calls while same-sequence video/audio track changes apply",
    },
    BaselineGroup {
        side: "less",
        kind: "sdk",
        class: "borrowed implicit selection discarded on file refresh",
        commands: &["edit.label", "edit.label.violet", "edit.label.blue"],
        proof: "kition-sdk crates/kition-headless/src/lib.rs (reloading an open document) replaces open.doc with self.read without transferring editor_state; binding lib.rs (EditorState) opens a new Session. No-file controls and context.get assertions pass; independent file rewrites then lose the selection before under/execute, producing a no-op generic label or disabled palette command",
    },
    BaselineGroup {
        side: "less",
        kind: "engine",
        class: "malformed saved allocation counter aliases a live source or overflows",
        commands: &["item.newColorMatte"],
        proof: "project/src/lib.rs::alloc_id increments the saved counter and add_item inserts at that id; format/src/lib.rs::validate_loaded did not check the counter. Counter 8 overwrites the fixture's source; u64::MAX panics on addition. issue-read-id-counter proves both before load-boundary validation",
    },
    BaselineGroup {
        side: "less",
        kind: "declaration",
        class: "editor state: Source monitor, selected mask, trim points and open tabs",
        commands: &[
            "clip.makeSubclip",
            "clip.replaceFromSource",
            "clip.replaceFromSourceMatchFrame",
            "edit.consolidateDuplicates",
            "edit.redo",
            "edit.removeUnused",
            "edit.undo",
            "file.close",
            "file.exportFrame",
            "file.save",
            "file.saveAll",
            "file.saveAs",
            "file.saveCopy",
            "mask.add",
            "mask.addVertex",
            "mask.moveVertex",
            "mask.remove",
            "mask.removeVertex",
            "mask.set",
            "mask.toggleVertexSmooth",
            "mask.track",
            "mask.translate",
            "project.delete",
            "project.setMarks",
            "sequence.close",
            "sequence.closeOthers",
            "sequence.moveTab",
            "sequence.open",
            "source.setPlayhead",
            "trim.applyDefaultTransition",
            "trim.backward",
            "trim.backwardMany",
            "trim.clear",
            "trim.extendToPlayhead",
            "trim.forward",
            "trim.forwardMany",
            "trim.nudge",
            "trim.selectEditPoint",
            "trim.toggleType",
        ],
        proof: "commands.rs (build: sequence.close to sequence.addEditAllTracks)(source.inspect to timeline.place, project.setMarks); masks.rs (target_clip, edit_mask, remove, track); trim.rs (select_nearest, TrimPlayback to DynamicTrim); clip_ops.rs (remove_unused, consolidate_duplicates, replace_with); lib.rs (impl Session: redo to fix_state); keyboard.rs (FrameExportTarget to frame_export_target). Reviewed source contexts; raw blind rows remain unchanged. Fresh imported/simplified tabs and unused replacement playheads are excluded with separate caller proofs in acts.rs",
    },
    BaselineGroup {
        side: "more",
        kind: "declaration",
        class: "eager Program playhead calculation unused by ordinary replacement",
        commands: &["clip.replaceFromSource", "clip.replaceFromBin"],
        proof: "clip_ops.rs (replace_with) calculates Program/Source playheads before the variant match, but only MatchFrame consumes them; ordinary replacement preserves target start. issue-read-replacement-source proves false refusals for unrelated target start changes",
    },
    BaselineGroup {
        side: "less",
        kind: "engine",
        class: "live camera replay loses its original base when the caller changes undo scope",
        commands: &["multicam.recordStop"],
        proof: "kdm_bridge.rs (origin to set_origin) closes the merge key on an origin/scope switch; multicam.rs (recipients to cancel) uses the provisional project as its base when not merging. A person records camera 2 at 0.5s, then an agent stops at 1s: camera 2 incorrectly continues beyond 1s without any file change",
    },
    BaselineGroup {
        side: "less",
        kind: "declaration",
        class: "editor state: restored timeline, marker and multicamera switches",
        commands: &["file.save", "file.saveAs", "file.saveCopy", "file.saveAll", "sequence.closeGap", "clip.automateToSequence"],
        proof: "commands.rs (write_project) -> lib.rs (impl Session) serializes nest mode; commands.rs (build: sequence.linkedSelection) reads ripple markers; project_tools.rs (automate_to_sequence) calls place_item_on (nest and ripple mode); scanner traces their callees, while the raw blind rows remain unchanged",
    },
    BaselineGroup {
        side: "less",
        kind: "engine",
        class: "equal split ranges discarded by the ordinary Source branch",
        commands: &["source.insert", "source.overwrite"],
        proof: "commands.rs (source_range) chose ordinary range/duration when vr == ar, even when both split ranges differed from that ordinary range; issue-read-equal-split demonstrates the wrong source-in before correction",
    },
    BaselineGroup {
        side: "less",
        kind: "engine",
        class: "flattened Source audio copies the video range and placement time",
        commands: &["source.insert", "source.overwrite"],
        proof: "commands.rs (place_item_on to source_range) computes independent audio range/time, but place_item_on dropped audio_split before sequence_tools.rs (place_sequence_clips) copied every kind using video range/time; issue-read-split-copy proves incorrect audio and the corresponding wrong range guard",
    },
    BaselineGroup {
        side: "less",
        kind: "sdk",
        class: "named session preset replaced by a built-in on file reread",
        commands: &["preset.apply"],
        proof: "bindings/wasm/src/lib.rs (settle to impl FilmDocument) creates a fresh host Session on open; presets.rs (set_dir to impl PresetLibrary) selects the user definition before a built-in; the pinned SDK cannot carry session definitions across rereads",
    },
    BaselineGroup {
        side: "less",
        kind: "declaration",
        class: "same-field protection: ripple suffix start assignments outside the point",
        commands: &["timeline.place"],
        proof: "commands.rs:place_item_on insert branch; edit/src/lib.rs (shift_track_from to insert_track_gap) shift_track_from assigns suffix clip/transition starts; baseline holds only material under the point",
    },
    BaselineGroup {
        side: "less",
        kind: "declaration",
        class: "sequence-from-selection inherits first parent timebase and placement geometry",
        commands: &["sequence.newFromClip"],
        proof: "clip_ops.rs (sequence_from_clip) resolves media_root for first settings and every placement; blind effects.rs already lists source parents/settings",
    },
    BaselineGroup {
        side: "more",
        kind: "declaration",
        class: "sequence-from-selection reads only a fresh destination part",
        commands: &["sequence.newFromClip"],
        proof: "clip_ops.rs (sequence_from_clip) creates/opens the destination before targeting and placement; blind effects.rs Part/Active were overstated",
    },
    BaselineGroup {
        side: "less",
        kind: "declaration",
        class: "new sequence placement reads indirect parent media",
        commands: &["sequence.new"],
        proof: "commands.rs (build: sequence.new, place_item_on);project/src/lib.rs (make_track_item to impl Project); blind core.rs from-item path already names resolved media",
    },
    BaselineGroup {
        side: "more",
        kind: "declaration",
        class: "new sequence whole source and newly assigned part",
        commands: &["sequence.new"],
        proof: "commands.rs (build: sequence.new); sequence destination and targeting are created before placement; marks/metadata unused, nest contents uncopied",
    },
    BaselineGroup {
        side: "more",
        kind: "declaration",
        class: "local Boolean misread as a nesting operation",
        commands: &["sequence.nestSequences"],
        proof: "commands.rs (build: sequence.addTracks) only reads sequences_as_clips; local nest is a Boolean, not commands::nest",
    },
    BaselineGroup {
        side: "less",
        kind: "declaration",
        class: "nested placement implicit duration and copied identity",
        commands: &["timeline.place"],
        proof: "commands.rs (build: timeline.place);project/src/lib.rs (nest_cycle to new_sequence);baseline premise.rs timeline.place branch lists duration as a position and omits name",
    },
    BaselineGroup {
        side: "more",
        kind: "declaration",
        class: "nested source properties instead of copied label",
        commands: &["timeline.place"],
        proof: "commands.rs (build: timeline.place);project/src/lib.rs (nest_cycle to new_sequence);baseline premise.rs timeline.place branch holds props including unused metadata",
    },
    BaselineGroup {
        side: "less",
        kind: "declaration",
        class: "Source placement inputs outside positional target",
        commands: &["source.insert", "source.overwrite"],
        proof: "commands.rs (source_range to edit_at_source, place_item_on); sequence_tools.rs (split_source_ranges to ripple_markers); project/src/lib.rs (nest_cycle to shift_media_time)",
    },
    BaselineGroup {
        side: "less",
        kind: "declaration",
        class: "inherited sequence default",
        commands: &[
            "item.newAdjustmentLayer",
            "item.newBarsAndTone",
            "item.newBlackVideo",
            "item.newColorMatte",
            "item.newCountingLeader",
            "item.newTransparentVideo",
        ],
        proof: "commands.rs (new_generator, build: item.newAdjustmentLayer to file.importDemoFootage)",
    },
    BaselineGroup {
        side: "less",
        kind: "declaration",
        class: "resolved source bounds",
        commands: &["timeline.slip"],
        proof: "edit/src/lib.rs (slip);engine/src/lib.rs (renderable_sequence to media_duration)",
    },
    BaselineGroup {
        side: "more",
        kind: "declaration",
        class: "whole track instead of assigned fields",
        commands: &["timeline.setTrack"],
        proof: "commands.rs (build: timeline.setTrack to timeline.setTargeting)",
    },
    BaselineGroup {
        side: "less",
        kind: "declaration",
        class: "caption eligibility lock",
        commands: &["caption.setText"],
        proof: "edit/src/captions.rs (track_mut to owner, set_caption to set_caption_times)",
    },
    BaselineGroup {
        side: "less",
        kind: "declaration",
        class: "assigned caption-enabled fields",
        commands: &["caption.showAll", "caption.hideAll"],
        proof: "captions.rs (show_all)",
    },
    BaselineGroup {
        side: "less",
        kind: "declaration",
        class: "clamping caption neighbour",
        commands: &["caption.add"],
        proof: "edit/src/captions.rs (add_caption to split_caption)",
    },
    BaselineGroup {
        side: "more",
        kind: "declaration",
        class: "caption patch replaces less than held track",
        commands: &["caption.setTrack", "caption.setStyle"],
        proof: "captions.rs (commands)",
    },
    BaselineGroup {
        side: "more",
        kind: "declaration",
        class: "caption timing instead of unrelated text and track fields",
        commands: &["caption.setTimes", "caption.trim", "caption.move"],
        proof: "edit/src/captions.rs (set_caption_times to delete_captions)",
    },
];

#[test]
fn clip_field_commands_do_not_claim_unconditional_owner_independence() {
    use kition_kit::KitDocument;
    let doc = kition_film_kit::FilmDocument::create("Edit.kfilm", 64, 36).unwrap();
    // Reviewed qualification, not a blind-row edit: commands.rs (build: edit.label to clip.speedDuration)
    // resolve clip ids only in the active sequence. Their temporal
    // fields are unused, but leaving that owning sequence changes eligibility.
    for id in ["edit.label", "clip.rename", "clip.enable"] {
        assert!(
            !doc.commands().iter().find(|command| command.id == id).unwrap().position_independent,
            "{id}: owner scope must remain a premise when context cannot be replayed"
        );
    }
}

#[test]
fn written_selections_and_all_track_razors_do_not_read_targeting() {
    use kition_kit::{EditorState, KitDocument};
    let doc = kition_film_kit::FilmDocument::create("Edit.kfilm", 64, 36).unwrap();
    // ReviewCorrection, not a blind-row edit: core.rs's nest and track-cut
    // rows overstate Active. commands.rs (nest to list_effects) reads Part/Selection and
    // linked-selection Mode, chooses lanes from the selected clips and occupied
    // spans, then ASSIGNS Project/timeline selections. It does not
    // consume the old track-target map. commands.rs (build: timeline.razor to timeline.setTrack) resolves an explicit
    // track, or passes an empty set to edit/src/lib.rs (razor) (all unlocked
    // tracks); the clip branch uses with_links, not targeting. These proofs do
    // not certify the commands' remaining facts or reduce unclassified paths.
    for id in ["clip.nest", "timeline.razor"] {
        let command = doc.commands().into_iter().find(|command| command.id == id).unwrap();
        assert!(!command.reads.contains(&EditorState::Active), "{id}: assigned selection and all-track defaults are not old targeting inputs");
        assert!(command.reads.contains(&EditorState::Mode), "{id}: linked-selection Mode remains an input");
    }
}
