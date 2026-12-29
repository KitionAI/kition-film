//! commands.rs (build: timeline.slide), keyboard.rs (set_targeting to toggle_all_targets) and edit/lib.rs (slip to slide):
//! sourceIn, source bounds and duration determine the slip; the keyboard
//! converts sequence frames through speed while the direct form accepts ticks.
use super::sync_compare::normalized;
use kition_film_engine::project::{ItemId, ItemKind, Project};
use kition_film_kit::FilmDocument;
use kition_kit::{EditorState, KitDocument, Premise, Under};
use serde_json::json;

pub const PATHS: &[(&str, &str)] = &[
    ("timeline.slip", "source-slip"),
    ("timeline.slipLeft", "slip source"),
    ("timeline.slipRight", "slip source"),
    ("timeline.slipLeft5", "slip source"),
    ("timeline.slipRight5", "slip source"),
];
pub fn compared_path(command: &str, path: &str) -> bool {
    let hash = |s: &str| s.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3));
    PATHS.contains(&(command, path))
        && hash(include_str!("../../../../crates/engine/engine/src/commands.rs")) == 0x823f6de1a760f83c
        && hash(include_str!("../../../../crates/engine/engine/src/keyboard.rs")) == 0xf923fec8e4894a86
        && hash(include_str!("../../../../crates/engine/engine/src/lib.rs")) == 0x636defbe14779aad
}
pub fn more(command: &str) -> Vec<&'static str> {
    let mut out = vec!["coarse-mode-state"];
    if command != "timeline.slip" {
        out.push("coarse-selection-state");
    }
    out
}
fn leaf(id: u64, fields: impl IntoIterator<Item = impl Into<String>>) -> Premise {
    Premise::on(json!(id)).fields(fields).positions(Vec::<String>::new())
}
fn bounds(project: &Project, id: ItemId, want: &mut Under) {
    let mut current = id;
    for _ in 0..=16 {
        let item = project.item(current).unwrap();
        let (fields, next) = match &item.kind {
            ItemKind::Subclip { restrict_trims: true, .. } => (vec!["kind", "props.restrictTrims", "props.range"], None),
            ItemKind::Subclip { parent, .. } => (vec!["kind", "props.restrictTrims", "props.parent"], Some(*parent)),
            ItemKind::Media(media) => {
                let mut fields = vec!["kind", "props.media.info.kind"];
                if !matches!(media.info.kind, kition_media_source::MediaKind::Still | kition_media_source::MediaKind::Synthetic) {
                    fields.push("props.media.info.duration");
                }
                (fields, None)
            }
            ItemKind::Sequence(_) => (vec!["kind", "sequence.duration"], None),
            _ => (vec!["kind"], None),
        };
        want.premises.push(leaf(current.0, fields));
        if let Some(next) = next {
            current = next;
        } else {
            break;
        }
    }
}

