//! What an insert does beside placing its clips. It opens its room on every track that is not locked and
//! has its sync lock on, so a clip that runs across the place there, the music too, is cut in two and
//! falls silent (or dark) for the length of what was put in. The answer of an insert names them.

use kition_film_project::{CaptionTrack, ClipId, Project, Sequence, Track, TrackId};
use kition_media_time::Tick;
use serde_json::{Value, json};

use crate::Session;

/// A clip, or a caption, that an insert cut in two: `id` now ends at `start`, and `rest` goes on with the
/// rest of it, `duration` later.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cut {
    pub caption: bool,
    pub id: u64,
    pub rest: u64,
    pub start: Tick,
    pub duration: Tick,
}

/// The clips and captions an insert cut in two that opened `length` at `at` in the sequence `before`,
/// which is now `after`: those on the tracks other than `asked`.
pub fn cut_by_insert(before: &Sequence, after: &Sequence, (at, length): (Tick, Tick), asked: &[TrackId]) -> Vec<Cut> {
    // Each its number, start and end, before and after.
    let cut_on = |caption: bool, old: &[(u64, Tick, Tick)], new: &[(u64, Tick, Tick)]| {
        let across = old.iter().find(|clip| clip.1 < at && at < clip.2)?;
        let rest = new.iter().find(|clip| clip.1 == at + length && !old.iter().any(|old| old.0 == clip.0))?;
        let ends = new.iter().any(|clip| clip.0 == across.0 && clip.2 == at);
        ends.then_some(Cut { caption, id: across.0, rest: rest.0, start: at, duration: length })
    };
    let clips = |track: &Track| track.items.iter().map(|it| (it.id.0, it.start, it.end())).collect::<Vec<_>>();
    let captions = |track: &CaptionTrack| track.captions.iter().map(|c| (c.id.0, c.start, c.end())).collect::<Vec<_>>();
    let tracks = after.all_tracks().filter(|track| !asked.contains(&track.id));
    let of_clips = tracks.filter_map(|track| cut_on(false, &clips(before.track(track.id)?), &clips(track)));
    let of_captions = after.caption_tracks.iter().filter_map(|track| {
        let old = before.caption_tracks.iter().find(|old| old.id == track.id)?;
        cut_on(true, &captions(old), &captions(track))
    });
    of_clips.chain(of_captions).collect()
}

/// The `cut` of an editor command's answer, for the clips `placed` it inserted together into the open
/// sequence of the project `before`: their gap is as long as they are, from the first of them on.
pub(crate) fn told(before: &Project, s: &Session, placed: &[ClipId]) -> Vec<Value> {
    let Some(new) = s.active_sequence() else { return Vec::new() };
    let spans = || placed.iter().filter_map(|id| new.find_item(*id)).map(|(_, clip)| clip.range());
    let gap = spans().map(|span| span.start).min().zip(spans().map(|span| span.end()).max());
    gap.map(|(at, end)| told_of_gap(before, s, (at, end - at))).unwrap_or_default()
}

/// The `cut` of an editor command's answer, for an insert that opened the `gap` (its place and length) in
/// the open sequence of the project `before`: `[{clip | caption, rest, start, duration}]` on every track,
/// the ones the clips went on too.
pub(crate) fn told_of_gap(before: &Project, s: &Session, gap: (Tick, Tick)) -> Vec<Value> {
    let Some((old, new)) = s.state.active_sequence.and_then(|id| before.sequence(id)).zip(s.active_sequence()) else { return Vec::new() };
    let named = |cut: &Cut| {
        let mut out = json!({"rest": cut.rest, "start": cut.start.0, "duration": cut.duration.0});
        out[if cut.caption { "caption" } else { "clip" }] = json!(cut.id);
        out
    };
    cut_by_insert(old, new, gap, &[]).iter().map(named).collect()
}

#[cfg(test)]
mod tests {
    use kition_film_project::ClipId;
    use kition_media_time::TICKS_PER_SECOND;
    use serde_json::{Value, json};

    use crate::Session;

