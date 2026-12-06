//! What a `.kfilm`'s `content.json` holds follows kition-sdk's value rules (`KitModel` M28 to M30,
//! `KitLinks` LR-S1): a project that uses every track and item kind, effects with every kind of
//! parameter, keyframes, masks, markers, captions, a LUT, a multi-camera clip, bins and a comment
//! is saved, and every value in its content is scanned for `null`, snake_case member names,
//! capitalised words and values of several shapes that are not told apart by `kind`. Then a clip
//! with its media link, a transition, an effect parameter with keyframes, a marker and a LUT are
//! compared with their JSON as the file holds it, written by hand.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use kition_film_engine::project::{
    Caption, CaptionFormat, CaptionTrack, ClipId, EffectKind, ItemId, ItemKind, Keyframe, Label, Marker, MarkerId, MarkerKind, Mask, MaskPath,
    MediaIdentity, MediaRef, MulticamSel, ParamKind, ParamValue, ProjectLut, TrackId, Transition, TransitionAlign, TransitionId, effect_defs,
};
use kition_film_engine::time::{FrameRate, Tick, TimeRange};
use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::{Map, Value, json};

const LUT: &str = "TITLE \"Warm\"\nLUT_1D_SIZE 2\n0 0 0\n1 0.9 0.8\n";

fn run(doc: &mut FilmDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params.clone()).unwrap_or_else(|error| panic!("{command} {params}: {error}"))
}

/// One video effect per kind of parameter a clip's effect can have (the first that has one).
fn one_effect_per_parameter_kind() -> Vec<&'static str> {
    let kind_of = |kind: &ParamKind| std::mem::discriminant(kind);
    let mut seen = Vec::new();
    let mut effects = Vec::new();
    let video = effect_defs()
        .iter()
        .filter(|def| def.kind == EffectKind::Video && !def.intrinsic && !kition_film_engine::project::graphic::is_layer_id(def.id));
    for def in video {
        for param in &def.params {
            if !seen.contains(&kind_of(&param.kind)) {
                seen.push(kind_of(&param.kind));
                if !effects.contains(&def.id) {
                    effects.push(def.id);
                }
            }
        }
    }
    effects
}

