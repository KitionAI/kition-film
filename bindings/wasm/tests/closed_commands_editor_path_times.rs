//! The editor's own path of the marked-range commands an agent no longer runs (`sequence.lift`,
//! `sequence.extract`, `kit.json` `agent.editorOnly`): what the document holds after the person
//! runs one on a sequence another program has changed. A clip wholly inside the marked range goes,
//! pieces outside it stay, and for an extract every later piece moves up by the range's length,
//! whatever the other program did to the clips (moved one to another track, trimmed, slipped,
//! disabled, rippled or moved a later one). And an extract takes the captions in the range and
//! moves the later ones up, the captions another program deleted staying deleted.
//!
//! These are the results the headless `dense_time_addresses.rs` matrices asserted of an agent's
//! Lift and Extract merged over another program's change, before an agent's call of them became a
//! refusal.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_film_engine::project::{ClipId, ItemId, Project, Sequence, Track};
use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::json;

const FILE: &str = "Edit.kfilm";
/// Ticks in a second.
const SECOND: i64 = 254_016_000_000;

/// Ten one-second colour mattes end to end on V1, markers at 1.5, 4.5 and 8.5 s, a caption from
/// half a second before each, In at 4 s and Out at 5 s; with `below`, an empty fourth video track.
fn seed(below: bool) -> Vec<u8> {
    let mut doc = FilmDocument::create(FILE, 320, 180).unwrap();
    for n in 0..10 {
        let color = format!("#{:02x}{:02x}{:02x}", (n * 37) % 256, (n * 91) % 256, (n * 53) % 256);
        let matte = doc.execute("item.newColorMatte", json!({ "color": {"rgb": color}, "duration": 254016000000_i64 })).unwrap();
        doc.execute("timeline.place", json!({ "item": matte["item"], "track": "V1", "time": i64::from(n) * 254_016_000_000 })).unwrap();
    }
    for t in [1.5, 4.5, 8.5] {
        doc.execute("marker.add", json!({"time":kition_film_engine::time::Tick::from_seconds_f64(t).0,"name":format!("M{t}")})).unwrap();
        doc.execute(
            "caption.add",
            json!({"time":kition_film_engine::time::Tick::from_seconds_f64(t - 0.5).0,"duration":254016000000_i64,"text":format!("C{t}")}),
        )
        .unwrap();
    }
    doc.execute("marker.markIn", json!({"time":1016064000000_i64})).unwrap();
    doc.execute("marker.markOut", json!({"time":1270080000000_i64})).unwrap();
    let mut loaded = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap();
    if below {
        let sequence = sequence_id(&doc);
        let id = loaded.project.alloc_id();
        let seq = loaded.project.sequence_mut(ItemId(sequence)).unwrap();
        let mut empty = seq.video_tracks[2].clone();
        empty.id.0 = id;
        empty.items.clear();
        empty.transitions.clear();
        seq.video_tracks.push(empty);
    }
    kdm_model::file::encode(&loaded.project)
}

fn sequence_id(doc: &FilmDocument) -> u64 {
    doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap()
}

/// `bytes` with `change` made by another program to its sequence.
fn changed(bytes: &[u8], change: impl FnOnce(&mut Project, ItemId)) -> Vec<u8> {
    let sequence = ItemId(sequence_id(&FilmDocument::open(FILE, bytes).unwrap()));
    let mut loaded = kdm_model::file::decode(bytes).unwrap();
    change(&mut loaded.project, sequence);
    kdm_model::file::encode(&loaded.project)
}

fn sequence_of(bytes: &[u8]) -> Sequence {
    let id = sequence_id(&FilmDocument::open(FILE, bytes).unwrap());
    kdm_model::file::decode(bytes).unwrap().project.sequence(ItemId(id)).unwrap().clone()
}

/// Each track's clips as (start, duration, source In, item).
type Pieces = Vec<(i64, i64, i64, u64)>;

fn pieces(track: &Track) -> Pieces {
    let mut out: Pieces = track.items.iter().map(|c| (c.start.0, c.duration.0, c.source_in.0, c.item.0)).collect();
    out.sort();
    out
}

fn all_pieces(q: &Sequence) -> Vec<Pieces> {
    q.all_tracks().map(pieces).collect()
}

