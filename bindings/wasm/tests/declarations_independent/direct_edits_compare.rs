//! commands.rs (build: clip.speedDuration to clip.group, build: timeline.razor to effect.setParam); edit/lib.rs (clamp_trim to set_speed_group).
//! Direct edits
//! consume the named or implicit recipients, source limits and adjacent/ripple
//! geometry. A selection is an operand list even when the playhead is elsewhere.
use super::{attributes_replace_compare::operands, sync_compare::normalized, trim_edits_compare::source_limits};
use kition_film_engine::project::{ClipId, ItemId, Project};
use kition_film_kit::FilmDocument;
use kition_kit::{KitDocument, Premise, TimeSpan, Under, Within};
use kition_media_time::Tick;
use serde_json::{Value, json};
pub const PATHS: &[(&str, &str)] =
    &[("clip.speedDuration", "speed"), ("timeline.trim", "regular/ripple"), ("timeline.roll", "adjacent"), ("timeline.slide", "slide")];
pub fn compared_path(command: &str, path: &str) -> bool {
    PATHS.contains(&(command, path))
}
pub fn more(command: &str) -> Vec<&'static str> {
    let mut out = vec!["coarse-selection-state", "coarse-mode-state", "whole-direct-edit-target", "whole-direct-edit-source-limits"];
    if matches!(command, "timeline.roll" | "timeline.slide") {
        out.push("whole-direct-edit-transition-list");
    } else {
        out.push("whole-direct-edit-neighbour-positions");
    }
    out
}
fn leaf(id: u64, fields: &[&str]) -> Premise {
    Premise::on(json!(id)).fields(fields.iter().copied()).positions(Vec::<String>::new())
}
fn expected(project: &Project, seq: u64, command: &str, selected: &[u64], linked: bool, markers: bool, p: &Value) -> Under {
    let q = project.sequence(ItemId(seq)).unwrap();
    let mut want = Under::default();
    let roll = command == "timeline.roll";
    let slide = command == "timeline.slide";
    let base = if roll {
        [p["left"].as_u64().unwrap(), p["right"].as_u64().unwrap()].to_vec()
    } else {
        p.get("clips")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_u64).collect::<Vec<_>>())
            .unwrap_or_else(|| p.get("clip").and_then(Value::as_u64).map(|id| vec![id]).unwrap_or_else(|| selected.to_vec()))
    };
    let ids = if roll { base.clone() } else { operands(q, &base, linked, &mut want) };
    want.premises.push(leaf(seq, &["sequence.settings.settings.frameRate"]));
    let mut bounded = ids.clone();
    if slide {
        for id in &ids {
            let (owner, _) = q.find_item(ClipId(*id)).unwrap();
            let track = q.track(owner).unwrap();
            let index = track.items.iter().position(|clip| clip.id.0 == *id).unwrap();
            for clip in index.checked_sub(1).and_then(|i| track.items.get(i)).into_iter().chain(track.items.get(index + 1)) {
                bounded.push(clip.id.0);
                if !ids.contains(&clip.id.0) {
                    want.premises.push(Premise::on(json!(clip.id.0)));
                }
            }
        }
    }
    for id in bounded {
        source_limits(project, q.find_item(ClipId(id)).unwrap().1.item, &mut want);
    }
    if roll || slide {
        for track in q.all_tracks().filter(|track| track.items.iter().any(|clip| ids.contains(&clip.id.0))) {
            want.premises.push(leaf(track.id.0, &["transitions"]));
        }
        if slide && linked {
            want.premises.extend(base.iter().map(|id| Premise::on(json!(id))));
        }
        return want;
    }
    want.premises.extend(ids.iter().map(|id| Premise::on(json!(id))));
    let Some(first) = ids.iter().filter_map(|id| q.find_item(ClipId(*id))).map(|(_, clip)| clip.start.0).min() else { return want };
    let ripple = if command == "timeline.trim" { p["mode"] == "ripple" } else { p["ripple"] == true };
    let mut affected = Vec::new();
    for track in q.all_tracks() {
        let member = track.items.iter().any(|clip| ids.contains(&clip.id.0));
        if !member && (!ripple || track.locked || !track.sync_lock) {
            continue;
        }
        let mut at = first.saturating_sub(1).max(0);
        let mut end = Tick::MAX.0;
        let mut from = track.items.iter().take_while(|clip| clip.end().0 <= at).count();
        let mut to = track.items.len();
        if !ripple {
            let head = track.items.iter().position(|clip| ids.contains(&clip.id.0)).unwrap();
            from = from.min(head.saturating_sub(1));
            at = at.min(track.items[from].start.0);
            let tail = track.items.iter().rposition(|clip| ids.contains(&clip.id.0)).unwrap();
            to = to.min(tail + 2);
            end = track.items[to - 1].end().0;
        }
        for clip in &track.items[from..to] {
            want.objects.push(json!(clip.id.0));
            affected.push(clip.id);
            if !ids.contains(&clip.id.0) {
                want.premises.push(Premise::on(json!(clip.id.0)).fields(["link"]));
            }
        }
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
    }
    for track in q.all_tracks() {
        want.premises.push(leaf(track.id.0, &["props.locked", "props.syncLock"]));
        want.premises.extend(
            track
                .transitions
                .iter()
                .filter(|transition| {
                    transition.from.is_some_and(|id| affected.contains(&id)) || transition.to.is_some_and(|id| affected.contains(&id))
                })
                .map(|transition| Premise::on(json!(transition.id.0))),
        );
    }
    if command == "timeline.trim" && ripple {
        super::placement_compare::caption_inputs(q, seq, &mut want);
    }
    if command == "timeline.trim" && markers {
        want.premises.push(leaf(seq, &["sequence.markers"]));
    }
    want
}
#[test]
fn direct_edits_compare_implicit_operands_links_source_bounds_neighbours_and_ripple_windows() {
    let mut doc = FilmDocument::create("Direct.kfilm", 64, 36).unwrap();
    let seq = doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap();
    let item = doc.execute("item.newBarsAndTone", json!({"duration":1524096000000_i64})).unwrap()["item"].clone();
    let first = doc.execute("timeline.place", json!({"item":item,"track":"V1","time":0})).unwrap()["clips"][0].as_u64().unwrap();
    let second = doc.execute("timeline.razor", json!({"clip":first,"time":254_016_000_000i64})).unwrap()["clips"][0].as_u64().unwrap();
    let third = doc.execute("timeline.razor", json!({"clip":second,"time":2*254_016_000_000i64})).unwrap()["clips"][0].as_u64().unwrap();
    let project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
    for linked in [false, true] {
        doc.execute("sequence.linkedSelection", json!({"on":linked})).unwrap();
        for markers in [false, true] {
            doc.execute("marker.rippleSequenceMarkers", json!({"on":markers})).unwrap();
            for selected in [vec![second], vec![third], vec![second, third]] {
                doc.execute("timeline.select", json!({"clips":selected,"linked":false})).unwrap();
                for command in ["clip.speedDuration", "timeline.trim", "timeline.roll", "timeline.slide"] {
                    for ripple in [false, true] {
                        for explicit in [false, true] {
                            // commands.rs (build: timeline.trim, build: timeline.slide) require one named clip; only
                            // Speed/Duration falls back to the selection.
                            if !explicit && matches!(command, "timeline.trim" | "timeline.slide") {
                                continue;
                            }
                            let mut p = match command {
                                "clip.speedDuration" => json!({"speed":0.012,"ripple":ripple}),
                                "timeline.trim" => json!({"edge":"in","delta":254_016_000,"mode":if ripple{"ripple"}else{"regular"}}),
                                "timeline.roll" => json!({"left":first,"right":second,"delta":254_016_000}),
                                _ => json!({"delta":254_016_000}),
                            };
                            if explicit && command != "timeline.roll" {
                                if command == "clip.speedDuration" {
                                    p["clips"] = json!(selected);
                                } else {
                                    p["clip"] = json!(selected[0]);
                                }
                            }
                            assert_eq!(
                                normalized(doc.under(command, &p).unwrap().unwrap_or_default()),
                                normalized(expected(&project, seq, command, &selected, linked, markers, &p)),
                                "{command}/{p}/{selected:?}/{linked}/{markers}"
                            );
                        }
                    }
                }
            }
        }
    }
}

