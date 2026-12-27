//! Every object answers the eager values declared by its type.
use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};

fn cut_with_transition() -> (FilmDocument, Value, Value, Value) {
    let mut doc = FilmDocument::create("Edit.kfilm", 64, 36).unwrap();
    let item = doc.execute("item.newColorMatte", json!({"duration":1_016_064_000_000_i64})).unwrap()["item"].clone();
    let left = doc.execute("timeline.place", json!({"item":item,"track":"V1","time":0})).unwrap()["clips"][0].clone();
    let right = doc.execute("timeline.razor", json!({"clip":left,"time":254_016_000_000_i64})).unwrap()["clips"][0].clone();
    let transition = doc.execute("sequence.applyVideoTransition", json!({"clip":right,"edge":"in","duration":84_756_672_000_i64})).unwrap();
    (doc, item, right, transition["transition"].clone())
}

#[test]
fn every_object_answers_its_declared_values_once() {
    let (mut doc, item, _, _) = cut_with_transition();
    let bus = doc.execute("mixer.addSubmix", json!({"name":"Bus"})).unwrap()["id"].clone();
    let media = doc.execute("item.newOfflineFile", json!({"name":"Source","duration":254_016_000_000_i64})).unwrap()["item"].clone();
    doc.execute("clip.makeSubclip", json!({"id":media,"name":"Sub"})).unwrap();
    doc.execute("item.newAdjustmentLayer", json!({"duration":254_016_000_000_i64})).unwrap();
    doc.execute("graphics.newText", json!({"newClip":true,"track":1,"time":0,"text":"Title"})).unwrap();
    let model = doc.model_describe().unwrap();
    let inventory = doc.model_batch(&json!({"ops":[], "objects":true})).unwrap();
    let mut types = BTreeSet::new();
    let mut eager = BTreeSet::new();
    let mut expected = HashMap::new();
    for object in inventory["objects"].as_array().unwrap() {
        let ty = object["type"].as_str().unwrap();
        let Some(declared) = model["types"][ty]["derived"].as_object() else { continue };
        let names: BTreeSet<_> = declared.iter().filter(|(_, fact)| fact["onDemand"] != true).map(|(name, _)| name.clone()).collect();
        if !names.is_empty() {
            types.insert(ty);
            eager.extend(names.iter().cloned());
            expected.insert(object["id"].as_str().unwrap(), names);
        }
    }
    assert_eq!(types, BTreeSet::from(["Project", "SearchPremises", "Bin", "Item", "Track", "Clip", "Transition"]));
    let rows = doc.as_agent(|doc| doc.derived(&[], &[])).unwrap();
    let ids: Vec<_> = expected.keys().map(|id| json!(id)).collect();
    let all = doc.as_agent(|doc| doc.derived(&ids, &eager.into_iter().collect::<Vec<_>>())).unwrap();
    assert_eq!(all, rows);
    for row in rows {
        let id = row.id.as_str().map_or_else(|| row.id.to_string(), str::to_owned);
        let names = expected.remove(id.as_str()).unwrap_or_else(|| panic!("unexpected or duplicate row for {id}"));
        assert_eq!(row.values.keys().cloned().collect::<BTreeSet<_>>(), names, "{id}");
        if id.starts_with("item:") {
            assert!(row.values["cameraMap"].is_null());
        } else if id.starts_with("sequence:") {
            assert!(row.values["cameraMap"].is_array());
        } else if id == format!("track:{bus}") {
            assert_eq!(row.values["submixDependants"], json!([]));
        } else if id.starts_with("track:") {
            assert!(row.values["submixDependants"].is_null());
        } else if id.starts_with("transition:") {
            assert!(row.values["assignedStart"].is_string());
        }
    }
    assert!(expected.is_empty(), "missing rows {expected:?}");

    let id = json!(format!("item:{item}"));
    let filtered = doc.as_agent(|doc| doc.derived(std::slice::from_ref(&id), &["cameraMap".into(), "submixDependants".into()])).unwrap();
    assert_eq!(json!(filtered), json!([{"id":id, "values":{"cameraMap":null}}]));
    let tracks = doc.derived(&[], &["submixDependants".into()]).unwrap();
    assert!(tracks.iter().all(|row| row.values.len() == 1 && row.values.contains_key("submixDependants")));
}

#[test]
fn rolling_a_cut_holds_its_transition_start() {
    let (doc, _, right, transition) = cut_with_transition();
    let params = json!({"id":format!("clip:{right}"),"mode":"roll","edge":"in","delta":0.25});
    let held = doc.as_agent(|doc| doc.under("timeline.trim", &params)).unwrap().unwrap();
    assert!(held.premises.iter().any(|need| need.id == format!("transition:{transition}")
        && need.fields.as_ref().is_some_and(|fields| fields.iter().any(|field| field == "~assignedStart"))));
}
