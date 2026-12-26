//! [`crate::drag_limits`]: a drag held inside the limits is what its command applies on release.

use kition_film_project::{ClipId, TrackItem};
use kition_media_time::Tick;
use serde_json::{Value, json};

use crate::Session;
use crate::drag_limits::drag_limits;

fn demo() -> Session {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    for t in ["V2", "V3", "A2", "A3"] {
        s.execute("timeline.setTrack", json!({"track": t, "syncLock": false})).unwrap();
    }
    s
}

fn item(s: &Session, id: ClipId) -> TrackItem {
    s.active_sequence().unwrap().find_item(id).unwrap().1.clone()
}

/// The least and the most delta `clip` takes in the drag `p`.
fn limits(s: &Session, p: &Value, clip: ClipId) -> (Option<i64>, Option<i64>) {
    let answer = drag_limits(s, p).unwrap();
    let row =
        answer["clips"].as_array().unwrap().iter().find(|row| row["clip"] == json!(clip.0)).unwrap_or_else(|| panic!("no {clip:?} in {answer}"));
    (row["min"].as_i64(), row["max"].as_i64())
}

/// V1's clips and, of the first cut with a clip touching each side, its two clips.
fn cut(s: &Session) -> (ClipId, ClipId) {
    let items = &s.active_sequence().unwrap().video_tracks[0].items;
    items.windows(2).find(|w| w[0].end() == w[1].start).map(|w| (w[0].id, w[1].id)).unwrap()
}

/// Farther than any clip here, and still a time a command takes (2^53 ticks).
const FAR: i64 = 30_000 * kition_media_time::TICKS_PER_SECOND;

/// For every drag: a release far past either limit applies exactly the limit, one undo step.
#[test]
fn a_release_past_a_limit_stops_at_the_limit_the_drag_was_held_at() {
    let (left, right) = cut(&demo());
    // The left clip's Out and the right clip's In have media to spare after a trim makes some.
    let ready = || {
        let mut s = demo();
        s.execute("timeline.trim", json!({"clip": left.0, "edge": "out", "mode": "ripple", "delta": -kition_media_time::TICKS_PER_SECOND / 2}))
            .unwrap();
        s
    };
    for (kind, command, extra) in [
        ("trim", "timeline.trim", json!({"mode": "regular"})),
        ("ripple", "timeline.trim", json!({"mode": "ripple"})),
        ("stretch", "timeline.rateStretch", json!({})),
        ("roll", "timeline.roll", json!({})),
        ("slide", "timeline.slide", json!({})),
        ("slip", "timeline.slip", json!({})),
    ] {
        for edge in ["in", "out"] {
            for toward in [-1, 1] {
                let mut s = ready();
                let mut drag = json!({"kind": kind, "clip": left.0, "edge": edge, "left": left.0, "right": right.0});
                let (min, max) = limits(&s, &drag, left);
                let Some(limit) = (if toward < 0 { min } else { max }) else { continue };
                let before = item(&s, left);
                drag.as_object_mut().unwrap().remove("kind");
                drag["delta"] = json!(toward * FAR);
                for (key, value) in extra.as_object().unwrap() {
                    drag[key] = value.clone();
                }
                let revision = s.project.clone();
                if let Err(error) = s.execute(command, drag.clone()) {
                    // A ripple may still be refused for what later clips on other tracks need.
                    assert_eq!(kind, "ripple", "{command} {drag}: {error}");
                    continue;
                }
                let after = item(&s, left);
                let applied = match (kind, edge) {
                    ("slip", _) => after.source_in - before.source_in,
                    ("slide", _) => after.start - before.start,
                    ("roll", _) | ("trim" | "stretch", "out") => after.end() - before.end(),
                    ("trim" | "stretch", _) => after.start - before.start,
                    (_, "in") => before.duration - after.duration,
                    _ => after.duration - before.duration,
                };
                assert_eq!(applied, Tick(limit), "{kind} {edge} toward {toward}: {drag}");
                if applied != Tick::ZERO {
                    s.execute("edit.undo", json!({})).unwrap();
                    assert_eq!(crate::ignoring_next_id((*s.project).clone(), &revision), *revision, "{kind}: one undo step");
                    s.execute("edit.redo", json!({})).unwrap();
                    assert_eq!(item(&s, left).range(), after.range(), "{kind}: redone");
                }
            }
        }
    }
}

