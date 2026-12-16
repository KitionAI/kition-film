//! Mixed-selection nudges edit Motion on every selected video.
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

/// What `kit.json` keeps for an agent instead of the editor's `command` (`agent.editorOnly`).
fn kept_way(command: &str) -> String {
    let manifest: Value = serde_json::from_str(include_str!("../../../kit.json")).unwrap();
    manifest["agent"]["editorOnly"]
        .get(command)
        .or_else(|| manifest["agent"]["editorOnly"].get(format!("{}.*", command.split('.').next().unwrap_or_default())))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("{command} is not the editor's"))
        .to_owned()
}

/// The agent's `step` (one of the editor's commands, as the old test made it, `on` and `at`
/// included) is refused with `unknown-command` naming the kept way, and the file stays as it was.
async fn assert_refused_for_an_agent(f: &Fixture, basis: &str, step: Value) {
    let command = step["command"].as_str().unwrap().to_owned();
    let before = std::fs::read(f.file()).unwrap();
    let error = f.refused("run", json!({"basis":basis,"steps":[step]})).await;
    assert_eq!(error["error"]["code"], "unknown-command", "{command}: {error}");
    let kept: String = kept_way(&command).chars().take(40).collect();
    assert!(error["error"]["message"].as_str().unwrap_or_default().contains(&kept), "{command}: {error}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "{command}: the refused call leaves the file as it was");
}

#[tokio::test(flavor = "multi_thread")]
async fn mixed_selection_nudges_after_a_motion_or_opacity_change_are_refused_for_an_agent() {
    for command in ["graphics.nudgeRight", "graphics.nudgeDown5"] {
        for changed_position in [false, true] {
            let mut doc = FilmDocument::open(FILE, &project(2)).unwrap();
            let clip = v1(&doc.inspect().unwrap()["sequence"])[0];
            let graphic = doc.execute("graphics.newText", json!({"newClip":true,"text":"Graphic","track":1,"time":0})).unwrap()["clip"].clone();
            let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
            let (_, basis) = f.inspect().await;
            f.colleague(&[(
                "effect.setParam",
                if changed_position {
                    json!({"clip":clip,"effect":"motion","param":"position","value":[30,40]})
                } else {
                    json!({"clip":clip,"effect":"opacity","param":"opacity","value":0.25})
                },
            )]);
            assert_refused_for_an_agent(&f, &basis, json!({"command":command,"on":[graphic,clip]})).await;
            f.shutdown().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn text_layer_creation_after_a_graphics_default_change_is_refused_for_an_agent() {
    for command in ["graphics.newText", "graphics.newVerticalText"] {
        let mut doc = FilmDocument::open(FILE, &project(1)).unwrap();
        let graphic = doc.execute("graphics.newText", json!({"newClip":true,"text":"Graphic","track":1,"time":0})).unwrap()["clip"].clone();
        let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
        let (_, basis) = f.inspect().await;
        let view = f.kits.open(kition_kits::Caller::User, FILE).await.unwrap();
        f.kits
            .execute(
                kition_kits::Caller::User,
                view.kit_id,
                &view.document_id,
                "prefs.set",
                json!({"key":"graphics.defaultFont","value":"Assigned font"}).as_object().unwrap().clone(),
            )
            .await
            .unwrap();
        assert_refused_for_an_agent(&f, &basis, json!({"command":command,"params":{"clip":graphic,"text":"Assigned text"}})).await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn motion_nudge_after_an_audio_clip_moved_to_video_is_refused_for_an_agent() {
    let mut doc = FilmDocument::create(FILE, 320, 180).unwrap();
    let source = doc.execute("item.newBarsAndTone", json!({"duration":508032000000_i64})).unwrap()["item"].clone();
    doc.execute("timeline.place", json!({"item":source,"track":"V1","audioTrack":"A1","time":0})).unwrap();
    let loaded = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap();
    let sequence = doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap();
    let q = loaded.project.sequence(kition_film_project::ItemId(sequence)).unwrap();
    let video = q.video_tracks[0].items[0].id;
    let audio = q.audio_tracks[0].items[0].id;
    let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
    let (_, basis) = f.inspect().await;
    rewrite(&f.file(), |project| {
        let q = project.sequence_mut(kition_film_project::ItemId(sequence)).unwrap();
        let clip = q.audio_tracks[0].items.remove(0);
        q.video_tracks[1].items.push(clip);
    });
    assert_refused_for_an_agent(&f, &basis, json!({"command":"graphics.nudgeRight","on":[video.0,audio.0]})).await;
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn motion_nudge_after_a_video_clip_moved_to_audio_is_refused_for_an_agent() {
    let mut doc = FilmDocument::create(FILE, 320, 180).unwrap();
    let source = doc.execute("item.newBarsAndTone", json!({"duration":508032000000_i64})).unwrap()["item"].clone();
    let first = doc.execute("timeline.place", json!({"item":source,"track":"V1","audioTrack":"A1","time":0})).unwrap()["clips"][0].clone();
    let second = doc.execute("timeline.place", json!({"item":source,"track":"V2","audioTrack":"A2","time":0})).unwrap()["clips"][0].clone();
    let sequence = doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap();
    let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
    let (_, basis) = f.inspect().await;
    rewrite(&f.file(), |project| {
        let q = project.sequence_mut(kition_film_project::ItemId(sequence)).unwrap();
        let mut clip = q.video_tracks[0].items.remove(0);
        clip.start.0 = 3 * SECOND;
        q.audio_tracks[0].items.push(clip);
    });
    assert_refused_for_an_agent(&f, &basis, json!({"command":"graphics.nudgeRight","on":[first,second]})).await;
    f.shutdown().await;
}
