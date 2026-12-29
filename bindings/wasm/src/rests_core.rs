//! Dependencies of the independently read core write paths.
use kition_film_engine::Session;
use kition_kit::{Premise, Under};
use serde_json::{Value, json};

/// Add reviewed implicit inputs and assignments without discarding each
/// command's existing target holds or positional address.
pub fn complete(session: &Session, command: &str, params: &Value, under: Option<Under>) -> Option<Under> {
    if matches!(command, "timeline.place" | "source.insert" | "source.overwrite" | "clip.automateToSequence") {
        return under;
    }
    let under = super::rests_edit_inputs::complete(session, command, params, under);
    let under = marker_timebase(session, command, params, under);
    let under = cut_inputs(session, command, params, under);
    let under = super::rests_navigation::source_marker_inputs(session, command, params, under);
    let under = if matches!(command, "marker.markClip" | "marker.markSelection") {
        let mut answer = under.unwrap_or_default();
        if let Some(sequence) = session.state.active_sequence {
            if command == "marker.markClip" {
                answer.premises.push(
                    Premise::on(json!(sequence.0))
                        .fields(["~videoTrackOrder", "~audioTrackOrder", "~submixTrackOrder"])
                        .positions(Vec::<String>::new()),
                );
            }
            answer.premises.push(
                Premise::on(json!(sequence.0))
                    .fields([
                        "sequence.settings.markIn",
                        "sequence.settings.markOut",
                        "sequence.settings.settings.frameRate",
                        "sequence.settings.split.videoIn",
                        "sequence.settings.split.videoOut",
                        "sequence.settings.split.audioIn",
                        "sequence.settings.split.audioOut",
                    ])
                    .positions(Vec::<String>::new()),
            );
        }
        if let Some(q) = session.active_sequence() {
            let selected = if command == "marker.markSelection" {
                session.state.selection.clone()
            } else {
                let targeted = session.targeting().targeted;
                q.all_tracks()
                    .filter(|track| targeted.contains(&track.id))
                    .find_map(|track| track.item_at(session.playhead()).map(|clip| vec![clip.id]))
                    .unwrap_or_default()
            };
            for clip in selected {
                answer.premises.push(Premise::on(json!(clip.0)).fields(Vec::<String>::new()).positions(["start", "duration"]));
            }
        }
        Some(answer)
    } else {
        under
    };
    let under = if matches!(
        command,
        "graphics.newText"
            | "graphics.newVerticalText"
            | "graphics.newShape"
            | "graphics.newRectangle"
            | "graphics.newEllipse"
            | "graphics.newPolygon"
            | "graphics.newFromFile"
    ) {
        let mut answer = under.unwrap_or_default();
        let explicit_new =
            matches!(command, "graphics.newText" | "graphics.newVerticalText") && params.get("newClip").and_then(Value::as_bool) == Some(true);
        let clip = if explicit_new { None } else { kition_film_engine::commands::clip_p(params, "clip") };
        if let Some(clip) = clip.and_then(|id| session.active_sequence().and_then(|q| q.find_item(id)).map(|(_, clip)| clip)) {
            answer.premises.push(Premise::on(json!(clip.id.0)).fields(["item"]).positions(Vec::<String>::new()));
            answer.premises.push(Premise::on(json!(clip.item.0)).fields(["kind"]).positions(Vec::<String>::new()));
        }
        let existing = clip.is_some_and(|clip| session.active_sequence().is_some_and(|q| kition_film_engine::graphics::is_graphic(session, q, clip)));
        if !existing && let Some(id) = session.state.active_sequence {
            // graphics::place_video_clip creates intrinsic Motion from the frame
            // size and snaps both placement and duration to this timebase.
            answer.premises.push(
                Premise::on(json!(id.0))
                    .fields(["sequence.settings.settings.width", "sequence.settings.settings.height", "sequence.settings.settings.frameRate"])
                    .positions(Vec::<String>::new()),
            );
        }
        Some(answer)
    } else {
        under
    };
    let under = if command == "sequence.newFromClip" {
        let sources: Vec<_> = kition_film_engine::clip_ops::items_p(session, params)
            .into_iter()
            .filter(|id| kition_film_engine::clip_ops::is_clip_item(&session.project, *id))
            .collect();
        let mut answer = under.unwrap_or_default();
        // Copy stored source fields without unrelated computed navigation
        // facts, whose inherited rates are not read by a later subclip.
        answer.premises.extend(
            sources.iter().map(|source| Premise::on(json!(source.0)).fields(["kind", "name", "props", "sequence", "~sourceGraphicDefinition"])),
        );
        for (index, source) in sources.into_iter().enumerate() {
            if !matches!(session.project.item(source).map(|item| &item.kind), Some(kition_film_engine::project::ItemKind::Subclip { .. })) {
                continue;
            }
            // Placement reads the same bounded media route and dimensions as
            // sequence.new. Unlike that command, this wrapper inherits
            // first-source settings through the media parent (clip_ops:665-673).
            let inputs = new_sequence(session, &json!({"fromItem":source.0}));
            answer.premises.extend(inputs.premises);
            if index == 0
                && let Some((parent, _, _)) = session.project.resolve_media(source)
            {
                answer.premises.push(
                    Premise::on(json!(parent.0))
                        .fields(["props.media.info.video.frameRate", "props.media.info.audioStreams.0.sampleRate"])
                        .positions(Vec::<String>::new()),
                );
            }
        }
        Some(answer)
    } else {
        under
    };
    let under = if command == "sequence.new" && params.get("name").and_then(Value::as_str).is_none() {
        let mut answer = under.unwrap_or_default();
        answer.premises.push(Premise::on(json!("project")).fields(["~sequenceCount"]).positions(Vec::<String>::new()));
        Some(answer)
    } else {
        under
    };
    if !session.state.linked_selection {
        return under;
    }
    let selection = matches!(command, "edit.cut" | "edit.copy" | "clip.nest" | "sequence.makeSubsequence");
    let follows = selection
        || matches!(
            command,
            "edit.delete"
                | "edit.rippleDelete"
                | "clip.speedDuration"
                | "clip.enable"
                | "timeline.trim"
                | "timeline.slip"
                | "timeline.slipLeft"
                | "timeline.slipRight"
                | "timeline.slipLeft5"
                | "timeline.slipRight5"
                | "timeline.slide"
                | "timeline.rateStretch"
                | "timeline.razor"
                | "timeline.select"
                | "edit.pasteAttributes"
                | "edit.removeAttributes"
                | "clip.audioGain"
                | "clip.audioPeak"
                | "clip.synchronize"
                | "clip.multicamEnable"
                | "clip.multicamFlatten"
                | "sequence.joinThroughEdits"
                | "clip.replaceFromSource"
                | "clip.replaceFromSourceMatchFrame"
                | "clip.replaceFromBin"
        )
        || (command.starts_with("audioMixing.") && !matches!(command, "audioMixing.deletePreset"));
    if !follows
        || (command == "timeline.select" && params.get("linked").and_then(Value::as_bool) == Some(false))
        || (command == "timeline.razor" && params.get("clip").is_none())
        || (command == "sequence.joinThroughEdits" && params.get("all").and_then(Value::as_bool) == Some(true))
    {
        return under;
    }
    session.active_sequence()?;
    let clips = if selection { session.state.selection.clone() } else { kition_film_engine::commands::clips_p(session, params) };
    if clips.is_empty() {
        return under;
    }
    let mut answer = under.unwrap_or_default();
    for id in clips {
        // A supplemental link fact must not replace the SDK's whole-target
        // default when no earlier handler narrowed this target explicitly.
        if !answer.premises.iter().any(|held| held.id == json!(id.0)) {
            answer.premises.push(Premise::on(json!(id.0)));
        }
        answer.premises.push(Premise::on(json!(id.0)).fields(["link", "~linkedGroup"]).positions(Vec::<String>::new()));
        if let Some(q) = session.active_sequence()
            && let Some(link) = q.find_item(id).and_then(|(_, clip)| clip.link)
            && let Some(root) = q.all_tracks().flat_map(|track| &track.items).filter(|clip| clip.link == Some(link)).map(|clip| clip.id.0).min()
        {
            answer.premises.push(Premise::on(json!(root)).fields(["~linkedMembers"]).positions(Vec::<String>::new()));
        }
    }
    Some(answer)
}