/// A clip one tick longer than its media (its length is in sequence frames, its media's is not) is
/// not shortened by a drag that would lengthen it.
#[test]
fn a_clip_past_the_end_of_its_media_is_left_alone_by_a_drag_outward() {
    let mut s = demo();
    let (left, right) = cut(&s);
    let project = s.project.clone();
    let length = crate::media_duration(&project, &s.media, item(&s, left).item).unwrap();
    // Its source starts where only one tick less than it needs is left.
    let over = length - item(&s, left).duration + Tick(1);
    let edited = std::sync::Arc::make_mut(&mut s.project);
    let sequence = s.state.active_sequence.unwrap();
    edited.sequence_mut(sequence).unwrap().find_item_mut(left).unwrap().1.source_in = over;
    let before = s.project.clone();
    for (command, drag) in [
        ("timeline.trim", json!({"kind": "trim", "clip": left.0, "edge": "out", "mode": "regular", "delta": FAR})),
        ("timeline.trim", json!({"kind": "ripple", "clip": left.0, "edge": "out", "mode": "ripple", "delta": FAR})),
        ("timeline.roll", json!({"kind": "roll", "left": left.0, "right": right.0, "delta": FAR})),
        ("timeline.slide", json!({"kind": "slide", "clip": right.0, "delta": FAR})),
        ("timeline.slip", json!({"kind": "slip", "clip": left.0, "delta": FAR})),
    ] {
        let clip = if command == "timeline.slide" { right } else { left };
        assert_eq!(limits(&s, &drag, clip).1, Some(0), "{drag}");
        let mut sent = drag.clone();
        sent.as_object_mut().unwrap().remove("kind");
        s.execute(command, sent).unwrap();
        assert_eq!(item(&s, left), *before.sequence(sequence).unwrap().find_item(left).unwrap().1, "{drag}");
    }
}

/// A trim of linked clips stops where the first of them must, and both report that one range.
#[test]
fn linked_clips_share_the_tighter_limit() {
    let mut s = demo();
    let q = s.active_sequence().unwrap();
    let v = q.video_tracks[0].items.last().unwrap().clone();
    let a = q.audio_tracks.iter().flat_map(|t| &t.items).find(|i| v.link.is_some() && i.link == v.link).unwrap().clone();
    // The sound alone is made shorter: its In can move less far right than the picture's.
    s.execute("sequence.linkedSelection", json!({"on": false})).unwrap();
    s.execute("timeline.trim", json!({"clip": a.id.0, "edge": "out", "mode": "regular", "delta": -(a.duration.0 / 2)})).unwrap();
    let alone = limits(&s, &json!({"kind": "trim", "clip": v.id.0, "edge": "in"}), v.id);
    s.execute("sequence.linkedSelection", json!({"on": true})).unwrap();
    let drag = json!({"kind": "trim", "clip": v.id.0, "edge": "in"});
    let linked = limits(&s, &drag, v.id);
    assert!(linked.1 < alone.1, "the shorter sound stops the trim: {linked:?} {alone:?}");
    assert_eq!(linked, limits(&s, &drag, a.id), "both clips are drawn to the same limit");
}

/// The read edits nothing, and what is not a drag is refused in words.
#[test]
fn reading_limits_changes_nothing_and_bad_drags_are_refused() {
    let s = demo();
    let (left, right) = cut(&s);
    let (project, revision) = (s.project.clone(), s.revision);
    drag_limits(&s, &json!({"kind": "roll", "left": left.0, "right": right.0})).unwrap();
    assert_eq!((*s.project).clone(), *project);
    assert_eq!(s.revision, revision);
    for bad in [
        json!({}),
        json!({"kind": "trim", "clip": left.0}),
        json!({"kind": "trim", "edge": "in"}),
        json!({"kind": "slip", "clip": 999_999}),
        json!({"kind": "roll", "left": right.0, "right": left.0}),
        json!({"kind": "turn", "clip": left.0}),
    ] {
        assert!(drag_limits(&s, &bad).is_err(), "{bad}");
    }
}
