//! Fixed keyboard commands retain the fields they assign.
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::json;

// The targeted-track toggles are the editor's; their premises are asserted on the editor's path
// (wasm tests `declarations_independent/media.rs` rows "timeline.toggle*Targeted*",
// `track_flags_compare.rs` `targeted_flags_compare_empty_and_populated_lanes_default_and_explicit_target_sets`).
#[tokio::test(flavor = "multi_thread")]
async fn targeted_track_toggles_are_refused_for_an_agent() {
    for (command, track, flag) in [
        ("timeline.toggleMuteTargetedAudio", "A2", "muted"),
        ("timeline.toggleSoloTargetedAudio", "A2", "solo"),
        ("timeline.toggleOutputTargetedVideo", "V2", "enabled"),
    ] {
        for related in [false, true] {
            let f = Fixture::new(1);
            let (_, basis) = f.inspect().await;
            let mut params = json!({"track":track});
            if related {
                params[flag] = json!(flag != "enabled");
            } else {
                params["name"] = json!("Colleague's name");
            }
            f.colleague(&[("timeline.setTrack", params)]);
            let before = std::fs::read(f.file()).unwrap();
            let refused = f.refused("run", json!({"basis":basis,"steps":[{"command":command,"params":{}}]})).await;
            assert_eq!(refused["error"]["code"], "unknown-command", "{command}/related={related}: {refused}");
            assert!(
                refused["error"]["message"].as_str().unwrap_or_default().contains("nothing: the selection and track targets are the editor's"),
                "{command}: {refused}"
            );
            assert_eq!(std::fs::read(f.file()).unwrap(), before, "{command}/related={related}");
            f.shutdown().await;
        }
    }
}

// The volume shortcuts are the editor's; their premises are asserted on the editor's path (wasm
// tests `declarations_independent/media.rs` rows "clip.volume*" and "clip.nudgeVolume*",
// `volume_compare.rs` `keyboard_volume_compares_all_shortcuts_link_modes_recipient_kinds_and_animation`).
#[tokio::test(flavor = "multi_thread")]
async fn volume_shortcuts_are_refused_for_an_agent() {
    for command in [
        "clip.volumeUp",
        "clip.volumeDown",
        "clip.volumeUpMany",
        "clip.volumeDownMany",
        "clip.nudgeVolumeUp1",
        "clip.nudgeVolumeUp3",
        "clip.nudgeVolumeDown1",
        "clip.nudgeVolumeDown3",
    ] {
        for related in [false, true] {
            let mut doc = FilmDocument::create(FILE, 64, 36).unwrap();
            let item = doc.execute("item.newBarsAndTone", json!({"duration":508032000000_i64})).unwrap()["item"].clone();
            let placed = doc.execute("timeline.place", json!({"item":item,"time":SECOND,"track":"V1"})).unwrap();
            let video = placed["clips"][0].clone();
            let audio = placed["clips"][1].clone();
            let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
            let (_, basis) = f.inspect().await;
            f.colleague(&[if related {
                ("effect.setParam", json!({"clip":audio,"effect":"volume","param":"level","value":-12}))
            } else {
                ("clip.rename", json!({"clip":audio,"name":"Colleague's name"}))
            }]);
            let before = std::fs::read(f.file()).unwrap();
            let refused = f.refused("run", json!({"basis":basis,"steps":[{"command":command,"on":[video],"params":{}}]})).await;
            assert_eq!(refused["error"]["code"], "unknown-command", "{command}/related={related}: {refused}");
            assert!(
                refused["error"]["message"].as_str().unwrap_or_default().contains("effect.setParam {id, effect: <the volume effect's place>"),
                "{command}: {refused}"
            );
            assert_eq!(std::fs::read(f.file()).unwrap(), before, "{command}/related={related}");
            f.shutdown().await;
        }
    }
}
