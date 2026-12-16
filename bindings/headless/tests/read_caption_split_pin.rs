//! Splitting captions consumes the sequence frame duration.
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn caption_split_is_refused_for_an_agent() {
    for change_rate in [true, false] {
        let mut doc = FilmDocument::open(FILE, &project(1)).unwrap();
        let added = doc.execute("caption.add", json!({"text":"Split this caption", "time":0,"duration":254016000000_i64})).unwrap();
        let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
        let (_, basis) = f.inspect().await;
        f.colleague(&[("sequence.settings", if change_rate { json!({"fps":30}) } else { json!({"name":"Independent"}) })]);
        let before = std::fs::read(f.file()).unwrap();
        let error = f
            .refused(
                "run",
                json!({"basis":basis,"steps":[{"command":"caption.split","params":{
                    "caption":added["caption"],"time":SECOND/2
                }}]}),
            )
            .await;
        assert_eq!(error["error"]["code"], "unknown-command", "change_rate={change_rate}: {error}");
        assert!(error["error"]["message"].as_str().unwrap_or_default().contains("caption.set {id"), "change_rate={change_rate}: {error}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before);
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn caption_timecode_and_tick_addresses_are_refused_for_an_agent() {
    for command in ["caption.add", "caption.setTimes"] {
        for timecode in [true, false] {
            let mut doc = FilmDocument::open(FILE, &project(1)).unwrap();
            doc.execute("sequence.settings", json!({"fps":29.97,"dropFrame":false})).unwrap();
            let caption = doc.execute("caption.add", json!({"text":"Original", "time":0,"duration":254016000000_i64})).unwrap()["caption"].clone();
            let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
            let (_, basis) = f.inspect().await;
            f.colleague(&[("sequence.settings", json!({"dropFrame":true}))]);
            let params = if command == "caption.add" {
                if timecode { json!({"text":"New", "timecode":"00:01:01:00"}) } else { json!({"text":"New", "time":61*SECOND}) }
            } else if timecode {
                json!({"caption":caption,"startTimecode":"00:01:01:00","endTimecode":"00:01:02:00"})
            } else {
                json!({"caption":caption,"start":61*SECOND,"end":62*SECOND})
            };
            let before = std::fs::read(f.file()).unwrap();
            let error = f.refused("run", json!({"basis":basis,"steps":[{"command":command,"params":params}]})).await;
            // `caption.add` in the editor's form (a timecode, or ticks in `time`) is a closed
            // form; `caption.setTimes` is the editor's command.
            let (code, kept) = if command == "caption.add" { ("invalid-params", "start") } else { ("unknown-command", "caption.set {id") };
            assert_eq!(error["error"]["code"], code, "{command}/timecode={timecode}: {error}");
            assert!(error["error"]["message"].as_str().unwrap_or_default().contains(kept), "{command}/timecode={timecode}: {error}");
            assert_eq!(std::fs::read(f.file()).unwrap(), before);
            f.shutdown().await;
        }
    }
}
