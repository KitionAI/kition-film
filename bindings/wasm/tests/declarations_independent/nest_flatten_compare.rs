//! commands.rs (nest to list_effects) and multicam.rs (flatten to Recorder): copied clip material,
//! camera routing, searched free lanes and overwritten destinations are inputs.
use super::{attributes_replace_compare::operands, source_inputs_compare::dimensions, sync_compare::normalized};
use kition_film_engine::project::{ClipId, ItemId, Project, TrackKind};
use kition_film_kit::FilmDocument;
use kition_kit::{KitDocument, Premise, Under};
use serde_json::{Value, json};
use std::collections::BTreeSet;
pub const PATHS: &[(&str, &str)] = &[("clip.nest", "nest"), ("clip.multicamFlatten", "video/audio")];
pub fn compared_path(command: &str, path: &str) -> bool {
    PATHS.contains(&(command, path))
}
pub fn more(command: &str) -> Vec<&'static str> {
    let mut out = vec!["coarse-selection-state", "coarse-mode-state", "all-candidate-lane-edges", "whole-lane-transition-list"];
    if command == "clip.nest" {
        out.extend(["whole-nest-track-layout", "whole-default-name-item-kinds"]);
    } else {
        out.extend(["whole-flatten-source-track", "coarse-camera-map", "whole-flatten-source-settings"]);
    }
    out
}
fn leaf(id: u64, fields: &[&str]) -> Premise {
    Premise::on(json!(id)).fields(fields.iter().copied()).positions(Vec::<String>::new())
}
fn expected(project: &Project, seq: u64, command: &str, selected: &[u64], linked: bool, p: &Value) -> Under {
    let q = project.sequence(ItemId(seq)).unwrap();
    let mut want = Under::default();
    let named =
        p.get("clips").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_u64).collect::<Vec<_>>()).unwrap_or_else(|| selected.to_vec());
    let ids = operands(q, &named, linked, &mut want);
    if command == "clip.nest" {
        want.premises.push(leaf(seq, &["sequence.settings.settings", "~videoTrackOrder", "~audioTrackOrder"]));
        if p.get("name").and_then(Value::as_str).is_none_or(|s| s.trim().is_empty()) {
            want.premises.push(Premise::on(json!("project")).fields(["~itemIds"]).positions(Vec::<String>::new()));
            for item in project.items.values() {
                want.premises.push(leaf(item.id.0, if item.as_sequence().is_some() { &["kind", "name"] } else { &["kind"] }));
            }
        }
        for track in q.video_tracks.iter().chain(&q.audio_tracks) {
            want.premises.push(leaf(track.id.0, &["props.name", "props.channels", "props.locked", "~editEdges", "transitions"]));
            for clip in &track.items {
                if ids.contains(&clip.id.0) && !track.locked {
                    want.premises.push(Premise::on(json!(clip.id.0)));
                } else {
                    want.premises.push(leaf(clip.id.0, &["link"]));
                }
            }
        }
        return want;
    }
    want.premises.push(leaf(seq, &["sequence.settings.settings.frameRate", "~videoTrackOrder", "~audioTrackOrder"]));
    let mut destinations = BTreeSet::new();
    for id in &ids {
        want.premises.push(Premise::on(json!(id)));
        let Some((owner, outer)) = q.find_item(ClipId(*id)) else { continue };
        if !outer.multicam.is_some_and(|mode| mode.enabled) {
            continue;
        }
        let Some(source) = project.sequence(outer.item) else { continue };
        want.premises.push(leaf(outer.item.0, &["kind", "~cameraMap", "sequence.settings"]));
        let owner = q.track(owner).unwrap();
        let sources = if owner.kind == TrackKind::Video {
            source
                .angle_video_track_index(outer.multicam.unwrap().angle as usize)
                .and_then(|i| source.video_tracks.get(i))
                .into_iter()
                .collect::<Vec<_>>()
        } else {
            match &source.multicam {
                Some(map) => map
                    .audible_tracks(if map.audio == kition_film_engine::project::MulticamAudio::SwitchAudio {
                        outer.multicam_angle(source)
                    } else {
                        None
                    })
                    .into_iter()
                    .filter_map(|id| source.track(id))
                    .collect(),
                None => source.audio_tracks.iter().filter(|track| !track.muted).collect(),
            }
        };
        if owner.kind == TrackKind::Video {
            destinations.insert(owner.id);
        } else {
            let at = q.audio_tracks.iter().position(|track| track.id == owner.id).unwrap();
            destinations.extend(q.audio_tracks.iter().skip(at).take(sources.len().max(1)).map(|track| track.id));
        }
        // multicam.rs flatten: without cameras it goes through all audio tracks there are.
        if owner.kind == TrackKind::Audio && source.multicam.is_none() {
            want.premises.push(leaf(outer.item.0, &["~audioTrackOrder"]));
            want.premises.extend(source.audio_tracks.iter().map(|track| leaf(track.id.0, &["props.muted"])));
        }
        for track in sources {
            want.premises.push(leaf(track.id.0, &["clips"]));
            // multicam.rs flatten_sound: the camera's fader, mute and automation go into its clips.
            if track.kind == TrackKind::Audio {
                want.premises.push(leaf(track.id.0, &["props.enabled", "props.muted", "props.mixer", "volume"]));
            }
            want.premises.extend(track.items.iter().map(|clip| Premise::on(json!(clip.id.0))));
            // multicam.rs flatten: a mask goes only into a camera whose picture has the size of the
            // camera sequence, and only a camera that shows in the clip is copied.
            if owner.kind == TrackKind::Video && outer.effects.iter().any(|effect| !effect.masks.is_empty()) {
                let (from, to) = (outer.source_in, outer.source_out());
                for camera in track.items.iter().filter(|camera| camera.start < to && from < camera.end()) {
                    dimensions(project, seq, camera.item, &mut want);
                }
            }
        }
    }
    for track in q.all_tracks().filter(|track| destinations.contains(&track.id)) {
        want.premises.push(leaf(track.id.0, &["props.locked", "~editEdges", "transitions"]));
        for clip in &track.items {
            let overwritten =
                ids.iter().filter_map(|id| q.find_item(ClipId(*id))).any(|(_, outer)| clip.start < outer.end() && clip.end() > outer.start);
            if overwritten {
                want.premises.push(Premise::on(json!(clip.id.0)));
            }
        }
    }
    want
}
#[test]
fn nesting_and_flatten_compare_links_locks_copy_material_sources_and_destination_lanes() {
    let mut doc = FilmDocument::create("Copies.kfilm", 64, 36).unwrap();
    let seq = doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap();
    let source = doc.execute("sequence.new", json!({"name":"Cameras","video":2,"audio":2})).unwrap()["sequence"].clone();
    let item = doc.execute("item.newBarsAndTone", json!({"duration":762048000000_i64})).unwrap()["item"].clone();
    doc.execute("timeline.place", json!({"item":item,"track":"V1","time":0})).unwrap();
    doc.execute("timeline.place", json!({"item":item,"track":"V2","audioTrack":"A2","time":0})).unwrap();
    doc.execute("sequence.open", json!({"id":seq})).unwrap();
    let clips = doc.execute("timeline.place", json!({"item":source,"track":"V1","time":0})).unwrap()["clips"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_u64)
        .collect::<Vec<_>>();
    doc.execute("clip.multicamEnable", json!({"clips":clips,"enabled":true})).unwrap();
    doc.execute("timeline.place", json!({"item":item,"track":"V2","audioTrack":"A2","time":5*254_016_000_000i64})).unwrap();
    for locked in [false, true] {
        doc.execute("timeline.setTrack", json!({"track":"V1","locked":locked})).unwrap();
        let project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
        for linked in [false, true] {
            doc.execute("sequence.linkedSelection", json!({"on":linked})).unwrap();
            for selected in [vec![], vec![clips[0]], vec![clips[1]], clips.clone()] {
                doc.execute("timeline.select", json!({"clips":selected,"linked":false})).unwrap();
                for command in ["clip.nest", "clip.multicamFlatten"] {
                    for p in if command == "clip.nest" {
                        vec![json!({}), json!({"name":"Given"})]
                    } else {
                        vec![json!({}), json!({"clips":clips}), json!({"clips":[clips[1]]})]
                    } {
                        assert_eq!(
                            normalized(doc.under(command, &p).unwrap().unwrap_or_default()),
                            normalized(expected(&project, seq, command, &selected, linked, &p)),
                            "{command}/{p}/{selected:?}/{linked}/{locked}"
                        );
                    }
                }
            }
        }
    }
}