fn cut_inputs(session: &Session, command: &str, params: &Value, under: Option<Under>) -> Option<Under> {
    if !matches!(command, "timeline.razor" | "sequence.addEdit" | "sequence.addEditAllTracks") {
        return under;
    }
    let Some(q) = session.active_sequence() else { return under };
    let Some(seq) = session.state.active_sequence else { return under };
    let mut answer = under.unwrap_or_default();
    let clip = kition_film_engine::commands::clip_p(params, "clip");
    let ids = clip.map(|id| kition_film_engine::commands::with_links(session, &[id])).unwrap_or_default();
    let track = super::rests_sequences::track_id(session, params.get("track"));
    for lane in q
        .all_tracks()
        .filter(|lane| if clip.is_some() { lane.items.iter().any(|clip| ids.contains(&clip.id)) } else { track.is_none_or(|id| id == lane.id) })
    {
        answer.premises.push(Premise::on(json!(lane.id.0)).fields(["props.locked", "transitions"]).positions(Vec::<String>::new()));
    }
    if clip.is_none() && track.is_none() {
        answer
            .premises
            .push(Premise::on(json!(seq.0)).fields(["~videoTrackOrder", "~audioTrackOrder", "~submixTrackOrder"]).positions(Vec::<String>::new()));
    }
    if params.get("time").is_none_or(Value::is_null) {
        let frames = params.get("frame").and_then(Value::as_i64).is_some();
        let timecode = !frames && params.get("timecode").and_then(Value::as_str).is_some();
        if frames || timecode {
            let fields = if timecode {
                vec!["sequence.settings.settings.frameRate", "sequence.settings.settings.dropFrame"]
            } else {
                vec!["sequence.settings.settings.frameRate"]
            };
            answer.premises.push(Premise::on(json!(seq.0)).fields(fields).positions(Vec::<String>::new()));
        }
    }
    Some(answer)
}

