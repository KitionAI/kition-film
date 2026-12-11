//! Keyboard moves use selected geometry and the actual destination.
mod common;
use common::*;
use serde_json::json;

// The keyboard moves are the editor's; their premises are asserted on the editor's path (wasm
// tests `declarations_independent/media.rs` rows "timeline.nudge*", `moves_compare.rs`
// `keyboard_moves_compare_every_direction_links_boundaries_and_destination_overwrites`).
#[tokio::test(flavor = "multi_thread")]
async fn keyboard_moves_are_refused_for_an_agent() {
    for command in
        ["timeline.nudgeLeft", "timeline.nudgeRight", "timeline.nudgeLeft5", "timeline.nudgeRight5", "timeline.nudgeUp", "timeline.nudgeDown"]
    {
        let vertical = matches!(command, "timeline.nudgeUp" | "timeline.nudgeDown");
        for change in ["position", "destination", "appearance", "rate"] {
            if vertical && change == "rate" {
                continue;
            }
            let f = Fixture::new(3);
            let (seen, _) = f.inspect().await;
            let selected = v1(&seen)[2];
            let source = seen["video"][0]["items"][0]["item"].clone();
            let source_track = if command == "timeline.nudgeDown" { "V2" } else { "V1" };
            let destination = if command == "timeline.nudgeDown" {
                "V1"
            } else if command == "timeline.nudgeUp" {
                "V2"
            } else {
                "V1"
            };
            if command == "timeline.nudgeDown" {
                f.colleague(&[("timeline.move", json!({"moves":[{"clip":selected,"track":source_track,"time":2*SECOND}]}))]);
            }
            let (_, basis) = f.inspect().await;
            match change {
                "position" => {
                    f.colleague(&[("timeline.move", json!({"moves":[{"clip":selected,"track":source_track,"time":4*SECOND}]}))]);
                }
                "destination" => {
                    f.colleague(&[("timeline.place", json!({"item":source,"track":destination,"time":2*SECOND+SECOND/2,"duration":SECOND/4}))]);
                }
                "rate" => {
                    f.colleague(&[("sequence.settings", json!({"fps":30}))]);
                }
                _ => {
                    f.colleague(&[opacity(selected, 0.42)]);
                }
            }
            let before = std::fs::read(f.file()).unwrap();
            let refused = f.refused("run", json!({"basis":basis,"steps":[{"command":command,"on":[selected],"at":{"time":0.0}}]})).await;
            assert_eq!(refused["error"]["code"], "unknown-command", "{command}/{change}: {refused}");
            assert!(
                refused["error"]["message"].as_str().unwrap_or_default().contains("timeline.move {moves: [{id, track?, start}]}"),
                "{command}/{change}: {refused}"
            );
            assert_eq!(std::fs::read(f.file()).unwrap(), before, "{command}/{change}");
            f.shutdown().await;
        }
    }
}
