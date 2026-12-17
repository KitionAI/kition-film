//! captions.rs (commands) appends a track and returns its ordinal. In the same
//! commands, Add Caption creates C1 only when the sequence has no caption tracks.
use super::sync_compare::normalized;
use kition_film_engine::project::ItemId;
use kition_film_kit::FilmDocument;
use kition_kit::{EditorState, KitDocument, Premise, Under};
use serde_json::{Value, json};

pub const PATHS: &[(&str, &str)] = &[("caption.newTrack", "append"), ("caption.add", "automatic C1")];
pub fn compared_path(command: &str, path: &str) -> bool {
    let hash = |s: &str| s.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3));
    PATHS.contains(&(command, path)) && hash(include_str!("../../../../crates/engine/engine/src/captions.rs")) == 0x94720a7b9a4e2337
}
pub fn more(command: &str) -> Vec<&'static str> {
    if command == "caption.add" { vec!["unconsumed-program-material", "unused-caption-playhead"] } else { vec![] }
}
fn leaf(sequence: u64, fields: &[&str]) -> Under {
    Under { premises: vec![Premise::on(json!(sequence)).fields(fields.iter().copied()).positions(Vec::<String>::new())], ..Default::default() }
}
#[test]
fn caption_creation_compares_append_counts_automatic_destinations_formats_and_time_spellings() {
    for populated in [false, true] {
        let mut doc = FilmDocument::create("Edit.kfilm", 64, 36).unwrap();
        let sequence = doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap();
        if populated {
            let source = doc.execute("item.newColorMatte", json!({"duration":1016064000000_i64})).unwrap()["item"].clone();
            doc.execute("timeline.place", json!({"item":source,"track":"V1","time":0})).unwrap();
        }
        let project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
        let q = project.sequence(ItemId(sequence)).unwrap();
        for address in [Value::Null, json!("C1"), json!("c1"), json!("1")] {
            for timing in [
                json!({}),
                json!({"time":254_016_000}),
                json!({"time":254016000000_i64}),
                json!({"frame":1}),
                json!({"timecode":"00:00:00:01"}),
                json!({"words":[{"text":"word","start":254016000000_i64,"end":508032000000_i64}]}),
            ] {
                for duration in [Value::Null, json!(0.0), json!(1.0)] {
                    let mut params = timing.clone();
                    params["track"] = address.clone();
                    params["duration"] = if duration.is_null() {
                        duration
                    } else {
                        json!(kition_film_engine::time::Tick::from_seconds_f64(duration.as_f64().unwrap()).0)
                    };
                    let mut want = leaf(
                        sequence,
                        if timing.get("timecode").is_some() {
                            &["sequence.settings.settings.frameRate", "sequence.settings.settings.dropFrame"]
                        } else {
                            &["sequence.settings.settings.frameRate"]
                        },
                    );
                    let at = if let Some(time) = timing.get("time") {
                        // ticks as given
                        time.as_i64().unwrap_or(254_016_000_000)
                    } else if timing.get("frame").is_some() || timing.get("timecode").is_some() {
                        q.settings.frame_rate.tick_of(1).0
                    } else {
                        0
                    };
                    super::marks_compare::program_material(q, at, &mut want);
                    assert_eq!(normalized(doc.under("caption.add", &params).unwrap().unwrap()), normalized(want), "automatic/{params}");
                }
            }
        }
        for count in 0..4 {
            let command = "caption.newTrack";
            let spec = doc.commands().into_iter().find(|s| s.id == command).unwrap();
            assert!(
                spec.enabled
                    && spec.mutates
                    && spec.targets.is_none()
                    && spec.objects.is_empty()
                    && spec.object_types.is_empty()
                    && spec.places.is_empty()
            );
            assert_eq!(spec.reads, vec![EditorState::Part]);
            let values = doc.derived(&[json!(sequence)], &["captionTrackCount".to_string()]).unwrap();
            assert_eq!(values.iter().find(|v| v.id == json!(sequence)).unwrap().values["captionTrackCount"], json!(count));
            for format in [Value::Null, json!("subtitle"), json!("cea608"), json!("cea708"), json!("teletext")] {
                for name in [Value::Null, json!("Named")] {
                    let params = json!({"format":format,"name":name,"language":"zh"});
                    assert_eq!(normalized(doc.under(command, &params).unwrap().unwrap()), normalized(leaf(sequence, &["~captionTrackCount"])));
                }
            }
            assert_eq!(doc.execute(command, json!({"name":"New"})).unwrap()["label"], json!(format!("C{}", count + 1)));
        }
        for &(command, path) in PATHS {
            assert!(compared_path(command, path));
        }
    }
}
