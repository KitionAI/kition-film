//! Source graphics reconcile only instances edited by this dispatch.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_film_project::{ClipId, ItemId, ParamValue, Project};
use kition_kit::KitDocument;
use serde_json::{Value, json};

fn graphics() -> (Fixture, u64, u64, u64, u64, u64) {
    let mut doc = FilmDocument::create(FILE, 320, 180).unwrap();
    let a = doc.execute("graphics.newText", json!({"newClip":true,"text":"A","duration":254016000000_i64})).unwrap()["clip"].as_u64().unwrap();
    let item = doc.execute("graphics.upgradeToSourceGraphic", json!({"clip":a})).unwrap()["item"].as_u64().unwrap();
    let copy = doc.execute("timeline.place", json!({"item":item,"track":"V2","time":0,"duration":SECOND})).unwrap()["clips"][0].as_u64().unwrap();
    let b = doc.execute("graphics.newText", json!({"newClip":true,"text":"B","duration":254016000000_i64})).unwrap()["clip"].as_u64().unwrap();
    let sequence = doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap();
    (Fixture::from_bytes(&doc.save(None).unwrap(), Default::default()), sequence, item, a, copy, b)
}

fn text(project: &Project, sequence: u64, clip: u64) -> String {
    let (_, clip) = project.sequence(ItemId(sequence)).unwrap().find_item(ClipId(clip)).unwrap();
    let ParamValue::Text(text) = &clip.effects.iter().find(|e| e.effect == "graphicText").unwrap().params["text"].value else { panic!("text value") };
    text.clone()
}

