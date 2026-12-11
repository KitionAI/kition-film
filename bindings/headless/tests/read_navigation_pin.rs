//! Navigation results depend on the observed timebase and geometry.
mod common;
use common::*;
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
/// 40 characters are enough), and the file is as it was. The refusal, as the agent receives it.
async fn assert_refused_to_the_agent(f: &Fixture, input: Value, code: &str, instead: &str) -> Value {
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", input).await;
    assert_eq!(refused["error"]["code"], code, "{refused}");
    let instead: String = instead.chars().take(40).collect();
    assert!(refused["error"]["message"].as_str().unwrap_or_default().contains(&instead), "{instead}: {refused}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "the refused call changed the file");
    refused
}

#[tokio::test(flavor = "multi_thread")]
async fn following_navigation_is_refused_for_an_agent() {
    for reordered in [false, true] {
        let f = Fixture::new(1);
        let item = f.colleague(&[("item.newColorMatte", json!({"duration":{"seconds": 1}}))])[0]["item"].clone();
        f.colleague(&[("timeline.place", json!({"item":item,"track":"V2","time":0}))]);
        let view = f.kits.open(kition_kits::Caller::User, FILE).await.unwrap();
        f.kits
            .execute(
                kition_kits::Caller::User,
                view.kit_id,
                &view.document_id,
                "sequence.selectionFollowsPlayhead",
                json!({"on":true}).as_object().unwrap().clone(),
            )
            .await
            .unwrap();
        f.kits.save(kition_kits::Caller::User, view.kit_id, &view.document_id).await.unwrap();
        let (_, basis) = f.inspect().await;
        if reordered {
            rewrite(&f.file(), |project| {
                let sequence = project.sequences().next().unwrap().id;
                project.sequence_mut(sequence).unwrap().video_tracks.swap(0, 1);
            });
        }
        // The run's first step moves the editor's playhead.
        assert_refused_to_the_agent(
            &f,
            json!({"basis":basis,"steps":[
                {"command":"playhead.set","params":{"time":0}},
                {"command":"clip.rename","params":{"name":"First observed recipient"}}
            ]}),
            "unknown-command",
            &kept_way("playhead.set"),
        )
        .await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn navigation_after_timebase_and_geometry_changes_is_refused_for_an_agent() {
    for (command, params, changed) in [
        ("playhead.step", json!({"frames":1}), "rate"),
        ("playhead.end", json!({}), "duration"),
        ("playhead.nextEditAnyTrack", json!({}), "start"),
        ("edit.selectAll", json!({}), "membership"),
        ("project.selectAll", json!({}), "items"),
    ] {
        let f = Fixture::new(2);
        if changed == "start" {
            let (seen, _) = f.inspect().await;
            f.colleague(&[("timeline.move", json!({"moves":[{"clip":v1(&seen)[1],"time":3*SECOND,"track":"V1"}]}))]);
        }
        let (seen, basis) = f.inspect().await;
        match changed {
            "rate" => f.colleague(&[("sequence.settings", json!({"fps":30}))]),
            "duration" => {
                rewrite(&f.file(), |project| {
                    let sequence = project.sequences().next().unwrap().id;
                    project.sequence_mut(sequence).unwrap().video_tracks[0].items.last_mut().unwrap().duration.0 /= 2;
                });
                vec![]
            }
            "start" => f.colleague(&[("timeline.move", json!({"moves":[{"clip":v1(&seen)[1],"time":4*SECOND,"track":"V1"}]}))]),
            "membership" => f.colleague(&[("edit.delete", json!({"clips":[v1(&seen)[1]]}))]),
            _ => f.colleague(&[("item.newColorMatte", json!({"duration":{"seconds": 1}}))]),
        };
        assert_refused_to_the_agent(
            &f,
            json!({"basis":basis,"steps":[{"command":command,"params":params,"at":{"time":if changed == "start" {2.5} else {0.0}}}]}),
            "unknown-command",
            &kept_way(command),
        )
        .await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn navigation_after_unconsumed_changes_is_refused_for_an_agent() {
    for command in ["playhead.step", "playhead.end", "playhead.nextEdit", "edit.selectAll", "project.selectAll"] {
        let f = Fixture::new(2);
        let (seen, _) = f.inspect().await;
        let clip = v1(&seen)[0];
        f.colleague(&[("timeline.setTargeting", json!({"track":"V2","targeted":false}))]);
        let (_, basis) = f.inspect().await;
        f.colleague(&[("effect.setParam", json!({"clip":clip,"effect":"opacity","param":"opacity","value":0.25}))]);
        let params = if command == "playhead.step" { json!({"frames":1}) } else { json!({}) };
        assert_refused_to_the_agent(&f, json!({"basis":basis,"steps":[{"command":command,"params":params}]}), "unknown-command", &kept_way(command))
            .await;
        f.shutdown().await;
    }
    let f = Fixture::new(2);
    let item = f.colleague(&[("item.newColorMatte", json!({"duration":{"seconds": 1}}))])[0]["item"].clone();
    let distant = f.colleague(&[("timeline.place", json!({"item":item,"track":"V2","time":0}))])[0]["clips"][0].clone();
    f.colleague(&[("timeline.setTargeting", json!({"track":"V2","targeted":false}))]);
    let (_, basis) = f.inspect().await;
    f.colleague(&[("timeline.move", json!({"moves":[{"clip":distant,"time":3*SECOND,"track":"V2"}]}))]);
    let answer = assert_refused_to_the_agent(
        &f,
        json!({"basis":basis,"steps":[
            {"command":"timeline.setTargeting","params":{"track":"V2","targeted":false}},
            {"command":"playhead.nextEdit"}
        ]}),
        "unknown-command",
        &kept_way("timeline.setTargeting"),
    )
    .await;
    assert!(!answer.to_string().contains("PremiseFact"), "private facts leaked: {answer}");
    assert!(!answer.to_string().contains("fact:"), "private fact ids leaked: {answer}");
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn marker_and_source_navigation_are_refused_for_an_agent() {
    for (command, source) in
        [("marker.goToIn", false), ("marker.goToOut", false), ("marker.goNext", false), ("source.setPlayhead", true), ("marker.goToOut", true)]
    {
        let f = Fixture::new(2);
        let (seen, _) = f.inspect().await;
        let item = seen["id"].clone();
        f.colleague(&[("marker.markIn", json!({"time":0})), ("marker.markOut", json!({"time":SECOND})), ("marker.add", json!({"time":SECOND}))]);
        let (_, basis) = f.inspect().await;
        match command {
            "marker.goToIn" => {
                f.colleague(&[("marker.markIn", json!({"time":SECOND/2}))]);
            }
            "marker.goToOut" => {
                f.colleague(&[("marker.markOut", json!({"time":SECOND*3/2}))]);
            }
            "marker.goNext" => {
                f.colleague(&[("marker.clearAll", json!({}))]);
            }
            _ => {
                f.colleague(&[("sequence.settings", json!({"fps":30}))]);
            }
        }
        let params = if source && command != "source.setPlayhead" {
            json!({"target":"source"})
        } else if source {
            json!({"frame":12})
        } else {
            json!({})
        };
        let mut steps = Vec::new();
        if source {
            steps.push(json!({"command":"source.open","params":{"item":item}}));
        }
        steps.push(json!({"command":command,"params":params}));
        // The run's first step is refused: the Source monitor's, or the navigation itself.
        let first = if source { "source.open" } else { command };
        assert_refused_to_the_agent(&f, json!({"basis":basis,"steps":steps}), "unknown-command", &kept_way(first)).await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn source_marker_routes_are_refused_for_an_agent() {
    for command in ["marker.goNext", "marker.goPrev", "marker.add", "marker.edit"] {
        let f = Fixture::new(2);
        let (seen, _) = f.inspect().await;
        let source = seen["id"].clone();
        let marker = f.colleague(&[("marker.add", json!({"time":SECOND}))])[0]["marker"].clone();
        let (_, basis) = f.inspect().await;
        if command.starts_with("marker.go") {
            f.colleague(&[("sequence.settings", json!({"fps":30}))]);
        } else {
            rewrite(&f.file(), |project| {
                let id = project.sequences().next().unwrap().id;
                project.sequence_mut(id).unwrap().video_tracks[0].items.last_mut().unwrap().duration.0 /= 2;
            });
        }
        let params = match command {
            // 12 frames at 30 fps, in seconds as an agent writes a time (Kition reads every time of
            // a run before its first step runs).
            "marker.edit" => json!({"target":"source","marker":marker,"duration":0.4}),
            "marker.add" => json!({"target":"source","time":0}),
            _ => json!({"target":"source"}),
        };
        let mut steps = vec![json!({"command":"source.open","params":{"item":source}})];
        if command == "marker.goPrev" {
            steps.push(json!({"command":"source.setPlayhead","params":{"time":SECOND*3/2}}));
        }
        steps.push(json!({"command":command,"params":params}));
        // The run's first step, opening the Source monitor, is refused.
        assert_refused_to_the_agent(&f, json!({"basis":basis,"steps":steps}), "unknown-command", &kept_way("source.open")).await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn marking_clip_and_selection_are_refused_for_an_agent() {
    for command in ["marker.markClip", "marker.markSelection"] {
        let f = Fixture::new(2);
        let (seen, basis) = f.inspect().await;
        f.colleague(&[("marker.markIn", json!({"time":SECOND/2}))]);
        let step = if command == "marker.markSelection" { json!({"command":command,"on":[v1(&seen)[0]]}) } else { json!({"command":command}) };
        assert_refused_to_the_agent(&f, json!({"basis":basis,"steps":[step]}), "unknown-command", &kept_way(command)).await;
        f.shutdown().await;
    }
}