/// A project using every track and item kind, every kind of parameter, keyframes, a mask,
/// markers, captions, a LUT, a multi-camera clip, bins and a comment, as its file's content.
fn everything() -> Value {
    let mut doc = FilmDocument::create("film.kfilm", 640, 360).unwrap();
    let a = run(&mut doc, "item.newColorMatte", json!({ "color": "#1f4e8c", "seconds": 2 }))["item"].as_u64().unwrap();
    let b = run(&mut doc, "item.newColorMatte", json!({ "color": "#c0392b", "seconds": 2 }))["item"].as_u64().unwrap();
    run(&mut doc, "timeline.place", json!({ "item": a, "track": "V1", "seconds": 0 }));
    run(&mut doc, "timeline.place", json!({ "item": b, "track": "V1", "seconds": 2 }));
    run(&mut doc, "bin.add", json!({ "name": "Footage bin" }));
    run(&mut doc, "item.newAdjustmentLayer", json!({ "seconds": 1 }));
    run(&mut doc, "mixer.addSubmix", json!({ "name": "Reverb bus" }));
    let multicam = run(&mut doc, "clip.addMulticam", json!({ "items": [a, b], "method": "in", "audio": "camera1", "cameraNames": "clip" }));
    let multicam = multicam["sequence"].as_u64().unwrap();
    run(&mut doc, "timeline.place", json!({ "item": multicam, "track": "V2", "seconds": 0 }));

    let mut project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
    let mut media = project.item(ItemId(a)).unwrap().as_media().unwrap().clone();
    media.media = MediaRef::File { path: "../clips/a.mov".into() };
    media.proxy = Some(MediaRef::File { path: "proxies/a.mov".into() });
    media.identity = Some(MediaIdentity { size: 48_213, fingerprint: 0x9f3c_0000_0000_0001 });
    media.mark_in = Some(Tick(254_016_000_000));
    media.markers.push(Marker {
        id: MarkerId(project.alloc_id()),
        start: Tick::ZERO,
        duration: Tick::ZERO,
        name: "Take two".into(),
        comment: String::new(),
        kind: MarkerKind::Segmentation,
        color: Label::Cerulean,
    });
    let file = project.add_item("a.mov", Label::Iris, ItemKind::Media(media), None);
    let range = TimeRange { start: Tick::ZERO, duration: Tick(254_016_000_000) };
    project.add_item("a.mov part", Label::Rose, ItemKind::Subclip { parent: file, range, restrict_trims: true }, None);
    project.add_item("Title canvas", Label::Mango, ItemKind::Graphic { width: 640, height: 360, rate: FrameRate::FPS_24 }, None);
    project.luts.push(ProjectLut {
        id: "lut1".into(),
        name: "Warm".into(),
        source_path: Some("luts/warm.cube".into()),
        format: "cube".into(),
        text: LUT.into(),
    });

    let sequence = project.sequences().map(|item| item.id).find(|id| *id != ItemId(multicam)).unwrap();
    let marker = MarkerId(project.alloc_id());
    let caption_track = TrackId(project.alloc_id());
    let caption = ClipId(project.alloc_id());
    let transition = TransitionId(project.alloc_id());
    let q = project.sequence_mut(sequence).unwrap();
    q.markers.push(Marker {
        id: marker,
        start: Tick(127_008_000_000),
        duration: Tick::ZERO,
        name: "Open here".into(),
        comment: "the first cut".into(),
        kind: MarkerKind::Chapter,
        color: Label::Forest,
    });
    let mut track = CaptionTrack::new(caption_track, "Subtitles".into(), CaptionFormat::Subtitle);
    track.captions.push(Caption {
        id: caption,
        start: Tick::ZERO,
        duration: Tick(254_016_000_000),
        text: "Hello there".into(),
        speaker: None,
        cue_id: None,
        settings: String::new(),
    });
    q.caption_tracks.push(track);
    let clips: Vec<ClipId> = q.video_tracks[0].items.iter().map(|clip| clip.id).collect();
    let dissolve = effect_defs().iter().find(|def| def.id == "cross_dissolve").unwrap().instance();
    let cut = q.video_tracks[0].items.iter().map(|clip| clip.start).max().unwrap();
    q.video_tracks[0].transitions.push(Transition {
        id: transition,
        effect: dissolve,
        start: cut - Tick(127_008_000_000),
        duration: Tick(254_016_000_000),
        from: Some(clips[0]),
        to: Some(clips[1]),
        align: TransitionAlign::CenterAtCut,
        reverse: false,
    });
    let clip = &mut q.video_tracks[0].items[0];
    clip.frame_hold = Some(Tick(254_016_000_000));
    clip.markers.push(Marker {
        id: MarkerId(marker.0 + 1_000_000),
        start: Tick::ZERO,
        duration: Tick::ZERO,
        name: "Clip note".into(),
        comment: String::new(),
        kind: MarkerKind::WebLink,
        color: Label::Violet,
    });
    for id in one_effect_per_parameter_kind() {
        let mut effect = effect_defs().iter().find(|def| def.id == id).unwrap().instance();
        if let Some(param) = effect.params.values_mut().find(|param| matches!(param.value, ParamValue::Float(_))) {
            param.keyframes = vec![Keyframe::new(Tick::ZERO, ParamValue::Float(0.25)), Keyframe::new(Tick(254_016_000_000), ParamValue::Float(0.75))];
        }
        clip.effects.push(effect);
    }
    clip.effects[0].masks.push(Mask::new("Mask 1", MaskPath::rect(220.0, 120.0, 420.0, 240.0)));
    if let Some(multicam_clip) = q.video_tracks.get_mut(1).and_then(|track| track.items.first_mut()) {
        multicam_clip.multicam = Some(MulticamSel { enabled: true, angle: 1 });
    }

    let mut doc = FilmDocument::open("film.kfilm", &kdm_model::file::encode(&project)).unwrap();
    run(&mut doc, "comment.add", json!({ "anchor": { "ids": [format!("clip:{}", clips[0].0)] }, "body": "Check the cut" }));
    let parts = kition_film_format::container::read(&doc.save(None).unwrap()).unwrap();
    serde_json::from_slice(&parts.content).unwrap()
}