/// A lift or extract of `[a, b)`, modelled apart from the engine: what lies in the range goes,
/// pieces outside it stay, and for an extract every later piece moves up by the range's length.
fn range_model(q: &Sequence, a: i64, b: i64, extract: bool) -> Vec<Pieces> {
    q.all_tracks()
        .map(|track| {
            let mut out = Pieces::new();
            for c in &track.items {
                let (start, end) = (c.start.0, c.start.0 + c.duration.0);
                if !track.locked && end > a && start < b {
                    if start < a {
                        out.push((start, a - start, c.source_in.0, c.item.0));
                    }
                    if end > b {
                        let skipped = ((b - start) as f64 * c.speed.abs()).round() as i64;
                        out.push((if extract { a } else { b }, end - b, c.source_in.0 + skipped, c.item.0));
                    }
                } else if !track.locked && extract && start >= b {
                    out.push((start - (b - a), c.duration.0, c.source_in.0, c.item.0));
                } else {
                    out.push((start, c.duration.0, c.source_in.0, c.item.0));
                }
            }
            out.sort();
            out
        })
        .collect()
}

/// Another program's change of the clips, by name (the changes of the headless matrices).
fn change(p: &mut Project, sequence: ItemId, kind: &str) {
    let fresh = p.alloc_id();
    let q = p.sequence_mut(sequence).unwrap();
    let lane = q.video_tracks.iter().position(|t| !t.items.is_empty()).unwrap();
    let track = &mut q.video_tracks[lane];
    match kind {
        "ripple-insert-after" | "ripple-delete-after" | "speed-after" => {
            let at = 8;
            let deleting = kind == "ripple-delete-after";
            let shift = if deleting { -SECOND } else { SECOND };
            if deleting {
                track.items.remove(at);
            } else if kind == "ripple-insert-after" {
                let mut inserted = track.items[at].clone();
                inserted.id = ClipId(fresh);
                track.items.insert(at, inserted);
            } else {
                track.items[at].speed = 0.5;
                track.items[at].duration.0 += SECOND;
            }
            for clip in track.items.iter_mut().skip(at + usize::from(!deleting)) {
                clip.start.0 += shift;
            }
            for track in &mut q.caption_tracks {
                for caption in &mut track.captions {
                    if caption.start.0 >= (at as i64 + 1) * SECOND {
                        caption.start.0 += shift;
                    }
                }
            }
            for marker in &mut q.markers {
                if marker.start.0 >= (at as i64 + 1) * SECOND {
                    marker.start.0 += shift;
                }
            }
        }
        "move-track" => {
            let clip = q.video_tracks[lane].items.remove(4);
            q.video_tracks[2].items.push(clip);
        }
        "move-earlier-after" => {
            let start = track.items[7].start;
            track.items[7].start = track.items[8].start;
            track.items[8].start = start;
            track.items.sort_by_key(|c| c.start);
        }
        "move-track-after" => {
            let clip = q.video_tracks[lane].items.remove(8);
            q.video_tracks[2].items.push(clip);
        }
        "trim-head-after" => {
            let clip = &mut track.items[8];
            clip.start.0 += SECOND / 4;
            clip.source_in.0 += SECOND / 4;
            clip.duration.0 -= SECOND / 4;
        }
        "trim-tail-away-after" => track.items[8].duration.0 = SECOND / 4,
        _ => {
            let i = if kind.ends_with("after") { 8 } else { 4 };
            let clip = &mut track.items[i];
            match kind {
                "move-after" => clip.start.0 += SECOND * 3,
                "trim-head-away" => {
                    clip.start.0 += SECOND * 3 / 4;
                    clip.source_in.0 += SECOND * 3 / 4;
                    clip.duration.0 /= 4;
                }
                "trim-tail-away" => clip.duration.0 /= 4,
                "trim-tail-covered" | "trim-after" => clip.duration.0 = SECOND * 3 / 4,
                "slip-at" => clip.source_in.0 += SECOND / 4,
                "appearance-at" => clip.enabled = false,
                _ => panic!("unknown change {kind}"),
            }
            track.items.sort_by_key(|c| c.start);
        }
    }
}

/// The person's `command` (Lift or Extract) on `theirs` leaves exactly the range model of it, and
/// no clip the person saw wholly inside the range of `was` stays.
fn assert_range_result(command: &str, was: &[u8], theirs: &[u8], case: &str) {
    let (before, other) = (sequence_of(was), sequence_of(theirs));
    let mut doc = FilmDocument::open(FILE, theirs).unwrap();
    doc.execute(command, json!({})).unwrap_or_else(|error| panic!("{case}: {command}: {error}"));
    let now = sequence_of(&doc.save(None).unwrap());
    let frame = other.settings.frame_rate.frame_duration().0;
    let (a, b) = (before.mark_in.unwrap().0, before.mark_out.unwrap().0 + frame);
    let gone: Vec<_> = before.all_tracks().flat_map(|t| &t.items).filter(|c| c.start.0 >= a && c.start.0 + c.duration.0 <= b).map(|c| c.id).collect();
    assert!(gone.iter().all(|id| now.find_item(*id).is_none()), "{case}: a clip seen inside the range is still there");
    assert_eq!(all_pieces(&now), range_model(&other, a, b, command == "sequence.extract"), "{case}");
}

