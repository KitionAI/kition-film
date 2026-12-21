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
    MediaIdentity, MediaRef, MulticamSel, ParamKind, ParamValue, Project, ProjectLut, TrackId, Transition, TransitionAlign, TransitionId,
    effect_defs,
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
/// markers, captions, a LUT, a multi-camera clip and bins, as the engine's model, and the clip a
/// comment is put on.
fn everything_project() -> (Project, ClipId) {
    let mut doc = FilmDocument::create("film.kfilm", 640, 360).unwrap();
    let a = run(&mut doc, "item.newColorMatte", json!({ "color": {"rgb": "#1F4E8C"}, "duration": 508032000000_i64 }))["item"].as_u64().unwrap();
    let b = run(&mut doc, "item.newColorMatte", json!({ "color": {"rgb": "#C0392B"}, "duration": 508032000000_i64 }))["item"].as_u64().unwrap();
    run(&mut doc, "timeline.place", json!({ "item": a, "track": "V1", "time": 0 }));
    run(&mut doc, "timeline.place", json!({ "item": b, "track": "V1", "time": 508032000000_i64 }));
    run(&mut doc, "bin.add", json!({ "name": "Footage bin" }));
    run(&mut doc, "item.newAdjustmentLayer", json!({ "duration": 254016000000_i64 }));
    run(&mut doc, "mixer.addSubmix", json!({ "name": "Reverb bus" }));
    let multicam = run(&mut doc, "clip.addMulticam", json!({ "items": [a, b], "method": "in", "audio": "camera1", "cameraNames": "clip" }));
    let multicam = multicam["sequence"].as_u64().unwrap();
    run(&mut doc, "timeline.place", json!({ "item": multicam, "track": "V2", "time": 0 }));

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
    let dissolve = effect_defs().iter().find(|def| def.id == "crossDissolve").unwrap().instance();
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

    (project, clips[0])
}

/// `project` opened in the kit, a comment put on `clip`, saved as a `.kfilm`.
fn saved_with_a_comment(project: &Project, clip: ClipId) -> Vec<u8> {
    let mut doc = FilmDocument::open("film.kfilm", &kdm_model::file::encode(project)).unwrap();
    run(&mut doc, "comment.add", json!({ "anchor": { "ids": [format!("clip:{}", clip.0)] }, "body": "Check the cut" }));
    doc.save(None).unwrap()
}

/// The `content.json` a `.kfilm` holds.
fn content_of(file: &[u8]) -> Value {
    let parts = kition_film_format::container::read(file).unwrap();
    serde_json::from_slice(&parts.content).unwrap()
}

/// [`everything_project`] with a comment, as its file's content.
fn everything() -> Value {
    let (project, clip) = everything_project();
    content_of(&saved_with_a_comment(&project, clip))
}

/// Members whose values are text a person or a file gave (names, comments, codec descriptions),
/// or labels the Project and Sequence Settings dialogs show and take verbatim: not words of a
/// fixed set, so not checked for capitals.
const FREE_TEXT: [&str; 18] = [
    "name",
    "fontFamily",
    "text",
    "comment",
    "body",
    "author",
    "codec",
    "container",
    "pixelFormat",
    "preset",
    "previewCodec",
    "videoDisplay",
    "audioMaster",
    "language",
    "source",
    "sync",
    "format",
    "settings",
];

