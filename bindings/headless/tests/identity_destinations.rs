//! Identity, insertion destinations and authored dependency boundaries.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

/// `film_batch`, the object model's batch, which the kit does not offer an agent: on the
/// environment's route (`call_as_environment`), as the environment calls it.
async fn batch(f: &Fixture, mut input: Value) -> Value {
    input["path"] = json!(FILE);
    match kition_kits::tools::call_as_environment(&f.kits, "film_batch", &input, f.options, ME).await {
        Some(Ok(output)) => output.output,
        Some(Err(error)) => panic!("film_batch: {}", error.structured()),
        None => panic!("film_batch is no tool"),
    }
}

/// The nest placement mode is the person's view state (Kit UI protocol 7n), not the file's: a
/// reopened file has the default mode, and the view state the host kept puts the person's back.
#[test]
fn nest_placement_mode_survives_save_and_reopen_through_the_view_state() {
    let mut doc = FilmDocument::open(FILE, &project(1)).unwrap();
    doc.execute("sequence.nestSequences", json!({"on":false})).unwrap();
    let saved = doc.save(None).unwrap();
    let mut plain = FilmDocument::open(FILE, &saved).unwrap();
    assert_eq!(plain.execute("sequence.nestSequences", json!({})).unwrap()["nest"], false, "the file keeps no mode: nests, toggled off");
    let mut reopened = FilmDocument::open(FILE, &saved).unwrap();
    assert!(reopened.restore_view(&doc.view_state()));
    assert_eq!(reopened.execute("sequence.nestSequences", json!({})).unwrap()["nest"], true);
}

#[tokio::test(flavor = "multi_thread")]
async fn model_timing_edits_settle_the_sequence_duration_in_the_receipt() {
    let f = Fixture::new(1);
    let (sequence, _) = f.inspect().await;
    let clip = v1(&sequence)[0];
    // An agent's times are seconds, on `film_batch` as on every tool.
    let answer = batch(&f, json!({"ops":[{"op":"set","target":clip_id(clip),"field":"duration","value":2}]})).await;
    assert!(
        answer["changes"]["changed"]
            .as_array()
            .unwrap()
            .iter()
            .any(|change| change["id"] == json!(sequence_id(&sequence["id"])) && change["fields"] == json!(["sequence.duration"])),
        "{answer}"
    );
    f.shutdown().await;
}

