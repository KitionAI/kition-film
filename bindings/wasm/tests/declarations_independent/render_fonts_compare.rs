//! graphic_presets.rs (fonts_used to commands) replaces matching family/style leaves;
//! sequence_extras.rs (mix_peak_db to normalize_mix) renders the complete mix; color.rs (apply_match)
//! renders the selected target and the composited reference frame. Source
//! profiles and render effect profiles retain the conservative facts below.
use super::{sound_paths_compare::source, sync_compare::normalized};
use kition_film_engine::project::{ClipId, ItemId, Project, TrackItem};
use kition_film_kit::FilmDocument;
use kition_kit::{EditorState, KitDocument, Premise, TimeSpan, Under, Within};
use serde_json::{Value, json};

pub const PATHS: &[(&str, &str)] =
    &[("file.replaceFonts", "global family/style matcher"), ("sequence.normalizeMixTrack", "audio render"), ("color.applyMatch", "render-derived")];
pub fn compared_path(command: &str, path: &str) -> bool {
    let hash = |s: &str| s.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3));
    PATHS.contains(&(command, path))
        && hash(include_str!("../../../../crates/engine/engine/src/graphic_presets.rs")) == 0x64a6b1032098bf48
        && hash(include_str!("../../../../crates/engine/engine/src/sequence_extras.rs")) == 0x2d80fd2b9ebefcc5
        && hash(include_str!("../../../../crates/engine/engine/src/color.rs")) == 0x9451e85846277fe4
}
pub fn more(command: &str) -> Vec<&'static str> {
    match command {
        "file.replaceFonts" => vec![],
        "sequence.normalizeMixTrack" => vec!["coarse-source-profile", "whole-audio-render-profile"],
        _ => vec!["coarse-source-profile", "coarse-selection-state", "whole-video-render-profile"],
    }
}
#[test]
fn render_and_font_contracts_compare_editor_and_object_addresses() {
    let doc = FilmDocument::create("Edit.kfilm", 64, 36).unwrap();
    for &(command, path) in PATHS {
        assert!(compared_path(command, path));
        let spec = doc.commands().into_iter().find(|spec| spec.id == command).unwrap();
        let matching = command == "color.applyMatch";
        assert!(spec.mutates && spec.objects.is_empty() && spec.name_params.is_empty());
        assert_eq!(spec.targets, matching.then_some("clip"));
        assert_eq!(spec.object_types, if matching { vec![("clip", &["Clip"][..])] } else { vec![] });
        assert_eq!(spec.places, if matching { vec!["referenceTime", "referenceFrame", "referenceTimecode"] } else { vec![] });
        assert_eq!(
            spec.reads,
            match command {
                "file.replaceFonts" => vec![],
                "sequence.normalizeMixTrack" => vec![EditorState::Part],
                _ => vec![EditorState::Part, EditorState::Selection, EditorState::Time],
            }
        );
        assert!(spec.name_field.is_none() && spec.index.is_none() && !spec.index_numbers && !spec.index_reversed);
    }
}
fn leaf(id: Value, fields: impl IntoIterator<Item = impl Into<String>>) -> Premise {
    Premise::on(id).fields(fields).positions(Vec::<String>::new())
}
fn font_key(text: &str) -> String {
    format!("f{}", text.to_ascii_lowercase().bytes().map(|b| format!("{b:02x}")).collect::<String>())
}
#[test]
fn font_replacement_compares_family_style_and_assigned_style_scopes() {
    let doc = FilmDocument::create("Edit.kfilm", 64, 36).unwrap();
    for family in ["Source Sans", "A.B/[C]~", "FONT"] {
        for style in [None, Some("Regular"), Some("Bold/Italic")] {
            for assigned in [false, true] {
                for object in [false, true] {
                    let mut params = json!({"from":family,"to":"Replacement"});
                    if let Some(style) = style {
                        params["from"] = json!({"family":family,"style":style});
                    }
                    if object {
                        params["to"] = if assigned { json!({"family":"Replacement","style":"Bold"}) } else { json!({"family":"Replacement"}) };
                    } else if assigned {
                        params["toStyle"] = json!("Bold");
                    }
                    let mut fields = vec![match style {
                        Some(style) => format!("byStyle.{}.{}", font_key(family), font_key(style)),
                        None => format!("byFamily.{}", font_key(family)),
                    }];
                    if assigned {
                        fields.push(match style {
                            Some(style) => format!("assignedStylesByStyle.{}.{}", font_key(family), font_key(style)),
                            None => format!("assignedStyles.{}", font_key(family)),
                        });
                    }
                    let mut want = Under::default();
                    want.premises.push(leaf(json!("project"), Vec::<String>::new()));
                    for field in fields {
                        want.premises.push(leaf(json!(format!("fact:project:~fontUses.{field}")), ["value"]));
                    }
                    assert_eq!(normalized(doc.under("file.replaceFonts", &params).unwrap().unwrap()), normalized(want), "{params}");
                }
            }
        }
    }
}
fn picture(project: &Project, clip: &TrackItem, want: &mut Under) {
    let mut fields = vec![
        "item",
        "sourceIn",
        "speed",
        "reverse",
        "effects",
        "props.enabled",
        "props.frameHold",
        "props.holdFilters",
        "props.scaleToFrame",
        "props.timeInterpolation",
        "props.multicam",
        "props.graphic",
    ];
    if clip.effects.iter().any(|effect| effect.enabled && effect.effect == "clipName") {
        fields.push("props.name");
    }
    want.premises.push(leaf(json!(clip.id.0), fields).positions(["start", "duration"]));
    source(want, project, clip.item);
    for effect in clip.effects.iter().filter(|effect| effect.enabled) {
        for param in effect.params.values() {
            if let kition_film_engine::project::ParamValue::Text(value) = &param.value
                && let Some(id) = value.strip_prefix("lib:")
            {
                let field = if id.bytes().all(|b| b.is_ascii_alphanumeric()) { format!("luts[id={id}]") } else { "luts".into() };
                want.premises.push(leaf(json!("project"), [field]));
            }
        }
    }
}
#[test]
fn render_consumers_compare_mix_graph_and_reference_frame_membership() {
    let mut doc = FilmDocument::create("Edit.kfilm", 64, 36).unwrap();
    let sequence = doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap();
    let item = doc.execute("item.newBarsAndTone", json!({"duration":508032000000_i64})).unwrap()["item"].clone();
    let clips = doc.execute("timeline.place", json!({"item":item,"track":"V1","time":0})).unwrap()["clips"].as_array().unwrap().clone();
    let target = clips[0].as_u64().unwrap();
    doc.execute("timeline.place", json!({"item":item,"track":"V2","time":762048000000_i64})).unwrap();
    doc.execute("timeline.select", json!({"clips":[target],"linked":false})).unwrap();
    doc.execute("effect.apply", json!({"clips":[target],"effect":"color"})).unwrap();
    for enabled in [true, false] {
        doc.execute("timeline.setTrack", json!({"track":"V2","enabled":enabled})).unwrap();
        let project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
        let q = project.sequence(ItemId(sequence)).unwrap();
        let mut mix = Under::default();
        mix.premises.push(
            leaf(
                json!(sequence),
                [
                    "~audioTrackOrder",
                    "~submixTrackOrder",
                    "sequence.masterVolume",
                    "sequence.masterEffects",
                    "sequence.mixer",
                    "sequence.settings.settings.sampleRate",
                    "sequence.settings.settings.audioMaster",
                ],
            )
            .positions(["sequence.duration"]),
        );
        for track in q.audio_tracks.iter().chain(&q.submix_tracks) {
            mix.premises.push(leaf(
                json!(track.id.0),
                ["volume", "pan", "effects", "props.channels", "props.muted", "props.solo", "props.mixer", "~clipOrder"],
            ));
            // a track whose output is off is not in the mix
            mix.premises.push(leaf(json!(track.id.0), ["props.enabled"]));
            mix.premises.extend(track.transitions.iter().map(|tr| Premise::on(json!(tr.id.0))));
            for clip in &track.items {
                mix.premises.push(
                    leaf(
                        json!(clip.id.0),
                        [
                            "item",
                            "sourceIn",
                            "speed",
                            "reverse",
                            "gain",
                            "effects",
                            "props.enabled",
                            "props.frameHold",
                            "props.holdFilters",
                            "props.audioMixing.mute",
                            "props.sourceChannels",
                            "props.audioStream",
                            "props.multicam",
                        ],
                    )
                    .positions(["start", "duration"]),
                );
                source(&mut mix, &project, clip.item);
            }
        }
        for db in [-12, 0] {
            assert_eq!(normalized(doc.under("sequence.normalizeMixTrack", &json!({"peak":db})).unwrap().unwrap()), normalized(mix.clone()));
        }
        for at in [0, 254_016_000_000i64, 1_016_064_000_000i64] {
            let mut want = Under::default();
            want.premises.push(leaf(json!(sequence), ["sequence.settings.settings", "~videoTrackOrder"]));
            picture(&project, q.find_item(ClipId(target)).unwrap().1, &mut want);
            for track in &q.video_tracks {
                want.premises.push(leaf(json!(track.id.0), ["props.enabled"]));
                if !track.enabled {
                    continue;
                }
                for (field, spans) in [
                    ("clips", track.items.iter().map(|clip| (clip.start.0, clip.end().0)).collect::<Vec<_>>()),
                    ("transitions", track.transitions.iter().map(|tr| (tr.start.0, tr.end().0)).collect()),
                ] {
                    let from = spans.iter().take_while(|(_, end)| *end <= at).count();
                    let to = spans.iter().take_while(|(start, _)| *start <= at).count().max(from);
                    want.within.push(Within {
                        parent: json!(track.id.0),
                        field: field.into(),
                        from,
                        to,
                        time: Some(TimeSpan {
                            from: json!(at.to_string()),
                            to: json!((at + 1).to_string()),
                            start: "start".into(),
                            duration: Some("duration".into()),
                            ..Default::default()
                        }),
                    });
                }
                if let Some(clip) = track.items.iter().find(|clip| clip.start.0 <= at && at < clip.end().0) {
                    want.objects.push(json!(clip.id.0));
                    picture(&project, clip, &mut want);
                }
            }
            for explicit in [false, true] {
                for face in [false, true] {
                    let mut params = json!({"referenceTime":at,"faceDetection":face});
                    if explicit {
                        params["clip"] = json!(target)
                    }
                    assert_eq!(normalized(doc.under("color.applyMatch", &params).unwrap().unwrap()), normalized(want.clone()), "{params}");
                }
            }
        }
    }
}