/// Maps whose keys are identifiers of the kit's catalogues or a person's names, not member names:
/// an effect's parameters by parameter id (`antiFlicker`, the effect catalogue's ids, which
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
            "start": 0,
            "duration": 508_032_000_000u64,
            "sourceIn": 0,
            "speed": 1,
            "reverse": false,
            "gain": 0,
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

    let cut: i64 = objects(&content, "Clip").iter().filter_map(|(_, clip)| clip["start"].as_i64()).max().unwrap();
    let transition = objects(&content, "Transition")[0].1;
    assert_eq!(
        without(transition, &["effect", "from", "to"]),
        json!({
            "$type": "Transition",
            "transitionId": transition["transitionId"],
            "start": cut - 127_008_000_000,
            "duration": 254_016_000_000u64,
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
        json!({ "$type": "Marker", "id": marker["id"], "start": 127_008_000_000u64, "duration": 0, "name": "Open here", "comment": "the first cut", "kind": "chapter", "color": "forest" })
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

/// [`everything_project`] with every other value the file stores: every generator, a media file
/// read with every stream detail and interpreted, an item's metadata and split marks, a
/// transcript, a graphic's source layers with style runs, a pin and a graphics preset, a search bin, a
/// sequence's marks, work area, split marks and merged sources, the master strip's automation and
/// sends, a track's output, a caption track's WebVTT blocks and a caption's speaker, cue and
/// settings, and a clip's Audio Mixing, field options, frame interpolation, channels, graphic and
/// links.
fn every_stored_value() -> (Project, ClipId) {
    use kition_film_engine::project::graphic_preset::{ControlKind, GraphicControl, PresetLink};
    use kition_film_engine::project::{
        AudioChannelMap, AudioChannels, AudioMixing, AudioType, AutomationMode, BinId, CharStyle, FieldOptions, FieldProcessing, FindOp, FindQuery,
        FindRow, GraphicMeta, InputMap, Interpretation, LayerExtra, MediaClip, MergedClip, MixerStrip, Param, Pin, PinTarget, Roll, RollMode,
        SearchBin, SourceGraphic, Speaker, SplitMarks, StyleRun, TimeInterpolation, TrackSend, Transcript, Word,
    };
    use kition_media_color::{ColorSpace, HdrMetadata};
    use kition_media_source::{AudioStreamInfo, DemoScene, Generator};

    let (mut project, first) = everything_project();
    let matte =
        project.items.values().find_map(|item| item.as_media().filter(|media| matches!(media.media, MediaRef::Generator(_)))).unwrap().clone();
    for generator in [
        Generator::BarsAndTone,
        Generator::BlackVideo,
        Generator::TransparentVideo,
        Generator::CountingLeader,
        Generator::Demo(DemoScene::Aurora),
        Generator::Tone { hz: 1000.0, db: -12.0 },
    ] {
        let media = MediaClip { media: MediaRef::Generator(generator.clone()), ..matte.clone() };
        project.add_item(&generator.label(), Label::Teal, ItemKind::Media(media), None);
    }

    let file = project.items.values().find(|item| item.name == "a.mov").unwrap().id;
    let item = project.item_mut(file).unwrap();
    item.metadata.insert("description".into(), "The first take".into());
    item.split = SplitMarks { video_in: Some(Tick::ZERO), audio_out: Some(Tick(254_016_000_000)), ..SplitMarks::default() };
    let media = item.as_media_mut().unwrap();
    media.mark_out = Some(Tick(508_032_000_000));
    media.offline = true;
    media.interpret = Interpretation {
        frame_rate: Some(FrameRate::FPS_24),
        par: Some((10, 11)),
        ignore_alpha: true,
        invert_alpha: false,
        color_space: Some(ColorSpace::Rec709),
        audio_channels: Some(AudioChannelMap::for_format(AudioChannels::Mono, 2)),
    };
    media.info.file_size = Some(48_213);
    media.info.start_timecode = Some(86_400);
    if let Some(video) = media.info.video.as_mut() {
        video.bitrate = Some(8_000_000);
        video.hdr =
            Some(HdrMetadata { mastering_max_nits: Some(1000.0), mastering_min_nits: Some(0.005), max_cll: Some(1000.0), max_fall: Some(400.0) });
    }
    media.info.audio_streams.push(AudioStreamInfo { sample_rate: 48_000, channels: 2, codec: "aac".into(), bits_per_sample: Some(16) });
    project.transcripts.insert(
        file,
        std::sync::Arc::new(Transcript {
            language: "en".into(),
            source: "speech".into(),
            speakers: vec![Speaker { name: "Ana".into() }],
            words: vec![Word { text: "Hello".into(), start: Tick::ZERO, end: Tick(127_008_000_000), speaker: Some(0), confidence: 0.75 }],
        }),
    );

    let mut title = kition_film_engine::project::graphic::new_text_layer("Title", Default::default(), 64.0);
    title.layer = Some(Box::new(LayerExtra {
        uid: 1,
        runs: vec![StyleRun {
            start: 0,
            end: 2,
            style: CharStyle {
                font_family: Some("Inter".into()),
                font_style: Some("Bold".into()),
                font_size: Some(72.0),
                fill: Some([1.0, 0.5, 0.0, 1.0]),
                faux_bold: Some(true),
                faux_italic: Some(false),
                underline: Some(true),
                tracking: Some(50.0),
                baseline_shift: Some(2.0),
                caps: Some(kition_film_engine::project::graphic_design::Caps::AllCaps),
            },
        }],
        pin: None,
    }));
    let mut subtitle = kition_film_engine::project::graphic::new_text_layer("Subtitle", Default::default(), 32.0);
    subtitle.layer = Some(Box::new(LayerExtra {
        uid: 2,
        runs: Vec::new(),
        pin: Some(Pin { to: PinTarget::Layer(1), left: true, top: true, right: false, bottom: false, offsets: [12.0, 40.0, 0.0, 0.0] }),
    }));
    let meta = GraphicMeta {
        roll: Roll {
            mode: RollMode::CrawlLeft,
            start_off_screen: true,
            end_off_screen: false,
            preroll: Tick::ZERO,
            ease_in: Tick(25_401_600_000),
            ease_out: Tick(25_401_600_000),
            postroll: Tick::ZERO,
        },
        intro: Tick(254_016_000_000),
        outro: Tick::ZERO,
        design_in: Tick::ZERO,
        design_duration: Tick(508_032_000_000),
        graphic_preset: Some(PresetLink {
            id: "lower-third".into(),
            name: "Lower third".into(),
            controls: vec![GraphicControl {
                id: "size".into(),
                name: "Size".into(),
                kind: ControlKind::Slider,
                layer: 1,
                param: "fontSize".into(),
                min: Some(8.0),
                max: Some(200.0),
            }],
        }),
    };
    let canvas = project.items.values().find(|item| item.name == "Title canvas").unwrap().id;
    project.source_graphics.insert(canvas, SourceGraphic { layers: vec![title.clone(), subtitle.clone()], meta: Some(meta.clone()) });
    let id = BinId(project.alloc_id());
    project.search_bins.push(SearchBin {
        id,
        name: "Takes".into(),
        query: FindQuery {
            rows: vec![FindRow { column: "Name".into(), op: FindOp::BeginsWith, text: "a".into() }],
            match_all: true,
            case_sensitive: true,
        },
    });

    let sequence = project.sequences().map(|item| item.id).find(|id| project.sequence(*id).is_some_and(|q| !q.caption_tracks.is_empty())).unwrap();
    let q = project.sequence_mut(sequence).unwrap();
    q.mark_in = Some(Tick::ZERO);
    q.mark_out = Some(Tick(254_016_000_000));
    q.work_area = Some(TimeRange { start: Tick::ZERO, duration: Tick(254_016_000_000) });
    q.split = SplitMarks { audio_in: Some(Tick::ZERO), ..SplitMarks::default() };
    q.merged = Some(MergedClip { video: Some(file), audio: vec![file], sync: "timecode".into() });
    let submix = q.submix_tracks.first().map(|track| track.id);
    let mut lane = Param::new(ParamValue::Float(0.0));
    lane.keyframes = vec![Keyframe::new(Tick::ZERO, ParamValue::Float(-6.0))];
    q.master_mixer = MixerStrip {
        mode: AutomationMode::Touch,
        lanes: [("volume".to_owned(), lane)].into_iter().collect(),
        sends: submix.map(|target| TrackSend { target, level: -3.0, pan: 0.2, pre_fader: true, muted: false }).into_iter().collect(),
        output: None,
        record_arm: true,
        solo_safe: true,
        input_map: InputMap::Swap,
    };
    if let (Some(submix), Some(track)) = (submix, q.audio_tracks.first_mut()) {
        track.mixer.output = Some(submix);
    }
    let captions = &mut q.caption_tracks[0];
    captions.vtt_blocks = vec!["STYLE\n::cue { color: lime }".into()];
    captions.captions[0].speaker = Some("Ana".into());
    captions.captions[0].cue_id = Some("1".into());
    captions.captions[0].settings = "line:90%".into();
    let clip = q.video_tracks.iter_mut().flat_map(|track| track.items.iter_mut()).find(|clip| clip.id == first).unwrap();
    let mut mixing = AudioMixing::new(AudioType::Music);
    mixing.ducking.enabled = true;
    mixing.ducking.against = vec![AudioType::Dialogue, AudioType::Sfx];
    clip.audio_mixing = Some(mixing);
    clip.field_options = Some(FieldOptions { reverse_field_dominance: true, processing: FieldProcessing::AlwaysDeinterlace });
    clip.time_interpolation = TimeInterpolation::OpticalFlow;
    clip.hold_filters = true;
    clip.source_channels = vec![0, 1];
    clip.audio_stream = 1;
    clip.graphic = Some(Box::new(meta));
    clip.effects.push(title);
    clip.effects.push(subtitle);
    (project, first)
}

/// What the conformance check reports of the KDM state a `.kfilm` holds, and whether it is clean:
/// the schema describes every value, every type it names resolves, and the content holds what it
/// describes.
fn conforms(file: &[u8]) -> (bool, String) {
    let mut blobs = kition_kit::session::MemoryBlobs::default();
    let actor = kition_kit::kdm::ActorId::from_u64(7).unwrap();
    let kdm_state = kdm_model::file::import_file(file, &mut blobs, actor).unwrap();
    let report = kition_kit::kdm::testing::conformance(&kdm_state).unwrap();
    (report.is_clean(), report.to_string())
}

/// The schema describes every value a project stores (`KitModel` M31), and a project using every
/// feature conforms to it: each field holds its kind's value and each described value has the
/// described shape, the shared types (`kdm.Link`, `kdm.AssetRef`, `kdm.CommentAnchor`) as
/// kition-sdk publishes them. The same project after edits made with the kit's commands conforms
/// too.
#[test]
fn a_project_using_every_feature_conforms_to_the_schema() {
    let (project, clip) = every_stored_value();
    let file = saved_with_a_comment(&project, clip);
    let (clean, report) = conforms(&file);
    assert!(clean, "{report}");
    let content = content_of(&file);
    let items: Vec<&Map<String, Value>> = objects(&content, "Item").into_iter().map(|(_, item)| item).collect();
    for kind in ["barsAndTone", "colorMatte", "blackVideo", "transparentVideo", "countingLeader", "demo", "tone"] {
        assert!(items.iter().any(|item| item["props"]["media"]["media"]["generator"]["kind"] == kind), "a generator of kind {kind}");
    }
    assert!(objects(&content, "Transcript").len() == 1 && objects(&content, "SourceGraphic").len() == 1 && objects(&content, "SearchBin").len() == 1);
    assert!(objects(&content, "Effect").iter().any(|(_, effect)| effect.get("layer").is_some_and(|layer| layer.get("pin").is_some())));
    assert!(objects(&content, "Sequence").iter().any(|(_, sequence)| sequence.contains_key("mixer") && sequence["settings"].get("merged").is_some()));
    assert!(objects(&content, "Clip").iter().any(|(_, clip)| clip["props"].get("audioMixing").is_some() && clip["props"].get("graphic").is_some()));

    let mut doc = FilmDocument::open("film.kfilm", &file).unwrap();
    let green = run(&mut doc, "item.newColorMatte", json!({ "color": {"rgb": "#2E8B57"}, "duration": 254016000000_i64 }))["item"].clone();
    run(&mut doc, "timeline.place", json!({ "item": green, "track": "V1", "time": 2032128000000_i64 }));
    run(&mut doc, "edit.selectAll", json!({}));
    run(&mut doc, "edit.delete", json!({}));
    let (clean, report) = conforms(&doc.save(None).unwrap());
    assert!(clean, "after edits:\n{report}");
}

/// Every committed `.kfilm` (the conformance projects, the agent cases' inputs, the model's
/// fixture and the editor's sample), read into a KDM state, conforms to the schema. The files an
/// earlier release saved (`tests/fixtures/previous-release`) hold that release's names on purpose:
/// the model's `previous_release` test opens them.
#[test]
fn every_committed_project_conforms_to_the_schema() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    let mut folders =
        vec![root.join("conformance"), root.join("cases"), root.join("crates/kdm/kdm-model/tests/fixtures"), root.join("web/public/sample")];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap_or_else(|error| panic!("{}: {error}", folder.display())) {
            let path = entry.unwrap().path();
            if path.is_dir() {
                if !path.ends_with("previous-release") {
                    folders.push(path);
                }
            } else if path.extension().is_some_and(|ext| ext == "kfilm") {
                files.push(path);
            }
        }
    }
    assert!(files.len() >= 17, "the committed projects: {files:?}");
    for path in files {
        let (clean, report) = conforms(&std::fs::read(&path).unwrap());
        assert!(clean, "{}:\n{report}", path.display());
    }
}

/// The JSON block of `docs/format.md`'s "A minimal file" section.
fn minimal_file_on_the_format_page() -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/format.md");
    let page = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let section = page.split_once("## A minimal file").map_or("", |(_, rest)| rest);
    let block = section.split_once("```json\n").and_then(|(_, rest)| rest.split_once("\n```")).map(|(block, _)| block);
    let block = block.unwrap_or_else(|| panic!("docs/format.md: no ```json block under \"A minimal file\""));
    serde_json::from_str(block).unwrap_or_else(|error| panic!("docs/format.md: the minimal file is not JSON: {error}"))
}

