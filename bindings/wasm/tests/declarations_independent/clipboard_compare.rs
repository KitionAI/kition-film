//! commands.rs (build: edit.delete to edit.label, paste to nest); edit/lib.rs (overwrite to razor, delete_items to ripple_delete_items).
//! Clipboard layout is ordinal. Copy consumes the frame rate, optional
//! markers and the transitions whose every end is copied; paste consumes source existence, destination intervals and locks.
use super::{attributes_replace_compare::operands, sync_compare::normalized};
use kition_film_engine::project::{ItemId, Project};
use kition_film_kit::FilmDocument;
use kition_kit::{KitDocument, Premise, TimeSpan, Under, Within};
use serde_json::{Value, json};

pub const PATHS: &[(&str, &str)] = &[
    ("edit.copy", "copy"),
    ("edit.cut", "copy"),
    ("edit.paste", "clipboard"),
    ("edit.pasteInsert", "clipboard"),
    ("edit.delete", "clips"),
    ("edit.rippleDelete", "clips"),
    ("edit.delete", "captions"),
    ("edit.rippleDelete", "captions"),
];
pub fn compared_path(command: &str, path: &str) -> bool {
    PATHS.contains(&(command, path))
}
pub fn more(command: &str) -> Vec<&'static str> {
    let mut out = vec!["coarse-mode-state", "coarse-selection-state"];
    if command.contains("aste") {
        out.extend(["whole-paste-boundary-material", "whole-paste-lane-order"]);
    }
    if command.contains("ripple") {
        out.extend(["whole-delete-geometry", "whole-delete-transition-list"]);
    }
    if command == "edit.cut" || command == "edit.delete" {
        out.push("whole-delete-transition-list");
    }
    out
}
fn leaf(id: Value, fields: impl IntoIterator<Item = impl Into<String>>) -> Premise {
    Premise::on(id).fields(fields).positions(Vec::<String>::new())
}
fn expected(project: &Project, sequence: u64, command: &str, selected: &[u64], linked: bool, markers: bool, captions: bool, at: i64) -> Under {
    let q = project.sequence(ItemId(sequence)).unwrap();
    let at = q.settings.frame_rate.snap(kition_media_time::Tick(at)).0;
    let mut want = Under::default();
    if captions {
        want.premises.push(leaf(json!(sequence), ["sequence.captionTracks", "sequence.captions"]));
        return want;
    }
    let copy = matches!(command, "edit.copy" | "edit.cut");
    let paste = command.contains("paste");
    let ripple = matches!(command, "edit.rippleDelete" | "edit.pasteInsert");
    if paste {
        want.premises.push(leaf(json!(sequence), ["sequence.settings.settings.frameRate", "~videoTrackOrder", "~audioTrackOrder"]));
        if markers {
            want.premises.push(leaf(json!(sequence), ["sequence.markers"]));
        }
        let copied: Vec<_> = q.all_tracks().flat_map(|track| &track.items).filter(|clip| selected.contains(&clip.id.0)).collect();
        let first = copied.iter().map(|clip| clip.start.0).min().unwrap();
        let last = copied.iter().map(|clip| clip.end().0).max().unwrap();
        for clip in &copied {
            want.premises.push(leaf(json!(clip.item.0), Vec::<String>::new()));
        }
        for track in q.all_tracks() {
            let member = track.items.iter().any(|clip| selected.contains(&clip.id.0));
            if !member && !ripple {
                continue;
            }
            want.premises.push(leaf(json!(track.id.0), if ripple { vec!["props.locked", "props.syncLock"] } else { vec!["props.locked"] }));
            if !member && (track.locked || !track.sync_lock) {
                continue;
            }
            let end = if ripple { i64::MAX } else { at + last - first };
            let from = track.items.partition_point(|clip| clip.end().0 <= at);
            let to = track.items.partition_point(|clip| clip.start.0 < end).max(from);
            want.within.push(Within {
                parent: json!(track.id.0),
                field: "clips".into(),
                from,
                to,
                time: Some(TimeSpan {
                    from: json!(at.to_string()),
                    to: json!(end.to_string()),
                    start: "start".into(),
                    duration: Some("duration".into()),
                    ..Default::default()
                }),
            });
            want.premises.push(leaf(json!(track.id.0), ["transitions"]));
            for clip in &track.items[from..to] {
                if !ripple || clip.start.0 < at {
                    want.premises.push(Premise::on(json!(clip.id.0)));
                } else {
                    want.premises.push(leaf(json!(clip.id.0), ["start", "~assignedStart"]).positions(["start"]));
                }
            }
        }
        if ripple {
            want.premises.push(leaf(json!(sequence), ["sequence.captionTracks", "sequence.captions"]));
        }
        return want;
    }
    if command == "edit.rippleDelete" {
        super::placement_compare::caption_inputs(q, sequence, &mut want);
    }
    let ids = if paste { selected.to_vec() } else { operands(q, selected, linked, &mut want) };
    let first = q.all_tracks().flat_map(|track| &track.items).filter(|clip| ids.contains(&clip.id.0)).map(|clip| clip.start).min();
    if copy || paste {
        want.premises.push(leaf(json!(sequence), ["sequence.settings.settings.frameRate"]));
    }
    if markers && command != "edit.delete" {
        want.premises.push(leaf(json!(sequence), ["sequence.markers"]));
    }
    if paste {
        want.premises.push(leaf(json!(sequence), ["~videoTrackOrder", "~audioTrackOrder"]));
    }
    for (tracks, position) in [(&q.video_tracks, "sequence.videoTracks"), (&q.audio_tracks, "sequence.audioTracks")] {
        for track in tracks {
            let member = track.items.iter().any(|clip| ids.contains(&clip.id.0));
            if copy && member {
                want.premises.push(leaf(json!(track.id.0), Vec::<String>::new()).positions([position]));
            }
            if (command != "edit.copy" && member) || ripple {
                want.premises.push(leaf(json!(track.id.0), if ripple { vec!["props.locked", "props.syncLock"] } else { vec!["props.locked"] }));
            }
            if ripple || paste && member {
                want.premises.push(leaf(json!(track.id.0), ["~clipOrder", "transitions"]));
            } else if matches!(command, "edit.delete" | "edit.cut") && member && !track.locked {
                want.premises.push(leaf(json!(track.id.0), ["transitions"]));
            }
            // commands.rs (copy_selection): a transition goes along when no clip it joins stays behind.
            // It is read off every track with a copied clip, a locked one too: only delete_items
            // skips those, after the copy.
            if copy && member {
                want.premises.push(leaf(json!(track.id.0), ["transitions"]));
                let taken = |end: Option<kition_film_engine::project::ClipId>| end.is_none_or(|clip| ids.contains(&clip.0));
                for transition in track.transitions.iter().filter(|t| (t.from.is_some() || t.to.is_some()) && taken(t.from) && taken(t.to)) {
                    want.premises.push(Premise::on(json!(transition.id.0)));
                }
            }
            for clip in &track.items {
                if ids.contains(&clip.id.0) && (copy || !track.locked) {
                    want.premises.push(Premise::on(json!(clip.id.0)));
                } else if ids.contains(&clip.id.0) {
                    want.premises.push(leaf(json!(clip.id.0), Vec::<String>::new()));
                } else if ripple {
                    let assigned = !track.locked && (member || track.sync_lock) && first.is_some_and(|first| clip.start >= first);
                    want.premises.push(
                        leaf(json!(clip.id.0), if assigned { vec!["start", "~assignedStart"] } else { vec![] }).positions(["start", "duration"]),
                    );
                }
                if paste && ids.contains(&clip.id.0) {
                    want.premises.push(leaf(json!(clip.item.0), Vec::<String>::new()));
                }
            }
        }
    }
    if command == "edit.pasteInsert" {
        want.premises.push(leaf(json!(sequence), ["sequence.captionTracks", "sequence.captions"]));
    }
    want
}

