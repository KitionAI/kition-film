//! commands.rs::sequence.settings/settings_size and edit/frame_size.rs::scale_motion.
//! The preset label copies the complete old size/rate; working_space is always
//! assigned from Color. Motion scaling only visits first Motion instances.
use super::sync_compare::normalized;
use kition_film_engine::project::ItemId;
use kition_film_kit::FilmDocument;
use kition_kit::{EditorState, KitDocument, Premise, Under};
use serde_json::{Value, json};

pub const PATHS: &[(&str, &str)] =
    &[("sequence.settings", "partial"), ("sequence.settings", "scale-motion"), ("sequence.colorSettings", "assigned color members")];

pub fn compared_path(command: &str, path: &str) -> bool {
    if command == "sequence.colorSettings" {
        return PATHS.contains(&(command, path))
            && include_str!("../../../../crates/engine/engine/src/color.rs")
                .bytes()
                .fold(0xcbf29ce484222325u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3))
                == 0x9451e85846277fe4;
    }
    PATHS.contains(&(command, path))
        && super::patches_compare::matches_source(
            include_str!("../../../../crates/engine/engine/src/commands.rs"),
            "            \"sequence.settings\",",
            "        cmd!(\"sequence.renderEffectsInToOut\"",
            0x46bc91cfeedd81bb,
        )
        && super::patches_compare::matches_source(
            include_str!("../../../../crates/engine/engine/src/commands.rs"),
            "pub(crate) fn settings_size(",
            "/// The track parameter `k` names:",
            0x9289e64abf76eedf,
        )
}

pub fn more(command: &str) -> Vec<&'static str> {
    if command == "sequence.colorSettings" { vec!["conditional-color-normalization"] } else { vec![] }
}

#[test]
fn sequence_settings_compare_every_patch_subset_resize_branch_and_motion_inputs() {
    let mut doc = FilmDocument::create("Edit.kfilm", 320, 180).unwrap();
    let sequence = doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap();
    let item = doc.execute("item.newColorMatte", json!({"duration":508032000000_i64})).unwrap()["item"].clone();
    for n in 0..2 {
        let clip =
            doc.execute("timeline.place", json!({"item":item,"track":"V1","time":i64::from(n * 2) * 254_016_000_000})).unwrap()["clips"][0].clone();
        if n == 0 {
            doc.execute("timeline.select", json!({"clips":[clip]})).unwrap();
            doc.execute("clip.scaleToFrameSize", json!({})).unwrap();
        }
        doc.execute("effect.addKeyframe", json!({"clip":clip,"effect":"motion","param":"position","time":0})).unwrap();
    }
    let spec = doc.commands().into_iter().find(|spec| spec.id == "sequence.settings").unwrap();
    assert!(spec.mutates && spec.enabled);
    assert_eq!(spec.reads, [EditorState::Part]);
    assert!(spec.targets.is_none() && spec.objects.is_empty() && spec.object_types.is_empty() && spec.places.is_empty());
    assert!(spec.name_field.is_none() && spec.name_params.is_empty() && spec.index.is_none() && !spec.index_numbers && !spec.index_reversed);
    let keys = [
        ("width", "width", json!(640)),
        ("height", "height", json!(360)),
        ("fps", "frameRate", json!(29.97)),
        ("sampleRate", "sampleRate", json!(44100)),
        ("mix", "audioMaster", json!("mono")),
        ("dropFrame", "dropFrame", json!(true)),
        ("maxRenderQuality", "maxRenderQuality", json!(true)),
        ("workingSpace", "color.working", json!("rec2100Pq")),
        ("wideGamut", "color.wideGamut", json!(true)),
        ("autoToneMap", "color.autoToneMap", json!(false)),
        ("name", "name", json!("Assigned")),
    ];
    for (command, path) in &PATHS[..2] {
        assert!(compared_path(command, path));
        for same_size in [false, true] {
            for subset in 0..(1usize << keys.len()) {
                let scale = *path == "scale-motion";
                let mut params = json!({"scaleMotion":scale});
                let mut fields = vec!["sequence.settings.settings.workingSpace".to_owned(), "sequence.settings.settings.color.working".to_owned()];
                for (index, (param, field, value)) in keys.iter().enumerate() {
                    if subset & (1 << index) == 0 {
                        continue;
                    }
                    params[*param] = if same_size && *param == "width" {
                        json!(320)
                    } else if same_size && *param == "height" {
                        json!(180)
                    } else {
                        value.clone()
                    };
                    fields.push(if *field == "name" { "name".into() } else { format!("sequence.settings.settings.{field}") });
                }
                let resizing = !same_size && (params.get("width").is_some() || params.get("height").is_some());
                if resizing || params.get("fps").is_some() {
                    fields.extend(["width", "height", "frameRate", "preset"].map(|field| format!("sequence.settings.settings.{field}")));
                }
                if params.get("dropFrame").is_some() && params.get("fps").is_none() {
                    fields.push("sequence.settings.settings.frameRate".into());
                }
                if resizing && scale {
                    fields.push("~motionScale".into());
                }
                let expected =
                    Under { premises: vec![Premise::on(json!(sequence)).fields(fields).positions(Vec::<String>::new())], ..Default::default() };
                assert_eq!(normalized(doc.under(command, &params).unwrap().unwrap()), normalized(expected), "{path}/{params}");
            }
        }
    }
    let project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
    let q = project.sequence(ItemId(sequence)).unwrap();
    let mut expected = serde_json::Map::new();
    for clip in q.video_tracks.iter().flat_map(|track| &track.items) {
        let effect = clip.effect("motion").unwrap();
        let mut values = json!({"refits":clip.scale_to_frame,"position":effect.param("position")});
        if !clip.scale_to_frame {
            values["scale"] = json!(effect.param("scale"));
            values["scaleWidth"] = json!(effect.param("scaleWidth"));
        }
        expected.insert(format!("c{}", clip.id.0), values);
    }
    let held = doc.derived(&[json!(sequence)], &["motionScale".into()]).unwrap();
    assert_eq!(held.iter().find(|value| value.id == sequence).unwrap().values["motionScale"], Value::Object(expected));
}