fn marker_timebase(session: &Session, command: &str, params: &Value, under: Option<Under>) -> Option<Under> {
    let add = matches!(command, "marker.add" | "marker.addRange" | "marker.addChapter" | "marker.addFlashCue");
    let mark = matches!(command, "marker.markIn" | "marker.markOut") || command.starts_with("marker.markSplit");
    if !add && !mark && command != "marker.edit" {
        return under;
    }
    // marker.add and marker.edit put a given `duration` on the nearest frame of the marker's
    // timebase (`commands::marker_duration_p`, `source_monitor::duration`), so they read the
    // frame rate; marker.addRange keeps a given duration as it is.
    let duration = matches!(command, "marker.add" | "marker.edit") && params.get("duration").is_some_and(|d| !d.is_null());
    if params.get("target").and_then(Value::as_str) == Some("source") {
        // A Source marker's time is ticks as given; only a duration is snapped, to the frames
        // of the media (or sequence) the marker lives on.
        if !duration {
            return under;
        }
        let Some(source) = session.state.source_item else { return under };
        let Some(view) = kition_film_engine::clip_ops::source_view(session, source) else { return under };
        let mut answer = under.unwrap_or_default();
        let mut current = source;
        for _ in 0..=16 {
            answer.premises.push(Premise::on(json!(current.0)).fields(["kind", "props.parent"]).positions(Vec::<String>::new()));
            let Some(kition_film_engine::project::ItemKind::Subclip { parent, .. }) = session.project.item(current).map(|item| &item.kind) else {
                break;
            };
            current = *parent;
        }
        let field = match session.project.item(view.media).map(|item| &item.kind) {
            Some(kition_film_engine::project::ItemKind::Sequence(_)) => "sequence.settings.settings.frameRate",
            Some(kition_film_engine::project::ItemKind::Media(_)) => "props.media.info.video.frameRate",
            _ => "props.rate",
        };
        answer.premises.push(Premise::on(json!(view.media.0)).fields([field]).positions(Vec::<String>::new()));
        return Some(answer);
    }
    let time = params.get("time").is_some_and(|t| !t.is_null());
    let frames = !time && params.get("frame").and_then(Value::as_i64).is_some();
    let timecode = !time && !frames && params.get("timecode").and_then(Value::as_str).is_some();
    let default_range = command == "marker.addRange" && params.get("duration").is_none_or(Value::is_null);
    if !(duration || default_range || ((add || mark) && (frames || timecode))) {
        return under;
    }
    let Some(sequence) = session.state.active_sequence else { return under };
    let mut answer = under.unwrap_or_default();
    let mut fields = vec!["sequence.settings.settings.frameRate"];
    if (add || mark) && timecode {
        fields.push("sequence.settings.settings.dropFrame");
    }
    answer.premises.push(Premise::on(json!(sequence.0)).fields(fields).positions(Vec::<String>::new()));
    Some(answer)
}

/// Content-only patches still resolve clip ids inside the active sequence.
/// Keep normal track/time moves independent; when the id has departed that
/// scope, retain its ordinary relocation premise instead of dropping the id.
pub(super) fn scoped_clip_fields(session: &Session, id: kition_film_engine::project::ClipId, fields: impl IntoIterator<Item = String>) -> Premise {
    let premise = Premise::on(json!(id.0)).fields(fields);
    if session.active_sequence().is_some_and(|sequence| sequence.find_item(id).is_some()) { premise.positions(Vec::<String>::new()) } else { premise }
}

/// The ranges the Source-sequence copy branch actually receives, independent of
/// which Source the editor currently shows. Also used for historical profiles.
pub(super) fn source_sequence_copy_ranges(
    session: &Session,
    item: kition_film_engine::project::ItemId,
) -> Option<(kition_media_time::TimeRange, kition_media_time::TimeRange)> {
    let source = session.project.sequence(item).filter(|q| q.multicam.is_none())?;
    // The real command catches malformed range arithmetic as an edit failure.
    // Premise discovery must not introduce that arithmetic outside its wrapper.
    let frame = source.settings.frame_rate.frame_duration().0;
    let valid = |time: kition_media_time::Tick| time.0 >= 0 && time.0.checked_add(frame).is_some();
    if source.mark_in.into_iter().chain(source.mark_out).any(|time| !valid(time))
        || session.project.item(item).is_some_and(|item| {
            [item.split.video_in, item.split.video_out, item.split.audio_in, item.split.audio_out].into_iter().flatten().any(|time| !valid(time))
        })
        || source.all_tracks().any(|track| {
            track.items.iter().any(|clip| clip.start.0 < 0 || clip.duration.0 < 0 || clip.start.0.checked_add(clip.duration.0).is_none())
        })
    {
        return None;
    }
    let (_, full) = kition_film_engine::commands::source_range(session, item)?;
    let (video, audio) = kition_film_engine::sequence_tools::split_source_ranges(session, item, full);
    // Equal split ranges still replace the ordinary Source range.
    Some((video, audio))
}