    /// A sequence with music of four seconds on A2, a caption over its second and third, and a shot of a
    /// second on V1 long after them: the session, the shot's item, the music, the caption and the shot.
    fn film() -> (Session, u64, u64, u64, u64) {
        let mut s = Session::default();
        s.execute("sequence.new", json!({"name": "Film", "fps": 24, "video": 2, "audio": 2})).unwrap();
        let bars = s.execute("item.newBarsAndTone", json!({"duration": 4 * TICKS_PER_SECOND})).unwrap()["item"].clone();
        let shot = s.execute("item.newColorMatte", json!({"color": {"rgb": "#FF0000"}, "duration": TICKS_PER_SECOND})).unwrap()["item"].clone();
        let music = s.execute("timeline.place", json!({"item": bars, "track": "A2", "time": 0})).unwrap()["clips"][0].clone();
        let put = s.execute("timeline.place", json!({"item": shot, "track": "V1", "time": 20 * TICKS_PER_SECOND})).unwrap();
        assert!(put.get("cut").is_none(), "{put}: only an insert cuts what it was not asked to");
        let captions = s.execute("caption.newTrack", json!({"name": "Words"})).unwrap()["track"].clone();
        let words = json!({"track": captions, "time": TICKS_PER_SECOND / 2, "duration": 2 * TICKS_PER_SECOND, "text": "Over the cut"});
        let caption = s.execute("caption.add", words).unwrap()["caption"].clone();
        s.execute("playhead.set", json!({"time": TICKS_PER_SECOND})).unwrap();
        (s, shot.as_u64().unwrap(), music.as_u64().unwrap(), caption.as_u64().unwrap(), put["clips"][0].as_u64().unwrap())
    }

    /// Every command that inserts says which clips and captions it cut in two on the other tracks, and
    /// which one goes on with the rest of each.
    #[test]
    fn an_insert_of_the_editor_names_what_it_cut_in_two() {
        type Run = fn(&mut Session, u64, u64) -> Value;
        let inserts: [(&str, Run); 5] = [
            ("timeline.place", |s, item, _| {
                s.execute("timeline.place", json!({"item": item, "track": "V1", "time": TICKS_PER_SECOND, "insert": true})).unwrap()
            }),
            ("source.insert", |s, item, _| {
                s.execute("source.open", json!({"id": item})).unwrap();
                s.execute("source.insert", json!({})).unwrap()
            }),
            ("timeline.move", |s, _, clip| {
                let to = json!([{"clip": clip, "track": "V1", "time": TICKS_PER_SECOND}]);
                s.execute("timeline.move", json!({"moves": to, "insert": true})).unwrap()
            }),
            ("edit.pasteInsert", |s, _, clip| {
                s.execute("timeline.select", json!({"clips": [clip]})).unwrap();
                s.execute("edit.copy", json!({})).unwrap();
                s.execute("edit.pasteInsert", json!({})).unwrap()
            }),
            ("clip.automateToSequence", |s, item, _| s.execute("clip.automateToSequence", json!({"items": [item], "method": "insert"})).unwrap()),
        ];
        for (command, insert) in inserts {
            let (mut s, item, music, caption, clip) = film();
            let answer = insert(&mut s, item, clip);
            let cut = answer["cut"].as_array().unwrap_or_else(|| panic!("{command}: {answer}"));
            let of = |kind: &str, id: u64| cut.iter().find(|cut| cut[kind] == id).unwrap_or_else(|| panic!("{command}: {answer}"));
            for (kind, id) in [("clip", music), ("caption", caption)] {
                let told = of(kind, id);
                assert_eq!((&told["start"], &told["duration"]), (&json!(TICKS_PER_SECOND), &json!(TICKS_PER_SECOND)), "{command}: {kind}");
            }
            let q = s.active_sequence().unwrap();
            let rest = q.find_item(ClipId(of("clip", music)["rest"].as_u64().unwrap())).unwrap().1;
            assert_eq!(rest.start.0, 2 * TICKS_PER_SECOND, "{command}");
            let rest = q.find_caption(ClipId(of("caption", caption)["rest"].as_u64().unwrap())).unwrap().1;
            assert_eq!((rest.start.0, rest.end().0), (2 * TICKS_PER_SECOND, TICKS_PER_SECOND * 7 / 2), "{command}");

            let (mut s, item, _, _, clip) = film();
            s.execute("timeline.setTrack", json!({"track": "A2", "locked": true})).unwrap();
            let answer = insert(&mut s, item, clip);
            assert!(answer["cut"].as_array().unwrap().iter().all(|cut| cut.get("clip").is_none()), "{command}: a locked track is whole: {answer}");
        }
    }
}
