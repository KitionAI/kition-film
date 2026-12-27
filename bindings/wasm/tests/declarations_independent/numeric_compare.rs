//! Reviewed parameter-resolution checks; these do not certify other dependencies.
//! SDK context.rs accepts finite integral floats as integer parameters. Native
//! commands.rs (u64_p to checked_u32_p, clip_p to resolve_effect_name, item_p) uses u64_p through item_p/clip_p; commands.rs (build: sequence.new,
//! clip.speedDuration,
//! source.setPlayhead, project.setMarks) and clip_ops.rs (video_clips) resolve those scalars that way.
//! presets.rs (save) and color.rs (color_clip) do likewise. Arrays deliberately retain their
//! handler's strict as_u64 semantics. These are post-review rows, not blind ones.
//! Freeform project_panel.rs (bin_p to freeform_move) uses item_p/bin_p for its scalar targets.
use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

#[test]
fn native_scalar_id_spellings_have_identical_premises() {
    let mut doc = FilmDocument::create("Edit.kfilm", 320, 180).unwrap();
    let source = doc.execute("item.newColorMatte", json!({"name":"Target","duration":254016000000_i64})).unwrap()["item"].as_u64().unwrap();
    let clip = doc.execute("timeline.place", json!({"item":source,"track":"V1","time":0})).unwrap()["clips"][0].as_u64().unwrap();
    let other = doc.execute("item.newColorMatte", json!({"name":"Other","duration":254016000000_i64})).unwrap()["item"].as_u64().unwrap();
    let other_clip = doc.execute("timeline.place", json!({"item":other,"track":"V1","time":254016000000_i64})).unwrap()["clips"][0].as_u64().unwrap();
    doc.execute("timeline.select", json!({"clips":[other_clip],"linked":false})).unwrap();
    let bin = doc.execute("bin.add", json!({"name":"Another bin"})).unwrap()["bin"].as_u64().unwrap();
    let cases = [
        ("sequence.new", "fromItem", source, json!({"name":"New"})),
        ("project.setMarks", "id", source, json!({"markIn":0})),
        ("project.matteColor", "id", source, json!({"color":{"rgb": "#000000"}})),
        ("source.open", "id", source, json!({})),
        ("clip.rename", "clip", clip, json!({"name":"New"})),
        ("clip.rename", "id", source, json!({"name":"New"})),
        ("clip.setTimeInterpolation", "clip", clip, json!({"mode":"opticalFlow"})),
        ("clip.timeInterpolation.frameSampling", "clip", clip, json!({})),
        ("clip.timeInterpolation.frameBlending", "clip", clip, json!({})),
        ("clip.timeInterpolation.opticalFlow", "clip", clip, json!({})),
        ("preset.save", "clip", clip, json!({"name":"New"})),
        ("effect.remove", "clip", clip, json!({"index":0})),
        ("effect.toggleEnabled", "clip", clip, json!({"index":0})),
        ("effect.move", "clip", clip, json!({"index":0,"to":0})),
        ("effect.setParam", "clip", clip, json!({"param":"scale","value":0.5})),
        ("color.applyMatch", "clip", clip, json!({"referenceTime":381024000000_i64})),
        ("project.freeform.stack", "id", source, json!({})),
        ("project.freeform.unstack", "id", source, json!({})),
        ("project.freeform.alignToGrid", "bin", bin, json!({})),
        ("project.freeform.reset", "bin", bin, json!({})),
        ("project.freeform.saveArrangement", "bin", bin, json!({"name":"Layout"})),
        ("project.freeform.restoreArrangement", "bin", bin, json!({"name":"Layout"})),
        ("project.freeform.deleteArrangement", "bin", bin, json!({"name":"Layout"})),
    ];
    let mut differences = Vec::new();
    for (command, parameter, id, mut params) in cases {
        let declaration = doc.commands().into_iter().find(|c| c.id == command).unwrap();
        assert!(declaration.schema.as_ref().and_then(|schema| schema.get(parameter)).is_some(), "{command}/{parameter} must be a public parameter");
        params[parameter] = json!(id);
        let integer = serde_json::to_value(doc.under(command, &params).unwrap()).unwrap();
        params[parameter] = json!(id as f64);
        let floating = serde_json::to_value(doc.under(command, &params).unwrap()).unwrap();
        if integer != floating {
            differences.push(format!("{command}/{parameter}: integer={integer}, floating={floating}"));
        }
        assert!(integer != Value::Null, "the exact target must have an explicit premise: {command}");
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}
