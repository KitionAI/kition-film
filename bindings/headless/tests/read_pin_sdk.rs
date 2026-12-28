//! Public SDK terminal replies and literal metadata paths, through the real process boundary.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn a_forced_close_is_refused_for_an_agent_and_never_saves_over_the_colleague() {
    for command in ["file.closeProject", "file.closeAllProjects"] {
        for tail in [false, true] {
            let f = Fixture::new(2);
            let (q, basis) = f.inspect().await;
            if !tail {
                f.colleague(&[("clip.rename", json!({"clip":v1(&q)[0],"name":"Colleague"}))]);
            }
            let bytes = std::fs::read(f.file()).unwrap();
            // A guarded close is last, as the SDK contract requires. Without a basis,
            // exercise terminal completion's notRun accounting for trailing steps too.
            let mut steps = vec![json!({"command":command,"params":{"force":true}})];
            if tail {
                steps.push(json!({"command":"bin.add","params":{"name":"Must not run"}}));
            }
            let mut input = json!({"steps":steps});
            if !tail {
                input["basis"] = json!(basis);
            }
            let error = f.refused("run", input).await;
            assert_eq!(error["error"]["code"], "unknown-command", "{command}/{tail}: {error}");
            assert!(
                error["error"]["message"]
                    .as_str()
                    .is_some_and(|message| message.contains("For an agent there is nothing: the host opens, saves and closes projects")),
                "{error}"
            );
            assert_eq!(std::fs::read(f.file()).unwrap(), bytes);
            f.shutdown().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn literal_metadata_writes_are_refused_for_an_agent() {
    for key in ["flag[id=7]", "a.b", "a/b", "a~b"] {
        for related in [false, true] {
            let f = Fixture::new(1);
            let (q, _) = f.inspect().await;
            let item = q["video"][0]["items"][0]["item"].clone();
            f.colleague(&[("metadata.set", json!({"id":item,"field":key,"value":"Observed"}))]);
            let (_, basis) = f.inspect().await;
            f.colleague(&[("metadata.set", json!({"id":item,"field":if related {key} else {"Other"},"value":"Colleague"}))]);
            let bytes = std::fs::read(f.file()).unwrap();
            let error =
                f.refused("run", json!({"basis":basis,"steps":[{"command":"metadata.set","params":{"id":item,"field":key,"value":"Agent"}}]})).await;
            assert_eq!(error["error"]["code"], "unknown-command", "{key}/{related}: {error}");
            assert!(
                error["error"]["message"]
                    .as_str()
                    .is_some_and(|message| message.contains("For an agent there is nothing: media files, proxies and links are the person's")),
                "{error}"
            );
            assert_eq!(std::fs::read(f.file()).unwrap(), bytes);
            f.shutdown().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn track_renumbering_guards_observed_names_and_rebases_a_distant_append() {
    for rename in [true, false] {
        let f = Fixture::new(2);
        let (_, basis) = f.inspect().await;
        let (sequence, v1) = (f.read().await.0["sequences"][0]["id"].clone(), f.track("V1").await);
        if rename {
            f.colleague(&[("timeline.setTrack", json!({"track":"V2","name":"Colleague"}))]);
        } else {
            f.colleague(&[("sequence.addTracks", json!({"video":1,"videoAfter":3}))]);
        }
        let answer = f
            .call("run", json!({"basis":basis,"steps":[{"command":"sequence.addTracks","params":{"sequence":sequence,"kind":"video","before":v1}}]}))
            .await;
        if rename {
            let error = answer.expect_err("renumbering reads the previously observed name");
            assert!(error["conflicts"].as_array().unwrap().iter().any(|conflict| conflict["reason"] == "changed"), "{error}");
        } else {
            answer.unwrap_or_else(|error| panic!("a distant newly added lane is rebased: {error}"));
            let (q, _) = f.inspect().await;
            assert_eq!(q["video"].as_array().unwrap().len(), 5);
        }
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_track_name_assigned_after_the_basis_refuses_a_renumbering_whoever_assigned_it() {
    for colleague in [false, true] {
        let f = Fixture::new(2);
        let (q, basis) = f.inspect().await;
        let original = q["video"][1]["name"].clone();
        let (sequence, v1, v2) = (f.read().await.0["sequences"][0]["id"].clone(), f.track("V1").await, f.track("V2").await);
        if colleague {
            f.colleague(&[("timeline.setTrack", json!({"track":"V2","name":"Temporary"}))]);
            let _ = f.inspect().await;
            f.colleague(&[("timeline.setTrack", json!({"track":"V2","name":original}))]);
        } else {
            f.ok("run", json!({"steps":[{"command":"timeline.setTrack","params":{"ids":[v2],"name":"Our assignment"}}]})).await;
        }
        let answer = f
            .call("run", json!({"basis":basis,"steps":[{"command":"sequence.addTracks","params":{"sequence":sequence,"kind":"video","before":v1}}]}))
            .await;
        // The colleague's name restored does not erase that it was assigned; our own earlier call may be
        // another agent's on this connection, so an older basis meets it too.
        let error = answer.expect_err("a name was assigned after the basis");
        assert!(error["conflicts"].as_array().unwrap().iter().any(|conflict| conflict["reason"] == "changed"), "{colleague}: {error}");
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_null_region_reaches_the_content_callback() {
    let f = Fixture::new(1);
    let view = f.kits.open(kition_kits::Caller::Agent, FILE).await.unwrap();
    let answer = f
        .kits
        .context(
            kition_kits::Caller::Agent,
            view.kit_id,
            &view.document_id,
            "context.content",
            json!({"id":"project","field":"~probe","region":null,"before":{}}).as_object().unwrap().clone(),
        )
        .await
        .unwrap_or_else(|error| panic!("a null region is a valid SDK ContentAsk and must reach the callback: {error}"));
    assert_eq!(answer.unwrap(), json!({"changed":null}));
    f.shutdown().await;
}