/// Lift and Extract after another program's change of a clip at or after the marked range (the
/// cells of `dense_time_matrix` and `strictly_after_time_matrix` the agent's call applied and
/// whose saved file was checked).
#[test]
fn lift_and_extract_after_another_programs_change_leave_the_range_model() {
    let lift = ["move-track", "trim-head-away", "trim-tail-away", "trim-tail-covered", "slip-at", "appearance-at"];
    let extract_more = ["ripple-insert-after", "ripple-delete-after", "move-after", "trim-after", "speed-after"];
    let after = ["move-earlier-after", "move-track-after", "trim-head-after", "trim-tail-away-after"];
    let was = seed(false);
    for kind in lift {
        let theirs = changed(&was, |p, q| change(p, q, kind));
        assert_range_result("sequence.lift", &was, &theirs, &format!("lift/{kind}"));
        assert_range_result("sequence.extract", &was, &theirs, &format!("extract/{kind}"));
    }
    for kind in extract_more {
        let theirs = changed(&was, |p, q| change(p, q, kind));
        assert_range_result("sequence.extract", &was, &theirs, &format!("extract/{kind}"));
    }
    let was = seed(true);
    for kind in after {
        let theirs = changed(&was, |p, q| change(p, q, kind));
        assert_range_result("sequence.extract", &was, &theirs, &format!("extract/{kind}"));
    }
}

/// Lift and Extract after another program moved a clip to V3 (the A cells of `range_edge_matrix`):
/// a clip wholly inside the range, moved or shrunk there, goes; a later clip moved before the
/// range, or an earlier one after it, stays where it was put (Lift).
#[test]
fn lift_and_extract_after_another_program_moved_a_clip_leave_the_range_model() {
    // (change, clip of V1, its new start in ms on V3, lift checked, extract checked)
    let cells = [
        ("inside-to-V3", 4, 4000, true, true),
        ("inside-shrink", 4, 0, false, true),
        ("later-to-before", 8, 1000, true, false),
        ("before-to-after", 1, 8000, true, false),
    ];
    let was = seed(false);
    for (case, index, millis, lift, extract) in cells {
        let theirs = changed(&was, |p, sequence| {
            let seq = p.sequence_mut(sequence).unwrap();
            if case == "inside-shrink" {
                let clip = &mut seq.video_tracks[0].items[index];
                clip.start.0 += SECOND / 4;
                clip.source_in.0 += SECOND / 4;
                clip.duration.0 = SECOND / 2;
                return;
            }
            let id = seq.video_tracks[0].items[index].id;
            seq.video_tracks[0].transitions.retain(|tr| tr.from != Some(id) && tr.to != Some(id));
            let mut clip = seq.video_tracks[0].items.remove(index);
            clip.start.0 = SECOND * millis / 1000;
            seq.video_tracks[2].items.push(clip);
            seq.video_tracks[2].items.sort_by_key(|c| c.start);
        });
        if lift {
            assert_range_result("sequence.lift", &was, &theirs, &format!("lift/{case}"));
        }
        if extract {
            assert_range_result("sequence.extract", &was, &theirs, &format!("extract/{case}"));
        }
    }
}

/// Extract after another program deleted the 8.5 s caption: the captions are those Extract leaves
/// of the unchanged sequence, less the deleted one (`caption_range_and_stored_marks_matrix`).
#[test]
fn extract_after_another_program_deleted_a_later_caption_keeps_it_deleted() {
    let was = seed(false);
    let mut alone = FilmDocument::open(FILE, &was).unwrap();
    alone.execute("sequence.extract", json!({})).unwrap();
    let mut want = sequence_of(&alone.save(None).unwrap()).caption_tracks;
    want[0].captions.retain(|c| c.text != "C8.5");
    let theirs = changed(&was, |p, sequence| {
        p.sequence_mut(sequence).unwrap().caption_tracks[0].captions.remove(2);
    });
    let mut doc = FilmDocument::open(FILE, &theirs).unwrap();
    doc.execute("sequence.extract", json!({})).unwrap();
    assert_eq!(sequence_of(&doc.save(None).unwrap()).caption_tracks, want);
}