#[test]
fn slips_compare_all_keys_link_closures_restricted_routes_frame_holds_and_delta_units() {
    let mut doc = FilmDocument::create("Edit.kfilm", 64, 36).unwrap();
    let nested = doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap();
    let finite = doc.execute("item.newOfflineFile", json!({"name":"Finite","duration":1016064000000_i64})).unwrap()["item"].as_u64().unwrap();
    doc.execute("timeline.place", json!({"item":finite,"track":"V1","time":0})).unwrap();
    let restricted = doc.execute("clip.makeSubclip", json!({"id":finite,"start":0,"end":762_048_000_000i64})).unwrap()["item"].as_u64().unwrap();
    let open = doc.execute("clip.makeSubclip", json!({"id":restricted,"start":0,"end":508_032_000_000i64,"restrictTrims":false})).unwrap()["item"]
        .as_u64()
        .unwrap();
    let tone = doc.execute("item.newBarsAndTone", json!({"duration":1016064000000_i64})).unwrap()["item"].as_u64().unwrap();
    let adjustment = doc.execute("item.newAdjustmentLayer", json!({"duration":508032000000_i64})).unwrap()["item"].as_u64().unwrap();
    let sequence = doc.execute("sequence.new", json!({"name":"Outer"})).unwrap()["sequence"].as_u64().unwrap();
    let mut clips = Vec::new();
    for (index, item) in [finite, restricted, open, tone, adjustment, nested].into_iter().enumerate() {
        let placed = doc
            .execute(
                "timeline.place",
                json!({"item":item,"track":"V1","audioTrack":"A1","time":index as i64*762_048_000_000i64,"duration":254_016_000_000i64}),
            )
            .unwrap();
        clips.extend(placed["clips"].as_array().unwrap().iter().map(|clip| clip.as_u64().unwrap()));
    }
    doc.execute("clip.frameHoldOptions", json!({"clip":clips[0],"enabled":true,"holdOn":"in"})).unwrap();
    let project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
    let q = project.sequence(ItemId(sequence)).unwrap();
    for linked in [false, true] {
        doc.execute("sequence.linkedSelection", json!({"on":linked})).unwrap();
        for selected in [vec![], vec![clips[0]], vec![clips[1]], vec![clips[2], clips[3]], clips.clone()] {
            doc.execute("timeline.select", json!({"clips":selected,"linked":false})).unwrap();
            for &(command, path) in PATHS {
                assert!(compared_path(command, path));
                let direct = command == "timeline.slip";
                let spec = doc.commands().into_iter().find(|spec| spec.id == command).unwrap();
                assert!(spec.mutates && spec.objects.is_empty() && spec.places.is_empty());
                assert_eq!(spec.enabled, direct || !selected.is_empty());
                assert_eq!(spec.targets, direct.then_some("clip"));
                assert_eq!(spec.object_types, if direct { vec![("clip", &["Clip"][..])] } else { vec![] });
                assert_eq!(
                    spec.reads,
                    if direct {
                        vec![EditorState::Part, EditorState::Mode]
                    } else {
                        vec![EditorState::Part, EditorState::Selection, EditorState::Mode]
                    }
                );
                assert!(
                    spec.name_params.is_empty() && spec.name_field.is_none() && spec.index.is_none() && !spec.index_numbers && !spec.index_reversed
                );
                for clip in &clips {
                    for ticks in [false, true] {
                        let params = if direct {
                            if ticks { json!({"clip":clip,"delta":2_540_160_000i64}) } else { json!({"clip":clip,"delta":2 * 10_594_584_000_i64}) }
                        } else {
                            json!({})
                        };
                        let base = if direct { vec![*clip] } else { selected.clone() };
                        let mut targets = base.clone();
                        let mut want = Under::default();
                        // A delta in ticks reads no frame rate; the slip keys step by the sequence's frames.
                        if !direct {
                            want.premises.push(leaf(sequence, ["sequence.settings.settings.frameRate"]));
                        }
                        if linked {
                            for id in &base {
                                want.premises.push(leaf(*id, ["link", "~linkedGroup"]));
                                if let Some(link) =
                                    q.all_tracks().flat_map(|track| &track.items).find(|clip| clip.id.0 == *id).and_then(|clip| clip.link)
                                {
                                    let peers: Vec<_> = q
                                        .all_tracks()
                                        .flat_map(|track| &track.items)
                                        .filter(|clip| clip.link == Some(link))
                                        .map(|clip| clip.id.0)
                                        .collect();
                                    want.premises.push(leaf(*peers.iter().min().unwrap(), ["~linkedMembers"]));
                                    targets.extend(peers);
                                }
                            }
                        }
                        targets.sort();
                        targets.dedup();
                        for id in targets {
                            let clip = q.all_tracks().flat_map(|track| &track.items).find(|clip| clip.id.0 == id).unwrap();
                            want.premises.push(leaf(id, ["item", "sourceIn", "speed", "props.frameHold", "link"]).positions(["duration"]));
                            if clip.frame_hold.is_none() {
                                bounds(&project, clip.item, &mut want);
                            }
                        }
                        assert_eq!(
                            normalized(doc.under(command, &params).unwrap().unwrap()),
                            normalized(want),
                            "{command}/{params}/selection={selected:?}/linked={linked}"
                        );
                    }
                }
            }
        }
    }
}

/// A slip changes the clip named, or those selected, and with Linked Selection the clips linked to them. The
/// tracks of these that are locked refuse it, so their lock is a premise; an open track is none.
#[test]
fn slips_compare_the_locked_tracks_of_the_clips_they_change() {
    let mut doc = FilmDocument::create("Edit.kfilm", 64, 36).unwrap();
    let sequence = doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap();
    let tone = doc.execute("item.newBarsAndTone", json!({"duration":1016064000000_i64})).unwrap()["item"].clone();
    doc.execute("timeline.place", json!({"item":tone,"track":"V1","audioTrack":"A1","time":0,"duration":254_016_000_000i64})).unwrap();
    let project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
    let q = project.sequence(ItemId(sequence)).unwrap();
    let (picture, sound) = (&q.video_tracks[0], &q.audio_tracks[0]);
    let clips = [picture.items[0].id.0, sound.items[0].id.0];
    assert!(picture.items[0].link.is_some() && picture.items[0].link == sound.items[0].link);
    for linked in [false, true] {
        doc.execute("sequence.linkedSelection", json!({"on":linked})).unwrap();
        for (index, clip) in clips.into_iter().enumerate() {
            doc.execute("timeline.select", json!({"clips":[clip],"linked":false})).unwrap();
            for &(command, _) in PATHS {
                let params = if command == "timeline.slip" { json!({"clip":clip,"delta":2_540_160_000i64}) } else { json!({}) };
                let open = doc.under(command, &params).unwrap().unwrap();
                for locked in [vec![], vec![0], vec![1], vec![0, 1]] {
                    for track in &locked {
                        let name = ["V1", "A1"][*track];
                        doc.execute("timeline.setTrack", json!({"track":name,"locked":true})).unwrap();
                    }
                    let mut want = open.clone();
                    let stopped = locked.iter().filter(|track| linked || **track == index);
                    want.premises.extend(stopped.clone().map(|track| leaf([picture.id.0, sound.id.0][*track], ["props.locked"])));
                    let held = normalized(doc.under(command, &params).unwrap().unwrap());
                    assert_eq!(held, normalized(want), "{command}/clip {index}/linked={linked}/locked={locked:?}");
                    let refused = doc.execute(command, params.clone()).is_err_and(|error| error.to_string().contains("track is locked"));
                    assert_eq!(refused, stopped.count() > 0, "{command}/clip {index}/linked={linked}/locked={locked:?}");
                    for track in ["V1", "A1"] {
                        doc.execute("timeline.setTrack", json!({"track":track,"locked":false})).unwrap();
                    }
                }
            }
        }
    }
}
