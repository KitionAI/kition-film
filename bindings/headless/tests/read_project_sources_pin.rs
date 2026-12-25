//! Implicit project creation keeps the inputs that choose its defaults.
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

/// An agent's run of `step` (as the editor writes it): refused with `code`, the refusal naming
/// `kept` (the way an agent writes it instead), and the file as it was.
async fn assert_refused_for_an_agent(f: &Fixture, basis: &str, step: Value, code: &str, kept: &str) {
    let before = std::fs::read(f.file()).unwrap();
    let error = f.refused("run", json!({"basis":basis,"steps":[step]})).await;
    assert_eq!(error["error"]["code"], code, "{error}");
    assert!(error["error"]["message"].as_str().is_some_and(|message| message.contains(kept)), "{error}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn subclips_from_a_context_target_are_refused_for_an_agent() {
    for related in [false, true] {
        let mut doc = FilmDocument::create(FILE, 64, 36).unwrap();
        let item = doc.execute("item.newBarsAndTone", json!({"duration":762048000000_i64})).unwrap()["item"].clone();
        let first = doc.execute("timeline.place", json!({"item":item,"track":"V1","time":5*SECOND})).unwrap()["clips"][0].clone();
        let other = doc.execute("timeline.place", json!({"item":item,"track":"V1","time":0})).unwrap()["clips"][0].clone();
        let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
        let (_, basis) = f.inspect().await;
        f.colleague(&[("clip.rename", json!({"clip":if related {&first}else{&other},"name":"Changed default"}))]);
        let step = json!({"on":[first],"command":"clip.makeSubclip","params":{}});
        assert_refused_for_an_agent(&f, &basis, step, "unknown-command", "For an agent there is nothing in the agent's set: clip.set {ids").await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn unnamed_bins_from_a_selection_are_refused_for_an_agent() {
    for related in [false, true] {
        let mut doc = FilmDocument::create(FILE, 64, 36).unwrap();
        let item = doc.execute("item.newColorMatte", json!({"duration":762048000000_i64})).unwrap()["item"].clone();
        let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
        let (_, basis) = f.inspect().await;
        if related {
            f.colleague(&[("bin.add", json!({"name":"Bin 01"}))]);
        } else {
            f.colleague(&[("clip.rename", json!({"id":item,"name":"Unread name"}))]);
        }
        let step = json!({"command":"bin.addFromSelection","params":{"items":[item]}});
        assert_refused_for_an_agent(&f, &basis, step, "unknown-command", "For an agent there is nothing: the Project panel's bins, views and items")
            .await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn sequences_from_clips_are_refused_for_an_agent() {
    for related in [true, false] {
        let mut doc = FilmDocument::create(FILE, 64, 36).unwrap();
        let item = doc.execute("item.newBarsAndTone", json!({"duration":762048000000_i64})).unwrap()["item"].clone();
        let clip = doc.execute("timeline.place", json!({"item":item,"track":"V1","time":0})).unwrap()["clips"][0].clone();
        let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
        let (_, basis) = f.inspect().await;
        if related {
            f.colleague(&[("clip.rename", json!({"id":item,"name":"Copied name"}))]);
        } else {
            f.colleague(&[("effect.setParam", json!({"clip":clip,"effect":"opacity","param":"opacity","value":0.45}))]);
        }
        let step = json!({"command":"sequence.newFromClip","params":{"items":[item]}});
        assert_refused_for_an_agent(&f, &basis, step, "unknown-command", "use sequence.new then timeline.place {item, track, start}").await;
        f.shutdown().await;
    }
}