// regressions/issue-flatten-reads-camera-size
/// A clip with a mask asks the cameras it shows for the size of their picture: not one that plays after the
/// part it shows, nor one of another camera's track. Without a mask no size is read.
#[test]
fn flattening_a_masked_clip_rests_on_the_size_of_its_cameras() {
    let mut doc = FilmDocument::create("Copies.kfilm", 64, 36).unwrap();
    // two whole seconds are a whole number of frames at 24 frames a second
    let cut = json!({"name":"Cut","fps":24,"width":64,"height":36,"video":1,"audio":1});
    let seq = doc.execute("sequence.new", cut).unwrap()["sequence"].as_u64().unwrap();
    let cameras = json!({"name":"Cameras","fps":24,"width":64,"height":36,"video":2,"audio":1});
    let source = doc.execute("sequence.new", cameras).unwrap()["sequence"].clone();
    let second = 254_016_000_000i64;
    let [shown, later, other] = [("V1", 0), ("V1", 5), ("V2", 0)].map(|(track, at)| {
        let item = doc.execute("item.newColorMatte", json!({"duration":3 * second})).unwrap()["item"].clone();
        doc.execute("timeline.place", json!({"item":item,"track":track,"time":at * second})).unwrap();
        item
    });
    doc.execute("sequence.open", json!({"id":seq})).unwrap();
    let placed = json!({"item":source,"track":"V1","time":0,"duration":2 * second});
    let clip = doc.execute("timeline.place", placed).unwrap()["clips"][0].as_u64().unwrap();
    doc.execute("clip.multicamEnable", json!({"clips":[clip],"enabled":true})).unwrap();
    doc.execute("sequence.linkedSelection", json!({"on":false})).unwrap();
    let project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
    assert_eq!(project.sequence(ItemId(seq)).unwrap().find_item(ClipId(clip)).unwrap().1.duration.0, 2 * second);
    let size = ["props.media.info.video.width".to_owned(), "props.media.info.video.height".to_owned()];
    for masked in [false, true] {
        if masked {
            doc.execute("mask.add", json!({"clip":clip,"shape":"rectangle"})).unwrap();
        }
        let p = json!({"clips":[clip]});
        let under = normalized(doc.under("clip.multicamFlatten", &p).unwrap().unwrap());
        let project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
        assert_eq!(under, normalized(expected(&project, seq, "clip.multicamFlatten", &[], false, &p)), "with a mask: {masked}");
        let held = |item: &Value| {
            let of_item = under.premises.iter().filter(|premise| premise.id == *item);
            of_item.filter(|premise| premise.fields.as_ref().is_none_or(|fields| size.iter().any(|field| fields.contains(field)))).count()
        };
        assert_eq!([&shown, &later, &other].map(held), [usize::from(masked), 0, 0], "with a mask: {masked}");
    }
}
