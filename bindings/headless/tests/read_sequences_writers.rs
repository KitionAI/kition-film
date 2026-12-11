//! Saved-file writer pairs for sequence dependencies read independently.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_film_project::{ClipId, ItemId};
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

#[tokio::test(flavor = "multi_thread")]
async fn making_a_subsequence_is_refused_for_an_agent() {
    for related in [true, false] {
        let f = Fixture::new(4);
        f.colleague(&[("marker.markIn", json!({"time":SECOND})), ("marker.markOut", json!({"time":2*SECOND}))]);
        let (sequence, basis) = f.inspect().await;
        let track = sequence["video"][0]["id"].as_u64().unwrap();
        f.colleague(&[(
            "timeline.setTrack",
            if related { json!({"track":track,"name":"Copied name"}) } else { json!({"track":track,"muted":true}) },
        )]);
        assert_refused_to_an_agent(
            &f,
            json!({"basis":basis,"steps":[{"command":"sequence.makeSubsequence","params":{"name":"Mine"}}]}),
            "sequence.makeSubsequence",
        )
        .await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn simplifying_a_sequence_is_refused_for_an_agent() {
    for related in [true, false] {
        let f = Fixture::new(4);
        let (sequence, basis) = f.inspect().await;
        if related {
            f.colleague(&[("clip.rename", json!({"clip":v1(&sequence)[2],"name":"Copied clip"}))]);
        } else {
            rewrite(&f.file(), |p| {
                p.item_mut(ItemId(sequence["id"].as_u64().unwrap())).unwrap().metadata.insert("unrelated".into(), "theirs".into());
            });
        }
        assert_refused_to_an_agent(
            &f,
            json!({"basis":basis,"steps":[{"command":"sequence.simplify","params":{"name":"Mine"}}]}),
            "sequence.simplify",
        )
        .await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn gap_navigation_is_refused_for_an_agent() {
    for related in [true, false] {
        let f = Fixture::new(4);
        let (sequence, basis) = f.inspect().await;
        let clip = v1(&sequence)[3];
        if related {
            rewrite(&f.file(), |p| {
                let q = p.sequence_mut(ItemId(sequence["id"].as_u64().unwrap())).unwrap();
                q.find_item_mut(ClipId(clip)).unwrap().1.start.0 += SECOND;
            });
        } else {
            f.colleague(&[("clip.rename", json!({"clip":clip,"name":"Unrelated name"}))]);
        }
        assert_refused_to_an_agent(&f, json!({"basis":basis,"steps":[{"command":"sequence.goToNextGap","params":{}}]}), "sequence.goToNextGap").await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn track_insertion_holds_renumbered_names_but_not_mute() {
    for related in [true, false] {
        let f = Fixture::new(4);
        let (sequence, basis) = f.inspect().await;
        let track = sequence["video"][1]["id"].as_u64().unwrap();
        let v1 = f.track("V1").await;
        f.colleague(&[("timeline.setTrack", if related { json!({"track":track,"name":"Theirs"}) } else { json!({"track":track,"muted":true}) })]);
        let answer = f
            .call(
                "run",
                json!({"basis":basis,"steps":[{"command":"sequence.addTracks","params":{"sequence":format!("sequence:{}", sequence["id"]),"kind":"video","before":v1}}]}),
            )
            .await;
        if related {
            assert_eq!(answer.expect_err("renumbering reads old name")["error"]["code"], "conflict");
        } else {
            answer.unwrap_or_else(|error| panic!("mute does not affect renumbering: {error}"));
        }
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn empty_track_deletion_is_refused_for_an_agent() {
    for related in [true, false] {
        let f = Fixture::new(4);
        let (sequence, basis) = f.inspect().await;
        let v2 = sequence["video"][1]["id"].as_u64().unwrap();
        if related {
            f.colleague(&[("timeline.move", json!({"moves":[{"clip":v1(&sequence)[3],"track":v2,"time":3*SECOND}],"linked":false}))]);
        } else {
            f.colleague(&[("timeline.setTrack", json!({"track":sequence["video"][0]["id"],"name":"Kept"}))]);
        }
        assert_refused_to_an_agent(
            &f,
            json!({"basis":basis,"steps":[{"command":"sequence.deleteTracks","params":{"video":"empty"}}]}),
            "sequence.deleteTracks",
        )
        .await;
        f.shutdown().await;
    }
}

fn multicam() -> (Fixture, u64, u64, u64) {
    let mut doc = FilmDocument::open(FILE, &project(4)).unwrap();
    let sequence = doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap();
    let source = doc.execute("sequence.new", json!({"name":"Camera source","video":2,"audio":1})).unwrap()["sequence"].as_u64().unwrap();
    let media = doc.execute("item.newColorMatte", json!({"name":"Camera","duration":{"seconds": 2}})).unwrap()["item"].as_u64().unwrap();
    doc.execute("timeline.place", json!({"item":media,"track":"V1","time":{"seconds": 0}})).unwrap();
    doc.execute("timeline.place", json!({"item":media,"track":"V2","time":{"seconds": 0}})).unwrap();
    doc.execute("sequence.open", json!({"item":sequence})).unwrap();
    let clip = doc.execute("timeline.place", json!({"item":source,"track":"V2","time":{"seconds": 0},"duration":2*SECOND})).unwrap()["clips"][0]
        .as_u64()
        .unwrap();
    doc.execute("clip.multicamEnable", json!({"clips":[clip],"enabled":true})).unwrap();
    (Fixture::from_bytes(&doc.save(None).unwrap(), Default::default()), sequence, source, clip)
}

#[tokio::test(flavor = "multi_thread")]
async fn multicamera_switch_is_refused_for_an_agent() {
    for related in [true, false] {
        let (f, _, source, clip) = multicam();
        let (_, basis) = f.inspect().await;
        rewrite(&f.file(), |p| {
            if related {
                let q = p.sequence_mut(ItemId(source)).unwrap();
                q.video_tracks.reverse();
            } else {
                for item in p.items.values_mut() {
                    if let kition_film_project::ItemKind::Sequence(q) = &mut item.kind
                        && let Some((_, found)) = q.find_item_mut(ClipId(clip))
                    {
                        found.name = "Unrelated".into();
                    }
                }
            }
        });
        assert_refused_to_an_agent(
            &f,
            json!({"basis":basis,"steps":[{"command":"multicam.switchAngle","params":{"clips":[clip],"camera":1}}]}),
            "multicam.switchAngle",
        )
        .await;
        f.shutdown().await;
    }
}

#[test]
fn simplified_sequence_has_independent_object_identities() {
    let mut doc = FilmDocument::open(FILE, &project(4)).unwrap();
    let before = doc.inspect().unwrap()["sequence"].clone();
    let original = before["id"].as_u64().unwrap();
    let original_clips = v1(&before);
    doc.execute("sequence.simplify", json!({"name":"Copy"})).unwrap();
    let copy = doc.inspect().unwrap()["sequence"].clone();
    let copy_clips = v1(&copy);
    assert!(copy_clips.iter().all(|clip| !original_clips.contains(clip)), "copied clips must receive fresh stable identities");
    doc.execute("clip.rename", json!({"clip":copy_clips[0],"name":"Copy only"})).unwrap();
    doc.execute("sequence.open", json!({"item":original})).unwrap();
    assert_eq!(doc.inspect().unwrap()["sequence"]["video"][0]["items"][0]["name"], before["video"][0]["items"][0]["name"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn source_marker_edit_by_target_is_refused_for_an_agent() {
    for related in [true, false] {
        let mut doc = FilmDocument::open(FILE, &project(4)).unwrap();
        let source = doc.inspect().unwrap()["sequence"]["video"][0]["items"][0]["item"].as_u64().unwrap();
        doc.execute("source.open", json!({"item":source})).unwrap();
        let marker = doc.execute("marker.add", json!({"target":"source","time":0,"name":"Old"})).unwrap()["marker"].as_u64().unwrap();
        let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
        let view = f.kits.open(kition_kits::Caller::User, FILE).await.unwrap();
        f.kits
            .execute(kition_kits::Caller::User, view.kit_id, &view.document_id, "source.open", json!({"item":source}).as_object().unwrap().clone())
            .await
            .unwrap();
        let (_, basis) = f.inspect().await;
        rewrite(&f.file(), |p| {
            let item = p.item_mut(ItemId(source)).unwrap();
            if related {
                item.as_media_mut().unwrap().markers.iter_mut().find(|m| m.id.0 == marker).unwrap().name = "Theirs".into();
            } else {
                item.metadata.insert("description".into(), "Unrelated".into());
            }
        });
        // `target` and a bare `marker` number are not members of the agent's marker.edit: it names
        // a sequence's marker by `id` (`marker:<n>`).
        let before = std::fs::read(f.file()).unwrap();
        let refused = f
            .refused("run", json!({"basis":basis,"steps":[{"command":"marker.edit","params":{"target":"source","marker":marker,"name":"Mine"}}]}))
            .await;
        assert_eq!(refused["error"]["code"], "invalid-params", "{refused}");
        let message = refused["error"]["message"].as_str().unwrap_or_default();
        assert!(message.contains("target") || message.contains("`id`"), "the refusal names the member: {refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before, "a refused call leaves the file as it was");
        f.shutdown().await;
    }
}