#[test]
fn color_settings_compare_patch_subsets_native_types_and_label_normalization() {
    let doc = FilmDocument::create("Edit.kfilm", 64, 36).unwrap();
    let sequence = doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap();
    let command = "sequence.colorSettings";
    assert!(compared_path(command, "assigned color members"));
    let spec = doc.commands().into_iter().find(|spec| spec.id == command).unwrap();
    assert!(spec.mutates && spec.enabled);
    assert_eq!(spec.reads, [EditorState::Part]);
    assert!(spec.targets.is_none() && spec.objects.is_empty() && spec.object_types.is_empty() && spec.places.is_empty());
    assert!(spec.name_field.is_none() && spec.name_params.is_empty() && spec.index.is_none() && !spec.index_numbers && !spec.index_reversed);
    for working in [None, Some(Value::Null), Some(json!("rec709")), Some(json!("rec2100Pq"))] {
        for wide in [None, Some(Value::Null), Some(json!(false)), Some(json!(true))] {
            for tone in [None, Some(Value::Null), Some(json!(false)), Some(json!(true))] {
                let mut params = json!({});
                let mut fields = vec!["sequence.settings.settings.workingSpace", "sequence.settings.settings.color.working"];
                for (key, value, field) in [
                    ("workingSpace", &working, "sequence.settings.settings.color.working"),
                    ("wideGamut", &wide, "sequence.settings.settings.color.wideGamut"),
                    ("autoToneMap", &tone, "sequence.settings.settings.color.autoToneMap"),
                ] {
                    if let Some(value) = value {
                        params[key] = value.clone();
                        if value.is_boolean() {
                            fields.push(field);
                        }
                    }
                }
                let expected =
                    Under { premises: vec![Premise::on(json!(sequence)).fields(fields).positions(Vec::<String>::new())], ..Default::default() };
                assert_eq!(normalized(doc.under(command, &params).unwrap().unwrap()), normalized(expected), "{params}");
            }
        }
    }
}

/// A new frame size that scales Motion changes the clips of every video track. The locked ones with a clip it
/// changes refuse it, so their lock is a premise; without `scaleMotion`, or at the same size, none is.
#[test]
fn motion_scaling_compares_the_locked_tracks_in_its_way() {
    let mut doc = FilmDocument::create("Edit.kfilm", 320, 180).unwrap();
    let item = doc.execute("item.newColorMatte", json!({"duration":508032000000_i64})).unwrap()["item"].clone();
    doc.execute("timeline.place", json!({"item":item,"track":"V1","time":0})).unwrap();
    doc.execute("sequence.addTracks", json!({"video":1,"audio":0})).unwrap();
    let tracks: Vec<u64> = {
        let project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
        let sequence = doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap();
        project.sequence(ItemId(sequence)).unwrap().video_tracks.iter().map(|track| track.id.0).collect()
    };
    let scaled = json!({"width":640,"height":360,"scaleMotion":true});
    let calls = [(scaled.clone(), true), (json!({"width":640,"height":360}), false), (json!({"width":320,"height":180,"scaleMotion":true}), false)];
    let open: Vec<Under> = calls.iter().map(|(params, _)| doc.under("sequence.settings", params).unwrap().unwrap()).collect();
    // V2 is empty: its lock keeps nothing
    for track in ["V1", "V2"] {
        doc.execute("timeline.setTrack", json!({"track":track,"locked":true})).unwrap();
    }
    for ((params, stopped), mut want) in calls.into_iter().zip(open) {
        if stopped {
            want.premises.push(Premise::on(json!(tracks[0])).fields(["props.locked"]).positions(Vec::<String>::new()));
        }
        assert_eq!(normalized(doc.under("sequence.settings", &params).unwrap().unwrap()), normalized(want), "{params}");
    }
    assert!(doc.execute("sequence.settings", scaled).unwrap_err().to_string().contains("locked tracks: V1; unlock"));
}