/// Members whose values are text a person or a file gave (names, comments, codec descriptions),
/// or labels the Project and Sequence Settings dialogs show and take verbatim: not words of a
/// fixed set, so not checked for capitals.
const FREE_TEXT: [&str; 21] = [
    "name",
    "font",
    "text",
    "comment",
    "body",
    "author",
    "codec",
    "container",
    "pixelFormat",
    "preset",
    "renderer",
    "workingSpace",
    "previewCodec",
    "videoDisplay",
    "captureFormat",
    "audioMaster",
    "language",
    "source",
    "sync",
    "format",
    "settings",
];

/// Maps whose keys are identifiers of the kit's catalogues or a person's names, not member names:
/// an effect's parameters by parameter id (`anti_flicker`, the effect catalogue's ids, which
/// commands take), an item's metadata by column name, the mixer's automation lanes by lane id.
const KEYED_BY_ID: [&str; 4] = ["params", "metadata", "lanes", "automation"];

fn scan(path: &str, value: &Value, problems: &mut Vec<String>) {
    match value {
        Value::Null => problems.push(format!("{path}: null")),
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                scan(&format!("{path}.{index}"), item, problems);
            }
        }
        Value::Object(members) => {
            let parent = path.rsplit('.').next().unwrap_or_default();
            for (name, member) in members {
                let keyed = KEYED_BY_ID.contains(&parent);
                if !keyed && !name.starts_with('$') && (name.contains('_') || name.starts_with(|c: char| c.is_ascii_uppercase())) {
                    problems.push(format!("{path}.{name}: not a lower camelCase member name"));
                }
                if let (false, Value::String(word)) = (FREE_TEXT.contains(&name.as_str()) || keyed || name.starts_with('$'), member) {
                    let capitalised = word.len() > 1
                        && word.starts_with(|c: char| c.is_ascii_uppercase())
                        && word.chars().all(|c| c.is_ascii_alphanumeric())
                        && word.chars().any(|c| c.is_ascii_lowercase());
                    if capitalised || (word.contains('_') && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && name != "def") {
                        problems.push(format!("{path}.{name}: {word:?} is not a lower camelCase word"));
                    }
                }
                if name == "kind" && !member.as_str().is_some_and(|kind| kind.starts_with(|c: char| c.is_ascii_lowercase())) && !member.is_object() {
                    problems.push(format!("{path}.kind: {member}"));
                }
                scan(&format!("{path}.{name}"), member, problems);
            }
        }
        _ => {}
    }
}

/// The objects of `$type` `ty` in a content, by id.
fn objects<'a>(content: &'a Value, ty: &str) -> Vec<(&'a String, &'a Map<String, Value>)> {
    content["objects"]
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, object)| object["$type"] == ty)
        .map(|(id, object)| (id, object.as_object().unwrap()))
        .collect()
}

/// `object` without the members that are object ids or lists of them (minted per save).
fn without(object: &Map<String, Value>, ids: &[&str]) -> Value {
    Value::Object(object.iter().filter(|(name, _)| !ids.contains(&name.as_str())).map(|(name, value)| (name.clone(), value.clone())).collect())
}

#[test]
fn the_content_holds_no_null_no_snake_case_no_capitalised_words_and_tags_every_shape_by_kind() {
    let content = everything();
    let mut problems = Vec::new();
    scan("content", &content, &mut problems);
    assert_eq!(problems, Vec::<String>::new(), "{content:#}");
    for ty in [
        "Project",
        "Bin",
        "Item",
        "Sequence",
        "Track",
        "Clip",
        "Transition",
        "Effect",
        "Param",
        "Marker",
        "CaptionTrack",
        "Caption",
        "Lut",
        "CommentThread",
        "Comment",
    ] {
        assert!(!objects(&content, ty).is_empty(), "the project holds a {ty}");
    }
    let kinds: Vec<&str> = objects(&content, "Item").iter().map(|(_, item)| item["kind"].as_str().unwrap()).collect();
    for kind in ["media", "sequence", "subclip", "adjustment", "graphic"] {
        assert!(kinds.contains(&kind), "an item of kind {kind}: {kinds:?}");
    }
    assert!(
        objects(&content, "Clip").iter().any(|(_, clip)| clip["props"]["multicam"] == json!({ "enabled": true, "angle": 1 })),
        "a multi-camera clip"
    );
    let values: Vec<&Value> = objects(&content, "Param").iter().map(|(_, param)| &param["value"]).collect();
    for kind in ["float", "point", "color", "bool", "choice", "curve"] {
        assert!(values.iter().any(|value| value["kind"] == kind), "a parameter value of kind {kind}");
    }
    let masks = objects(&content, "Effect").into_iter().find_map(|(_, effect)| effect.get("masks")).unwrap();
    assert_eq!(masks[0]["path"]["value"]["kind"], "path", "a mask's path is a parameter of kind path");
    assert_eq!(masks[0]["opacity"]["value"], json!({ "kind": "float", "value": 1 }), "a mask's opacity is a fraction");
}