/// Source membership of New Sequence's full-item copy, independent of Source
/// monitor marks. Saturating ends keep discovery safe for malformed input.
pub(super) fn new_sequence_material(q: &kition_film_engine::project::Sequence, tracks: &[kition_film_engine::project::Track]) -> Value {
    let media_end = q.all_tracks().flat_map(|track| &track.items).map(|clip| clip.start.0.saturating_add(clip.duration.0)).max().unwrap_or(0);
    let caption_end = q
        .caption_tracks
        .iter()
        .flat_map(|track| &track.captions)
        .map(|caption| caption.start.0.saturating_add(caption.duration.0))
        .max()
        .unwrap_or(0);
    let end = media_end.max(caption_end);
    let lanes: Vec<_> = tracks
        .iter()
        .filter_map(|track| {
            let clips: std::collections::BTreeSet<_> = track
                .items
                .iter()
                .filter(|clip| clip.start.0 < end && clip.start.0.saturating_add(clip.duration.0) > 0)
                .map(|clip| clip.id)
                .collect();
            if clips.is_empty() {
                return None;
            }
            let ordered: Vec<_> = track.items.iter().filter(|clip| clips.contains(&clip.id)).map(|clip| clip.id.0).collect();
            let transitions: Vec<_> = track
                .transitions
                .iter()
                .filter(|transition| {
                    transition.start.0 >= 0
                        && transition.start.0.checked_add(transition.duration.0).is_some_and(|to| to <= end)
                        && transition.from.is_none_or(|id| clips.contains(&id))
                        && transition.to.is_none_or(|id| clips.contains(&id))
                })
                .map(|transition| transition.id.0)
                .collect();
            Some(json!({"clips":ordered,"transitions":transitions}))
        })
        .collect();
    json!(lanes)
}

/// New Sequence creates its destination before resolving targeting.
/// Only source facts survive from the observed project (commands.rs:943-1000).
fn new_sequence(session: &Session, params: &Value) -> Under {
    use kition_film_engine::project::ItemKind;
    let mut answer = Under::default();
    let Some(source) = kition_film_engine::commands::item_p(params, "fromItem") else { return answer };
    let Some(item) = session.project.item(source) else { return answer };
    let video = params.get("video").and_then(Value::as_f64) != Some(0.0);
    let audio = params.get("audio").and_then(Value::as_f64) != Some(0.0);
    let flatten = session.state.sequences_as_clips && item.as_sequence().is_some_and(|q| q.multicam.is_none());
    let mut fields = vec!["kind"];
    if !flatten {
        fields.extend(["name", "props.common.label"]);
        if video {
            fields.push("~sourceGraphicDefinition");
        }
    }
    match &item.kind {
        ItemKind::Media(_) => {
            fields.push("props.media.info.duration");
            for (parameter, field) in [
                ("width", "props.media.info.video.width"),
                ("height", "props.media.info.video.height"),
                ("fps", "props.media.info.video.frameRate"),
                ("sampleRate", "props.media.info.audioStreams.0.sampleRate"),
            ] {
                if !params.get(parameter).is_some_and(Value::is_number) {
                    fields.push(field);
                }
            }
        }
        ItemKind::Subclip { .. } => fields.push("props.range.duration"),
        ItemKind::Sequence(_) => {
            fields.extend(["sequence.duration", "sequence.settings.multicam"]);
            if !flatten && audio {
                fields.push("~sourceHasAudio");
            }
        }
        ItemKind::AdjustmentLayer { .. } => fields.push("props.duration"),
        ItemKind::Graphic { .. } => {}
    }
    answer.premises.push(Premise::on(json!(source.0)).fields(fields).positions(Vec::<String>::new()));
    if flatten {
        if let Some(q) = item.as_sequence() {
            // The ordinary full-item duration includes every valid media clip.
            // Empty lanes and their names/locks are not copied. Membership must
            // also survive a clip/transition leaving before today's under call.
            for (enabled, tracks, field) in
                [(video, &q.video_tracks, "~newSequenceVideoMaterial"), (audio, &q.audio_tracks, "~newSequenceAudioMaterial")]
            {
                if !enabled {
                    continue;
                }
                answer.premises.push(Premise::on(json!(source.0)).fields([field]).positions(Vec::<String>::new()));
                for lane in new_sequence_material(q, tracks).as_array().into_iter().flatten() {
                    for key in ["clips", "transitions"] {
                        answer.premises.extend(lane[key].as_array().into_iter().flatten().cloned().map(Premise::on));
                    }
                }
            }
        }
        return answer;
    }
    // resolve_media/source_size follow at most sixteen parent links. Parent
    // names, marks, ranges and metadata are not inherited by this placement.
    let mut next = Some(source);
    for _ in 0..16 {
        let Some(id) = next.take() else { break };
        let Some(item) = session.project.item(id) else {
            answer.premises.push(Premise::on(json!(id.0)).fields(["kind"]).positions(Vec::<String>::new()));
            break;
        };
        let mut fields = vec!["kind"];
        match &item.kind {
            ItemKind::Subclip { parent, .. } => {
                fields.push("props.parent");
                next = Some(*parent);
            }
            ItemKind::Media(_) => {
                if video {
                    fields.extend(["props.media.info.video.width", "props.media.info.video.height"]);
                }
                if audio {
                    fields.push("~sourceAudioPlacement");
                }
            }
            ItemKind::Sequence(_) => {
                if video {
                    fields.extend(["sequence.settings.settings.width", "sequence.settings.settings.height"]);
                }
            }
            ItemKind::AdjustmentLayer { .. } | ItemKind::Graphic { .. } => {
                if video {
                    fields.extend(["props.width", "props.height"]);
                }
            }
        }
        answer.premises.push(Premise::on(json!(id.0)).fields(fields).positions(Vec::<String>::new()));
    }
    answer
}

