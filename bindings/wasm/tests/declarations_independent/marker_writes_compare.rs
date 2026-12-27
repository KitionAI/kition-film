//! commands.rs (build: marker.markSelection to playhead.stepForward5); sequence_tools.rs (add_range_marker to filter_colors);
//! source_monitor.rs (route: marker.edit); clip_ops.rs (source_view).
//! Re-read for marker.edit's `time` (a sequence marker moved along the ruler): the
//! marker's new start is checked against its duration (its end must stay in range) and
//! the markers are kept in time order, so the whole marker is held, as for a new
//! duration; the Source route refuses `time` before reading anything.
use super::sync_compare::normalized;
use kition_film_engine::project::{ItemId, ItemKind};
use kition_film_kit::FilmDocument;
use kition_kit::{KitDocument, Premise, TimeSpan, Under, Within};
use kition_media_time::Tick;
use serde_json::json;

pub const PATHS: &[(&str, &str)] = &[
    ("marker.markClip", "point"),
    ("marker.markSelection", "selection"),
    ("marker.add", "program"),
    ("marker.clearCurrent", "program"),
    ("marker.clearAll", "program"),
    ("marker.edit", "program"),
    ("marker.addRange", "point"),
    ("marker.addRangeInOut", "marked range"),
    ("marker.addChapter", "point"),
    ("marker.addFlashCue", "point"),
    ("marker.goNext", "target=source"),
    ("marker.goPrev", "target=source"),
    ("marker.add", "target=source"),
    ("marker.edit", "target=source"),
    ("marker.clearCurrent", "target=source"),
    ("marker.clearAll", "target=source"),
    ("timeline.setTargeting", "target"),
];

pub fn compared_path(command: &str, path: &str) -> bool {
    let hash = |s: &str| s.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3));
    PATHS.contains(&(command, path))
        && hash(include_str!("../../../../crates/engine/engine/src/commands.rs")) == 0x41c7eed3c33ee950
        && hash(include_str!("../../../../crates/engine/engine/src/sequence_tools.rs")) == 0x77b66bc442158eee
        && hash(include_str!("../../../../crates/engine/engine/src/source_monitor.rs")) == 0x0fc4940fc3c89936
        && hash(include_str!("../../../../crates/engine/engine/src/clip_ops.rs")) == 0xc0728ebc54c904f1
}

pub fn more(command: &str, path: &str) -> Vec<&'static str> {
    if command == "timeline.setTargeting" {
        return vec!["coarse-active-state"];
    }
    if path == "target=source" {
        let mut out = vec!["source-only-part", "coarse-active-state", "coarse-mode-state", "coarse-time-state", "coarse-source-route"];
        if command != "marker.add" {
            out.push("whole-source-marker-list");
        }
        return out;
    }
    if matches!(command, "marker.clearCurrent" | "marker.clearAll") {
        return vec!["coarse-time-state", "coarse-mode-state", "coarse-active-state"];
    }
    let mut out = vec!["coarse-time-state", "coarse-mode-state", "coarse-active-state"];
    if command == "marker.markSelection" {
        out.extend(["coarse-selection-state", "unconsumed-program-material"]);
    } else if command == "marker.markClip" {
        out.push("unconsumed-program-material");
    } else if command == "marker.edit" {
        out.extend(["whole-duration-marker", "whole-moved-marker"]);
    }
    out
}

#[test]
fn private_source_tick_facts_keep_exact_values_and_honor_requested_names() {
    let mut doc = FilmDocument::create("Edit.kfilm", 64, 36).unwrap();
    // A time past ±2^53 ticks (about 9.85 hours) is refused (owner, 2026-12-08), naming the
    // parameter and the limit; nothing is made.
    let items = |doc: &mut FilmDocument| kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project.items.len();
    let before = items(&mut doc);
    let refused = doc.execute("item.newColorMatte", json!({"duration":15_240_960_000_000_000_i64})).unwrap_err().to_string();
    assert!(refused.contains("`duration`") && refused.contains("9007199254740992"), "{refused}");
    assert_eq!(items(&mut doc), before, "nothing was made");
    // A long source within the range keeps its exact tick.
    let source = doc.execute("item.newColorMatte", json!({"duration":8890560000000000_i64})).unwrap()["item"].as_u64().unwrap();
    let project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
    let duration = project.item(ItemId(source)).unwrap().as_media().unwrap().duration().0;
    assert_eq!(duration, 35_000 * 254_016_000_000);
    for id in [json!(source), json!(source.to_string())] {
        let facts = doc.derived(&[id], &["sourceEnd".into()]).unwrap();
        assert_eq!(facts.len(), 1);
        assert_eq!(facts[0].id, source);
        assert_eq!(facts[0].values, serde_json::Map::from_iter([("sourceEnd".into(), json!(duration.to_string()))]));
    }
}