#[test]
fn a_clip_a_transition_a_parameter_a_marker_and_a_lut_are_written_as_the_file_holds_them() {
    let content = everything();
    let file = objects(&content, "Item").into_iter().find(|(_, item)| item["name"] == "a.mov").unwrap().1;
    let media = &file["props"]["media"];
    assert_eq!(media["media"], json!({ "kind": "media", "target": { "path": "../clips/a.mov" } }));
    assert_eq!(media["proxy"], json!({ "kind": "media", "target": { "path": "proxies/a.mov" } }));
    assert_eq!(media["identity"], json!({ "size": 48213, "fingerprint": "9f3c000000000001" }));
    let link: kition_kit::kdm::link::Link = serde_json::from_value(media["media"].clone()).unwrap();
    assert_eq!(link, kition_kit::kdm::link::Link::to_path(kition_kit::kdm::link::LinkKind::Media, "../clips/a.mov"), "kition-sdk's kdm.Link");
    assert_eq!(media["markIn"], json!(254_016_000_000u64));
    assert!(media.get("markOut").is_none(), "an unset member is left out");

    let held = objects(&content, "Clip").into_iter().find(|(_, clip)| clip["props"].get("frameHold").is_some()).unwrap().1;
    assert_eq!(
        without(held, &["item", "effects", "markers"]),
        json!({
            "$type": "Clip",
            "clipId": held["clipId"],
            "start": "0",
            "duration": "508032000000",
            "sourceIn": "0",
            "speed": 1,
            "reverse": false,
            "gain": { "gainDb": 0 },
            "props": {
                "name": "Color Matte",
                "label": held["props"]["label"],
                "enabled": true,
                "frameHold": 254_016_000_000u64,
                "scaleToFrame": false,
                "timeInterpolation": "frameSampling",
                "holdFilters": false,
                "sourceChannels": [],
                "audioStream": 0
            }
        })
    );

    let cut: i64 = objects(&content, "Clip").iter().filter_map(|(_, clip)| clip["start"].as_str()?.parse().ok()).max().unwrap();
    let transition = objects(&content, "Transition")[0].1;
    assert_eq!(
        without(transition, &["effect", "from", "to"]),
        json!({
            "$type": "Transition",
            "transitionId": transition["transitionId"],
            "start": (cut - 127_008_000_000).to_string(),
            "duration": "254016000000",
            "align": "centerAtCut",
            "reverse": false
        })
    );

    let keyed = objects(&content, "Param").into_iter().find(|(_, param)| param.contains_key("keyframes")).unwrap().1;
    assert_eq!(
        keyed["keyframes"][0],
        json!({ "time": 0, "value": { "kind": "float", "value": 0.25 }, "interp": "linear", "outInfluence": 1.0 / 3.0, "inInfluence": 1.0 / 3.0 })
    );
    assert_eq!(keyed["keyframes"][1]["time"], json!(254_016_000_000u64));

    let marker = objects(&content, "Marker").into_iter().find(|(_, marker)| marker["name"] == "Open here").unwrap().1;
    assert_eq!(
        Value::Object(marker.clone()),
        json!({ "$type": "Marker", "id": marker["id"], "start": "127008000000", "duration": "0", "name": "Open here", "comment": "the first cut", "kind": "chapter", "color": "forest" })
    );

    let lut = objects(&content, "Lut")[0].1;
    let hash = kition_kit::session::sha256_hex(LUT.as_bytes());
    assert_eq!(
        Value::Object(lut.clone()),
        json!({
            "$type": "Lut",
            "id": "lut1",
            "name": "Warm",
            "format": "cube",
            "sourcePath": "luts/warm.cube",
            "asset": { "asset": format!("kition-asset:{hash}"), "mime": "text/plain", "size": LUT.len() }
        })
    );
    assert!(kition_kit::kdm::asset::is_asset_ref_value(&lut["asset"]));
}