// kdm-model/src/props.rs:120-138 stores every Item kind's metadata through
// ItemCommon; keyboard::poster_item is the shared target resolver.
fn poster_dependencies(session: &Session, command: &str, params: &Value) -> Option<Under> {
    use kition_film_engine::project::ItemKind;
    let source = kition_film_engine::keyboard::poster_item(session, params)?;
    let mut answer = Under {
        premises: vec![Premise::on(json!(source.0)).fields(["kind", "props.common.metadata.Poster Frame"]).positions(Vec::<String>::new())],
        ..Default::default()
    };
    if command == "clip.clearPosterFrame" {
        return Some(answer);
    }
    let (_, time) = kition_film_engine::keyboard::poster_target(session, params)?;
    let uses_source = params.get("id").and_then(Value::as_u64).is_none() && session.state.source_item == Some(source);
    if !uses_source
        && (params.get("frame").and_then(Value::as_i64).is_some() || params.get("timecode").and_then(Value::as_str).is_some())
        && let Some(sequence) = session.state.active_sequence
    {
        let mut fields = vec!["sequence.settings.settings.frameRate"];
        if params.get("timecode").and_then(Value::as_str).is_some() {
            fields.push("sequence.settings.settings.dropFrame");
        }
        answer.premises.push(Premise::on(json!(sequence.0)).fields(fields).positions(Vec::<String>::new()));
    }
    // Snapping zero is independent of the source timebase. Clear never snaps.
    if time.0 == 0 {
        return Some(answer);
    }
    let mut id = source;
    for _ in 0..16 {
        let Some(item) = session.project.item(id) else { break };
        let mut fields = vec!["kind"];
        let parent = match &item.kind {
            ItemKind::Media(media) => {
                fields.push("props.media.interpret.frameRate");
                if media.interpret.frame_rate.is_none() {
                    fields.push("props.media.info.video.frameRate");
                }
                None
            }
            ItemKind::Subclip { parent, .. } => {
                fields.push("props.parent");
                Some(*parent)
            }
            _ => None,
        };
        answer.premises.push(Premise::on(json!(id.0)).fields(fields).positions(Vec::<String>::new()));
        let Some(parent) = parent else { break };
        id = parent;
    }
    // With no media parent, ProjectItem::frame_rate consumes only the original
    // item's timebase (a subclip's fallback is a fixed default).
    let fallback = match session.project.item(source).map(|item| &item.kind) {
        Some(ItemKind::Sequence(_)) => Some("sequence.settings.settings.frameRate"),
        Some(ItemKind::Graphic { .. }) => Some("props.rate"),
        _ => None,
    };
    if let Some(field) = fallback {
        answer.premises.push(Premise::on(json!(source.0)).fields([field]).positions(Vec::<String>::new()));
    }
    Some(answer)
}