fn leaf(id: u64, fields: impl IntoIterator<Item = impl Into<String>>) -> Premise {
    Premise::on(json!(id)).fields(fields).positions(Vec::<String>::new())
}

#[test]
fn marked_range_holds_all_four_split_points() {
    let mut doc = FilmDocument::create("Edit.kfilm", 64, 36).unwrap();
    let seq = doc.inspect().unwrap()["sequence"]["id"].clone();
    let item = doc.execute("item.newColorMatte", json!({})).unwrap()["item"].clone();
    let clip = doc.execute("timeline.place", json!({"item":item,"track":"V1","time":0})).unwrap()["clips"][0].clone();
    doc.execute("marker.markSplitAudioIn", json!({"frame":2})).unwrap();
    doc.execute("playhead.set", json!({"frame":0})).unwrap();
    doc.execute("timeline.select", json!({"clips":[clip]})).unwrap();
    for command in ["marker.markClip", "marker.markSelection"] {
        let under = normalized(doc.under(command, &json!({})).unwrap().unwrap());
        let fields = under.premises.iter().find(|p| p.id == seq).unwrap().fields.as_ref().unwrap();
        for point in ["audioIn", "audioOut", "videoIn", "videoOut"] {
            assert!(fields.contains(&format!("sequence.settings.split.{point}")), "{command} did not guard {point}");
        }
    }
}

