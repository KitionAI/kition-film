//! Independent-file writers for the effects dependency audit.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use kition_film_project::{ClipId, ItemId};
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

/// The agent's `step` (one of the editor's commands) is refused with `unknown-command` naming the
/// kept way, and the file stays as it was.
async fn assert_refused_for_an_agent(f: &Fixture, basis: &str, step: Value) {
    let command = step["command"].as_str().unwrap().to_owned();
    let before = std::fs::read(f.file()).unwrap();
    let error = f.refused("run", json!({"basis":basis,"steps":[step]})).await;
    assert_eq!(error["error"]["code"], "unknown-command", "{command}: {error}");
    let kept: String = kept_way(&command).chars().take(40).collect();
    assert!(error["error"]["message"].as_str().unwrap_or_default().contains(&kept), "{command}: {error}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "{command}: the refused call leaves the file as it was");
}

async fn linked_audio() -> (Fixture, u64, u64) {
    let f = Fixture::new(4);
    let (seq, _) = f.inspect().await;
    let clips = v1(&seq);
    rewrite(&f.file(), |p| {
        let q = p.sequence_mut(ItemId(seq["id"].as_u64().unwrap())).unwrap();
        let mut audio = q.video_tracks[0].items.remove(1);
        audio.link = Some(910);
        audio.effects = ["volume", "panner"].iter().map(|id| kition_film_project::find_effect(id).unwrap().instance()).collect();
        q.video_tracks[0].items[0].link = Some(910);
        q.audio_tracks[0].items.push(audio);
    });
    (f, clips[0], clips[1])
}

#[tokio::test(flavor = "multi_thread")]
async fn audio_gain_after_a_linked_audio_change_is_refused_for_an_agent() {
    for related in [true, false] {
        let (f, video, audio) = linked_audio().await;
        let (_, basis) = f.inspect().await;
        rewrite(&f.file(), |p| {
            let q = p.sequences().next().unwrap().id;
            let (_, clip) = p.sequence_mut(q).unwrap().find_item_mut(ClipId(audio)).unwrap();
            if related {
                clip.gain = -7.0;
            } else {
                clip.name = "colleague".into();
            }
        });
        assert_refused_for_an_agent(&f, &basis, json!({"command":"clip.audioGain","params":{"clips":[video],"mode":"set","gain":-3}})).await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn sound_type_after_a_linked_audio_change_is_refused_for_an_agent() {
    for related in [true, false] {
        let (f, video, audio) = linked_audio().await;
        let (_, basis) = f.inspect().await;
        rewrite(&f.file(), |p| {
            let q = p.sequences().next().unwrap().id;
            let (_, clip) = p.sequence_mut(q).unwrap().find_item_mut(ClipId(audio)).unwrap();
            if related {
                clip.audio_mixing = Some(kition_film_project::AudioMixing::new(kition_film_project::audio_mixing::AudioType::Dialogue));
            } else {
                clip.name = "colleague".into();
            }
        });
        assert_refused_for_an_agent(&f, &basis, json!({"command":"audioMixing.setType","params":{"clips":[video],"kind":"music"}})).await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn deleting_submix_after_a_send_or_fader_change_is_refused_for_an_agent() {
    for related in [true, false] {
        let f = Fixture::new(2);
        let sub = f.colleague(&[("mixer.addSubmix", json!({"name":"bus"}))])[0]["id"].as_u64().unwrap();
        f.colleague(&[("mixer.addSend", json!({"strip":"A1","target":sub,"level":-10}))]);
        let (_, basis) = f.inspect().await;
        f.colleague(&[if related {
            ("mixer.setSend", json!({"strip":"A1","send":0,"level":-6}))
        } else {
            ("mixer.setStrip", json!({"strip":"A1","volume":-6}))
        }]);
        {
            use kition_kit::KitDocument;
            let doc = kition_film_kit::FilmDocument::open(FILE, &std::fs::read(f.file()).unwrap()).unwrap();
            let held = doc.under("mixer.deleteSubmix", &json!({"strip":sub})).unwrap().unwrap();
            assert!(
                held.premises.iter().any(|p| p.fields.as_ref().is_some_and(|fs| fs.iter().any(|name| name.starts_with("props.mixer.sends")))),
                "dependent send declaration: {held:?}"
            );
        }
        assert_refused_for_an_agent(&f, &basis, json!({"command":"mixer.deleteSubmix","params":{"strip":sub}})).await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn automation_after_a_sample_rate_or_track_name_change_is_refused_for_an_agent() {
    for related in [true, false] {
        let f = Fixture::new(2);
        let (seq, basis) = f.inspect().await;
        if related {
            rewrite(&f.file(), |p| {
                p.sequence_mut(ItemId(seq["id"].as_u64().unwrap())).unwrap().settings.sample_rate = 96000;
            });
        } else {
            f.colleague(&[("mixer.setStrip", json!({"strip":"A1","name":"renamed"}))]);
        }
        assert_refused_for_an_agent(
            &f,
            &basis,
            json!({"command":"mixer.writeAutomation","params":{"strip":"A1","points":[[SECOND,-5],[2*SECOND,-8]]}}),
        )
        .await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn set_text_after_a_source_graphic_peers_change_is_refused_for_an_agent() {
    for related in [true, false] {
        let f = Fixture::new(1);
        let clip = f.colleague(&[("graphics.newText", json!({"newClip":true,"text":"initial","time":2*SECOND}))])[0]["clip"].as_u64().unwrap();
        f.colleague(&[("graphics.upgradeToSourceGraphic", json!({"clip":clip}))]);
        let mut peer = 0;
        rewrite(&f.file(), |p| {
            peer = p.alloc_id();
            let qid = p.sequences().next().unwrap().id;
            let q = p.sequence_mut(qid).unwrap();
            let (tid, source) = q.find_item(ClipId(clip)).unwrap();
            let mut copy = source.clone();
            copy.id = ClipId(peer);
            copy.start.0 += 8 * SECOND;
            q.track_mut(tid).unwrap().items.push(copy);
        });
        let (_, basis) = f.inspect().await;
        rewrite(&f.file(), |p| {
            let qid = p.sequences().next().unwrap().id;
            let (_, copy) = p.sequence_mut(qid).unwrap().find_item_mut(ClipId(peer)).unwrap();
            if related {
                copy.effect_mut("graphicText").unwrap().param_mut("text").unwrap().value = kition_film_project::ParamValue::Text("colleague".into());
            } else {
                copy.enabled = false;
            }
        });
        assert_refused_for_an_agent(&f, &basis, json!({"command":"graphics.setText","params":{"clip":clip,"layer":0,"text":"mine"}})).await;
        f.shutdown().await;
    }
}
