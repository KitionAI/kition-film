//! commands.rs (add_video_track to edit_at_source, build: timeline.place to timeline.select); project_tools.rs (automation_plan to
//! automate_to_sequence).
//! Placement consumes source profiles and a destination layout, including free
//! lane searches, stream expansion, overwritten material and insert suffixes.
use super::sync_compare::normalized;
use kition_film_engine::project::{ItemId, ItemKind, MarkerKind, Project, Sequence};
use kition_film_kit::FilmDocument;
use kition_kit::{KitDocument, Premise, TimeSpan, Under, Within};
use serde_json::{Value, json};

pub const PATHS: &[(&str, &str)] = &[
    ("source.insert", "source-placement"),
    ("source.overwrite", "source-placement"),
    ("timeline.place", "named/default"),
    ("timeline.place", "auto-track"),
    ("clip.automateToSequence", "sequentially insert/overwrite"),
    ("clip.automateToSequence", "unnumberedMarkers insert/overwrite"),
];
pub fn compared_path(command: &str, path: &str) -> bool {
    PATHS.contains(&(command, path))
}
pub fn more(_: &str) -> Vec<&'static str> {
    vec![
        "coarse-active-state",
        "coarse-mode-state",
        "whole-placement-source-profile",
        "whole-placement-destination-transitions",
        "whole-placement-insert-suffix",
    ]
}
fn leaf(id: Value, fields: &[&str]) -> Premise {
    Premise::on(id).fields(fields.iter().copied()).positions(Vec::<String>::new())
}
pub(super) fn caption_inputs(q: &Sequence, seq: u64, want: &mut Under) {
    want.premises.push(leaf(json!(seq), &["~captionTrackOrder"]));
    for track in &q.caption_tracks {
        let path = format!("sequence.captionTracks[id={}]", track.id.0);
        let mut fields = vec![format!("{path}.locked"), format!("{path}.syncLock")];
        if !track.locked && track.sync_lock {
            fields.push(format!("sequence.captions[track={}]", track.id.0));
        }
        want.premises.push(Premise::on(json!(seq)).fields(fields).positions(Vec::<String>::new()));
    }
}
fn source(project: &Project, id: ItemId, explicit_length: bool, want: &mut Under) {
    let mut next = Some(id);
    let mut seen = std::collections::BTreeSet::new();
    want.premises.push(leaf(json!(id.0), &["name", "props.common.label", "props.common.split", "~sourceGraphic"]));
    while let Some(id) = next.filter(|id| seen.insert(*id)) {
        let item = project.item(id).unwrap();
        next = None;
        let mut fields = vec!["kind"];
        match &item.kind {
            ItemKind::Media(_) => fields.extend([
                "props.media.markIn",
                "props.media.markOut",
                "props.media.info.kind",
                "props.media.info.duration",
                "props.media.info.video",
                "props.media.info.audioStreams",
                "props.media.interpret",
            ]),
            ItemKind::Subclip { parent, .. } => {
                fields.extend(["props.parent", "props.range"]);
                next = Some(*parent);
            }
            ItemKind::Sequence(_) => {
                fields.extend([
                    "sequence.settings.markIn",
                    "sequence.settings.markOut",
                    "sequence.settings.settings",
                    "sequence.settings.multicam",
                    "~sourceHasAudio",
                ]);
                if !explicit_length {
                    fields.push("sequence.duration");
                }
            }
            _ => fields.extend(["props.width", "props.height", "props.rate", "props.duration"]),
        }
        want.premises.push(leaf(json!(id.0), &fields));
    }
}
fn window(track: &kition_film_engine::project::Track, start: i64, end: i64, want: &mut Under) {
    let from = track.items.iter().take_while(|clip| clip.end().0 <= start).count();
    let to = track.items.iter().take_while(|clip| clip.start.0 < end).count().max(from);
    want.within.push(Within {
        parent: json!(track.id.0),
        field: "clips".into(),
        from,
        to,
        time: Some(TimeSpan {
            from: json!(start.to_string()),
            to: json!(end.to_string()),
            start: "start".into(),
            duration: Some("duration".into()),
            ..Default::default()
        }),
    });
    for clip in &track.items[from..to] {
        want.objects.push(json!(clip.id.0));
        want.premises.push(Premise::on(json!(clip.id.0)).positions(["start", "clipId"]));
    }
}
/// The clips of a track that gaps cut in two, each `(place, length)` in the order they open. A gap moves what
/// is after its place, so the next one cuts what the gaps before it left: `(clip it was, start, end)`.
fn cut_in_two(track: &kition_film_engine::project::Track, gaps: &[(i64, i64)]) -> std::collections::BTreeSet<u64> {
    let mut pieces: Vec<_> = track.items.iter().map(|clip| (clip.id.0, clip.start.0, clip.end().0)).collect();
    let mut cut = std::collections::BTreeSet::new();
    for &(at, length) in gaps {
        let mut opened = Vec::new();
        for (clip, start, end) in pieces {
            if end <= at {
                opened.push((clip, start, end));
            } else if start >= at {
                opened.push((clip, start + length, end + length));
            } else {
                cut.insert(clip);
                opened.extend([(clip, start, at), (clip, at + length, end + length)]);
            }
        }
        pieces = opened;
    }
    cut
}
fn expected(project: &Project, seq: u64, command: &str, p: &Value, source_id: u64, marked: bool) -> Under {
    let q = project.sequence(ItemId(seq)).unwrap();
    let automated = command == "clip.automateToSequence";
    let source_command = command.starts_with("source.");
    let insert = command == "source.insert" || p["insert"] == true || automated && p["method"] != "overwrite";
    let mut want = Under::default();
    want.premises
        .push(leaf(json!(seq), &["sequence.settings.settings.frameRate", "sequence.settings.settings.width", "sequence.settings.settings.height"]));
    if source_command {
        want.premises.push(leaf(json!(seq), &["sequence.settings.markIn"]));
    }
    if insert && marked {
        want.premises.push(leaf(json!(seq), &["sequence.markers"]));
    }
    if automated {
        // project_tools.rs (automate_to_sequence): default transitions only at a sequential layout's cuts.
        if p["placement"] != "unnumberedMarkers" && (p["videoTransition"] != false || p["audioTransition"] != false) {
            want.premises.push(leaf(
                json!("project"),
                &["settings.default_video_transition", "settings.default_audio_transition", "settings.defaultTransitionDuration"],
            ));
        }
        if p["placement"] == "unnumberedMarkers" {
            want.premises.push(leaf(json!(seq), &["sequence.markers"]));
        }
        // project_tools.rs (automation_plan): `sort` reads the bins' order of the items, nothing else of the bins.
        if p["ordering"] != "selection" {
            for id in p["items"].as_array().unwrap() {
                want.premises.push(leaf(id.clone(), &["~projectOrder"]));
            }
        }
    }
    // edit/src/lib.rs (insert), project_tools.rs (automate_to_sequence): an insert shifts every unlocked
    // sync-locked caption track.
    if insert {
        caption_inputs(q, seq, &mut want);
    }
    // snap.rs: the targets are every marker's start (and a range marker's end) and the beats
    // of the enabled audio clips; the tolerance is in frames of the sequence rate.
    let kinds: Vec<&str> = match &p["snap"] {
        Value::String(kind) => vec![kind.as_str()],
        Value::Array(kinds) => kinds.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    if kinds.contains(&"markers") {
        want.premises.push(leaf(json!(seq), &["sequence.markers"]));
    }
    if kinds.contains(&"beats") {
        want.premises.push(leaf(json!(seq), &["~audioTrackOrder"]));
        for track in &q.audio_tracks {
            want.premises.push(leaf(json!(track.id.0), &["props.kind", "~clipOrder"]));
            want.premises.extend(track.items.iter().map(|clip| Premise::on(json!(clip.id.0))));
        }
    }
    let ids = if automated {
        p["items"].as_array().unwrap().iter().filter_map(Value::as_u64).collect::<Vec<_>>()
    } else {
        vec![if source_command { source_id } else { p["item"].as_u64().unwrap() }]
    };
    for id in &ids {
        // commands.rs (build: timeline.place): an explicit `duration` replaces the source's own length.
        source(project, ItemId(*id), command == "timeline.place" && p["duration"].is_i64(), &mut want);
    }
    let durations = ids.iter().map(|id| q.settings.frame_rate.snap_nearest(project.item(ItemId(*id)).unwrap().duration()).0).collect::<Vec<_>>();
    // Zero overlap and explicit order make the independent automation layout
    // unambiguous. Source durations still need the sequence's frame snapping.
    let starts = if automated && p["placement"] == "unnumberedMarkers" {
        // project_tools.rs (automation_plan): the unnumbered markers are the comment markers without a name.
        let unnumbered = q.markers.iter().filter(|marker| marker.name.is_empty() && marker.kind == MarkerKind::Comment);
        let mut at = unnumbered.map(|marker| q.settings.frame_rate.snap(marker.start).0).collect::<Vec<_>>();
        at.sort_unstable();
        at.truncate(ids.len());
        at
    } else if automated {
        vec![0, durations[0]]
    } else {
        let asked = p["time"].as_i64().unwrap_or(0);
        let tolerance = q.settings.frame_rate.tick_of(3).0;
        let landing = if kinds.contains(&"markers") {
            q.markers
                .iter()
                .flat_map(|m| [Some(m.start.0), (m.duration.0 > 0).then(|| m.start.0 + m.duration.0)])
                .flatten()
                .filter(|at| (at - asked).abs() <= tolerance)
                .min_by_key(|at| ((at - asked).abs(), *at))
        } else {
            None
        };
        vec![landing.unwrap_or(asked)]
    };
    let auto = p["track"] == "auto";
    if auto {
        want.premises.push(leaf(json!(seq), &["~videoTrackOrder"]));
    }
    let v = if auto {
        q.video_tracks.iter().find(|t| !t.locked && t.items.iter().all(|c| c.end().0 <= starts[0] || c.start.0 >= starts[0] + durations[0]))
    } else {
        q.video_tracks.first()
    };
    // commands.rs (audio_placement_specs, free_track): a source's sounds go on consecutive tracks, one
    // for each clip of its channel map and for each further stream. `auto` takes the first tracks with
    // room for all of them; those it lacks below the last one are new, and all are when none has room.
    let sounds = project.resolve_media(ItemId(ids[0])).map_or(1, |(_, media, _)| {
        let mapped = media.interpret.audio_channels.as_ref().map_or(1, |map| map.clips.len().max(1));
        mapped + media.info.audio_streams.len().saturating_sub(1)
    });
    let sound_auto = p["audioTrack"] == "auto";
    let room = |t: &&kition_film_engine::project::Track| {
        !t.locked && t.items.iter().all(|c| c.end().0 <= starts[0] || c.start.0 >= starts[0] + durations[0])
    };
    let first_sound = if sound_auto {
        (0..q.audio_tracks.len()).find(|first| q.audio_tracks.iter().skip(*first).take(sounds).all(|t| room(&t)))
    } else {
        let named = p["audioTrack"].as_str().and_then(|name| name.strip_prefix('A')).and_then(|n| n.parse::<usize>().ok());
        Some(named.unwrap_or(1) - 1)
    };
    let a = first_sound.map(|first| q.audio_tracks.iter().skip(first).take(sounds).collect::<Vec<_>>()).unwrap_or_default();
    if sound_auto {
        want.premises.push(leaf(json!(seq), &["~audioTrackOrder"]));
        for track in q.audio_tracks.iter().take(first_sound.map_or(usize::MAX, |first| first + sounds)) {
            want.premises.push(leaf(json!(track.id.0), &["props.locked", "~editEdges"]));
        }
    }
    // commands.rs (lane_tracks): further sounds go after the track named, on the next ones or on new ones.
    if !sound_auto && sounds > 1 {
        want.premises.push(leaf(json!(seq), &["~audioTrackOrder"]));
    }
    // commands.rs (ensure_audio_tracks): a new audio track is a copy of the first sound's track, else of
    // the last one, without its name, clips, transitions, lock, mute, solo and mixer state.
    if a.len() < sounds
        && let Some(model) = a.first().copied().or(q.audio_tracks.last())
    {
        want.premises.push(leaf(json!(model.id.0), &["props.channels", "props.enabled", "props.syncLock", "volume", "pan", "effects"]));
    }
    if p["track"] == "V1" {
        want.premises.push(leaf(json!(v.unwrap().id.0), &[]).positions(["sequence.videoTracks"]));
    }
    if p["audioTrack"].is_string() && !sound_auto {
        want.premises.push(leaf(json!(a.first().unwrap().id.0), &[]).positions(["sequence.audioTracks"]));
    }
    if auto {
        for track in &q.video_tracks {
            want.premises.push(leaf(json!(track.id.0), &["props.locked", "~editEdges"]));
            if v.is_some_and(|v| v.id == track.id) {
                break;
            }
        }
    }
    let targets = v.into_iter().chain(a).map(|t| t.id).collect::<Vec<_>>();
    // An insert at each marker opens a gap for each source; every other insert opens one for all of them.
    let gaps = if automated && p["placement"] == "unnumberedMarkers" {
        starts.iter().copied().zip(durations.iter().copied()).collect::<Vec<_>>()
    } else {
        vec![(starts[0], durations.iter().sum())]
    };
    for track in q.all_tracks() {
        let target = targets.contains(&track.id);
        // edit/src/lib.rs (insert): an insert's gap changes a lane only where it has material
        // ending after the insert's time.
        let affected = track.items.iter().any(|c| c.end().0 > starts[0]) || track.transitions.iter().any(|t| t.start.0 + t.duration.0 > starts[0]);
        if insert && affected || target {
            want.premises.push(leaf(json!(track.id.0), if insert { &["props.locked", "props.syncLock"] } else { &["props.locked"] }));
        }
        if target {
            want.premises.push(leaf(json!(track.id.0), &["props.kind", "transitions"]));
        }
        if !track.locked && (target || insert && track.sync_lock) {
            if insert {
                if target {
                    window(track, starts[0], starts[0] + 1, &mut want);
                }
                for clip in track.items.iter().filter(|c| c.start.0 >= starts[0]) {
                    want.premises.push(leaf(json!(clip.id.0), &["start", "~assignedStart"]));
                }
                // edit/src/lib.rs (insert_track_gap, split_track_at): a clip a gap opens in is cut in two, all
                // it holds copied to the other half.
                for clip in cut_in_two(track, &gaps) {
                    want.premises.push(Premise::on(json!(clip)).positions(["start", "clipId"]));
                }
                // edit/src/lib.rs (insert_track_gap): on every track it opens on, the gap deletes the
                // transitions it separates or falls into, and moves the later ones.
                let gap = starts[0];
                let next = track.items.iter().find(|c| c.start.0 == gap).map(|c| c.id);
                for transition in &track.transitions {
                    let separated = transition.from.is_some() && transition.to.is_some() && transition.to == next;
                    if separated || transition.start.0 < gap && gap < transition.start.0 + transition.duration.0 {
                        want.premises.push(Premise::on(json!(transition.id.0)));
                    } else if transition.start.0 >= gap {
                        want.premises.push(leaf(json!(transition.id.0), &["start", "~assignedStart"]));
                    }
                }
            } else {
                for (at, duration) in starts.iter().zip(&durations) {
                    window(track, *at, at + duration, &mut want);
                }
            }
        }
    }
    want.objects.sort_by_key(Value::as_u64);
    want.objects.dedup();
    want
}
#[test]
fn placements_compare_named_default_auto_source_and_automation_layouts() {
    let mut doc = FilmDocument::create("Placement.kfilm", 64, 36).unwrap();
    let seq = doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap();
    let item = doc.execute("item.newBarsAndTone", json!({"duration":254016000000_i64})).unwrap()["item"].as_u64().unwrap();
    let sub =
        doc.execute("clip.makeSubclip", json!({"id":item,"start":0,"end":kition_media_time::TICKS_PER_SECOND})).unwrap()["item"].as_u64().unwrap();
    doc.execute("timeline.place", json!({"item":item,"track":"V1","audioTrack":"A1","time":1016064000000_i64})).unwrap();
    doc.execute("marker.add", json!({"time":0})).unwrap();
    doc.execute("marker.add", json!({"time":508032000000_i64})).unwrap();
    // A sync-locked caption track an insert shifts, and a locked one it does not.
    let shifted = doc.execute("caption.newTrack", json!({"name":"Shifted"})).unwrap()["track"].as_u64().unwrap();
    doc.execute("caption.add", json!({"track":shifted,"time":1524096000000_i64,"text":"after"})).unwrap();
    let kept = doc.execute("caption.newTrack", json!({"name":"Kept"})).unwrap()["track"].as_u64().unwrap();
    doc.execute("caption.setTrack", json!({"track":kept,"locked":true})).unwrap();
    for marked in [false, true] {
        doc.execute("marker.rippleSequenceMarkers", json!({"on":marked})).unwrap();
        for locked in [false, true] {
            doc.execute("timeline.setTrack", json!({"track":"V1","locked":locked})).unwrap();
            for source_id in [item, sub] {
                doc.execute("source.open", json!({"id":source_id})).unwrap();
                doc.execute("playhead.set", json!({"time":0})).unwrap();
                let project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
                let q = project.sequence(ItemId(seq)).unwrap();
                let near_marker = q.markers.iter().map(|m| m.start.0).max().unwrap() + q.settings.frame_rate.tick_of(1).0;
                for &(command, path) in PATHS {
                    for insert in [false, true] {
                        let mut variants = Vec::new();
                        if command == "timeline.place" {
                            // `snap` varies where Place lands: none, the markers, or markers and
                            // beats, asked at a marker (0) and a frame past the 2 s marker.
                            for snap in [Value::Null, json!("markers"), json!(["markers", "beats"])] {
                                for time in if snap.is_null() { vec![0] } else { vec![0, near_marker] } {
                                    let mut p = json!({"item":source_id,"track":if path=="auto-track"{"auto"}else{"V1"},"audioTrack":"A1","time":time,"insert":insert});
                                    if !snap.is_null() {
                                        p["snap"] = snap.clone();
                                    }
                                    variants.push(p);
                                }
                            }
                        } else if command.starts_with("source.") {
                            variants.push(json!({}));
                        } else {
                            // Ordering by the bins or by the list, with and without default transitions.
                            for (ordering, transitions) in [("selection", false), ("sort", false), ("selection", true)] {
                                variants.push(json!({"items":[item,sub],"ordering":ordering,"placement":if path.starts_with("unnumbered"){"unnumberedMarkers"}else{"sequentially"},"method":if insert{"insert"}else{"overwrite"},"overlap":0,"videoTransition":transitions,"audioTransition":transitions}));
                            }
                        }
                        for p in &variants {
                            assert_eq!(
                                normalized(doc.under(command, p).unwrap().unwrap()),
                                normalized(expected(&project, seq, command, p, source_id, marked)),
                                "{command}/{path}/{p}/{locked}/{marked}"
                            );
                        }
                    }
                }
            }
        }
    }
}

/// `audioTrack: "auto"` with a source of one, two and three sounds, over every way three audio tracks can
/// be taken where it goes: on tracks that are there, on some that are there and new ones below them, and
/// on new ones alone. A named last track grows the sequence too.
#[test]
fn automatic_placement_compares_room_for_several_sounds_and_the_track_new_ones_copy() {
    const SECOND: i64 = kition_media_time::TICKS_PER_SECOND;
    let mut seen = std::collections::BTreeSet::new();
    for taken in 0..8 {
        let mut doc = FilmDocument::create("Placement.kfilm", 64, 36).unwrap();
        let seq = doc.execute("sequence.new", json!({"width":64,"height":36,"fps":24,"video":1,"audio":3})).unwrap()["sequence"].as_u64().unwrap();
        let music = doc.execute("item.newBarsAndTone", json!({"duration":SECOND})).unwrap()["item"].clone();
        for n in (0..3).filter(|n| taken & (1 << n) != 0) {
            doc.execute("timeline.place", json!({"item":music,"track":format!("A{}", n + 1),"time":SECOND / 2})).unwrap();
        }
        let sources: Vec<u64> = [json!([[0, 1]]), json!([[0], [1]]), json!([[0], [1], [0]])]
            .into_iter()
            .map(|clips| {
                let item = doc.execute("item.newBarsAndTone", json!({"duration":SECOND})).unwrap()["item"].clone();
                let format = if clips.as_array().unwrap().len() == 1 { "stereo" } else { "mono" };
                doc.execute("clip.audioChannels", json!({"id":item,"format":format,"clips":clips})).unwrap();
                item.as_u64().unwrap()
            })
            .collect();
        for locked in [None, Some("A1"), Some("A3")] {
            for n in 1..=3 {
                let name = format!("A{n}");
                doc.execute("timeline.setTrack", json!({"track":name,"locked":locked == Some(name.as_str())})).unwrap();
            }
            let project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
            let tracks: Vec<_> = project.sequence(ItemId(seq)).unwrap().audio_tracks.iter().map(|track| track.id.0).collect();
            for (n, &item) in sources.iter().enumerate() {
                for (track, audio) in [("V1", "auto"), ("auto", "auto"), ("V1", "A3")] {
                    for insert in [false, true] {
                        for time in [0, 2 * SECOND] {
                            let p = json!({"item":item,"track":track,"audioTrack":audio,"time":time,"insert":insert});
                            let label = format!("{p}: {} sounds/{taken:03b}/{locked:?}", n + 1);
                            let held = normalized(doc.under("timeline.place", &p).unwrap().unwrap());
                            assert_eq!(held, normalized(expected(&project, seq, "timeline.place", &p, item, false)), "{label}");
                            // The tracks held as models, and whether the sounds go on them.
                            let models: Vec<_> = tracks
                                .iter()
                                .filter(|track| {
                                    let fields = |need: &Premise| {
                                        need.id == json!(track) && need.fields.as_ref().is_some_and(|f| f.iter().any(|f| f == "volume"))
                                    };
                                    held.premises.iter().any(fields)
                                })
                                .collect();
                            assert!(models.len() <= 1, "{label}: {models:?}");
                            let on = |track: &u64| held.within.iter().any(|window| window.parent == json!(track));
                            seen.insert((audio, models.first().map(|model| on(model)), tracks.iter().any(on)));
                        }
                    }
                }
            }
        }
    }
    // No track is new; some are, below the first sound's, which is the model; all are.
    for all in [("auto", None, true), ("auto", Some(true), true), ("auto", Some(false), false), ("A3", None, true), ("A3", Some(true), true)] {
        assert!(seen.contains(&all), "{all:?} in {seen:?}");
    }
}

/// A sequence placed on the first tracks with room while sequences edit in as their clips (commands.rs,
/// `free_tracks`): its clips go where there is room for all of them, and without such tracks it goes as
/// one clip. That rests on every track, also when the one clip then finds room on the first.
#[test]
fn a_sequence_placed_as_one_clip_for_want_of_room_rests_on_every_track() {
    const SECOND: i64 = kition_media_time::TICKS_PER_SECOND;
    let mut doc = FilmDocument::create("Placement.kfilm", 64, 36).unwrap();
    let matte = doc.execute("item.newColorMatte", json!({"color":{"rgb":"#0000FF"},"duration":SECOND})).unwrap()["item"].clone();
    let mut sequence = |tracks: &[&str]| {
        let made = doc.execute("sequence.new", json!({"width":64,"height":36,"fps":24,"video":2,"audio":1})).unwrap()["sequence"].clone();
        for track in tracks {
            doc.execute("timeline.place", json!({"item":matte,"track":track,"time":0})).unwrap();
        }
        made
    };
    // Pictures on two tracks, and a sequence where the upper one of its two tracks is taken.
    let source = sequence(&["V1", "V2"]);
    let seq = sequence(&["V2"]).as_u64().unwrap();
    doc.execute("sequence.nestSequences", json!({"on":false})).unwrap();
    let project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
    let q = project.sequence(ItemId(seq)).unwrap();
    let p = json!({"item":source,"track":"auto","audio":false,"time":0});
    let under = normalized(doc.under("timeline.place", &p).unwrap().unwrap());
    for track in &q.video_tracks {
        let looked_at = |need: &Premise| {
            need.id == json!(track.id.0)
                && need.fields.as_ref().is_some_and(|f| ["props.locked", "~editEdges"].iter().all(|name| f.iter().any(|f| f == name)))
        };
        assert!(under.premises.iter().any(looked_at), "{} is not held", track.name);
    }
    let placed = doc.execute("timeline.place", p).unwrap();
    assert_eq!((&placed["track"], placed["clips"].as_array().unwrap().len()), (&json!("V1"), 1), "one clip, on the track with room for it");
}

/// A source of two sounds placed on a named track: the second goes on a track below with room, so the
/// placement rests on whether those it looked at are locked and where their clips are.
#[test]
fn a_named_track_for_several_sounds_rests_on_the_tracks_below_it() {
    const SECOND: i64 = kition_media_time::TICKS_PER_SECOND;
    let mut doc = FilmDocument::create("Placement.kfilm", 64, 36).unwrap();
    let seq = doc.execute("sequence.new", json!({"width":64,"height":36,"fps":24,"video":1,"audio":4})).unwrap()["sequence"].as_u64().unwrap();
    let source = |doc: &mut FilmDocument| doc.execute("item.newBarsAndTone", json!({"duration":SECOND})).unwrap()["item"].clone();
    let (voice, pair) = (source(&mut doc), source(&mut doc));
    doc.execute("clip.audioChannels", json!({"id":pair,"format":"mono","clips":[[0],[1]]})).unwrap();
    doc.execute("timeline.place", json!({"item":voice,"track":"A2","time":0})).unwrap();
    let project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
    let tracks: Vec<_> = project.sequence(ItemId(seq)).unwrap().audio_tracks.iter().map(|track| json!(track.id.0)).collect();
    let looked = |doc: &FilmDocument, insert: bool| {
        let under = doc.under("timeline.place", &json!({"item":pair,"track":"V1","audioTrack":"A1","time":0,"insert":insert})).unwrap().unwrap();
        let has = |track: &Value, field: &str| {
            under.premises.iter().any(|p| p.id == *track && p.fields.as_ref().is_some_and(|fields| fields.iter().any(|name| name == field)))
        };
        let edges: Vec<_> = tracks.iter().map(|track| has(track, "~editEdges") && has(track, "props.locked")).collect();
        let on: Vec<_> = tracks.iter().map(|track| under.within.iter().any(|window| window.parent == *track)).collect();
        (edges, on)
    };
    assert_eq!(looked(&doc, false), (vec![false, true, true, false], vec![true, false, true, false]), "past the clip on A2");
    assert_eq!(looked(&doc, true).1, [true, true, false, false], "an insert opens the track below");
    doc.execute("timeline.setTrack", json!({"track":"A3","locked":true})).unwrap();
    assert_eq!(looked(&doc, false), (vec![false, true, true, true], vec![true, false, false, true]), "past the locked A3");
}

/// A sequence placed as its clips on a named track: its further picture goes on a track above with room, so
/// the placement rests on whether those it looked at are locked and where their clips are.
#[test]
fn a_named_track_for_a_sequence_as_clips_rests_on_the_tracks_past_it() {
    const SECOND: i64 = kition_media_time::TICKS_PER_SECOND;
    let mut doc = FilmDocument::create("Placement.kfilm", 64, 36).unwrap();
    let matte = doc.execute("item.newColorMatte", json!({"color":{"rgb":"#0000FF"},"duration":SECOND})).unwrap()["item"].clone();
    let sequence = |doc: &mut FilmDocument, tracks: &[&str]| {
        let made = doc.execute("sequence.new", json!({"width":64,"height":36,"fps":24,"video":4,"audio":1})).unwrap()["sequence"].clone();
        for track in tracks {
            doc.execute("timeline.place", json!({"item":matte,"track":track,"time":0})).unwrap();
        }
        made
    };
    let source = sequence(&mut doc, &["V1", "V2"]);
    let seq = sequence(&mut doc, &["V2"]).as_u64().unwrap();
    doc.execute("sequence.nestSequences", json!({"on":false})).unwrap();
    let project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
    let tracks: Vec<_> = project.sequence(ItemId(seq)).unwrap().video_tracks.iter().map(|track| json!(track.id.0)).collect();
    let looked = |doc: &FilmDocument, insert: bool| {
        let under = doc.under("timeline.place", &json!({"item":source,"track":"V1","time":0,"insert":insert})).unwrap().unwrap();
        let has = |track: &Value, field: &str| {
            under.premises.iter().any(|p| p.id == *track && p.fields.as_ref().is_some_and(|fields| fields.iter().any(|name| name == field)))
        };
        let edges: Vec<_> = tracks.iter().map(|track| has(track, "~editEdges") && has(track, "props.locked")).collect();
        let on: Vec<_> = tracks.iter().map(|track| under.within.iter().any(|window| window.parent == *track)).collect();
        // Which of the free tracks is the next one: moving another in front of it changes where the clip goes.
        assert!(has(&json!(seq), "~videoTrackOrder"), "the order of the tracks it goes on to use, insert: {insert}");
        (edges, on)
    };
    assert_eq!(looked(&doc, false), (vec![false, true, true, false], vec![true, false, true, false]), "past the clip on V2");
    assert_eq!(looked(&doc, true).1, [true, true, false, false], "an insert opens the track above");
    doc.execute("timeline.setTrack", json!({"track":"V3","locked":true})).unwrap();
    assert_eq!(looked(&doc, false), (vec![false, true, true, true], vec![true, false, false, true]), "past the locked V3");
}

/// An insert of two sounds goes on the track named and the one after it, whatever is there: which one that
/// is depends on the order of the tracks. One sound goes on the track named alone.
#[test]
fn an_insert_of_several_sounds_rests_on_the_order_of_the_tracks_it_goes_on() {
    const SECOND: i64 = kition_media_time::TICKS_PER_SECOND;
    let mut doc = FilmDocument::create("Placement.kfilm", 64, 36).unwrap();
    let seq = doc.execute("sequence.new", json!({"width":64,"height":36,"fps":24,"video":1,"audio":4})).unwrap()["sequence"].clone();
    let source = |doc: &mut FilmDocument| doc.execute("item.newBarsAndTone", json!({"duration":SECOND})).unwrap()["item"].clone();
    let (voice, pair) = (source(&mut doc), source(&mut doc));
    doc.execute("clip.audioChannels", json!({"id":pair,"format":"mono","clips":[[0],[1]]})).unwrap();
    for (item, sounds) in [(&voice, 1), (&pair, 2)] {
        for insert in [false, true] {
            let p = json!({"item":item,"track":"V1","audioTrack":"A2","time":0,"insert":insert});
            let under = doc.under("timeline.place", &p).unwrap().unwrap();
            let order = |need: &Premise| need.id == seq && need.fields.as_ref().is_some_and(|f| f.iter().any(|f| f == "~audioTrackOrder"));
            assert_eq!(under.premises.iter().any(order), sounds == 2, "{sounds} sounds, insert: {insert}");
        }
    }
}

/// An insert on V1 and A1 opens its gap on every sync-locked track: V2 loses a dissolve to it, and A2
/// the crossfade at its time, and what comes later moves.
#[test]
fn an_insert_rests_on_the_transitions_its_gap_deletes_on_other_tracks() {
    const SECOND: i64 = kition_media_time::TICKS_PER_SECOND;
    let mut doc = FilmDocument::create("Placement.kfilm", 64, 36).unwrap();
    let seq = doc.execute("sequence.new", json!({"width":64,"height":36,"fps":24,"video":2,"audio":2})).unwrap()["sequence"].as_u64().unwrap();
    let bars = doc.execute("item.newBarsAndTone", json!({"duration":4 * SECOND})).unwrap()["item"].clone();
    let mut clips = Vec::new();
    for at in 0..4 {
        let p = json!({"item":bars,"track":"V2","audioTrack":"A2","time":at * SECOND,"sourceIn":SECOND,"duration":SECOND});
        clips.push(doc.execute("timeline.place", p).unwrap()["clips"].clone());
    }
    for at in 1..4 {
        doc.execute("sequence.applyVideoTransition", json!({"clip":clips[at][0],"edge":"in","duration":SECOND / 4})).unwrap();
        doc.execute("sequence.applyAudioTransition", json!({"clip":clips[at][1],"edge":"in","duration":SECOND / 2})).unwrap();
    }
    let project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
    let q = project.sequence(ItemId(seq)).unwrap();
    assert_eq!((q.video_tracks[1].transitions.len(), q.audio_tracks[1].transitions.len()), (3, 3));
    let mut held = Vec::new();
    // in a clip clear of both, in the crossfade alone, and on the cut
    for time in [SECOND + SECOND / 2, SECOND + SECOND / 6, 2 * SECOND] {
        let p = json!({"item":bars,"track":"V1","time":time,"insert":true});
        let under = normalized(doc.under("timeline.place", &p).unwrap().unwrap());
        assert_eq!(under, normalized(expected(&project, seq, "timeline.place", &p, 0, false)), "{p}");
        let whole = |id: u64| under.premises.iter().any(|need| need.id == json!(id) && need.fields.is_none());
        held.push(q.all_tracks().flat_map(|track| &track.transitions).filter(|transition| whole(transition.id.0)).count());
    }
    assert_eq!(held, [0, 1, 2], "transitions deleted");
}

/// An insert at each of two markers, 0 and 3 s, opens a second on V2 each time. The first gap moves the clip
/// at 1.5 s across the second marker, which cuts it in two, and the one across that marker past it: the
/// automation rests on all of the clip it cuts, and only on where the others are.
#[test]
fn an_insert_at_each_marker_rests_on_the_clips_it_really_cuts() {
    const SECOND: i64 = kition_media_time::TICKS_PER_SECOND;
    let mut doc = FilmDocument::create("Placement.kfilm", 64, 36).unwrap();
    let seq = doc.execute("sequence.new", json!({"width":64,"height":36,"fps":24,"video":2,"audio":1})).unwrap()["sequence"].as_u64().unwrap();
    let mut bars = || doc.execute("item.newBarsAndTone", json!({"duration":SECOND})).unwrap()["item"].clone();
    let items = [bars(), bars()];
    let mut place = |time: i64, duration: i64| {
        let p = json!({"item":items[0],"track":"V2","audio":false,"time":time,"duration":duration});
        doc.execute("timeline.place", p).unwrap()["clips"][0].clone()
    };
    let (before, cut, across) = (place(SECOND / 2, SECOND / 2), place(SECOND * 3 / 2, SECOND), place(SECOND * 21 / 8, SECOND * 3 / 4));
    for time in [0, 3 * SECOND] {
        doc.execute("marker.add", json!({"time":time})).unwrap();
    }
    // a marker with a name is not one a clip goes to
    doc.execute("marker.add", json!({"time":SECOND * 3 / 4,"name":"Laugh"})).unwrap();
    let p = json!({"items":items,"ordering":"selection","placement":"unnumberedMarkers","method":"insert","overlap":0,"videoTransition":false,"audioTransition":false});
    let under = normalized(doc.under("clip.automateToSequence", &p).unwrap().unwrap());
    let project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
    assert_eq!(under, normalized(expected(&project, seq, "clip.automateToSequence", &p, 0, false)));
    for (clip, whole) in [(&before, false), (&cut, true), (&across, false)] {
        let need = under.premises.iter().find(|need| need.id == *clip).unwrap();
        assert_eq!(
            (need.fields.is_none(), need.fields.as_deref().is_some_and(|fields| fields.contains(&"start".to_owned()))),
            (whole, !whole),
            "{need:?}"
        );
    }
    let answer = doc.execute("clip.automateToSequence", p).unwrap();
    let told: Vec<_> = answer["cut"].as_array().unwrap().iter().map(|told| &told["clip"]).collect();
    assert_eq!(told, [&cut], "{answer}");
}

/// A row inserted with pictures alone opens its gap on the sound track patched for it all the same, with sync
/// lock off too: it rests on the sound it cuts there. A sound on a track that is locked, left out or not
/// patched stays whole, and is not held.
#[test]
fn an_inserted_row_of_pictures_rests_on_the_sound_it_cuts_on_its_track() {
    const SECOND: i64 = kition_media_time::TICKS_PER_SECOND;
    let mut doc = FilmDocument::create("Placement.kfilm", 64, 36).unwrap();
    let made = json!({"width":64,"height":36,"fps":24,"video":1,"audio":2});
    doc.execute("sequence.new", made).unwrap();
    let matte = doc.execute("item.newColorMatte", json!({"color":{"rgb":"#0000FF"},"duration":SECOND})).unwrap()["item"].clone();
    let voice = doc.execute("item.newBarsAndTone", json!({"duration":4 * SECOND})).unwrap()["item"].clone();
    let sounds = ["A1", "A2"].map(|track| {
        let clip = doc.execute("timeline.place", json!({"item":voice,"track":track,"time":0})).unwrap()["clips"][0].clone();
        doc.execute("timeline.setTrack", json!({"track":track,"syncLock":false})).unwrap();
        clip
    });
    doc.execute("playhead.set", json!({"time":2 * SECOND})).unwrap();
    for (locked, ignored) in [(false, false), (true, false), (false, true)] {
        doc.execute("timeline.setTrack", json!({"track":"A1","locked":locked})).unwrap();
        let p = json!({"items":[matte],"ordering":"selection","method":"insert","ignoreAudio":ignored});
        let under = doc.under("clip.automateToSequence", &p).unwrap().unwrap();
        let whole = |clip: &Value| under.premises.iter().any(|need| need.id == *clip && need.fields.is_none());
        let label = format!("locked: {locked}, left out: {ignored}");
        assert_eq!([whole(&sounds[0]), whole(&sounds[1])], [!locked && !ignored, false], "{label}");
        let answer = doc.execute("clip.automateToSequence", p).unwrap();
        let cut: Vec<_> = answer["cut"].as_array().unwrap().iter().map(|told| &told["clip"]).collect();
        assert_eq!(cut, sounds[..1].iter().filter(|_| !locked && !ignored).collect::<Vec<_>>(), "{label}");
        doc.execute("edit.undo", json!({})).unwrap();
        doc.execute("playhead.set", json!({"time":2 * SECOND})).unwrap();
    }
}

/// A row begins with a sequence whose first second is empty. Its gap opens where the sequence begins, a second
/// before its first clip, and is as long as the sequence: the row rests on what moves and is cut there, and its
/// answer tells that place.
#[test]
fn a_row_that_begins_with_a_rest_rests_on_what_its_whole_gap_changes() {
    const SECOND: i64 = kition_media_time::TICKS_PER_SECOND;
    let mut doc = FilmDocument::create("Placement.kfilm", 64, 36).unwrap();
    let made = json!({"width":64,"height":36,"fps":24,"video":1,"audio":2});
    let matte = doc.execute("item.newColorMatte", json!({"color":{"rgb":"#0000FF"},"duration":SECOND})).unwrap()["item"].clone();
    let voice = doc.execute("item.newBarsAndTone", json!({"duration":4 * SECOND})).unwrap()["item"].clone();
    let source = doc.execute("sequence.new", made.clone()).unwrap()["sequence"].clone();
    doc.execute("timeline.place", json!({"item":matte,"track":"V1","time":SECOND})).unwrap();
    doc.execute("sequence.new", made).unwrap();
    let mut sound = |track: &str, time: i64, duration: i64| {
        let p = json!({"item":voice,"track":track,"time":time,"duration":duration});
        doc.execute("timeline.place", p).unwrap()["clips"][0].clone()
    };
    let (moved, across) = (sound("A1", SECOND * 9 / 4, SECOND / 2), sound("A2", SECOND, 2 * SECOND));
    let track = doc.execute("caption.newTrack", json!({})).unwrap()["track"].clone();
    let words = json!({"track":track,"time":SECOND,"duration":2 * SECOND,"text":"Across the place"});
    let caption = doc.execute("caption.add", words).unwrap()["caption"].clone();
    doc.execute("sequence.nestSequences", json!({"on":false})).unwrap();
    doc.execute("playhead.set", json!({"time":2 * SECOND})).unwrap();
    let p = json!({"items":[source],"ordering":"selection","method":"insert"});
    let under = doc.under("clip.automateToSequence", &p).unwrap().unwrap();
    let start = |need: &Premise| need.id == moved && need.fields.as_ref().is_some_and(|fields| fields.iter().any(|name| name == "start"));
    assert!(under.premises.iter().any(start), "it moves the sound at 2.25 s");
    assert!(under.premises.iter().any(|need| need.id == across && need.fields.is_none()), "it cuts the sound across 2 s");
    let words = format!("sequence.captions[track={track}]");
    let captions = |need: &Premise| need.fields.as_ref().is_some_and(|fields| fields.contains(&words));
    assert!(under.premises.iter().any(captions), "it splits the caption across 2 s");
    let answer = doc.execute("clip.automateToSequence", p).unwrap();
    let told = answer["cut"].as_array().unwrap();
    let of = |kind: &str, id: &Value| told.iter().find(|cut| cut[kind] == *id).unwrap_or_else(|| panic!("{answer}"));
    let (cut, split) = (of("clip", &across), of("caption", &caption));
    for cut in [cut, split] {
        assert_eq!((&cut["start"], &cut["duration"]), (&json!(2 * SECOND), &json!(2 * SECOND)), "{answer}");
    }
    let project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
    let rest = kition_film_engine::project::ClipId(split["rest"].as_u64().unwrap());
    let rest = project.sequences().find_map(|item| item.as_sequence()?.find_caption(rest)).unwrap().1;
    assert_eq!((rest.start.0, rest.end().0), (4 * SECOND, 5 * SECOND));
    let at = |clip: &Value| {
        let id = kition_film_engine::project::ClipId(clip.as_u64().unwrap());
        project.sequences().find_map(|item| item.as_sequence()?.find_item(id)).unwrap().1.start.0
    };
    assert_eq!([at(&moved), at(&cut["rest"]), at(&answer["clips"][0])], [SECOND * 17 / 4, 4 * SECOND, 3 * SECOND]);
}

/// A row of a sequence with pictures on two tracks, which begins with a second of rest. Its gap opens at 2 s,
/// where the row begins, on V1, which it is patched to; the pictures on V2 go there at 3 s. With the sync lock
/// of V2 off no gap opens there: the clip across 2 s stays as it is and is not held, and only the second the
/// pictures take is. With it on, that clip is cut and held.
#[test]
fn a_row_rests_on_a_further_track_as_its_gap_opens_there_or_not() {
    const SECOND: i64 = kition_media_time::TICKS_PER_SECOND;
    let mut doc = FilmDocument::create("Placement.kfilm", 64, 36).unwrap();
    let made = json!({"width":64,"height":36,"fps":24,"video":2,"audio":1});
    let matte = doc.execute("item.newColorMatte", json!({"color":{"rgb":"#0000FF"},"duration":SECOND})).unwrap()["item"].clone();
    let source = doc.execute("sequence.new", made.clone()).unwrap()["sequence"].clone();
    for track in ["V1", "V2"] {
        doc.execute("timeline.place", json!({"item":matte,"track":track,"time":SECOND})).unwrap();
    }
    doc.execute("sequence.new", made).unwrap();
    let long = doc.execute("item.newColorMatte", json!({"color":{"rgb":"#FF0000"},"duration":4 * SECOND})).unwrap()["item"].clone();
    let [across, later] = [(SECOND, SECOND * 3 / 2), (5 * SECOND, SECOND)].map(|(time, duration)| {
        let p = json!({"item":long,"track":"V2","time":time,"duration":duration});
        doc.execute("timeline.place", p).unwrap()["clips"][0].clone()
    });
    doc.execute("sequence.nestSequences", json!({"on":false})).unwrap();
    for follows in [false, true] {
        doc.execute("timeline.setTrack", json!({"track":"V2","syncLock":follows})).unwrap();
        doc.execute("playhead.set", json!({"time":2 * SECOND})).unwrap();
        let project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
        let clip = kition_film_engine::project::ClipId(later.as_u64().unwrap());
        let track = project.sequences().find_map(|item| item.as_sequence()?.find_item(clip)).unwrap().0;
        let p = json!({"items":[source],"ordering":"selection","method":"insert"});
        let under = doc.under("clip.automateToSequence", &p).unwrap().unwrap();
        let whole = |clip: &Value| under.premises.iter().any(|need| need.id == *clip && need.fields.is_none());
        let named = |clip: &Value| under.premises.iter().any(|need| need.id == *clip);
        assert_eq!([whole(&across), named(&across), named(&later)], [follows; 3], "sync lock: {follows}");
        let times: Vec<_> = under
            .within
            .iter()
            .filter(|window| window.parent == json!(track.0))
            .map(|window| window.time.as_ref().map(|time| (time.from.clone(), time.to.clone())).unwrap())
            .collect();
        let window = if follows { (2 * SECOND, 2 * SECOND + 1) } else { (3 * SECOND, 4 * SECOND) };
        assert_eq!(times, [(json!(window.0.to_string()), json!(window.1.to_string()))], "sync lock: {follows}");
        let v2 = |under: &Under, name: &str| {
            let has =
                |need: &Premise| need.id == json!(track.0) && need.fields.as_ref().is_some_and(|fields| fields.iter().any(|field| field == name));
            under.premises.iter().any(has)
        };
        assert_eq!([v2(&under, "props.locked"), v2(&under, "~editEdges")], [true, false], "its lock, and not where all its clips are");
        if !follows {
            // Another clip comes to V2 after the row: what the call rests on there is as it was. One that comes
            // where the pictures go sends them to a new track, and where the clips of V2 are is held then.
            let place = |doc: &mut FilmDocument, time: i64| {
                doc.execute("timeline.place", json!({"item":matte,"track":"V2","time":time})).unwrap();
                doc.execute("playhead.set", json!({"time":2 * SECOND})).unwrap();
            };
            place(&mut doc, 8 * SECOND);
            assert_eq!(normalized(doc.under("clip.automateToSequence", &p).unwrap().unwrap()), normalized(under.clone()));
            doc.execute("edit.undo", json!({})).unwrap();
            place(&mut doc, 3 * SECOND);
            let past = doc.under("clip.automateToSequence", &p).unwrap().unwrap();
            assert!(v2(&past, "~editEdges") && v2(&past, "props.locked") && !past.within.iter().any(|window| window.parent == json!(track.0)));
            doc.execute("edit.undo", json!({})).unwrap();
            doc.execute("playhead.set", json!({"time":2 * SECOND})).unwrap();
        }
        let answer = doc.execute("clip.automateToSequence", p).unwrap();
        let cut: Vec<_> = answer["cut"].as_array().unwrap().iter().map(|told| &told["clip"]).collect();
        assert_eq!(cut, [&across].into_iter().filter(|_| follows).collect::<Vec<_>>(), "{answer}");
        doc.execute("edit.undo", json!({})).unwrap();
    }
}