#[test]
fn program_marker_writes_compare_times_ranges_presence_and_assignment_inputs() {
    const SECOND: i64 = 254_016_000_000;
    let mut doc = FilmDocument::create("Edit.kfilm", 64, 36).unwrap();
    let sequence = doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap();
    let item = doc.execute("item.newColorMatte", json!({"duration":1016064000000_i64})).unwrap()["item"].clone();
    let clip = doc.execute("timeline.place", json!({"item":item,"track":"V1","time":0})).unwrap()["clips"][0].as_u64().unwrap();
    let marker = doc.execute("marker.add", json!({"time":SECOND})).unwrap()["marker"].as_u64().unwrap();
    doc.execute("marker.markIn", json!({"time":0})).unwrap();
    doc.execute("marker.markOut", json!({"time":2*SECOND})).unwrap();
    doc.execute("timeline.select", json!({"clips":[clip]})).unwrap();
    let project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
    let q = project.sequence(ItemId(sequence)).unwrap();
    for &(command, path) in PATHS.iter().filter(|(_, path)| *path != "target=source" && *path != "target") {
        assert!(compared_path(command, path));
        for time in [0, SECOND, 5 * SECOND] {
            doc.execute("playhead.set", json!({"time":time})).unwrap();
            let at = doc.inspect().unwrap()["playhead"].as_i64().unwrap();
            for params in [json!({}), json!({"time":0}), json!({"frame":12}), json!({"time":381024000000_i64}), json!({"timecode":"00:00:01:00"})] {
                for patch in [
                    json!({}),
                    json!({"name":"Assigned","comment":"Text","color":"rose"}),
                    json!({"duration":127_135_008_000i64}),
                    json!({"duration":127008000000_i64}),
                    json!({"duration":SECOND}),
                ] {
                    let mut p = params.clone();
                    p.as_object_mut().unwrap().extend(patch.as_object().unwrap().clone());
                    p["marker"] = json!(marker);
                    let spec = doc.commands().into_iter().find(|spec| spec.id == command).unwrap();
                    p.as_object_mut().unwrap().retain(|key, _| spec.schema.as_ref().is_some_and(|schema| schema.get(key).is_some()));
                    let mut want = Under::default();
                    let add = matches!(command, "marker.add" | "marker.addRange" | "marker.addChapter" | "marker.addFlashCue");
                    if !matches!(command, "marker.clearCurrent" | "marker.clearAll" | "marker.edit") {
                        let start = if command == "marker.addRangeInOut" {
                            0
                        } else if add {
                            if let Some(time) = p.get("time") {
                                // ticks as given
                                time.as_i64().unwrap_or_else(|| q.settings.frame_rate.snap(Tick::from_seconds_f64(1.5)).0)
                            } else if p.get("frame").is_some() {
                                q.settings.frame_rate.tick_of(12).0
                            } else if p.get("seconds").is_some() {
                                q.settings.frame_rate.snap(Tick::from_seconds_f64(1.5)).0
                            } else if p.get("timecode").is_some() {
                                q.settings.frame_rate.tick_of(24).0
                            } else {
                                at
                            }
                        } else {
                            at
                        };
                        let end = if command == "marker.addRangeInOut" { 2 * SECOND + q.settings.frame_rate.frame_duration().0 } else { start };
                        for track in q.all_tracks() {
                            let from = track.items.iter().take_while(|clip| clip.end().0 <= start).count();
                            let to = track.items.iter().take_while(|clip| clip.start.0 < end.max(start + 1)).count().max(from);
                            for clip in &track.items[from..to] {
                                want.objects.push(json!(clip.id.0));
                                if add || command == "marker.addRangeInOut" {
                                    want.premises.push(Premise::on(json!(clip.id.0)).positions(["start", "clipId"]));
                                }
                            }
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
                        }
                    }
                    let duration = matches!(command, "marker.add" | "marker.addRange" | "marker.edit")
                        && !(command == "marker.addRange" && p.get("duration").is_some())
                        && (p.get("duration").is_some());
                    let seconds = |key: &str| p.get(key).is_some_and(|value| value.get("seconds").is_some());
                    let converted = add && (p.get("frame").is_some() || p.get("timecode").is_some() || p.get("seconds").is_some() || seconds("time"));
                    if duration || converted || command == "marker.addRange" && (p.get("duration").is_none() || seconds("duration")) {
                        let mut fields = vec!["sequence.settings.settings.frameRate"];
                        if add && p.get("timecode").is_some() {
                            fields.push("sequence.settings.settings.dropFrame");
                        }
                        want.premises.push(leaf(sequence, fields));
                    }
                    match command {
                        "marker.markClip" | "marker.markSelection" => {
                            want.premises.push(leaf(
                                sequence,
                                ["sequence.settings.markIn", "sequence.settings.markOut", "sequence.settings.settings.frameRate"],
                            ));
                            // Setting both ends of the range also replaces both channels' splits.
                            let sides = ["videoIn", "videoOut", "audioIn", "audioOut"];
                            want.premises.push(leaf(sequence, sides.map(|side| format!("sequence.settings.split.{side}"))));
                            if command == "marker.markClip" {
                                want.premises.push(leaf(sequence, ["~videoTrackOrder", "~audioTrackOrder", "~submixTrackOrder"]));
                            }
                            if command == "marker.markSelection" || at < q.video_tracks[0].items[0].end().0 {
                                want.premises.push(Premise::on(json!(clip)).fields(Vec::<String>::new()).positions(["start", "duration"]));
                            }
                        }
                        "marker.addChapter" | "marker.addFlashCue" if p.get("name").is_none() => {
                            want.premises.push(leaf(sequence, ["sequence.markers"]))
                        }
                        "marker.clearCurrent" => want.premises.push(leaf(sequence, [format!("sequence.markers[start={at}]")])),
                        "marker.clearAll" => want.premises.push(leaf(sequence, ["sequence.markers"])),
                        "marker.edit" => {
                            let prefix = format!("sequence.markers[id={marker}]");
                            let moved = p.get("time").is_some();
                            let mut fields: Vec<_> = if duration || moved {
                                vec![prefix.clone()]
                            } else {
                                ["name", "comment", "color"]
                                    .iter()
                                    .filter(|key| p.get(**key).is_some())
                                    .map(|key| format!("{prefix}.{key}"))
                                    .collect()
                            };
                            if fields.is_empty() {
                                fields.push(format!("{prefix}.id"));
                            }
                            want.premises.push(leaf(sequence, fields));
                        }
                        "marker.addRangeInOut" => want.premises.push(leaf(
                            sequence,
                            ["sequence.settings.markIn", "sequence.settings.markOut", "sequence.settings.settings.frameRate", "~markedMaterial"],
                        )),
                        _ => {}
                    }
                    assert!(spec.targets.is_none() && spec.objects.is_empty() && spec.object_types.is_empty());
                    assert!(
                        spec.name_params.is_empty()
                            && spec.name_field.is_none()
                            && spec.index.is_none()
                            && !spec.index_numbers
                            && !spec.index_reversed
                    );
                    assert_eq!(normalized(doc.under(command, &p).unwrap().unwrap()), normalized(want), "{command}/{p}/time={time}");
                }
            }
        }
    }
}