/// The ids of `content`'s objects by type, for the types that have exactly one object.
fn ids_by_type(content: &Value) -> std::collections::BTreeMap<String, Option<String>> {
    let mut out = std::collections::BTreeMap::new();
    for (id, object) in content["objects"].as_object().into_iter().flatten() {
        let ty = object["$type"].as_str().unwrap_or_default().to_owned();
        out.entry(ty).and_modify(|seen| *seen = None).or_insert_with(|| Some(id.clone()));
    }
    out
}

/// `docs/format.md`'s minimal file is the `content.json` of a new, empty project named "Minimal",
/// as the kit stores it, but for the ids the kit mints for every project (matched by type, each
/// type having one object, and the document id by its member); and it conforms to the schema.
#[test]
fn the_minimal_file_on_the_format_page_is_what_the_kit_stores() {
    let file = kdm_model::file::encode(&Project::new("Minimal"));
    let stored = content_of(&file);
    let page = minimal_file_on_the_format_page();
    let mut text = stored.to_string();
    let theirs = ids_by_type(&page);
    for (ty, ours) in ids_by_type(&stored) {
        if let (Some(ours), Some(Some(theirs))) = (ours, theirs.get(&ty))
            && ours != *theirs
        {
            text = text.replace(&ours, theirs);
        }
    }
    for (member, value) in stored.as_object().into_iter().flatten() {
        if let (Some(ours), Some(theirs)) = (value.as_str().filter(|_| member == "docId"), page.get(member).and_then(Value::as_str)) {
            text = text.replace(ours, theirs);
        }
    }
    let stored: Value = serde_json::from_str(&text).unwrap();
    let pretty = serde_json::to_string_pretty(&stored).unwrap_or_default();
    assert!(stored == page, "docs/format.md's minimal file is not what the kit stores; the kit stores:\n{pretty}");
    let (clean, report) = conforms(&file);
    assert!(clean, "the minimal file:\n{report}");
}