#[test]
fn clipboard_paths_compare_links_locks_rates_track_ordinals_captions_and_markers() {
    for linked in [false, true] {
        let mut doc = FilmDocument::create("Edit.kfilm", 64, 36).unwrap();
        let sequence = doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap();
        let source = doc.execute("item.newBarsAndTone", json!({"duration":508032000000_i64})).unwrap()["item"].clone();
        let clips: Vec<u64> = doc.execute("timeline.place", json!({"item":source,"track":"V1","audioTrack":"A1","time":0})).unwrap()["clips"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_u64)
            .collect();
        doc.execute("timeline.place", json!({"item":source,"track":"V1","audioTrack":"A1","time":1_016_064_000_000i64})).unwrap();
        doc.execute("caption.newTrack", json!({})).unwrap();
        let caption = doc.execute("caption.add", json!({"time":0,"text":"Caption","duration":254016000000_i64})).unwrap()["caption"].clone();
        doc.execute("sequence.linkedSelection", json!({"on":linked})).unwrap();
        for locked in [false, true] {
            doc.execute("timeline.setTrack", json!({"track":"V1","locked":locked})).unwrap();
            let project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
            for markers in [false, true] {
                doc.execute("marker.copyPasteIncludesSequenceMarkers", json!({"on":markers})).unwrap();
                doc.execute("marker.rippleSequenceMarkers", json!({"on":markers})).unwrap();
                for selected in [vec![clips[0]], clips.clone()] {
                    doc.execute("timeline.select", json!({"clips":selected,"linked":false})).unwrap();
                    doc.execute("edit.copy", json!({})).unwrap();
                    let copied = if linked { clips.clone() } else { selected.clone() };
                    for &(command, path) in PATHS {
                        if path == "captions" {
                            continue;
                        }
                        assert!(compared_path(command, path));
                        let params = if matches!(command, "edit.delete" | "edit.rippleDelete") { json!({"clips":selected}) } else { json!({}) };
                        for at in [0, 254_016_000_000i64, 1_270_080_000_000i64] {
                            doc.execute("playhead.set", json!({"time":at})).unwrap();
                            assert_eq!(
                                normalized(doc.under(command, &params).unwrap().unwrap_or_default()),
                                normalized(expected(
                                    &project,
                                    sequence,
                                    command,
                                    if command.contains("paste") { &copied } else { &selected },
                                    linked,
                                    markers,
                                    false,
                                    at
                                )),
                                "{command}/{selected:?}/{locked}/{linked}/{markers}/{at}"
                            );
                        }
                    }
                }
            }
            doc.execute("timeline.select", json!({"clips":[],"linked":false})).unwrap();
            doc.execute("caption.select", json!({"captions":[caption]})).unwrap();
            for command in ["edit.delete", "edit.rippleDelete"] {
                assert!(compared_path(command, "captions"));
                assert_eq!(
                    normalized(doc.under(command, &json!({})).unwrap().unwrap_or_default()),
                    normalized(expected(&project, sequence, command, &[], linked, false, true, 0)),
                    "{command}/captions"
                );
            }
        }
    }
}