#[test]
fn source_marker_writes_compare_parent_routes_filtered_destinations_and_duration_bounds() {
    let mut doc = FilmDocument::create("Edit.kfilm", 64, 36).unwrap();
    let sequence = doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap();
    let media = doc.execute("item.newColorMatte", json!({"duration":1016064000000_i64})).unwrap()["item"].as_u64().unwrap();
    doc.execute("timeline.place", json!({"item":media,"track":"V1","time":0})).unwrap();
    let mut sources = vec![sequence, media];
    for restrict in [false, true] {
        sources.push(
            doc.execute("clip.makeSubclip", json!({"id":media,"start":10_584_000_000i64,"end":508_032_000_000i64,"restrictTrims":restrict})).unwrap()
                ["item"]
                .as_u64()
                .unwrap(),
        );
    }
    for source in sources {
        doc.execute("source.open", json!({"id":source})).unwrap();
        let marker = doc.execute("marker.add", json!({"target":"source","time":254_016_000_000i64})).unwrap()["marker"].as_u64().unwrap();
        let project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
        let root = if source == sequence { sequence } else { media };
        let path = if root == sequence { "sequence.markers" } else { "markers" };
        for &(command, blind_path) in PATHS.iter().filter(|(_, path)| *path == "target=source") {
            assert!(compared_path(command, blind_path));
            for time in [0, 254_016_000_000i64, 762_048_000_000i64] {
                doc.execute("source.setPlayhead", json!({"time":time})).unwrap();
                let cursor = doc.editor_state()["time"]["source"].as_i64().unwrap();
                for patch in [
                    json!({}),
                    json!({"name":"Assigned"}),
                    json!({"duration":127_135_008_000i64}),
                    json!({"name":"Assigned","comment":"Text","color":"rose","duration":127_135_008_000i64}),
                ] {
                    let mut p = patch;
                    p["target"] = json!("source");
                    p["marker"] = json!(marker);
                    p["time"] = json!(254_016_000_000i64);
                    let mut want = Under::default();
                    let mut route = vec![source];
                    if source != root {
                        route.push(root);
                    }
                    if command != "marker.add" || p.get("duration").is_some() {
                        for &id in &route {
                            want.premises.push(leaf(id, ["kind", "props.parent"]));
                        }
                    }
                    if p.get("duration").is_some() && matches!(command, "marker.add" | "marker.edit") {
                        want.premises.push(leaf(
                            root,
                            [if root == sequence { "sequence.settings.settings.frameRate" } else { "props.media.info.video.frameRate" }],
                        ));
                    }
                    if command != "marker.add" {
                        let fields = if command == "marker.edit" {
                            let prefix = format!("{path}[id={marker}]");
                            let mut fields = vec![format!("{prefix}.id")];
                            fields.extend(
                                ["name", "comment", "color"].iter().filter(|key| p.get(**key).is_some()).map(|key| format!("{prefix}.{key}")),
                            );
                            if p.get("duration").is_some() {
                                fields.extend([format!("{prefix}.start"), format!("{prefix}.duration")]);
                            }
                            fields
                        } else {
                            vec![path.to_owned()]
                        };
                        want.premises.push(leaf(root, fields));
                    }
                    if matches!(command, "marker.goNext" | "marker.goPrev" | "marker.add" | "marker.edit") {
                        let mut fields = vec!["~sourceMedia"];
                        let navigation = matches!(command, "marker.goNext" | "marker.goPrev");
                        if navigation {
                            fields.push("~sourceMarkerStarts");
                        }
                        let destination = if navigation {
                            let range =
                                if let ItemKind::Subclip { range, .. } = &project.item(ItemId(source)).unwrap().kind { Some(*range) } else { None };
                            let markers = if root == sequence {
                                &project.sequence(ItemId(root)).unwrap().markers
                            } else {
                                &project.item(ItemId(root)).unwrap().as_media().unwrap().markers
                            };
                            markers.iter().any(|marker| {
                                range.is_none_or(|range| marker.start >= range.start && marker.start < range.end())
                                    && if command == "marker.goNext" { marker.start.0 > cursor } else { marker.start.0 < cursor }
                            })
                        } else {
                            false
                        };
                        if destination || command == "marker.add" || command == "marker.edit" && p.get("duration").is_some() {
                            fields.extend(["~sourceStart", "~sourceEnd"]);
                            if destination || p.get("duration").is_some() {
                                fields.push("~sourceRate");
                            }
                        }
                        want.premises.push(leaf(source, fields));
                    }
                    assert_eq!(normalized(doc.under(command, &p).unwrap().unwrap()), normalized(want), "{command}/{p}/source={source}/time={time}");
                }
            }
        }
    }
}