pub fn under(session: &Session, command: &str, params: &Value) -> Option<Under> {
    if matches!(
        command,
        "edit.selectAllMatching" | "edit.selectLabelGroup" | "edit.removeUnused" | "edit.consolidateDuplicates" | "project.find" | "project.findNext"
    ) {
        let timeline = command == "edit.selectAllMatching" || command == "edit.selectLabelGroup" && !session.state.selection.is_empty();
        let premise = if timeline {
            Premise::on(json!(session.state.active_sequence?.0)).fields(["sequence"]).positions(Vec::<String>::new())
        } else {
            Premise::on(json!("project"))
        };
        return Some(Under { premises: vec![premise], ..Default::default() });
    }
    if matches!(command, "timeline.slip" | "timeline.slipLeft" | "timeline.slipRight" | "timeline.slipLeft5" | "timeline.slipRight5") {
        return slip_inputs(session, command, params);
    }
    if matches!(
        command,
        "item.newAdjustmentLayer"
            | "item.newBarsAndTone"
            | "item.newBlackVideo"
            | "item.newColorMatte"
            | "item.newCountingLeader"
            | "item.newTransparentVideo"
    ) {
        // `duration` is the new source's length, not a Program address.
        return Some(Under {
            premises: session
                .premises(command, params)
                .into_iter()
                .map(|held| Premise { id: json!(held.id), fields: held.fields, positions: held.positions, ..Default::default() })
                .collect(),
            ..Default::default()
        });
    }
    if matches!(command, "clip.setPosterFrame" | "clip.clearPosterFrame") {
        return poster_dependencies(session, command, params);
    }
    if command == "sequence.new" {
        return Some(new_sequence(session, params));
    }
    if matches!(command, "file.newProject" | "file.openDemoProject" | "file.revert" | "file.saveAll") {
        return Some(Under { premises: vec![Premise::on(json!("project"))], ..Default::default() });
    }
    if command == "item.newOfflineFile" {
        let id = session.state.active_sequence?;
        let mut fields = Vec::new();
        if params.get("fps").and_then(Value::as_f64).is_none() {
            fields.push("sequence.settings.settings.frameRate");
        }
        if params.get("video").and_then(Value::as_bool) != Some(false) {
            for field in ["width", "height"] {
                let Ok(dimension) = kition_film_engine::commands::checked_u32_p(params, field, command) else { return None };
                if dimension.is_none() {
                    fields.push(if field == "width" { "sequence.settings.settings.width" } else { "sequence.settings.settings.height" });
                }
            }
        }
        return Some(Under { premises: vec![Premise::on(json!(id.0)).fields(fields).positions(Vec::<String>::new())], ..Default::default() });
    }
    if command == "project.setMarks" {
        let id = kition_film_engine::commands::item_p(params, "id").or(session.state.source_item)?;
        return source_marks(session, id, params.get("markIn").is_some(), params.get("markOut").is_some());
    }
    if params.get("target").and_then(Value::as_str) == Some("source")
        && matches!(command, "marker.markIn" | "marker.markOut" | "marker.clearIn" | "marker.clearOut" | "marker.clearInOut")
    {
        return source_marks(
            session,
            session.state.source_item?,
            matches!(command, "marker.markIn" | "marker.clearIn" | "marker.clearInOut"),
            matches!(command, "marker.markOut" | "marker.clearOut" | "marker.clearInOut"),
        );
    }
    if matches!(command, "clip.link" | "clip.group" | "clip.ungroup" | "clip.enable" | "clip.scaleToFrameSize" | "timeline.select") {
        let clips = if matches!(command, "clip.group" | "clip.ungroup" | "clip.scaleToFrameSize") {
            session.state.selection.clone()
        } else {
            kition_film_engine::commands::clips_p(session, params)
        };
        let clips = if command == "clip.enable" { kition_film_engine::commands::with_links(session, &clips) } else { clips };
        let fields: &[&str] = match command {
            "clip.link" => &["link"],
            "clip.group" | "clip.ungroup" => &["group"],
            "clip.enable" => &["props.enabled", "link"],
            "clip.scaleToFrameSize" => &["props.scaleToFrame"],
            _ => &[],
        };
        return Some(Under {
            premises: clips
                .iter()
                .map(|id| {
                    if command == "timeline.select" {
                        Premise::on(json!(id.0)).fields(fields.iter().copied()).positions(Vec::<String>::new())
                    } else {
                        scoped_clip_fields(session, *id, fields.iter().map(|field| (*field).to_owned()))
                    }
                })
                .collect(),
            ..Default::default()
        });
    }
    if command == "clip.rename" {
        let target = params.get("id").and_then(|_| kition_film_engine::commands::item_p(params, "id")).map(|id| (id.0, "name")).or_else(|| {
            kition_film_engine::commands::clip_p(params, "clip").or_else(|| session.state.selection.first().copied()).map(|id| (id.0, "props.name"))
        });
        return Some(Under {
            premises: target
                .into_iter()
                .map(|(id, field)| {
                    if field == "props.name" {
                        scoped_clip_fields(session, kition_film_engine::project::ClipId(id), [field.to_owned()])
                    } else {
                        Premise::on(json!(id)).fields([field]).positions(Vec::<String>::new())
                    }
                })
                .collect(),
            ..Default::default()
        });
    }
    if command == "project.matteColor" {
        let id = kition_film_engine::commands::item_p(params, "id").map(|id| id.0).or(match session.state.project_selection.as_slice() {
            [id] => Some(id.0),
            _ => None,
        })?;
        return Some(Under {
            premises: vec![Premise::on(json!(id)).fields(["kind", "props.media.media"]).positions(Vec::<String>::new())],
            ..Default::default()
        });
    }
    if command == "edit.duplicate" {
        let premises = session
            .state
            .project_selection
            .iter()
            .filter_map(|id| session.project.item(*id))
            .map(|item| {
                use kition_film_engine::project::ItemKind;
                let mut fields = vec!["kind", "name", "props.common.label"];
                fields.extend(match &item.kind {
                    ItemKind::Sequence(_) => vec!["sequence"],
                    ItemKind::Media(_) => vec!["props.media"],
                    ItemKind::Subclip { .. } => vec!["props.parent", "props.range", "props.restrictTrims"],
                    ItemKind::AdjustmentLayer { .. } => vec!["props.width", "props.height", "props.rate", "props.duration"],
                    ItemKind::Graphic { .. } => vec!["props.width", "props.height", "props.rate"],
                });
                Premise::on(json!(item.id.0)).fields(fields).positions(Vec::<String>::new())
            })
            .collect();
        return Some(Under { premises, ..Default::default() });
    }
    if command == "source.open" {
        let item = kition_film_engine::commands::item_p(params, "id").or_else(|| session.state.project_selection.first().copied())?;
        let mut answer = Under::default();
        let mut current = item;
        for _ in 0..=16 {
            let Some(source) = session.project.item(current) else { break };
            let mut fields = vec!["kind"];
            if let kition_film_engine::project::ItemKind::Subclip { parent, restrict_trims, .. } = &source.kind {
                fields.extend(["props.parent", "props.restrictTrims"]);
                if *restrict_trims {
                    fields.push("props.range.start");
                }
                answer.premises.push(Premise::on(json!(current.0)).fields(fields).positions(Vec::<String>::new()));
                current = *parent;
            } else {
                answer.premises.push(Premise::on(json!(current.0)).fields(fields).positions(Vec::<String>::new()));
                break;
            }
        }
        return Some(answer);
    }
    if params.get("target").and_then(Value::as_str) != Some("source") || !kition_film_engine::source_monitor::source_command(command) {
        return None;
    }
    let item = session.state.source_item?;
    let view = kition_film_engine::clip_ops::source_view(session, item)?;
    let mut answer = Under::default();
    // A subclip's source route is part of the address. The marker itself lives
    // on the resolved media/sequence, rather than on that subclip.
    let mut current = item;
    for _ in 0..=16 {
        answer.premises.push(Premise::on(json!(current.0)).fields(["kind", "props.parent"]).positions(Vec::<String>::new()));
        let Some(kition_film_engine::project::ItemKind::Subclip { parent, .. }) = session.project.item(current).map(|item| &item.kind) else { break };
        current = *parent;
    }
    let sequence = session.project.sequence(view.media).is_some();
    let markers = if sequence { "sequence.markers" } else { "markers" };
    let fields = match command {
        "marker.edit" => {
            let marker = params.get("marker").and_then(Value::as_u64)?;
            let prefix = format!("{markers}[id={marker}]");
            let mut fields = vec![format!("{prefix}.id")];
            fields.extend(["name", "comment", "color"].into_iter().filter(|key| params.get(*key).is_some()).map(|key| format!("{prefix}.{key}")));
            if params.get("duration").is_some() {
                fields.extend([format!("{prefix}.start"), format!("{prefix}.duration")]);
            }
            fields
        }
        "marker.clearAll" | "marker.clearCurrent" | "marker.goNext" | "marker.goPrev" => vec![markers.to_owned()],
        _ => return None,
    };
    answer.premises.push(Premise::on(json!(view.media.0)).fields(fields).positions(Vec::<String>::new()));
    Some(answer)
}

