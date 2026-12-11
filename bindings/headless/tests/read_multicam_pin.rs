//! Camera addresses retain the effective source map and lookup winner.
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_film_project::{ItemId, MulticamSource};
use kition_kit::KitDocument;
use serde_json::{Value, json};

/// What an agent uses instead of the editor's `command` (`agent.editorOnly` in `kit.json`).
fn kept_way(command: &str) -> String {
    let manifest: Value = serde_json::from_str(include_str!("../../../kit.json")).unwrap();
    manifest["agent"]["editorOnly"]
        .get(command)
        .or_else(|| manifest["agent"]["editorOnly"].get(format!("{}.*", command.split('.').next().unwrap_or_default())))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("{command} is not the editor's"))
        .to_owned()
}

/// An agent's `film_run` of `input` is refused with `code`, the refusal names `instead` (its first
/// 40 characters are enough), and the file is as it was.
async fn assert_refused_to_the_agent(f: &Fixture, input: Value, code: &str, instead: &str) {
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", input).await;
    assert_eq!(refused["error"]["code"], code, "{refused}");
    let instead: String = instead.chars().take(40).collect();
    assert!(refused["error"]["message"].as_str().unwrap_or_default().contains(&instead), "{instead}: {refused}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "the refused call changed the file");
}

fn cameras() -> (Fixture, u64, u64, u64) {
    let mut doc = FilmDocument::open(FILE, &project(1)).unwrap();
    let sequence = doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap();
    let source = doc.execute("sequence.new", json!({"name":"Cameras","video":2,"audio":1})).unwrap()["sequence"].as_u64().unwrap();
    for track in ["V1", "V2"] {
        let item = doc.execute("item.newColorMatte", json!({"duration":{"seconds": 2}})).unwrap()["item"].clone();
        doc.execute("timeline.place", json!({"item":item,"track":track,"time":0})).unwrap();
    }
    doc.execute("sequence.open", json!({"item":sequence})).unwrap();
    let clip = doc.execute("timeline.place", json!({"item":source,"track":"V2","time":0,"duration":2*SECOND})).unwrap()["clips"][0].as_u64().unwrap();
    doc.execute("clip.multicamEnable", json!({"clips":[clip],"enabled":true})).unwrap();
    (Fixture::from_bytes(&doc.save(None).unwrap(), Default::default()), sequence, source, clip)
}

#[tokio::test(flavor = "multi_thread")]
async fn camera_switch_after_a_source_map_change_is_refused_for_an_agent() {
    for related in [false, true] {
        let (f, sequence, source, clip) = cameras();
        let (_, basis) = f.inspect().await;
        rewrite(&f.file(), |project| {
            let source = project.sequence_mut(ItemId(source)).unwrap();
            let mut map: MulticamSource = source.cameras();
            if related {
                map.cameras.reverse();
            } else {
                map.cameras[0].name = "Display name only".into();
            }
            source.multicam = Some(map);
        });
        assert_refused_to_the_agent(
            &f,
            json!({"basis":basis,"steps":[{"command":"multicam.switchAngle","params":{"clips":[clip],"camera":2},"at":{"part":{"sequence":sequence}}}]}),
            "unknown-command",
            &kept_way("multicam.switchAngle"),
        )
        .await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn implicit_camera_switch_is_refused_for_an_agent() {
    for reordered in [false, true] {
        let (f, sequence, source, _) = cameras();
        let second = f.colleague(&[("timeline.place", json!({"item":source,"track":"V3","time":0,"duration":2*SECOND}))])[0]["clips"][0].clone();
        f.colleague(&[("clip.multicamEnable", json!({"clips":[second],"enabled":true}))]);
        let (_, basis) = f.inspect().await;
        if reordered {
            rewrite(&f.file(), |project| project.sequence_mut(ItemId(sequence)).unwrap().video_tracks.swap(1, 2));
        }
        assert_refused_to_the_agent(
            &f,
            json!({"basis":basis,"steps":[{"command":"multicam.switchAngle","params":{"camera":2},"at":{"part":{"sequence":sequence},"time":0.5}}]}),
            "unknown-command",
            &kept_way("multicam.switchAngle"),
        )
        .await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn camera_page_navigation_is_refused_for_an_agent() {
    for command in ["multicam.page", "multicam.nextPage", "multicam.prevPage"] {
        let (f, sequence, source, _) = cameras();
        f.colleague(&[
            ("sequence.open", json!({"item":source})),
            ("sequence.addTracks", json!({"video":7,"audio":0})),
            ("sequence.open", json!({"item":sequence})),
        ]);
        let view = f.kits.open(kition_kits::Caller::User, FILE).await.unwrap();
        f.kits
            .execute(
                kition_kits::Caller::User,
                view.kit_id,
                &view.document_id,
                "multicam.gridLayout",
                json!({"layout":"2x2"}).as_object().unwrap().clone(),
            )
            .await
            .unwrap();
        let (_, basis) = f.inspect().await;
        rewrite(&f.file(), |project| {
            let q = project.sequence_mut(ItemId(source)).unwrap();
            let mut map = q.cameras();
            for camera in map.cameras.iter_mut().skip(4) {
                camera.enabled = false;
            }
            q.multicam = Some(map);
        });
        let params = if command == "multicam.page" { json!({"page":1}) } else { json!({}) };
        assert_refused_to_the_agent(
            &f,
            json!({"basis":basis,"steps":[{"command":command,"params":params,"at":{"part":{"sequence":sequence},"time":0.5}}]}),
            "unknown-command",
            &kept_way(command),
        )
        .await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn live_camera_switch_is_refused_for_an_agent() {
    for command in ["multicam.cut", "multicam.selectCamera2", "multicam.cutToCamera", "multicam.cutToCamera2"] {
        for related in [false, true] {
            let (f, _, source, _) = cameras();
            let view = f.kits.open(kition_kits::Caller::User, FILE).await.unwrap();
            f.kits.execute(kition_kits::Caller::User, view.kit_id, &view.document_id, "multicam.recordStart", Default::default()).await.unwrap();
            let (_, basis) = f.inspect().await;
            rewrite(&f.file(), |project| {
                let q = project.sequence_mut(ItemId(source)).unwrap();
                if related {
                    q.video_tracks.reverse();
                } else {
                    q.video_tracks[0].name = "Display name".into();
                }
            });
            let params = if matches!(command, "multicam.cut" | "multicam.cutToCamera") { json!({"camera":2}) } else { json!({}) };
            assert_refused_to_the_agent(
                &f,
                json!({"basis":basis,"steps":[{"command":command,"params":params,"at":{"time":0.5}}]}),
                "unknown-command",
                &kept_way(command),
            )
            .await;
            f.shutdown().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn live_camera_cut_with_later_pass_recipients_is_refused_for_an_agent() {
    let (f, sequence, source, _) = cameras();
    let later = f.colleague(&[("timeline.place", json!({"item":source,"track":"V2","time":2*SECOND,"duration":2*SECOND,"audio":false}))])[0]["clips"]
        [0]
    .as_u64()
    .unwrap();
    f.colleague(&[("clip.multicamEnable", json!({"clips":[later],"enabled":true}))]);
    let view = f.kits.open(kition_kits::Caller::User, FILE).await.unwrap();
    f.kits.execute(kition_kits::Caller::User, view.kit_id, &view.document_id, "multicam.recordStart", Default::default()).await.unwrap();
    let (_, basis) = f.inspect().await;
    rewrite(&f.file(), |project| {
        project
            .sequence_mut(ItemId(sequence))
            .unwrap()
            .find_item_mut(kition_film_project::ClipId(later))
            .unwrap()
            .1
            .multicam
            .as_mut()
            .unwrap()
            .angle = 1;
    });
    assert_refused_to_the_agent(
        &f,
        json!({"basis":basis,"steps":[{"command":"multicam.cut","params":{"camera":2},"at":{"time":0.5}}]}),
        "unknown-command",
        &kept_way("multicam.cut"),
    )
    .await;
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn camera_stop_is_refused_for_an_agent() {
    let (f, _, _, _) = cameras();
    let view = f.kits.open(kition_kits::Caller::User, FILE).await.unwrap();
    for (command, params) in [("multicam.recordStart", json!({})), ("multicam.cut", json!({"camera":2,"time":SECOND/2}))] {
        f.kits.execute(kition_kits::Caller::User, view.kit_id, &view.document_id, command, params.as_object().unwrap().clone()).await.unwrap();
    }
    f.kits.save(kition_kits::Caller::User, view.kit_id, &view.document_id).await.unwrap();
    let (_, basis) = f.inspect().await;
    f.kits.execute(kition_kits::Caller::User, view.kit_id, &view.document_id, "multicam.recordStart", Default::default()).await.unwrap();
    assert_refused_to_the_agent(
        &f,
        json!({"basis":basis,"steps":[{"command":"multicam.recordStop","params":{"time":SECOND}}]}),
        "unknown-command",
        &kept_way("multicam.recordStop"),
    )
    .await;
    f.shutdown().await;
}