/// Three pictures that touch, each with its linked sound: a fade at the first one's start, a dissolve on
/// each cut, and the same fade and first dissolve on the sound's track.
#[test]
fn clipboard_paths_compare_the_transitions_that_go_along_with_the_clips() {
    const SECOND: i64 = kition_media_time::TICKS_PER_SECOND;
    for linked in [false, true] {
        let mut doc = FilmDocument::create("Edit.kfilm", 64, 36).unwrap();
        let sequence = doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap();
        let source = doc.execute("item.newBarsAndTone", json!({"duration":20 * SECOND})).unwrap()["item"].clone();
        for (time, from) in [(0, 2), (2, 6), (4, 10)] {
            let place = json!({"item":source,"track":"V1","audioTrack":"A1","time":time * SECOND,"sourceIn":from * SECOND,"duration":2 * SECOND});
            doc.execute("timeline.place", place).unwrap();
        }
        let project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
        let q = project.sequence(ItemId(sequence)).unwrap();
        let [picture, sound] = [&q.video_tracks[0], &q.audio_tracks[0]].map(|track| track.items.iter().map(|clip| clip.id.0).collect::<Vec<_>>());
        for (command, clip, edge) in [
            ("sequence.applyVideoTransition", picture[0], "in"),
            ("sequence.applyVideoTransition", picture[0], "out"),
            ("sequence.applyVideoTransition", picture[2], "in"),
            ("sequence.applyAudioTransition", sound[0], "in"),
            ("sequence.applyAudioTransition", sound[0], "out"),
        ] {
            doc.execute(command, json!({"clip":clip,"edge":edge,"duration":SECOND / 2})).unwrap();
        }
        doc.execute("sequence.linkedSelection", json!({"on":linked})).unwrap();
        doc.execute("marker.copyPasteIncludesSequenceMarkers", json!({"on":false})).unwrap();
        doc.execute("marker.rippleSequenceMarkers", json!({"on":false})).unwrap();
        // The sound is the picture's linked partner: locked, it is copied and not cut.
        for locked in [false, true] {
            doc.execute("timeline.setTrack", json!({"track":"A1","locked":locked})).unwrap();
            let project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
            let q = project.sequence(ItemId(sequence)).unwrap();
            let on = |track: &kition_film_engine::project::Track| track.transitions.iter().map(|x| x.id.0).collect::<Vec<_>>();
            let (video, audio) = (on(&q.video_tracks[0]), on(&q.audio_tracks[0]));
            assert_eq!((video.len(), audio.len()), (3, 2), "the fade and the dissolves");
            // The selected pictures, and how many of each track's transitions go along: the fade is the
            // first, the dissolves follow; one with an end that is not copied stays.
            for (selected, along) in [(0..1, 0..1), (0..2, 0..2), (1..2, 0..0), (1..3, 2..3), (0..3, 0..3)] {
                let base = picture[selected.clone()].to_vec();
                doc.execute("timeline.select", json!({"clips":base,"linked":false})).unwrap();
                doc.execute("edit.copy", json!({})).unwrap();
                let copied = if linked { [&picture[selected.clone()], &sound[selected.clone()]].concat() } else { base.clone() };
                let mut taken = video[along.clone()].to_vec();
                if linked {
                    taken.extend(&audio[along.start.min(audio.len())..along.end.min(audio.len())]);
                }
                taken.sort_unstable();
                for &(command, path) in PATHS.iter().filter(|(_, path)| *path != "captions") {
                    let params = if matches!(command, "edit.delete" | "edit.rippleDelete") { json!({"clips":base}) } else { json!({}) };
                    for at in [0, 3 * SECOND, 10 * SECOND] {
                        doc.execute("playhead.set", json!({"time":at})).unwrap();
                        let held = normalized(doc.under(command, &params).unwrap().unwrap_or_default());
                        let clips = if command.contains("paste") { &copied } else { &base };
                        assert_eq!(
                            held,
                            normalized(expected(&project, sequence, command, clips, linked, false, false, at)),
                            "{command}/{selected:?}/{locked}/{linked}/{at}"
                        );
                        if path == "copy" {
                            let whole = |id: &u64| held.premises.contains(&Premise::on(json!(id)));
                            let held: Vec<_> = video.iter().chain(&audio).copied().filter(whole).collect();
                            assert_eq!(held, taken, "{command}/{selected:?}/{locked}/{linked}: the transitions copied");
                        }
                    }
                }
            }
        }
    }
}
