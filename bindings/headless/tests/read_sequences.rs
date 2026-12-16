//! Independent writer cases from the blind caption paths.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

/// What `kit.json` names as an agent's way instead of the editor's `command` (`agent.editorOnly`).
fn kept_way(command: &str) -> String {
    let manifest: Value = serde_json::from_str(include_str!("../../../kit.json")).unwrap();
    manifest["agent"]["editorOnly"]
        .get(command)
        .or_else(|| manifest["agent"]["editorOnly"].get(format!("{}.*", command.split('.').next().unwrap_or_default())))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("{command} is not the editor's"))
        .to_owned()
}

/// The agent's `film_run` of `input` is refused because `command` is the editor's: code
/// `unknown-command`, the message naming the kept way, and the file as it was.
async fn assert_refused_to_an_agent(f: &Fixture, input: Value, command: &str) {
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", input).await;
    assert_eq!(refused["error"]["code"], "unknown-command", "{command}: {refused}");
    let kept: String = kept_way(command).chars().take(40).collect();
    assert!(refused["error"]["message"].as_str().unwrap_or_default().contains(&kept), "{command}: {refused}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "{command}: a refused call leaves the file as it was");
}

fn captions() -> (Fixture, u64, u64, u64) {
    let mut doc = FilmDocument::open(FILE, &project(8)).unwrap();
    let track = doc.execute("caption.newTrack", json!({"name":"Words"})).unwrap()["track"].as_u64().unwrap();
    let a = doc.execute("caption.add", json!({"track":track,"time":254016000000_i64,"duration":254016000000_i64,"text":"one"})).unwrap()["caption"]
        .as_u64()
        .unwrap();
    let b = doc.execute("caption.add", json!({"track":track,"time":1016064000000_i64,"duration":254016000000_i64,"text":"two"})).unwrap()["caption"]
        .as_u64()
        .unwrap();
    (Fixture::from_bytes(&doc.save(None).unwrap(), Default::default()), track, a, b)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_changed_caption_track_lock_is_an_eligibility_conflict() {
    for unrelated in [false, true] {
        let (f, track, a, _) = captions();
        let (_, basis) = f.inspect().await;
        f.colleague(&[("caption.setTrack", if unrelated { json!({"track":track,"language":"fr"}) } else { json!({"track":track,"locked":true}) })]);
        let answer =
            f.call("run", json!({"basis":basis,"steps":[{"command":"caption.set","params":{"id":format!("caption:{a}"),"text":"mine"}}]})).await;
        if unrelated {
            answer.unwrap();
        } else {
            assert_eq!(answer.unwrap_err()["error"]["code"], "conflict");
        }
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn caption_track_patch_is_refused_for_an_agent() {
    for same_field in [false, true] {
        let (f, track, a, _) = captions();
        let (_, basis) = f.inspect().await;
        f.colleague(&[if same_field {
            ("caption.setTrack", json!({"track":track,"language":"fr"}))
        } else {
            ("caption.setText", json!({"caption":a,"text":"colleague"}))
        }]);
        assert_refused_to_an_agent(
            &f,
            json!({"basis":basis,"steps":[{"command":"caption.setTrack","params":{"track":track,"language":"de"}}]}),
            "caption.setTrack",
        )
        .await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn caption_style_patch_is_refused_for_an_agent() {
    for same_field in [false, true] {
        let (f, track, _, _) = captions();
        let (_, basis) = f.inspect().await;
        f.colleague(&[if same_field {
            ("caption.setStyle", json!({"track":track,"fontSize":31}))
        } else {
            ("caption.setTrack", json!({"track":track,"name":"Theirs"}))
        }]);
        assert_refused_to_an_agent(
            &f,
            json!({"basis":basis,"steps":[{"command":"caption.setStyle","params":{"track":track,"fontSize":40}}]}),
            "caption.setStyle",
        )
        .await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn caption_trim_is_refused_for_an_agent() {
    for timing in [false, true] {
        let (f, _, a, b) = captions();
        let (_, basis) = f.inspect().await;
        f.colleague(&[if timing {
            ("caption.setTimes", json!({"caption":b,"start":889056000000_i64,"end":1270080000000_i64}))
        } else {
            ("caption.setText", json!({"caption":b,"text":"colleague"}))
        }]);
        assert_refused_to_an_agent(
            &f,
            json!({"basis":basis,"steps":[{"command":"caption.trim","params":{"caption":a,"edge":"out","delta":{"frames":120}}}]}),
            "caption.trim",
        )
        .await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_caption_add_holds_the_next_start_that_clamps_its_duration() {
    for timing in [false, true] {
        let (f, track, _, b) = captions();
        let (_, basis) = f.inspect().await;
        f.colleague(&[if timing {
            ("caption.setTimes", json!({"caption":b,"start":889056000000_i64,"end":1270080000000_i64}))
        } else {
            ("caption.setText", json!({"caption":b,"text":"colleague"}))
        }]);
        let answer = f
            .call(
                "run",
                json!({"basis":basis,"steps":[{"command":"caption.add","params":{"track":format!("track:{track}"),"start":3,"duration":3,"text":"mine"}}]}),
            )
            .await;
        if timing {
            assert_eq!(answer.unwrap_err()["error"]["code"], "conflict");
        } else {
            answer.unwrap();
        }
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn showing_all_captions_is_refused_for_an_agent() {
    for enabled in [false, true] {
        let (f, track, a, _) = captions();
        let (_, basis) = f.inspect().await;
        f.colleague(&[if enabled {
            ("caption.setTrack", json!({"track":track,"enabled":false}))
        } else {
            ("caption.setText", json!({"caption":a,"text":"colleague"}))
        }]);
        assert_refused_to_an_agent(&f, json!({"basis":basis,"steps":[{"command":"caption.showAll","params":{}}]}), "caption.showAll").await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn caption_move_by_ticks_is_refused_for_an_agent() {
    let (f, _, a, _) = captions();
    let (_, basis) = f.inspect().await;
    f.colleague(&[("sequence.settings", json!({"fps":30}))]);
    assert_refused_to_an_agent(
        &f,
        json!({"basis":basis,"steps":[{"command":"caption.move","params":{"caption":a,"delta":SECOND/8}}]}),
        "caption.move",
    )
    .await;
    f.shutdown().await;
}
