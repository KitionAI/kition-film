//! A host's replay of a live room, as Kition One assembles a version when everyone leaves: the
//! headless kit opens the checkpoint an editor saved (`model.open` with its KDM state snapshot and
//! blobs), starts live mode at the checkpoint's sequence (`model.liveStart`), receives the
//! ordered batches written after it by two people (`model.liveReceive`), and saves a file that is
//! the editors' own file, byte for byte.
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use kition_film_kit::FilmDocument;
use kition_headless::{Headless, KitInfo};
use kition_kit::{KitDocument, kdm::live_port::LiveRequest};
use kition_kit_server::KitBackend;
use serde_json::{Value, json};

const MANIFEST: &str = include_str!("../../../kit.json");
const NAME: &str = "Cut.kfilm";
const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn encode(bytes: &[u8]) -> String {
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8) | u32::from(*chunk.get(2).unwrap_or(&0));
        for k in 0..4 {
            out.push(if k <= chunk.len() { char::from(BASE64[((n >> (18 - 6 * k)) & 63) as usize]) } else { '=' });
        }
    }
    out
}

fn decode(text: &str) -> Vec<u8> {
    let (mut out, mut buffer, mut bits) = (Vec::new(), 0u32, 0u32);
    for byte in text.trim_end_matches('=').bytes() {
        let value = BASE64.iter().position(|known| *known == byte).expect("base64");
        buffer = (buffer << 6) | value as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xff) as u8);
        }
    }
    out
}

fn edit(doc: &mut FilmDocument, id: &str, params: Value) -> Value {
    doc.execute(id, params).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn write(doc: &mut FilmDocument, request: LiveRequest) {
    request.through(|ticket| doc.import_changes(ticket), |e| e.to_owned()).unwrap();
}

fn read(doc: &mut FilmDocument, request: LiveRequest) -> Vec<u8> {
    request.through(|ticket| doc.export_changes(ticket), |e| e.to_owned()).unwrap()
}

/// An editor joining the room from a checkpoint (its file and KDM state, saved together).
fn join(file: &[u8], snapshot: &[u8], blobs: &[u8], seq: u64) -> FilmDocument {
    let mut doc = FilmDocument::open_with_kdm_state(NAME, file, snapshot, blobs).unwrap();
    write(&mut doc, LiveRequest::Start(seq));
    doc
}

/// The server orders `writer`'s pending edit as batch `seq`: the writer accepts it, everyone
/// else receives it. Answers the batch, as the server's journal keeps it.
fn submit(editors: &mut [FilmDocument], writer: usize, seq: u64) -> Vec<u8> {
    let batch = read(&mut editors[writer], LiveRequest::Export);
    assert!(!batch.is_empty(), "editor {writer} has an edit for batch {seq}");
    for (i, doc) in editors.iter_mut().enumerate() {
        write(doc, if i == writer { LiveRequest::Accept(seq, batch.clone()) } else { LiveRequest::Receive(seq, batch.clone(), None) });
    }
    batch
}

fn title(doc: &mut FilmDocument, clip: &Value) -> String {
    edit(doc, "graphics.list", json!({"clip":clip}))["layers"][0]["text"].as_str().unwrap().to_owned()
}

#[test]
fn live_replay_of_an_editor_checkpoint_saves_the_editors_file() {
    // The room's first checkpoint: a project with two titles.
    let mut seed = FilmDocument::create(NAME, 128, 72).unwrap();
    let clips: Vec<Value> = (0..2)
        .map(|i| {
            edit(&mut seed, "graphics.newText", json!({"text":"T","track":i,"time":i64::from(i * 130) * 10_594_584_000_i64,"newClip":true}))["clip"]
                .clone()
        })
        .collect();
    let (file, snapshot, blobs) = (seed.save(None).unwrap(), seed.snapshot().unwrap(), seed.blobs().unwrap());
    let mut editors = vec![join(&file, &snapshot, &blobs, 0), join(&file, &snapshot, &blobs, 0)];

    // Two people edit live before the checkpoint an editor saves.
    edit(&mut editors[0], "clip.rename", json!({"clip":clips[0],"name":"alice"}));
    submit(&mut editors, 0, 1);
    edit(&mut editors[1], "clip.rename", json!({"clip":clips[1],"name":"bob"}));
    submit(&mut editors, 1, 2);
    let checkpoint = (editors[0].snapshot().unwrap(), editors[0].blobs().unwrap());

    // And after it: the batches the journal holds past the checkpoint, from both of them.
    let mut journal = Vec::new();
    edit(&mut editors[0], "graphics.setText", json!({"clip":clips[0],"layer":0,"text":"Alice"}));
    journal.push((3, submit(&mut editors, 0, 3)));
    edit(&mut editors[1], "graphics.setText", json!({"clip":clips[1],"layer":0,"text":"Bob"}));
    journal.push((4, submit(&mut editors, 1, 4)));
    edit(&mut editors[1], "clip.enable", json!({"clips":[clips[0]]}));
    journal.push((5, submit(&mut editors, 1, 5)));
    let saved = editors[0].save(None).unwrap();
    assert!(editors[1].save(None).unwrap() == saved, "the editors converged");
    assert_eq!((title(&mut editors[0], &clips[0]), title(&mut editors[0], &clips[1])), ("Alice".to_owned(), "Bob".to_owned()));

    // Everyone left: the host replays the journal on the checkpoint, headless.
    let mut kit =
        Headless::<FilmDocument>::with_kdm_state_port(KitInfo::from_manifest(MANIFEST, &["file.import"], kition_film_kit::EDITOR_STATE).unwrap());
    let opened = kit.model("model.open", json!({"name":NAME,"snapshot":encode(&checkpoint.0),"blobs":encode(&checkpoint.1)})).unwrap();
    let id = opened["documentId"].as_str().unwrap().to_owned();
    kit.model("model.liveStart", json!({"documentId":id,"seq":2})).unwrap_or_else(|e| panic!("model.liveStart on an editor's checkpoint: {e:?}"));
    for (seq, batch) in &journal {
        kit.model("model.liveReceive", json!({"documentId":id,"seq":seq,"changes":encode(batch)}))
            .unwrap_or_else(|e| panic!("model.liveReceive of batch {seq}: {e:?}"));
    }
    let replayed = kit.model("model.save", json!({"documentId":id})).unwrap();
    assert!(decode(replayed["data"].as_str().unwrap()) == saved, "the replayed file is the editors' file, byte for byte");
    let exported = kit.model("model.export", json!({"documentId":id})).unwrap();
    assert!(decode(exported["changes"].as_str().unwrap()) == editors[0].snapshot().unwrap(), "the replayed KDM state is the editors' KDM state");
}
