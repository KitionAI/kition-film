//! Gap navigation snaps the destination to the sequence's current timebase.
mod common;
use common::*;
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
async fn gap_navigation_after_a_frame_rate_change_is_refused_for_an_agent() {
    for command in ["sequence.goToNextGap", "sequence.goToNextGapInTrack", "sequence.goToPrevGap", "sequence.goToPrevGapInTrack"] {
        let f = Fixture::new(3);
        f.colleague(&[("timeline.move", json!({"moves":[{"clip":v1(&f.inspect().await.0)[1],"time":3*SECOND,"track":"V1"}]}))]);
        let (_, basis) = f.inspect().await;
        f.colleague(&[("sequence.settings", json!({"fps":60}))]);
        let params = if command.ends_with("InTrack") { json!({"track":"V1"}) } else { json!({}) };
        assert_refused_for_an_agent(
            &f,
            &basis,
            json!({"command":command,"params":params,"at":{"time":if command.contains("Prev") {3.5} else {0.0}}}),
        )
        .await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn gap_navigation_after_a_linked_selection_change_is_refused_for_an_agent() {
    use kition_film_project::ClipId;
    for change in ["link", "opacity"] {
        let f = Fixture::new(2);
        let (seen, _) = f.inspect().await;
        f.colleague(&[("timeline.move", json!({"moves":[{"clip":v1(&seen)[1],"time":3*SECOND,"track":"V1"}]}))]);
        let item = f.colleague(&[("item.newBarsAndTone", json!({"duration":{"seconds": 3}}))])[0]["item"].clone();
        let placed = f.colleague(&[("timeline.place", json!({"item":item,"track":"V2","audioTrack":"A2","time":0}))])[0].clone();
        let picture = placed["clips"][0].as_u64().unwrap();
        let sound = placed["clips"][1].as_u64().unwrap();
        let view = f.kits.open(kition_kits::Caller::User, FILE).await.unwrap();
        for (command, params) in [
            ("timeline.setTargeting", json!({"track":"V2","targeted":true})),
            ("timeline.setTargeting", json!({"track":"A2","targeted":false})),
            ("sequence.selectionFollowsPlayhead", json!({"on":true})),
        ] {
            f.kits.execute(kition_kits::Caller::User, view.kit_id, &view.document_id, command, params.as_object().unwrap().clone()).await.unwrap();
        }
        f.kits.save(kition_kits::Caller::User, view.kit_id, &view.document_id).await.unwrap();
        let (_, basis) = f.inspect().await;
        if change == "link" {
            rewrite(&f.file(), |project| {
                let id = project.sequences().next().unwrap().id;
                project.sequence_mut(id).unwrap().find_item_mut(ClipId(sound)).unwrap().1.link = None;
            });
        } else {
            f.colleague(&[("effect.setParam", json!({"clip":picture,"effect":"opacity","param":"opacity","value":0.25}))]);
        }
        assert_refused_for_an_agent(&f, &basis, json!({"command":"sequence.goToNextGapInTrack","params":{"track":"V1"},"at":{"time":0}})).await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn enabling_playhead_selection_after_a_group_change_is_refused_for_an_agent() {
    use kition_film_project::ClipId;
    for params in [json!({"on":true}), json!({})] {
        for change in ["link", "opacity"] {
            let f = Fixture::new(1);
            let item = f.colleague(&[("item.newBarsAndTone", json!({"duration":{"seconds": 3}}))])[0]["item"].clone();
            let placed = f.colleague(&[("timeline.place", json!({"item":item,"track":"V2","audioTrack":"A2","time":0}))])[0].clone();
            let picture = placed["clips"][0].as_u64().unwrap();
            let sound = placed["clips"][1].as_u64().unwrap();
            let view = f.kits.open(kition_kits::Caller::User, FILE).await.unwrap();
            for (command, params) in
                [("timeline.setTargeting", json!({"track":"V2","targeted":true})), ("timeline.setTargeting", json!({"track":"A2","targeted":false}))]
            {
                f.kits
                    .execute(kition_kits::Caller::User, view.kit_id, &view.document_id, command, params.as_object().unwrap().clone())
                    .await
                    .unwrap();
            }
            f.kits.save(kition_kits::Caller::User, view.kit_id, &view.document_id).await.unwrap();
            let (_, basis) = f.inspect().await;
            if change == "link" {
                rewrite(&f.file(), |project| {
                    let id = project.sequences().next().unwrap().id;
                    project.sequence_mut(id).unwrap().find_item_mut(ClipId(sound)).unwrap().1.link = None;
                });
            } else {
                f.colleague(&[("effect.setParam", json!({"clip":picture,"effect":"opacity","param":"opacity","value":0.25}))]);
            }
            assert_refused_for_an_agent(&f, &basis, json!({"command":"sequence.selectionFollowsPlayhead","params":params,"at":{"time":0}})).await;
            f.shutdown().await;
        }
    }
}
