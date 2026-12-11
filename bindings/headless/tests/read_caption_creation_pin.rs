//! Returned caption-track ordinals and automatic C1 creation use membership.
mod common;
use common::*;
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn caption_creation_retains_the_track_membership_it_uses() {
    let mut missing = Vec::new();
    for command in ["caption.newTrack", "caption.add"] {
        let f = Fixture::new(0);
        let (details, basis) = f.read().await;
        f.colleague(&[("caption.newTrack", json!({"name":"Outside C1"}))]);
        if command == "caption.add" {
            // Add Caption with no track (C1 made when the sequence has none) is a form an agent
            // no longer writes: `caption.add` takes a caption track by id and `start`.
            let before = std::fs::read(f.file()).unwrap();
            let error = f.refused("run", json!({"basis":basis,"steps":[{"command":command,"params":{"text":"Mine","time":0}}]})).await;
            assert_eq!(error["error"]["code"], "invalid-params", "{command}: {error}");
            assert!(error["error"]["message"].as_str().unwrap_or_default().contains("start"), "{command}: {error}");
            assert_eq!(std::fs::read(f.file()).unwrap(), before, "{command}");
            f.shutdown().await;
            continue;
        }
        let params = json!({"sequence":details["sequences"][0]["id"],"name":"Mine"});
        let result = f.call("run", json!({"basis":basis,"steps":[{"command":command,"params":params}]})).await;
        match result {
            Err(error) => assert_eq!(error["error"]["code"], "conflict", "{command}: {error}"),
            Ok(_) => missing.push(command),
        }
        f.shutdown().await;
    }
    assert!(missing.is_empty(), "changed caption track membership accepted: {missing:?}");
}