/// The locked tracks with a title or captions in the font refuse a replacement, so their lock is a premise. A
/// caption track is told by its sequence.
#[test]
fn font_replacement_compares_the_locked_tracks_that_use_the_font() {
    let mut doc = FilmDocument::create("Edit.kfilm", 64, 36).unwrap();
    let sequence = doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap();
    doc.execute("graphics.newText", json!({"text":"Title","fontFamily":"Noto Serif","time":0})).unwrap();
    let captions = doc.execute("caption.newTrack", json!({})).unwrap()["track"].as_u64().unwrap();
    doc.execute("caption.setStyle", json!({"track":"C1","fontFamily":"Noto Serif"})).unwrap();
    let project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
    let title = project.sequence(ItemId(sequence)).unwrap().video_tracks.iter().find(|track| !track.items.is_empty()).unwrap().id.0;
    let (swap, other) = (json!({"from":"Noto Serif","to":"Inter"}), json!({"from":"Didot","to":"Inter"}));
    let mut want = doc.under("file.replaceFonts", &swap).unwrap().unwrap();
    let unused = normalized(doc.under("file.replaceFonts", &other).unwrap().unwrap());
    doc.execute("timeline.setTrack", json!({"track":title,"locked":true})).unwrap();
    doc.execute("caption.setTrack", json!({"track":"C1","locked":true})).unwrap();
    want.premises.push(leaf(json!(title), ["props.locked"]));
    want.premises.push(leaf(json!(sequence), [format!("sequence.captionTracks[id={captions}].locked")]));
    assert_eq!(normalized(doc.under("file.replaceFonts", &swap).unwrap().unwrap()), normalized(want));
    assert_eq!(normalized(doc.under("file.replaceFonts", &other).unwrap().unwrap()), unused);
    assert!(doc.execute("file.replaceFonts", swap).is_err());
}