fn slip_inputs(session: &Session, command: &str, params: &Value) -> Option<Under> {
    let sequence = session.state.active_sequence?;
    let q = session.active_sequence()?;
    let direct = command == "timeline.slip";
    let base = if direct { kition_film_engine::commands::clip_p(params, "clip").into_iter().collect() } else { session.state.selection.clone() };
    let mut answer = Under::default();
    if !direct || params.get("delta").and_then(Value::as_i64).is_none() {
        answer.premises.push(Premise::on(json!(sequence.0)).fields(["sequence.settings.settings.frameRate"]).positions(Vec::<String>::new()));
    }
    for id in kition_film_engine::commands::with_links(session, &base) {
        let Some((_, clip)) = q.find_item(id) else {
            answer.premises.push(Premise::on(json!(id.0)).fields(["item", "sourceIn", "speed", "props.frameHold", "link"]));
            continue;
        };
        answer.premises.push(Premise::on(json!(id.0)).fields(["item", "sourceIn", "speed", "props.frameHold", "link"]).positions(["duration"]));
        if clip.frame_hold.is_none() {
            source_bounds(session, clip.item, &mut answer);
        }
    }
    Some(answer)
}

pub(super) fn source_bounds(session: &Session, mut id: kition_film_engine::project::ItemId, answer: &mut Under) {
    use kition_film_engine::project::ItemKind;
    for _ in 0..=16 {
        let Some(item) = session.project.item(id) else { break };
        let mut fields = vec!["kind"];
        let next = match &item.kind {
            ItemKind::Subclip { parent, restrict_trims, .. } => {
                fields.push("props.restrictTrims");
                if *restrict_trims {
                    fields.push("props.range");
                    None
                } else {
                    fields.push("props.parent");
                    Some(*parent)
                }
            }
            ItemKind::Media(media) => {
                fields.push("props.media.info.kind");
                if !matches!(media.info.kind, kition_media_source::MediaKind::Still | kition_media_source::MediaKind::Synthetic) {
                    fields.push("props.media.info.duration");
                }
                None
            }
            ItemKind::Sequence(_) => {
                fields.push("sequence.duration");
                None
            }
            ItemKind::AdjustmentLayer { .. } | ItemKind::Graphic { .. } => None,
        };
        answer.premises.push(Premise::on(json!(id.0)).fields(fields).positions(Vec::<String>::new()));
        let Some(parent) = next else { break };
        id = parent;
    }
}