/// A ripple speed change (`clip.speedDuration` with `ripple`) is the editor's: an agent's call of it
/// is refused, naming `clip.set` (which keeps later clips where they are), and the file stays as
/// another program left it. Its premises (the later positions a ripple moves) are compared on the
/// editor's path (wasm `declarations_independent/direct_edits_compare.rs`).
#[tokio::test(flavor = "multi_thread")]
async fn ripple_speed_is_refused_for_an_agent() {
    for dependent in [true, false] {
        let f = Fixture::new(6);
        let (sequence, basis) = f.inspect().await;
        let clips = v1(&sequence);
        f.colleague(&[if dependent {
            ("timeline.move", json!({"moves":[{"clip":clips[4],"track":"V2","time":4*SECOND}],"linked":false}))
        } else {
            opacity(clips[0], 0.25)
        }]);
        let saved = std::fs::read(f.file()).unwrap();
        let refused = f
            .refused("run", json!({"basis":basis,"steps":[{"command":"clip.speedDuration","params":{"clips":[clips[2]],"speed":0.5,"ripple":true}}]}))
            .await;
        assert_eq!(refused["error"]["code"], "unknown-command", "{refused}");
        assert!(refused["error"]["message"].as_str().unwrap().contains("clip.set {ids"), "the refusal names the kept way: {refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), saved, "a refused call leaves the file as it was");
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn non_ripple_speed_does_not_hold_distant_later_placements() {
    let f = Fixture::new(6);
    let (sequence, basis) = f.inspect().await;
    let clips = v1(&sequence);
    f.colleague(&[("timeline.move", json!({"moves":[{"clip":clips[4],"track":"V2","time":4*SECOND}],"linked":false}))]);
    f.ok("run", json!({"basis":basis,"steps":[{"command":"clip.set","params":{"ids":[clip_id(clips[1])],"speed":2}}]})).await;
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn ripple_trim_and_roll_hold_the_neighbours_they_change() {
    for command in ["timeline.trim", "timeline.roll"] {
        for dependent in [true, false] {
            let f = Fixture::new(6);
            let (sequence, basis) = f.inspect().await;
            let clips = v1(&sequence);
            f.colleague(&[if dependent {
                ("timeline.move", json!({"moves":[{"clip":clips[3],"track":"V2","time":3*SECOND}],"linked":false}))
            } else {
                opacity(clips[0], 0.25)
            }]);
            // Three frames earlier at 24000/1001 fps, in seconds; a roll is timeline.trim's mode
            // `roll` at the clip's out edge (the cut with the clip after it).
            let delta = -3.0 * 1001.0 / 24000.0;
            let params = if command == "timeline.trim" {
                json!({"id":clip_id(clips[2]),"edge":"out","mode":"ripple","delta":delta})
            } else {
                json!({"id":clip_id(clips[2]),"edge":"out","mode":"roll","delta":delta})
            };
            let answer = f.call("run", json!({"basis":basis,"steps":[{"command":"timeline.trim","params":params}]})).await;
            if dependent {
                let error = answer.expect_err("the neighbouring placement changed");
                assert_eq!(error["error"]["code"], "conflict", "{command}: {error}");
            } else {
                answer.unwrap();
            }
            f.shutdown().await;
        }
    }
}

/// Placing a sequence expanded (`sequence.nestSequences` off) or nested, in the editor's form
/// (`time`, a bare item id), is the editor's: that an expanded placement rests on the nested
/// sequence's content and a nested one does not is asserted on the editor's path (wasm
/// `closed_commands_editor_path.rs` `an_expanded_nest_placement_rests_on_the_clips_it_copies`).
/// After the colleague changed a clip inside, the agent's run is refused, naming the kept way,
/// and nothing is written.
#[tokio::test(flavor = "multi_thread")]
async fn placing_a_sequence_expanded_or_nested_is_refused_for_an_agent() {
    for expand in [true, false] {
        let mut doc = FilmDocument::open(FILE, &project(3)).unwrap();
        let outer = doc.inspect().unwrap()["sequence"]["id"].clone();
        let clips = v1(&doc.inspect().unwrap()["sequence"]);
        doc.execute("timeline.select", json!({"clips":[clips[1]]})).unwrap();
        let inner = doc.execute("clip.nest", json!({"name":"Inner"})).unwrap()["sequence"].clone();
        doc.execute("sequence.nestSequences", json!({"on":!expand})).unwrap();
        doc.execute("sequence.open", json!({"item":inner})).unwrap();
        let inside = v1(&doc.inspect().unwrap()["sequence"])[0];
        doc.execute("sequence.open", json!({"item":outer})).unwrap();
        let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
        let (shown, basis) = f.inspect().await;
        assert_eq!(shown["id"], outer, "the file opens on its first sequence, the outer one");
        f.colleague(&[("sequence.open", json!({"item":inner})), opacity(inside, 0.25), ("sequence.open", json!({"item":outer}))]);
        // The file keeps no placement mode (it is the person's view state): nesting is the
        // default, and the run turns it off to expand.
        let mut steps = vec![json!({"command":"timeline.place","params":{"item":inner,"track":"V2","time":{"seconds": 6}}})];
        if expand {
            steps.insert(0, json!({"command":"sequence.nestSequences","params":{"on":false}}));
        }
        let before = std::fs::read(f.file()).unwrap();
        let refused = f.refused("run", json!({"basis":basis,"steps":steps})).await;
        // Expanding: `sequence.nestSequences` is the editor's command. Nesting: `timeline.place`
        // in the editor's form (`time`) is a member an agent does not send.
        let (code, kept) = if expand {
            ("unknown-command", "sequence.new then timeline.place {item, track, start}")
        } else {
            ("invalid-params", "write it as timeline.place {")
        };
        assert_eq!(refused["error"]["code"], code, "expand={expand}: {refused}");
        assert!(refused["error"]["message"].as_str().unwrap_or_default().contains(kept), "expand={expand}: {refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before, "expand={expand}: a refused call leaves the file as it was");
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_local_effect_does_not_hold_an_adjustment_layer() {
    for dependent in [true, false] {
        let f = Fixture::new(2);
        let (sequence, _) = f.inspect().await;
        let target = v1(&sequence)[0];
        let item = f.colleague(&[("item.newAdjustmentLayer", json!({"duration":{"seconds": 2}}))])[0]["item"].clone();
        f.colleague(&[("timeline.place", json!({"item":item,"track":"V2","time":{"seconds": 0}}))]);
        let (sequence, basis) = f.inspect().await;
        let adjustment = sequence["video"][1]["items"][0]["clip"].as_u64().unwrap();
        f.colleague(&[opacity(if dependent { target } else { adjustment }, 0.25)]);
        let answer = f.call("run", json!({"basis":basis,"steps":[set_opacity(target,0.75)]})).await;
        if dependent {
            assert!(answer.is_err(), "the authored effect changed");
        } else {
            answer.unwrap();
        }
        f.shutdown().await;
    }
}

/// Flattening a multi-camera clip (`clip.multicamFlatten`, after `sequence.open`) is the editor's:
/// an agent's run of it is refused, naming what to do instead, and the file stays as another
/// program left it. Its premises (the angle it copies) are compared on the editor's path (wasm
/// `declarations_independent/nest_flatten_compare.rs`).
#[tokio::test(flavor = "multi_thread")]
async fn multicam_flatten_is_refused_for_an_agent() {
    for dependent in [true, false] {
        let mut doc = FilmDocument::create(FILE, 64, 36).unwrap();
        let source =
            doc.execute("sequence.new", json!({"name":"Cameras","width":64,"height":36,"fps":24,"video":2,"audio":1})).unwrap()["sequence"].clone();
        for (track, color) in [("V1", "#ff0000"), ("V2", "#0000ff")] {
            let item = doc.execute("item.newColorMatte", json!({"color":{"rgb": color},"duration":{"seconds": 2}})).unwrap()["item"].clone();
            doc.execute("timeline.place", json!({"item":item,"track":track,"time":{"seconds": 0}})).unwrap();
        }
        let cameras = doc.inspect().unwrap()["sequence"].clone();
        let inside = cameras["video"][if dependent { 0 } else { 1 }]["items"][0]["clip"].as_u64().unwrap();
        let program = doc.execute("sequence.new", json!({"name":"Program","width":64,"height":36,"fps":24})).unwrap()["sequence"].clone();
        doc.execute("timeline.place", json!({"item":source,"track":"V1","time":{"seconds": 0}})).unwrap();
        let target = v1(&doc.inspect().unwrap()["sequence"])[0];
        doc.execute("clip.multicamEnable", json!({"clips":[target],"enabled":true})).unwrap();
        let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
        let (_, basis) = f.inspect().await;
        f.colleague(&[("sequence.open", json!({"item":source})), opacity(inside, 0.25), ("sequence.open", json!({"item":program}))]);
        // The file keeps no open sequence (the person's view state): the run opens the program.
        let steps = json!([{"command":"sequence.open","params":{"item":program}},{"command":"clip.multicamFlatten","params":{"clips":[target]}}]);
        let saved = std::fs::read(f.file()).unwrap();
        let refused = f.refused("run", json!({"basis":basis,"steps":steps})).await;
        assert_eq!(refused["error"]["code"], "unknown-command", "{refused}");
        assert!(refused["error"]["message"].as_str().unwrap().contains("nothing: which sequence is open is the editor's"), "{refused}");
        assert_eq!(std::fs::read(f.file()).unwrap(), saved, "a refused run leaves the file as it was");
        f.shutdown().await;
    }
}