// regressions/issue-clips-on-a-locked-track
/// The style of a caption track is refused by the lock of that track, so the lock is a premise while it is on,
/// and the lock of another caption track is none.
#[test]
fn a_caption_style_compares_the_lock_of_its_track() {
    let mut doc = FilmDocument::create("Edit.kfilm", 64, 36).unwrap();
    let sequence = doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap();
    let [styled, other] = [(); 2].map(|()| doc.execute("caption.newTrack", json!({})).unwrap()["track"].as_u64().unwrap());
    let p = json!({"track":styled,"fontSize":40});
    let mut want = doc.under("caption.setStyle", &p).unwrap().unwrap();
    doc.execute("caption.setTrack", json!({"track":other,"locked":true})).unwrap();
    assert_eq!(normalized(doc.under("caption.setStyle", &p).unwrap().unwrap()), normalized(want.clone()));
    doc.execute("caption.setTrack", json!({"track":styled,"locked":true})).unwrap();
    want.premises.push(leaf(json!(sequence), [format!("sequence.captionTracks[id={styled}].locked")]));
    assert_eq!(normalized(doc.under("caption.setStyle", &p).unwrap().unwrap()), normalized(want));
    assert!(doc.execute("caption.setStyle", p).is_err());
}

// regressions/issue-clips-on-a-locked-track
/// Deleting a caption track is refused by its lock while a caption is on it: then the lock is a premise.
#[test]
fn deleting_a_caption_track_compares_the_lock_that_keeps_its_captions() {
    let mut doc = FilmDocument::create("Edit.kfilm", 64, 36).unwrap();
    let sequence = doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap();
    let track = doc.execute("caption.newTrack", json!({})).unwrap()["track"].as_u64().unwrap();
    let p = json!({"track":track});
    let want = doc.under("caption.deleteTrack", &p).unwrap().unwrap();
    doc.execute("caption.setTrack", json!({"track":track,"locked":true})).unwrap();
    assert_eq!(normalized(doc.under("caption.deleteTrack", &p).unwrap().unwrap()), normalized(want.clone()), "an empty track");
    doc.execute("caption.setTrack", json!({"track":track,"locked":false})).unwrap();
    doc.execute("caption.add", json!({"track":track,"time":0,"text":"Hello"})).unwrap();
    assert_eq!(normalized(doc.under("caption.deleteTrack", &p).unwrap().unwrap()), normalized(want.clone()));
    doc.execute("caption.setTrack", json!({"track":track,"locked":true})).unwrap();
    let mut held = want;
    held.premises.push(leaf(json!(sequence), [format!("sequence.captionTracks[id={track}].locked")]));
    assert_eq!(normalized(doc.under("caption.deleteTrack", &p).unwrap().unwrap()), normalized(held));
    assert!(doc.execute("caption.deleteTrack", p).is_err());
}