/// A caption track that follows sync, a locked one and one that does not follow it, each with a caption after
/// the clip: a ripple trim rests on the state of all three and on the captions of the first alone, which are the
/// ones it moves. A speed change moves none of them, and rests on none.
#[test]
fn a_ripple_trim_rests_on_the_captions_it_moves_and_on_the_state_of_every_caption_track() {
    const SECOND: i64 = 254_016_000_000;
    let mut doc = FilmDocument::create("Direct.kfilm", 64, 36).unwrap();
    let made = json!({"width":64,"height":36,"fps":24,"video":1,"audio":1});
    let seq = doc.execute("sequence.new", made).unwrap()["sequence"].as_u64().unwrap();
    let item = doc.execute("item.newBarsAndTone", json!({"duration":6 * SECOND})).unwrap()["item"].clone();
    let placed = doc.execute("timeline.place", json!({"item":item,"track":"V1","audioTrack":"A1","time":0})).unwrap();
    let clip = placed["clips"][0].as_u64().unwrap();
    doc.execute("sequence.linkedSelection", json!({"on":true})).unwrap();
    doc.execute("marker.rippleSequenceMarkers", json!({"on":false})).unwrap();
    doc.execute("timeline.razor", json!({"clip":clip,"time":2 * SECOND})).unwrap();
    let mut tracks = Vec::new();
    for (name, state) in [("Follows", json!({})), ("Locked", json!({"locked":true})), ("Free", json!({"syncLock":false}))] {
        let track = doc.execute("caption.newTrack", json!({"name":name})).unwrap()["track"].as_u64().unwrap();
        for (at, text) in [(0, "over"), (3, "after")] {
            doc.execute("caption.add", json!({"track":track,"time":at * SECOND,"duration":SECOND,"text":text})).unwrap();
        }
        let mut set = state;
        set["track"] = json!(track);
        doc.execute("caption.setTrack", set).unwrap();
        tracks.push(track);
    }
    let captions = |doc: &FilmDocument| -> Vec<Vec<(i64, i64)>> {
        let project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
        let q = project.sequence(ItemId(seq)).unwrap();
        q.caption_tracks.iter().map(|track| track.captions.iter().map(|c| (c.start.0, c.duration.0)).collect()).collect()
    };
    let there = vec![vec![(0, SECOND), (3 * SECOND, SECOND)]; 3];
    assert_eq!(captions(&doc), there);
    let project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
    for (command, ripple, p) in [
        ("clip.speedDuration", true, json!({"clips":[clip],"speed":0.5,"ripple":true})),
        ("clip.speedDuration", false, json!({"clips":[clip],"speed":2.0,"ripple":false})),
        ("timeline.trim", true, json!({"clip":clip,"edge":"out","delta":-SECOND,"mode":"ripple"})),
        ("timeline.trim", false, json!({"clip":clip,"edge":"out","delta":-SECOND,"mode":"regular"})),
    ] {
        let under = doc.under(command, &p).unwrap().unwrap();
        assert_eq!(normalized(under.clone()), normalized(expected(&project, seq, command, &[], true, false, &p)), "{command}/{ripple}");
        let named =
            |field: String| under.premises.iter().any(|need| need.id == json!(seq) && need.fields.as_ref().is_some_and(|f| f.contains(&field)));
        let moves = ripple && command == "timeline.trim";
        for (at, track) in tracks.iter().enumerate() {
            assert_eq!(named(format!("sequence.captionTracks[id={track}].locked")), moves, "{command}/{ripple}: the lock of C{}", at + 1);
            assert_eq!(named(format!("sequence.captionTracks[id={track}].syncLock")), moves, "{command}/{ripple}: the sync lock of C{}", at + 1);
            assert_eq!(named(format!("sequence.captions[track={track}]")), moves && at == 0, "{command}/{ripple}: the captions of C{}", at + 1);
        }
        assert_eq!(named("~captionTrackOrder".to_owned()), moves, "{command}/{ripple}");
        doc.execute(command, p).unwrap();
        let mut want = there.clone();
        // the shorter clip closes one second before the later caption
        if moves {
            want[0] = vec![(0, SECOND), (2 * SECOND, SECOND)];
        }
        assert_eq!(captions(&doc), want, "{command}/{ripple}");
        doc.execute("edit.undo", json!({})).unwrap();
        assert_eq!(captions(&doc), there, "{command}/{ripple}: undone");
    }
}