fn source_marks(session: &Session, id: kition_film_engine::project::ItemId, mark_in: bool, mark_out: bool) -> Option<Under> {
    use kition_film_engine::project::ItemKind;
    let item = session.project.item(id)?;
    let mut fields = Vec::new();
    if mark_in || mark_out {
        fields.push("kind");
    }
    for (set, side) in [(mark_in, "in"), (mark_out, "out")] {
        if !set {
            continue;
        }
        fields.extend(if side == "in" {
            ["props.common.split.videoIn", "props.common.split.audioIn"]
        } else {
            ["props.common.split.videoOut", "props.common.split.audioOut"]
        });
        match &item.kind {
            ItemKind::Media(_) => fields.push(if side == "in" { "props.media.markIn" } else { "props.media.markOut" }),
            ItemKind::Sequence(_) => {
                fields.push(if side == "in" { "sequence.settings.markIn" } else { "sequence.settings.markOut" });
                fields.extend(if side == "in" {
                    ["sequence.settings.split.videoIn", "sequence.settings.split.audioIn"]
                } else {
                    ["sequence.settings.split.videoOut", "sequence.settings.split.audioOut"]
                });
            }
            _ => {}
        }
    }
    Some(Under { premises: vec![Premise::on(json!(id.0)).fields(fields).positions(Vec::<String>::new())], ..Default::default() })
}

/// A step can read several disjoint facts of one object. SDK 34dff06 takes
/// one premise per id, so express their union before sending the answer.
pub fn coalesce(mut under: Under) -> Under {
    let mut merged: Vec<Premise> = Vec::new();
    let mut at: std::collections::HashMap<Value, usize> = std::collections::HashMap::new();
    for premise in under.premises {
        match at.get(&premise.id).and_then(|index| merged.get_mut(*index)) {
            Some(held) => {
                union(&mut held.fields, premise.fields);
                union(&mut held.positions, premise.positions);
                held.identities.extend(premise.identities);
            }
            None => {
                at.insert(premise.id.clone(), merged.len());
                merged.push(premise);
            }
        }
    }
    under.premises = merged;
    under
}

fn union(held: &mut Option<Vec<String>>, more: Option<Vec<String>>) {
    match (held.as_mut(), more) {
        (Some(fields), Some(more)) => {
            for field in more {
                if !fields.contains(&field) {
                    fields.push(field);
                }
            }
        }
        (_, None) => *held = None,
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One premise for each object, in the order they were first named, with the facts of all of them; and an
    /// answer about very many objects is put together in one pass over it.
    #[test]
    fn the_facts_of_one_object_come_together_whatever_the_number_of_objects() {
        const OBJECTS: u64 = 200_000;
        let on = |id: Value, field: &str| Premise::on(id).fields([field]).positions(Vec::<String>::new());
        let mut premises: Vec<Premise> = (0..OBJECTS).map(|id| on(json!(id), "start")).collect();
        premises.extend([on(json!("project"), "name"), on(json!(7), "effects"), on(json!(OBJECTS - 1), "start"), Premise::on(json!(8))]);
        let began = std::time::Instant::now();
        let merged = coalesce(Under { premises, ..Default::default() }).premises;
        assert!(began.elapsed() < std::time::Duration::from_secs(5), "{:?} for {OBJECTS} objects", began.elapsed());
        assert_eq!(merged.len() as u64, OBJECTS + 1);
        assert!(merged.iter().zip(0..OBJECTS).all(|(held, id)| held.id == json!(id)));
        let fields = |id: usize| merged[id].fields.clone();
        assert_eq!(fields(7), Some(vec!["start".to_owned(), "effects".to_owned()]));
        assert_eq!((fields(8), fields(OBJECTS as usize - 1)), (None, Some(vec!["start".to_owned()])));
        assert_eq!(merged[OBJECTS as usize].id, json!("project"));
    }
}