fn change_text(project: &mut Project, sequence: u64, clip: u64, value: &str) {
    let (_, clip) = project.sequence_mut(ItemId(sequence)).unwrap().find_item_mut(ClipId(clip)).unwrap();
    clip.effects.iter_mut().find(|e| e.effect == "graphicText").unwrap().params.get_mut("text").unwrap().value = ParamValue::Text(value.to_owned());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unrelated_graphic_write_preserves_divergent_source_instances() {
    let (f, sequence, source, a, copy, b) = graphics();
    let (_, basis) = f.inspect().await;
    rewrite(&f.file(), |p| change_text(p, sequence, copy, "Colleague"));
    f.ok("run", json!({"basis":basis,"steps":[{"command":"graphics.set","params":{"id":clip_id(b),"layers":[{"kind":"text","text":"Mine"}]}}]}))
        .await;
    let saved = kdm_model::file::decode(&std::fs::read(f.file()).unwrap()).unwrap();
    assert_eq!(text(&saved.project, sequence, a), "A", "an unrelated command must not rewrite this source instance");
    assert_eq!(text(&saved.project, sequence, copy), "Colleague");
    assert_eq!(text(&saved.project, sequence, b), "Mine");
    assert_eq!(saved.project.source_graphics[&ItemId(source)].layers[0].params["text"].value, ParamValue::Text("A".to_owned()));
    f.shutdown().await;
}

#[test]
fn the_edited_instance_supplies_the_source_content() {
    let (f, sequence, _, a, copy, _) = graphics();
    rewrite(&f.file(), |p| change_text(p, sequence, copy, "Earlier divergence"));
    let mut doc = FilmDocument::open(FILE, &std::fs::read(f.file()).unwrap()).unwrap();
    doc.execute("graphics.setText", json!({"clip":a,"text":"Mine"})).unwrap();
    let saved = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap();
    assert_eq!(text(&saved.project, sequence, a), "Mine", "the requested edit must survive reconciliation");
    assert_eq!(text(&saved.project, sequence, copy), "Mine");
}

#[tokio::test(flavor = "multi_thread")]
async fn setting_text_ignores_source_geometry_and_rate_but_protects_the_assigned_text() {
    let mut failures = Vec::new();
    for shared in [false, true] {
        for change in ["geometry", "rate", "text"] {
            let mut doc = FilmDocument::create(FILE, 320, 180).unwrap();
            let clip = doc.execute("graphics.newText", json!({"newClip":true,"text":"Original","time":0})).unwrap()["clip"].as_u64().unwrap();
            let sequence = doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap();
            if shared {
                doc.execute("graphics.upgradeToSourceGraphic", json!({"clip":clip})).unwrap();
            }
            let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
            let (q, basis) = f.inspect().await;
            let source = ItemId(
                q["video"].as_array().unwrap().iter().flat_map(|tr| tr["items"].as_array().unwrap()).find(|it| it["clip"] == clip).unwrap()["item"]
                    .as_u64()
                    .unwrap(),
            );
            rewrite(&f.file(), |p| {
                if change == "text" {
                    change_text(p, sequence, clip, "Colleague");
                } else {
                    let kition_film_project::ItemKind::Graphic { width, rate, .. } = &mut p.item_mut(source).unwrap().kind else { panic!("graphic") };
                    if change == "geometry" {
                        *width = 640;
                    } else {
                        rate.num = 30;
                        rate.den = 1;
                    }
                }
            });
            let result =
                f.call("run", json!({"basis":basis,"steps":[{"command":"graphics.set","params":{"id":clip_id(clip),"layers":[{"kind":"text","text":"Mine"}]}}]})).await;
            let label = format!("shared={shared}/{change}");
            if change == "text" {
                if !result.as_ref().is_err_and(|error| error["error"]["code"] == "conflict") {
                    failures.push(format!("{label}: assigned text changed"));
                }
            } else if let Err(error) = result {
                failures.push(format!("{label}: unrelated source change refused: {}", error["error"]));
            } else {
                let saved = kdm_model::file::decode(&std::fs::read(f.file()).unwrap()).unwrap();
                assert_eq!(text(&saved.project, sequence, clip), "Mine", "{label}");
                let kition_film_project::ItemKind::Graphic { width, rate, .. } = &saved.project.item(source).unwrap().kind else { panic!("graphic") };
                if change == "geometry" {
                    assert_eq!(*width, 640, "{label}");
                } else {
                    assert_eq!((rate.num, rate.den), (30, 1), "{label}");
                }
            }
            f.shutdown().await;
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[tokio::test(flavor = "multi_thread")]
async fn split_title_keeps_inspected_animation_when_only_text_changes() {
    fn v1_clips(details: &Value) -> &Value {
        let tracks = details["sequences"][0]["tracks"].as_array().unwrap();
        &tracks.iter().find(|track| track["label"] == "V1").unwrap()["clips"]
    }

    let f = Fixture::new(0);
    let track = f.track("V1").await;
    let layer = json!({"kind":"text","text":"A","position":{"keys":[{"time":0,"value":[120,180]},{"time":2,"value":[420,180]}]}});
    let add = json!({"command":"graphics.add","params":{"track":track,"start":0,"duration":2,"layers":[layer]}});
    let made = f.ok("run", json!({"steps":[add]})).await;
    let title = &made["completed"][0]["result"]["id"];
    let cut = json!({"command":"timeline.razor","params":{"id":title,"time":1}});
    let (_, basis) = f.read().await;
    f.ok("run", json!({"basis":basis,"steps":[cut]})).await;

    for half in [0usize, 1] {
        let (seen, basis) = f.read().await;
        let clips = v1_clips(&seen);
        assert_eq!(clips.as_array().unwrap().len(), 2);
        let id = &clips[half]["id"];
        let mut layers = clips[half]["layers"].clone();
        assert_eq!(layers[0]["text"], "A");
        assert_eq!(layers[0]["position"]["keys"].as_array().unwrap().len(), 2);
        layers[0]["text"] = json!("B");
        let expected = layers.clone();
        if half == 0 {
            // A JSON client may write whole coordinates as 120 instead of 120.0.
            layers[0]["position"]["keys"][0]["value"] = json!([120, 180]);
            layers[0]["position"]["keys"][1]["value"] = json!([420, 180]);
        }
        let edit = json!({"command":"graphics.set","params":{"id":id,"layers":layers}});
        let result = f.call("run", json!({"basis":basis,"steps":[edit]})).await;
        assert!(result.is_ok(), "unchanged keys rejected on half {half}: {result:?}");
        let (after, basis) = f.read().await;
        let saved = v1_clips(&after);
        assert_eq!(saved[half]["layers"], expected);
        assert_eq!(saved[1 - half], clips[1 - half]);

        // Changing the hidden key is still an out-of-range write.
        layers[0]["position"]["keys"][1 - half]["value"] = json!([90, 90]);
        let invalid = json!({"command":"graphics.set","params":{"id":id,"layers":layers}});
        let error = f.refused("run", json!({"basis":basis,"steps":[invalid]})).await;
        assert!(error.to_string().contains("a key lies within its clip"), "{error}");
        assert_eq!(v1_clips(&f.read().await.0), saved);
    }
    f.shutdown().await;
}

/// Everything stored of the title `clip`'s layers, back to front.
fn layers_on_disk(f: &Fixture, sequence: u64, clip: u64) -> Vec<kition_film_project::EffectInstance> {
    let saved = kdm_model::file::decode(&std::fs::read(f.file()).unwrap()).unwrap();
    let (_, clip) = saved.project.sequence(ItemId(sequence)).unwrap().find_item(ClipId(clip)).unwrap();
    clip.effects.iter().filter(|e| kition_film_project::graphic::is_layer(e)).cloned().collect()
}

/// The layers of the title `clip` as the agent reads them, and the answer's revision.
async fn layers_read(f: &Fixture, clip: u64) -> (Value, String) {
    let (details, basis) = f.read().await;
    let tracks = details["sequences"][0]["tracks"].as_array().unwrap();
    let mut clips = tracks.iter().flat_map(|track| track["clips"].as_array().unwrap());
    (clips.find(|found| found["id"] == clip_id(clip)).unwrap()["layers"].clone(), basis)
}

/// The agent writes `layers` to the title `clip`, over what it read at `basis`.
async fn set_layers(f: &Fixture, basis: &str, clip: u64, layers: Value) -> Result<Value, Value> {
    f.call("run", json!({"basis":basis,"steps":[{"command":"graphics.set","params":{"id":clip_id(clip),"layers":layers}}]})).await
}

/// A title of a white shape with the words `Opening night` before it, their first word red and in
/// another size, pinned to the shape, both layers half transparent.
fn styled_title() -> (Fixture, u64, u64) {
    let mut doc = FilmDocument::create(FILE, 320, 180).unwrap();
    let clip = doc.execute("graphics.newRectangle", json!({"duration":SECOND})).unwrap()["clip"].as_u64().unwrap();
    doc.execute("graphics.newText", json!({"clip":clip,"text":"Opening night"})).unwrap();
    for (layer, props) in [(0, json!({"fillColor":{"rgb":"#FFFFFF"},"opacity":0.5})), (1, json!({"fontSize":40,"opacity":0.5}))] {
        doc.execute("graphics.set", json!({"clip":clip,"layer":layer,"props":props})).unwrap();
    }
    let style = json!({"clip":clip,"layer":1,"start":0,"end":7,"style":{"fill":{"rgb":"#FF0000"},"fontSize":60}});
    doc.execute("graphics.setCharStyle", style).unwrap();
    doc.execute("graphics.pin", json!({"clip":clip,"layer":1,"to":0,"edges":["left","top"]})).unwrap();
    let sequence = doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap();
    (Fixture::from_bytes(&doc.save(None).unwrap(), Default::default()), sequence, clip)
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_edit_of_a_title_keeps_what_it_does_not_name() {
    let (f, sequence, clip) = styled_title();
    let before = layers_on_disk(&f, sequence, clip);
    let runs =
        |layer: &kition_film_project::EffectInstance| layer.layer.as_ref().unwrap().runs.iter().map(|run| (run.start, run.end)).collect::<Vec<_>>();
    assert_eq!(runs(&before[1]), [(0, 7)], "the fixture styles the first word");
    assert!(before[1].layer.as_ref().unwrap().pin.is_some() && before[0].layer.as_ref().unwrap().uid != 0, "and pins it to the shape");

    // Read, one parameter changed, written: the shape is untouched, the words keep their style and pin.
    let (mut layers, basis) = layers_read(&f, clip).await;
    layers[1]["text"] = json!("Opening nights");
    set_layers(&f, &basis, clip, layers).await.unwrap();
    let after = layers_on_disk(&f, sequence, clip);
    let mut expected = before.clone();
    expected[1].params.get_mut("text").unwrap().value = ParamValue::Text("Opening nights".to_owned());
    assert_eq!(after, expected, "only the words change");

    // Written alone, a parameter changes alone; the style follows its characters.
    let (_, basis) = f.read().await;
    set_layers(&f, &basis, clip, json!([{"kind":"shape"},{"kind":"text","text":"The Opening nights"}])).await.unwrap();
    let after = layers_on_disk(&f, sequence, clip);
    assert_eq!(after[0], before[0], "a layer with nothing written stays as it is");
    let ParamValue::Text(words) = &after[1].params["text"].value else { panic!("text value") };
    let styled = &after[1].layer.as_ref().unwrap().runs;
    assert_eq!(words, "The Opening nights");
    let last = styled.last().unwrap();
    assert_eq!(&words[last.start..last.end], "The Opening", "inserted characters take the style beside them");
    assert_eq!(last.style, before[1].layer.as_ref().unwrap().runs[0].style);
    let but_words = |layer: &kition_film_project::EffectInstance| {
        let mut layer = layer.clone();
        layer.params.remove("text");
        layer.layer.as_mut().unwrap().runs.clear();
        layer
    };
    assert_eq!(but_words(&after[1]), but_words(&before[1]), "size, opacity, place, pin and id stay");
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_layer_of_a_title_takes_nothing_from_the_ones_there() {
    let (f, sequence, clip) = styled_title();
    let before = layers_on_disk(&f, sequence, clip);
    let (layers, basis) = layers_read(&f, clip).await;
    let added = json!([{"kind":"text","text":"Behind"}, {"kind":"shape","shape":"ellipse"}, layers[0], layers[1]]);
    set_layers(&f, &basis, clip, added).await.unwrap();
    let after = layers_on_disk(&f, sequence, clip);
    assert_eq!(after.len(), 4);
    assert_eq!(after[2..], before[..], "the layers that were there");
    assert!(after[0].layer.is_none() && after[1].layer.is_none(), "{after:?}");
    assert_eq!(after[0].params["opacity"].value, ParamValue::Float(1.0));
    assert_eq!(after[1].params["fillColor"].value, ParamValue::Color([0.85, 0.2, 0.25, 1.0]), "a new shape has the fill of one");

    // One left out is removed; the other stays what it is.
    let (_, basis) = f.read().await;
    set_layers(&f, &basis, clip, json!([layers[1]])).await.unwrap();
    assert_eq!(layers_on_disk(&f, sequence, clip), before[1..]);
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_title_read_and_made_again_has_the_same_layers() {
    let (f, sequence, clip) = styled_title();
    let (layers, basis) = layers_read(&f, clip).await;
    let track = f.track("V1").await;
    let add = json!({"command":"graphics.add","params":{"track":track,"start":2,"duration":1,"layers":layers}});
    let made = f.ok("run", json!({"basis":basis,"steps":[add]})).await;
    let copy = made["completed"][0]["result"]["id"].as_str().unwrap().trim_start_matches("clip:").parse().unwrap();
    let (first, second) = (layers_on_disk(&f, sequence, clip), layers_on_disk(&f, sequence, copy));
    assert_eq!(second.len(), first.len());
    for (first, second) in first.iter().zip(&second) {
        assert_eq!((&second.effect, second.enabled), (&first.effect, first.enabled));
        assert_eq!(second.params, first.params);
    }
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_changes_every_title_of_a_source_graphic() {
    let (f, sequence, source, a, copy, b) = graphics();
    let (mut layers, basis) = layers_read(&f, a).await;
    layers[0]["text"] = json!("Mine");
    set_layers(&f, &basis, a, layers.clone()).await.unwrap();
    let saved = kdm_model::file::decode(&std::fs::read(f.file()).unwrap()).unwrap();
    assert_eq!(text(&saved.project, sequence, a), "Mine");
    assert_eq!(text(&saved.project, sequence, copy), "Mine", "the other title of the source graphic shows the same");
    assert_eq!(text(&saved.project, sequence, b), "B", "a title of its own stays");
    let master = &saved.project.source_graphics[&ItemId(source)].layers;
    assert_eq!(master[0].params["text"].value, ParamValue::Text("Mine".to_owned()));
    for clip in [a, copy] {
        assert_eq!(layers_on_disk(&f, sequence, clip), *master);
    }

    // The edit rests on what it writes to: a colleague's change of the copy's words is a conflict,
    // one of the copy's name is not.
    let (_, basis) = f.read().await;
    rewrite(&f.file(), |p| p.sequence_mut(ItemId(sequence)).unwrap().find_item_mut(ClipId(copy)).unwrap().1.name = "Renamed".to_owned());
    layers[0]["text"] = json!("Mine again");
    set_layers(&f, &basis, a, layers.clone()).await.unwrap();
    let (_, basis) = f.read().await;
    rewrite(&f.file(), |p| change_text(p, sequence, copy, "Colleague"));
    let refused = set_layers(&f, &basis, a, layers.clone()).await.expect_err("the copy changed since");
    assert_conflict(&refused, &clip_id(copy), "changed");

    // A copy on a locked track keeps its layers: nothing is changed, and the refusal names it.
    let (_, basis) = f.read().await;
    let track = f.track("V2").await;
    f.ok("run", json!({"basis":basis,"steps":[{"command":"timeline.setTrack","params":{"ids":[track],"locked":true}}]})).await;
    let kept = std::fs::read(f.file()).unwrap();
    let (_, basis) = f.read().await;
    let refused = set_layers(&f, &basis, a, layers).await.expect_err("the copy's track is locked").to_string();
    for word in [&clip_id(copy), &track, "source graphic", "locked"] {
        assert!(refused.contains(word), "{word}: {refused}");
    }
    assert_eq!(std::fs::read(f.file()).unwrap(), kept);
    f.shutdown().await;
}