/// The safe areas are stored as ratios of the frame (0 to 0.5), an item's import counter as
/// `importOrder` and a pixel aspect ratio as `{numerator, denominator}`: written so, read back the
/// same, and the old names (`created`, `num`, `den`) are not in the file.
#[test]
fn safe_areas_import_order_and_pixel_aspect_ratio_are_stored_by_their_names() {
    let mut doc = FilmDocument::create("film.kfilm", 640, 360).unwrap();
    run(&mut doc, "item.newColorMatte", json!({ "color": {"rgb": "#1F4E8C"}, "duration": 254016000000_i64 }));
    let safe = json!({ "titleSafe": {"horizontal": 0.15, "vertical": 0.125}, "actionSafe": {"horizontal": 0.05, "vertical": 0.075} });
    run(&mut doc, "file.projectSettings.general", safe.clone());
    let file = doc.save(None).unwrap();
    let content = content_of(&file);

    let projects = objects(&content, "Project");
    let (_, project) = projects.first().unwrap();
    assert_eq!((&project["settings"]["titleSafe"], &project["settings"]["actionSafe"]), (&safe["titleSafe"], &safe["actionSafe"]));

    let items = objects(&content, "Item");
    assert!(!items.is_empty(), "{content}");
    for (id, item) in &items {
        let common = &item["props"]["common"];
        assert!(common["importOrder"].is_u64(), "{id}: {common}");
        assert!(common.get("created").is_none(), "{id}: {common}");
    }

    let sequences = objects(&content, "Sequence");
    assert!(!sequences.is_empty(), "{content}");
    for (id, sequence) in &sequences {
        let par = sequence["settings"]["settings"]["par"].as_object().unwrap_or_else(|| panic!("{id}: {sequence:?}"));
        let mut names: Vec<&str> = par.keys().map(String::as_str).collect();
        names.sort_unstable();
        assert_eq!(names, ["denominator", "numerator"], "{id}: {par:?}");
        assert!(par.values().all(Value::is_u64), "{id}: {par:?}");
    }

    // Read back: the same safe areas, and the file it writes again holds the same content.
    let mut reopened = FilmDocument::open("film.kfilm", &file).unwrap();
    let general = run(&mut reopened, "file.projectSettings.general", json!({}));
    assert_eq!((&general["titleSafe"], &general["actionSafe"]), (&safe["titleSafe"], &safe["actionSafe"]));
    let again = content_of(&reopened.save(None).unwrap());
    assert_eq!(objects(&again, "Project").first().map(|(_, project)| &project["settings"]), Some(&project["settings"]));
}
