//! The agent's commands: each a small function over the editor's commands (or the project, where
//! no command takes the value whole), its description and its parameters.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use kition_film_engine::commands::with_links;
use kition_film_engine::insert_cuts::{Cut, cut_by_insert};
use kition_film_engine::project::{
    ClipId, EffectInstance, EffectKind, ItemId, ItemKind, Label, MarkerKind, ParamValue, Sequence, Track, TrackId, TrackItem, TrackKind, graphic,
    passed,
};
use kition_film_engine::time::{FrameRate, TICKS_PER_SECOND, Tick, TimeRange};
use kition_film_engine::{EngineError, Session};
use serde_json::{Map, Value, json};

use super::keys::{members_alike, set_param, write_members};
use super::read::{layers_json, plays};
use super::time::{duration_of, on_frame, rate_of, text as time_text, tick_json, tick_member, ticks_of, time_of};
use super::{Res, Spec, TrackOf, bad, caption, clip, focus, item, marker, need, number_of, sequence, track, transition, typed};

// ---------- schema pieces ----------

pub(crate) fn id_of(kind: &str, required: bool, description: &str) -> Value {
    json!({ "type": "string", "pattern": format!("^{kind}:[0-9]+$"), "required": required, "description": description })
}

fn ids_of(kinds: &[&str], description: &str) -> Value {
    json!({ "type": "array", "required": true, "items": { "type": "string", "pattern": format!("^({}):[0-9]+$", kinds.join("|")) }, "description": description })
}

/// A time member: ticks to the kit, seconds to an agent (Kition converts, `agent::time`).
fn time_member(required: bool, description: &str) -> Value {
    tick_member(required, description)
}

fn flag(description: &str) -> Value {
    json!({ "type": "boolean", "required": false, "description": description })
}

fn text(required: bool, description: &str) -> Value {
    json!({ "type": "string", "required": required, "description": description })
}

const FRAME_RATE: &str =
    "{numerator, denominator}: {\"numerator\": 25, \"denominator\": 1} is 25 fps, {\"numerator\": 30000, \"denominator\": 1001} is 29.97 fps";
const LABELS: &str = "violet, iris, caribbean, lavender, cerulean, forest, rose, mango, purple, blue, teal, magenta, tan, green, brown, yellow";

fn frame_rate(required: bool) -> Value {
    json!({ "type": "object", "required": required, "description": format!("The frame rate, {FRAME_RATE}."), "properties": { "numerator": { "type": "integer", "required": true }, "denominator": { "type": "integer", "required": true } } })
}

/// A title's layers as written and read, back to front: each `{kind, enabled?, <parameter>: value
/// | {keys}}`, every parameter of a text or shape layer named, so that Kition reads the times of
/// its keys (`kdm.Keys`) from the agent's seconds.
fn layers_schema(description: &str) -> Value {
    let mut properties = Map::new();
    properties.insert("kind".into(), words(true, &["text", "shape"], "The layer's kind."));
    properties.insert("enabled".into(), flag("Shown (true by default)."));
    for effect in [graphic::TEXT_LAYER, graphic::SHAPE_LAYER] {
        for param in kition_film_engine::project::find_effect(effect).map(|def| def.params.as_slice()).unwrap_or_default() {
            properties.entry(param.id.to_owned()).or_insert_with(|| {
                json!({ "type": "json", "description": "A value, or {keys: [{time, value, easing?}]} to animate it.", "properties": { "keys": { "type": "array", "x-khp-type": "kdm.Keys" } } })
            });
        }
    }
    json!({ "type": "array", "required": true, "description": description, "items": { "type": "object", "additionalProperties": true, "properties": properties } })
}

fn words(required: bool, list: &[&str], description: &str) -> Value {
    json!({ "type": "string", "enum": list, "required": required, "description": description })
}

// ---------- helpers ----------

/// A time member as it is written.
fn written_time(command: &str, params: &Value, member: &str) -> Result<Option<Tick>, EngineError> {
    params.get(member).filter(|v| !v.is_null()).map(|v| time_of(v, member).map_err(|why| bad(command, why))).transpose()
}

/// A time member on the frames of `rate`.
fn frame_time(command: &str, params: &Value, member: &str, rate: FrameRate) -> Result<Option<Tick>, EngineError> {
    Ok(written_time(command, params, member)?.map(|time| on_frame(rate, time)))
}

/// The length on the frames of `rate` of what is written to last `duration` from `start`: from the
/// frame `start` lands on to the one its end lands on. The end is what is rounded, not the length:
/// what starts, in seconds, where this ends starts there in frames too, with no frame between them
/// and none in both.
fn length_from(rate: FrameRate, start: Tick, duration: Tick) -> Tick {
    on_frame(rate, start + duration) - on_frame(rate, start)
}

/// A length member of what is written to start at `start` ([`length_from`]). One that covers no frame,
/// its start and its end on the same one, is refused: a frame of it would be over what starts there next.
fn frame_length(command: &str, params: &Value, member: &str, rate: FrameRate, start: Tick) -> Result<Option<Tick>, EngineError> {
    let Some(v) = params.get(member).filter(|v| !v.is_null()) else { return Ok(None) };
    let written = duration_of(v, member).map_err(|why| bad(command, why))?;
    let length = length_from(rate, start, written);
    if length <= Tick::ZERO {
        return Err(bad(
            command,
            format!(
                "`{member}` {} from {} covers no frame: it starts and ends on the frame at {} ({} a frame here). Give it at least a frame, \
                 or leave it out",
                time_text(written),
                time_text(start),
                time_text(on_frame(rate, start)),
                time_text(rate.frame_duration())
            ),
        ));
    }
    Ok(Some(length))
}

/// The length member of a transition, which is written about a cut on a frame: its length alone is
/// rounded, to at least one frame.
fn cut_length(command: &str, params: &Value, member: &str, rate: FrameRate) -> Result<Option<Tick>, EngineError> {
    let written = params.get(member).filter(|v| !v.is_null()).map(|v| duration_of(v, member).map_err(|why| bad(command, why))).transpose()?;
    Ok(written.map(|length| on_frame(rate, length).max(rate.frame_duration())))
}

fn rate_of_sequence(s: &Session, sequence: ItemId) -> FrameRate {
    s.project.sequence(sequence).map_or(FrameRate::FPS_25, |q| q.settings.frame_rate)
}

fn bool_of(command: &str, params: &Value, member: &str) -> Result<Option<bool>, EngineError> {
    match params.get(member).filter(|v| !v.is_null()) {
        None => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(other) => Err(bad(command, format!("`{member}` is true or false, not {other}"))),
    }
}

fn str_of<'a>(command: &str, params: &'a Value, member: &str) -> Result<Option<&'a str>, EngineError> {
    match params.get(member).filter(|v| !v.is_null()) {
        None => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(other) => Err(bad(command, format!("`{member}` is text, not {other}"))),
    }
}

fn number_member(command: &str, params: &Value, member: &str) -> Result<Option<f64>, EngineError> {
    match params.get(member).filter(|v| !v.is_null()) {
        None => Ok(None),
        Some(v) => v.as_f64().filter(|n| n.is_finite()).map(Some).ok_or_else(|| bad(command, format!("`{member}` is a number, not {v}"))),
    }
}

fn clip_in(s: &Session, sequence: ItemId, id: ClipId) -> Option<&TrackItem> {
    s.project.sequence(sequence)?.find_item(id).map(|(_, it)| it)
}

fn track_in(s: &Session, sequence: ItemId, id: TrackId) -> Option<&Track> {
    s.project.sequence(sequence)?.track(id)
}

/// The clip ids of a sequence.
fn clip_ids(s: &Session, sequence: ItemId) -> Vec<ClipId> {
    s.project.sequence(sequence).map(|q| q.all_tracks().flat_map(|t| t.items.iter().map(|i| i.id)).collect()).unwrap_or_default()
}

fn typed_clips(ids: &[u64]) -> Vec<Value> {
    ids.iter().map(|n| typed("clip", *n)).collect()
}

/// The numbers in a list answer member.
fn numbers(value: &Value) -> Vec<u64> {
    value.as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default()
}

/// Moves each new clip's gain (dB) into its Volume effect's `level`, the one place a clip's
/// loudness is written: what the recipes place is then read and written back as `level`.
fn gain_to_level(s: &mut Session, sequence: ItemId, before: &[ClipId], label: &str) -> Result<Vec<u64>, EngineError> {
    let new: Vec<ClipId> = clip_ids(s, sequence).into_iter().filter(|id| !before.contains(id)).collect();
    let moved = new.clone();
    s.edit(label, move |p, _| {
        let q = p.sequence_mut(sequence).ok_or(EngineError::NoSequence)?;
        for id in &moved {
            let Some((_, it)) = q.find_item_mut(*id) else { continue };
            if it.gain == 0.0 {
                continue;
            }
            let gain = it.gain;
            if it.effect("volume").is_none()
                && let Some(def) = kition_film_engine::project::find_effect("volume")
            {
                it.effects.insert(0, def.instance());
            }
            if let Some(volume) = it.effect_mut("volume") {
                let level = volume.param("level").and_then(|p| p.value.as_f64()).unwrap_or(0.0);
                let entry = volume
                    .params
                    .entry("level".into())
                    .or_insert_with(|| kition_film_engine::project::Param::new(kition_film_engine::project::ParamValue::Float(0.0)));
                entry.value = kition_film_engine::project::ParamValue::Float(level + gain);
                for key in &mut entry.keyframes {
                    if let Some(v) = key.value.as_f64() {
                        key.value = kition_film_engine::project::ParamValue::Float(v + gain);
                    }
                }
                it.gain = 0.0;
            }
        }
        Ok(())
    })?;
    Ok(new.iter().map(|c| c.0).collect())
}

// ---------- media ----------

fn import(s: &mut Session, p: &Value) -> Res {
    const C: &str = "file.import";
    let path = str_of(C, p, "path")?.ok_or_else(|| bad(C, "`path` is missing"))?;
    let answer = super::premises::inner(s, C, json!({ "paths": [path] }))?;
    let made = numbers(&answer["items"]);
    let Some(first) = made.first() else {
        let why =
            answer["errors"].as_array().and_then(|e| e.first()).map_or_else(|| "it is not a media file the kit reads".to_owned(), Value::to_string);
        return Err(EngineError::Other(format!("{path} was not imported: {why}")));
    };
    Ok(json!({ "id": typed("item", *first) }))
}

fn color_matte(s: &mut Session, p: &Value) -> Res {
    const C: &str = "item.newColorMatte";
    let mut engine = json!({ "color": need(C, p, "color")? });
    if let Some(d) = p.get("duration").filter(|v| !v.is_null()) {
        engine["duration"] = json!(duration_of(d, "duration").map_err(|why| bad(C, why))?.0);
    }
    let answer = super::premises::inner(s, C, engine)?;
    Ok(json!({ "id": typed("item", answer["item"].as_u64().unwrap_or_default()) }))
}

// ---------- sequences and tracks ----------

fn sequence_settings_params(command: &str, p: &Value, engine: &mut Value) -> Result<Option<FrameRate>, EngineError> {
    if let Some(v) = str_of(command, p, "name")? {
        engine["name"] = json!(v);
    }
    for member in ["width", "height", "sampleRate"] {
        if let Some(v) = p.get(member).filter(|v| !v.is_null()) {
            let n = v.as_u64().filter(|n| *n > 0).ok_or_else(|| bad(command, format!("`{member}` is a whole number above 0, not {v}")))?;
            engine[member] = json!(n);
        }
    }
    let rate = p.get("frameRate").filter(|v| !v.is_null()).map(|v| rate_of(v, "frameRate").map_err(|why| bad(command, why))).transpose()?;
    if let Some(rate) = rate {
        if FrameRate::from_f64(rate.as_f64()) != rate {
            return Err(bad(command, format!("`frameRate` {}/{} is not a rate this kit keeps exactly: {FRAME_RATE}", rate.num, rate.den)));
        }
        engine["fps"] = json!(rate.as_f64());
    }
    Ok(rate)
}

fn sequence_new(s: &mut Session, p: &Value) -> Res {
    const C: &str = "sequence.new";
    let mut engine = json!({});
    sequence_settings_params(C, p, &mut engine)?;
    let answer = super::premises::inner(s, C, engine)?;
    let id = answer["sequence"].as_u64().unwrap_or_default();
    Ok(json!({ "id": typed("sequence", id) }))
}

fn sequence_settings(s: &mut Session, p: &Value) -> Res {
    const C: &str = "sequence.settings";
    let seq = sequence(s, C, need(C, p, "id")?, "id")?;
    let mut engine = json!({});
    sequence_settings_params(C, p, &mut engine)?;
    focus(s, seq);
    super::premises::inner(s, C, engine)?;
    Ok(json!({}))
}

fn add_track(s: &mut Session, p: &Value) -> Res {
    const C: &str = "sequence.addTracks";
    let seq = sequence(s, C, need(C, p, "sequence")?, "sequence")?;
    let kind = match str_of(C, p, "kind")? {
        Some("video") => TrackKind::Video,
        Some("audio") => TrackKind::Audio,
        other => return Err(bad(C, format!("`kind` is \"video\" or \"audio\" (a caption track is caption.newTrack), not {other:?}"))),
    };
    let tracks = s.project.sequence(seq).map(|q| q.tracks(kind).iter().map(|t| t.id).collect::<Vec<_>>()).unwrap_or_default();
    // Where the new track goes, as tracks before it in the stored order (bottom first for
    // video): directly above `before` (video), directly before it (audio); else on top or last.
    let after = match p.get("before").filter(|v| !v.is_null()) {
        None => tracks.len(),
        Some(v) => {
            let (owner, id, of) = track(s, C, v, "before")?;
            if owner != seq || of != TrackOf::Media(kind) {
                return Err(bad(
                    C,
                    format!("`before` is {v}: a {} track of the same sequence", if kind == TrackKind::Video { "video" } else { "audio" }),
                ));
            }
            let index = tracks.iter().position(|t| *t == id).unwrap_or(tracks.len());
            if kind == TrackKind::Video { index + 1 } else { index }
        }
    };
    focus(s, seq);
    let engine = if kind == TrackKind::Video {
        json!({ "video": 1, "audio": 0, "videoAfter": after })
    } else {
        json!({ "video": 0, "audio": 1, "audioAfter": after })
    };
    let answer = super::premises::inner(s, C, engine)?;
    let made = numbers(&answer[if kind == TrackKind::Video { "video" } else { "audio" }]);
    Ok(json!({ "id": typed("track", made.first().copied().unwrap_or_default()) }))
}

fn set_track(s: &mut Session, p: &Value) -> Res {
    const C: &str = "timeline.setTrack";
    let ids = need(C, p, "ids")?.as_array().filter(|a| !a.is_empty()).ok_or_else(|| bad(C, "`ids` is a list of track ids"))?.clone();
    for v in &ids {
        let (seq, id, of) = track(s, C, v, "ids")?;
        let TrackOf::Media(kind) = of else {
            set_caption_track(s, p, v, seq, id)?;
            continue;
        };
        let mut engine = json!({ "track": id.0 });
        for member in ["locked", "enabled", "muted", "solo"] {
            if let Some(b) = bool_of(C, p, member)? {
                if kind == TrackKind::Video && matches!(member, "muted" | "solo") {
                    return Err(bad(C, format!("`{member}` is an audio track's; {v} is a video track (`enabled` shows or hides it)")));
                }
                engine[member] = json!(b);
            }
        }
        if let Some(name) = str_of(C, p, "name")? {
            engine["name"] = json!(name);
        }
        for member in ["volume", "pan"] {
            if let Some(n) = number_member(C, p, member)? {
                if kind == TrackKind::Video {
                    return Err(bad(C, format!("`{member}` is an audio track's; {v} is a video track")));
                }
                if member == "pan" && !(-1.0..=1.0).contains(&n) {
                    return Err(bad(C, format!("`pan` is from -1 (left) to 1 (right), not {n}")));
                }
                if member == "volume" && !(-96.0..=15.0).contains(&n) {
                    return Err(bad(C, format!("`volume` is from -96 to 15 dB, not {n}")));
                }
                engine[member] = json!(n);
            }
        }
        focus(s, seq);
        super::premises::inner(s, C, engine)?;
    }
    Ok(json!({}))
}

/// `timeline.setTrack` on the caption track `id` of `seq`, written `v`.
fn set_caption_track(s: &mut Session, p: &Value, v: &Value, seq: ItemId, id: TrackId) -> Result<(), EngineError> {
    const C: &str = "timeline.setTrack";
    if let Some(member) = ["muted", "solo", "volume", "pan"].into_iter().find(|member| p.get(*member).is_some_and(|given| !given.is_null())) {
        return Err(bad(C, format!("`{member}` is an audio track's; {v} is a caption track (`enabled` shows or hides it)")));
    }
    let mut engine = json!({ "track": id.0 });
    for member in ["locked", "enabled"] {
        if let Some(b) = bool_of(C, p, member)? {
            engine[member] = json!(b);
        }
    }
    if let Some(name) = str_of(C, p, "name")? {
        engine["name"] = json!(name);
    }
    focus(s, seq);
    super::premises::inner(s, "caption.setTrack", engine)?;
    Ok(())
}

// ---------- clips ----------

fn place(s: &mut Session, p: &Value) -> Res {
    const C: &str = "timeline.place";
    let it = item(s, C, need(C, p, "item")?, "item")?;
    let (seq, tid, of) = track(s, C, need(C, p, "track")?, "track")?;
    let TrackOf::Media(kind) = of else { return Err(bad(C, "`track` is a video or audio track; a caption is caption.add")) };
    let rate = rate_of_sequence(s, seq);
    let start = written_time(C, p, "start")?.ok_or_else(|| bad(C, "`start` is missing: seconds on the sequence"))?;
    let insert = bool_of(C, p, "insert")?.unwrap_or(false);
    // The In and Out points a person marked on the item are theirs, for what they place: here it plays
    // from its own start (a subclip's in its media) to its own end.
    // A still, a matte without a length and an adjustment layer end too, after what the engine places of them.
    let length = s.project.item(it).map(|item| kition_film_engine::commands::item_length(s, item)).filter(|length| *length > Tick::ZERO);
    let (own_start, own_end, marked) = match s.project.item(it).map(|item| &item.kind) {
        Some(ItemKind::Subclip { range, .. }) => (range.start, Some(range.end()), false),
        Some(ItemKind::Media(media)) => (Tick::ZERO, length, media.mark_out.is_some()),
        _ => (Tick::ZERO, length, false),
    };
    let source_in = match p.get("sourceIn").filter(|v| !v.is_null()) {
        Some(v) => time_of(v, "sourceIn").map_err(|why| bad(C, why))?,
        None => own_start,
    };
    let mut engine = json!({ "item": it.0, "track": tid.0, "time": on_frame(rate, start).0, "insert": insert, "sourceIn": source_in.0 });
    if let Some(d) = frame_length(C, p, "duration", rate, start)? {
        engine["duration"] = json!(d.0);
    } else if let Some(end) = own_end
        && (source_in < own_start || source_in >= end)
    {
        // The editor gives even an empty source range a frame, replacing what is there.
        let range = format!("at least {} and less than {}", time_text(own_start), time_text(end));
        return Err(bad(C, format!("without a `duration`, `sourceIn` must be {range}. Got {}", time_text(source_in))));
    }
    let (picture, sounds) = plays(&s.project, it).ok_or_else(|| bad(C, format!("the media {} is a part of is missing", p["item"])))?;
    if kind == TrackKind::Video && !picture {
        return Err(bad(C, format!("{} has no picture: place it on an audio track", p["item"])));
    }
    if kind == TrackKind::Video && sounds > 0 {
        engine["audioTrack"] = json!("auto");
    }
    focus(s, seq);
    if marked
        && engine.get("duration").is_none()
        && let Some(item) = s.project.item(it)
    {
        engine["duration"] = json!((kition_film_engine::commands::item_length(s, item) - source_in).0);
    }
    let before = insert.then(|| s.project.sequence(seq).cloned()).flatten();
    let answer = super::premises::inner(s, C, engine)?;
    let ids = numbers(&answer["clips"]);
    let placed = ids.first().and_then(|n| clip_in(s, seq, ClipId(*n)));
    let mut out = json!({ "ids": typed_clips(&ids) });
    if let Some(placed) = placed {
        out["start"] = tick_json(placed.start);
        out["duration"] = tick_json(placed.duration);
    }
    if let (Some(before), Some(after)) = (&before, s.project.sequence(seq)) {
        told_of_insert(&mut out, before, after, &ids, &[tid]);
    }
    Ok(out)
}

/// What an insert opened: room of a length at a time, on its tracks.
type Room = (Tick, Tick);

/// Adds to the answer `out` of an insert into the sequence `before`, which is now `after`, what it did
/// beside placing `placed` (their numbers): `cut` ([`cut_json`]) of the tracks other than the ones
/// `asked` for, and `unsynced` ([`told_unsynced`]).
fn told_of_insert(out: &mut Value, before: &Sequence, after: &Sequence, placed: &[u64], asked: &[TrackId]) {
    let spans: Vec<TimeRange> = after.all_tracks().flat_map(|t| &t.items).filter(|it| placed.contains(&it.id.0)).map(TrackItem::range).collect();
    let room = spans.iter().map(|span| span.start).min().zip(spans.iter().map(|span| span.end()).max()).map(|(at, end)| (at, end - at));
    out["cut"] = room.map_or_else(|| json!([]), |room| cut_json(before, after, room, asked));
    told_unsynced(out, before, after, room);
}

/// The clips and captions the `room` an insert opened cut in two, on the tracks other than the ones
/// `asked` for: `[{id, rest, start, duration}]`, the clip `id` that now ends at `start`, the one that
/// goes on with the `rest` of it, and the `duration` the insert opened between them.
fn cut_json(before: &Sequence, after: &Sequence, room: Room, asked: &[TrackId]) -> Value {
    let cuts = cut_by_insert(before, after, room, asked);
    let named = |cut: &Cut| {
        let kind = if cut.caption { "caption" } else { "clip" };
        json!({ "id": typed(kind, cut.id), "rest": typed(kind, cut.rest), "start": tick_json(cut.start), "duration": tick_json(cut.duration) })
    };
    json!(cuts.iter().map(named).collect::<Vec<_>>())
}

/// The clips of `sequence` with their tracks, by id: for an answer that looks up as many as there are.
fn clips_by_id(sequence: &Sequence) -> HashMap<ClipId, (&Track, &TrackItem)> {
    let clips = sequence.all_tracks().flat_map(|track| track.items.iter().map(move |clip| (clip.id, (track, clip))));
    clips.inspect(|_| passed::one()).collect()
}

/// Adds to the answer `out` of a move or an insert (which opened `room`) in the sequence `before`, which
/// is now `after`, `unsynced`: the linked clips that played together and no longer do, because one of
/// them moved and the other, on a track that is locked or not synced, did not. Two clips of one item that
/// show the same moment of it at the same time play together, wherever they were. Without any, no member.
fn told_unsynced(out: &mut Value, before: &Sequence, after: &Sequence, room: Option<Room>) {
    let mut linked: BTreeMap<u64, Vec<&TrackItem>> = BTreeMap::new();
    for clip in before.all_tracks().flat_map(|track| &track.items) {
        if let Some(link) = clip.link {
            linked.entry(link).or_default().push(clip);
        }
    }
    if linked.values().all(|clips| clips.len() < 2) {
        return;
    }
    let (there, here) = (clips_by_id(before), clips_by_id(after));
    // The clip that shows what `clip` showed at `time`, and how far that moved.
    let now = |clip: &TrackItem, time: Tick| {
        let (track, same) = here.get(&clip.id)?;
        if time - clip.start < same.duration {
            return Some((same.id, same.start - clip.start));
        }
        let rests = track.items.iter().inspect(|_| passed::one()).filter(|rest| rest.item == clip.item && !there.contains_key(&rest.id));
        let moved = |rest: &TrackItem| [Tick::ZERO, room.map_or(Tick::ZERO, |room| room.1)].into_iter().find(|by| rest.range().contains(time + *by));
        rests.filter_map(|rest| Some((rest.id, moved(rest)?))).next()
    };
    // How far apart `one` and `other` are in the media they both play, at `time`, once `by` has moved them
    // apart: of two that play it alike.
    let offset = |one: &TrackItem, other: &TrackItem, time: Tick, by: Tick| {
        let shown = |clip: &TrackItem| clip.source_in.0 as f64 + (time - clip.start).0 as f64 * clip.speed.abs();
        let alike = one.item == other.item && one.speed == other.speed && !one.reverse && !other.reverse;
        alike.then(|| (shown(one) - shown(other) - by.0 as f64 * one.speed.abs()).abs())
    };
    let frame = before.settings.frame_rate.frame_duration().0 as f64;
    let mut apart = BTreeSet::new();
    for clips in linked.values() {
        for (index, one) in clips.iter().enumerate() {
            for other in &clips[index + 1..] {
                let (first, last) = (one.start.max(other.start), one.end().min(other.end()) - Tick(1));
                for time in [first, last].into_iter().filter(|_| first <= last) {
                    if let (Some(a), Some(b)) = (now(one, time), now(other, time))
                        && a.1 != b.1
                        && offset(one, other, time, a.1 - b.1).is_none_or(|offset| offset >= frame)
                    {
                        apart.extend([a.0.0, b.0.0]);
                    }
                }
            }
        }
    }
    if !apart.is_empty() {
        out["unsynced"] = json!(typed_clips(&apart.into_iter().collect::<Vec<_>>()));
    }
}

fn move_clips(s: &mut Session, p: &Value) -> Res {
    const C: &str = "timeline.move";
    let moves = need(C, p, "moves")?.as_array().filter(|a| !a.is_empty()).ok_or_else(|| bad(C, "`moves` is a list of {id, track?, start}"))?.clone();
    let mut engine_moves = Vec::new();
    let mut seq = None;
    let mut ids = Vec::new();
    for (index, m) in moves.iter().enumerate() {
        if let Some(other) = m.as_object().and_then(|o| o.keys().find(|k| !matches!(k.as_str(), "id" | "track" | "start"))) {
            return Err(bad(C, format!("move {index} has `{other}`: a move is {{id, track?, start}}")));
        }
        let (owner, current, id, kind) = clip(s, C, &m["id"], "id")?;
        if seq.is_some_and(|q| q != owner) {
            return Err(bad(C, "the clips of one move are of one sequence"));
        }
        seq = Some(owner);
        let to = match m.get("track").filter(|v| !v.is_null()) {
            Some(v) => {
                let (to_seq, to, of) = track(s, C, v, "track")?;
                if to_seq != owner || of != TrackOf::Media(kind) {
                    return Err(bad(C, format!("move {index}: `track` is a track of the clip's kind in its sequence")));
                }
                to
            }
            None => current,
        };
        let rate = rate_of_sequence(s, owner);
        let start = frame_time(C, m, "start", rate)?.ok_or_else(|| bad(C, format!("move {index} has no `start`")))?;
        engine_moves.push(json!({ "clip": id.0, "track": to.0, "time": start.0 }));
        ids.push(id);
    }
    let seq = seq.ok_or(EngineError::NoSequence)?;
    focus(s, seq);
    let insert = bool_of(C, p, "insert")?.unwrap_or(false);
    let before = s.project.sequence(seq).cloned().ok_or(EngineError::NoSequence)?;
    if insert {
        // The engine leaves a linked clip that stays where it is (a move to another track alone) out of
        // the move, and the room the insert opens then pushes it away from the one it is linked to.
        let stay = linked_moves(&before, &engine_moves);
        engine_moves.extend(stay);
    }
    let asked: Vec<TrackId> = engine_moves[..ids.len()].iter().filter_map(|m| m["track"].as_u64().map(TrackId)).collect();
    let answer = super::premises::inner(s, C, json!({ "moves": engine_moves, "insert": insert, "linked": true }))?;
    let starts: Vec<Value> = ids.iter().map(|id| clip_in(s, seq, *id).map_or(Value::Null, |it| tick_json(it.start))).collect();
    let mut out = json!({ "starts": starts });
    if let Some(after) = s.project.sequence(seq) {
        if insert {
            told_of_insert(&mut out, &before, after, &numbers(&answer["moved"]), &asked);
        } else {
            told_unsynced(&mut out, &before, after, None);
        }
    }
    Ok(out)
}

/// The moves of the clips linked to the ones `moves` names and not named themselves, on unlocked tracks:
/// each on its own track, by as much as the clip it is linked to.
fn linked_moves(q: &Sequence, moves: &[Value]) -> Vec<Value> {
    let named: Vec<u64> = moves.iter().filter_map(|m| m["clip"].as_u64()).collect();
    let mut out: Vec<Value> = Vec::new();
    for m in moves {
        let (Some(clip), Some(start)) = (m["clip"].as_u64(), m["time"].as_i64()) else { continue };
        let Some((_, clip)) = q.find_item(ClipId(clip)) else { continue };
        for track in q.all_tracks().filter(|track| !track.locked) {
            for other in track.items.iter().filter(|other| other.link.is_some() && other.link == clip.link) {
                if !named.contains(&other.id.0) && !out.iter().any(|m| m["clip"] == other.id.0) {
                    out.push(json!({ "clip": other.id.0, "track": track.id.0, "time": other.start.0 + start - clip.start.0 }));
                }
            }
        }
    }
    out
}

fn trim(s: &mut Session, p: &Value) -> Res {
    const C: &str = "timeline.trim";
    let (seq, tid, id, _) = clip(s, C, need(C, p, "id")?, "id")?;
    let rate = rate_of_sequence(s, seq);
    let written = ticks_of(need(C, p, "delta")?, "delta").map_err(|why| bad(C, why))?;
    let delta = on_frame(rate, written);
    if delta == Tick::ZERO {
        return Err(bad(
            C,
            format!("`delta` {} rounds to no frame here ({} a frame): nothing to trim", time_text(written), time_text(rate.frame_duration())),
        ));
    }
    let mode = str_of(C, p, "mode")?.unwrap_or("regular");
    let edge = str_of(C, p, "edge")?;
    let need_edge = || edge.filter(|e| matches!(*e, "in" | "out")).ok_or_else(|| bad(C, format!("`edge` is \"in\" or \"out\" for mode {mode}")));
    focus(s, seq);
    // The engine refuses a clip on a locked track, and one linked to it there. Asked here, the refusal
    // says which clip it is and how to unlock its track.
    let changed = if mode == "roll" { vec![id] } else { with_links(s, &[id]) };
    unlocked(s, C, seq, &[id], &changed)?;
    match mode {
        "regular" | "ripple" => {
            super::premises::inner(s, C, json!({ "clip": id.0, "edge": need_edge()?, "mode": mode, "delta": delta.0 }))?;
        }
        "roll" => {
            let edge = need_edge()?;
            let it = clip_in(s, seq, id).ok_or_else(|| bad(C, "no such clip"))?;
            let track = track_in(s, seq, tid).ok_or_else(|| bad(C, "no such track"))?;
            let neighbour = if edge == "out" {
                track.items.iter().find(|other| other.start == it.end()).map(|other| (id, other.id))
            } else {
                track.items.iter().find(|other| other.end() == it.start).map(|other| (other.id, id))
            };
            let (left, right) = neighbour
                .ok_or_else(|| bad(C, format!("mode roll moves a cut between two clips: {} has no clip against its {edge} edge", p["id"])))?;
            super::premises::inner(s, "timeline.roll", json!({ "left": left.0, "right": right.0, "delta": delta.0 }))?;
        }
        "slip" | "slide" => {
            if edge.is_some() {
                return Err(bad(C, format!("mode {mode} moves the whole clip and takes no `edge`")));
            }
            super::premises::inner(s, if mode == "slip" { "timeline.slip" } else { "timeline.slide" }, json!({ "clip": id.0, "delta": delta.0 }))?;
        }
        "rate" => {
            super::premises::inner(s, "timeline.rateStretch", json!({ "clip": id.0, "edge": need_edge()?, "delta": delta.0 }))?;
        }
        other => return Err(bad(C, format!("`mode` is regular, ripple, roll, slip, slide or rate, not {other:?}"))),
    }
    let it = clip_in(s, seq, id).ok_or_else(|| bad(C, "the clip is gone"))?;
    Ok(json!({ "start": tick_json(it.start), "duration": tick_json(it.duration), "sourceIn": tick_json(it.source_in), "speed": it.speed }))
}

/// Refuses a change of `clips` of `seq`, `named` among them, when one of them is on a locked track: locked,
/// a track keeps its clips as they are, those linked to a clip elsewhere too.
fn unlocked(s: &Session, command: &str, seq: ItemId, named: &[ClipId], clips: &[ClipId]) -> Result<(), EngineError> {
    let Some(q) = s.project.sequence(seq) else { return Ok(()) };
    let mut locked = None;
    for id in clips {
        let Some(track) = q.find_item(*id).and_then(|(track, _)| q.track(track)) else { continue };
        super::premises::hold_lock(track.id);
        if track.locked && locked.is_none() {
            locked = Some((id, track));
        }
    }
    let Some((id, track)) = locked else { return Ok(()) };
    let own = typed("clip", id.0);
    let which = if named.contains(id) { own.to_string() } else { format!("{own}, which is linked to what this changes,") };
    Err(locked_track(command, q, track.id, &format!("{which} is on ")))
}

/// Refuses `what` (the start of a sentence) on the caption track `track` of `seq` when it is locked.
fn captions_unlocked(s: &Session, command: &str, seq: ItemId, track: TrackId, what: &str) -> Result<(), EngineError> {
    match s.project.sequence(seq) {
        Some(q) if q.caption_tracks.iter().any(|t| t.id == track && t.locked) => Err(locked_track(command, q, track, what)),
        _ => Ok(()),
    }
}

/// [`captions_unlocked`] for a change of the caption `id`.
fn caption_unlocked(s: &Session, command: &str, seq: ItemId, id: ClipId) -> Result<(), EngineError> {
    let track = s.project.sequence(seq).and_then(|q| q.find_caption(id)).map(|(track, _)| track);
    track.map_or(Ok(()), |track| captions_unlocked(s, command, seq, track, &format!("{} is on ", typed("caption", id.0))))
}

/// Refuses to delete the locked `track` of `seq` with a clip on it that is not among the `named`, or with a
/// caption: a track takes what is on it along, and locked, it keeps that. Its clips go with it when a call
/// names them all beside it. A caption named goes before its track, and is refused there.
fn empty_or_unlocked(s: &Session, command: &str, seq: ItemId, track: TrackId, named: &[u64]) -> Result<(), EngineError> {
    let Some(q) = s.project.sequence(seq) else { return Ok(()) };
    let kept = if let Some(of) = q.caption_tracks.iter().find(|of| of.id == track) {
        of.captions.first().filter(|_| of.locked).map(|caption| typed("caption", caption.id.0))
    } else {
        let of = q.track(track).filter(|of| of.locked);
        of.and_then(|of| of.items.iter().find(|clip| !named.contains(&clip.id.0))).map(|clip| typed("clip", clip.id.0))
    };
    kept.map_or(Ok(()), |kept| Err(locked_track(command, q, track, &format!("this also deletes {kept} on "))))
}

/// The refusal of a change of what `what` names on the locked `track`.
fn locked_track(command: &str, q: &Sequence, track: TrackId, what: &str) -> EngineError {
    let (label, track) = (kition_film_edit::track_label(q, track), typed("track", track.0));
    bad(
        command,
        format!(
            "nothing was changed: {what}{label} ({track}), which is locked. If it may change, unlock the track first: \
             timeline.setTrack {{ids: [{track}], locked: false}}"
        ),
    )
}

fn razor(s: &mut Session, p: &Value) -> Res {
    const C: &str = "timeline.razor";
    let v = need(C, p, "id")?;
    let (kind, _) = number_of(C, v, "id", &["clip", "track"])?;
    let (seq, named, engine) = if kind == "clip" {
        let (seq, _, id, _) = clip(s, C, v, "id")?;
        (seq, Some(id), json!({ "clip": id.0 }))
    } else {
        let (seq, id, of) = track(s, C, v, "id")?;
        if of == TrackOf::Captions {
            return Err(bad(C, "`id` is a clip or a video or audio track"));
        }
        super::premises::hold_lock(id);
        if let Some(q) = s.project.sequence(seq).filter(|q| q.track(id).is_some_and(|t| t.locked)) {
            return Err(locked_track(C, q, id, "this cuts "));
        }
        (seq, None, json!({ "track": id.0 }))
    };
    let rate = rate_of_sequence(s, seq);
    let at = frame_time(C, p, "time", rate)?.ok_or_else(|| bad(C, "`time` is missing"))?;
    let mut engine = engine;
    engine["time"] = json!(at.0);
    focus(s, seq);
    // A clip linked to the one named stays whole on a locked track: it is not cut, and the answer says so.
    let mut uncut = Vec::new();
    if let Some(id) = named {
        unlocked(s, C, seq, &[id], &[id])?;
        for linked in with_links(s, &[id]) {
            let Some((track, clip)) = s.project.sequence(seq).and_then(|q| q.find_item(linked).and_then(|(t, it)| Some((q.track(t)?, it)))) else {
                continue;
            };
            super::premises::hold_lock(track.id);
            if track.locked && clip.start < at && at < clip.end() {
                uncut.push(linked.0);
            }
        }
    }
    let answer = super::premises::inner(s, C, engine)?;
    let mut out = json!({ "ids": typed_clips(&numbers(&answer["clips"])), "time": tick_json(at) });
    if !uncut.is_empty() {
        out["uncut"] = json!(typed_clips(&uncut));
    }
    Ok(out)
}

fn clip_set(s: &mut Session, p: &Value) -> Res {
    const C: &str = "clip.set";
    let ids = need(C, p, "ids")?.as_array().filter(|a| !a.is_empty()).ok_or_else(|| bad(C, "`ids` is a list of clip ids"))?.clone();
    let name = str_of(C, p, "name")?.map(str::to_owned);
    let enabled = bool_of(C, p, "enabled")?;
    let label =
        str_of(C, p, "label")?.map(|w| Label::from_word(w).ok_or_else(|| bad(C, format!("`label` is one of {LABELS}, not {w:?}")))).transpose()?;
    let speed = number_member(C, p, "speed")?;
    if let Some(speed) = speed
        && !(0.01..=100.0).contains(&speed)
    {
        return Err(bad(C, format!("`speed` is a ratio from 0.01 to 100 (1 is normal speed), not {speed}")));
    }
    let reverse = bool_of(C, p, "reverse")?;
    let new_item = p.get("item").filter(|v| !v.is_null()).map(|v| item(s, C, v, "item")).transpose()?;
    let mut by_sequence: Vec<(ItemId, Vec<ClipId>)> = Vec::new();
    let mut on_locked = Vec::new();
    for v in &ids {
        let (seq, track, id, _) = clip(s, C, v, "ids")?;
        if s.project.sequence(seq).and_then(|q| q.track(track)).is_some_and(|track| track.locked) {
            on_locked.push((seq, id));
        }
        match by_sequence.iter_mut().find(|(q, _)| *q == seq) {
            Some((_, list)) => list.push(id),
            None => by_sequence.push((seq, vec![id])),
        }
    }
    let simple = name.is_some() || enabled.is_some() || label.is_some();
    if new_item.is_some() || speed.is_some() || reverse.is_some() {
        for (seq, clips) in &by_sequence {
            focus(s, *seq);
            unlocked(s, C, *seq, clips, &with_links(s, clips))?;
            if let Some(new_item) = new_item {
                take_item(s, *seq, clips, new_item).map_err(|why| bad(C, why))?;
            }
        }
    } else if simple {
        // Rename, Enable and Label touch only the named clips, never their linked clips. They follow a
        // clip to the track somebody moved it to, a new one too: they rest on the lock that stops them,
        // not on the one of a track that is open.
        for (seq, id) in on_locked {
            unlocked(s, C, seq, &[id], &[id])?;
        }
    }
    let (mut short, mut clamped) = (Vec::new(), Vec::new());
    for (seq, clips) in by_sequence {
        if speed.is_some() || reverse.is_some() {
            focus(s, seq);
            for id in &clips {
                let it = clip_in(s, seq, *id).ok_or_else(|| bad(C, "no such clip"))?;
                let engine =
                    json!({ "clips": [id.0], "speed": speed.unwrap_or(it.speed), "reverse": reverse.unwrap_or(it.reverse), "ripple": false });
                super::premises::inner(s, "clip.speedDuration", engine)?;
            }
        }
        // After the speed, which says how much of the item the clip plays; before the name and the
        // label, which an item brings its own of.
        if let Some(new_item) = new_item {
            focus(s, seq);
            let answer = put_item(s, seq, &clips, new_item)?;
            short.extend(
                answer["short"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|clip| Some(json!({ "id": typed("clip", clip["clip"].as_u64()?), "duration": clip["shortBy"] }))),
            );
            clamped.extend(typed_clips(&numbers(&answer["sourceInClamped"])));
        }
        if simple {
            // What the editor's Rename, Enable and Label rest on, for each clip (written below in one edit).
            focus(s, seq);
            for id in &clips {
                if let Some(name) = &name {
                    super::premises::as_editor(s, "clip.rename", json!({ "clip": id.0, "name": name }), &[]);
                }
                if let Some(enabled) = enabled {
                    super::premises::as_editor(s, "clip.enable", json!({ "clips": [id.0], "enabled": enabled }), &[]);
                }
                if let Some(label) = label {
                    super::premises::as_editor(s, &format!("edit.label.{}", label.word()), json!({ "clips": [id.0] }), &[]);
                }
            }
            let (name, clips_for_edit) = (name.clone(), clips.clone());
            s.edit("Set Clip", move |project, _| {
                let q = project.sequence_mut(seq).ok_or(EngineError::NoSequence)?;
                for id in &clips_for_edit {
                    let (_, it) = q.find_item_mut(*id).ok_or_else(|| EngineError::Other("no such clip".into()))?;
                    if let Some(name) = &name {
                        it.name.clone_from(name);
                    }
                    if let Some(enabled) = enabled {
                        it.enabled = enabled;
                    }
                    if let Some(label) = label {
                        it.label = label;
                    }
                }
                Ok(())
            })?;
        }
    }
    let mut out = json!({});
    if new_item.is_some() {
        out["short"] = json!(short);
    }
    if !clamped.is_empty() {
        out["sourceInClamped"] = json!(clamped);
    }
    Ok(out)
}

/// Whether `clips` and the ones linked to them, which follow, can all play `item`; else what keeps
/// one from it.
fn take_item(s: &Session, seq: ItemId, clips: &[ClipId], item: ItemId) -> Result<(), String> {
    use kition_film_engine::render::remix;
    for id in with_links(s, clips) {
        let Some((track, clip)) = s.project.sequence(seq).and_then(|q| q.find_item(id).and_then(|(track, clip)| Some((q.track(track)?, clip))))
        else {
            continue;
        };
        if track.kind == TrackKind::Audio {
            // Which effects it has, not what they are set to.
            let effects = (0..=clip.effects.len()).map(|index| format!("effects.{index}.def"));
            super::premises::hold_clip(id, effects.chain(["props.audioStream".to_owned()]));
        }
        let own = typed("clip", id.0);
        let name = if clips.contains(&id) { own.to_string() } else { format!("{own}, which is linked to them,") };
        can_play(s, track.kind, clip, item).map_err(|why| format!("{name} cannot play {}: {why}", typed("item", item.0)))?;
        // Turned off, it would come back with the cuts of the other music.
        if clip.effects.iter().any(|effect| effect.effect == remix::EFFECT) {
            return Err(format!("{name} keeps its item: it is remixed, and its cuts are of the music it plays now"));
        }
    }
    Ok(())
}

/// Whether `clip` on a track of `kind` can play `item`, or its parent's media when it is a subclip;
/// else the reason.
fn can_play(s: &Session, kind: TrackKind, clip: &TrackItem, item: ItemId) -> Result<(), String> {
    let (picture, sounds) = plays(&s.project, item).ok_or("the media it is a part of is missing")?;
    match kind {
        TrackKind::Video if !picture => Err("the item has no picture".to_owned()),
        TrackKind::Audio if sounds == 0 => Err("the item has no sound".to_owned()),
        TrackKind::Audio if clip.audio_stream >= sounds => {
            Err(format!("the clip plays sound stream {} of its media, and the item has {sounds}", clip.audio_stream + 1))
        }
        _ => Ok(()),
    }
}

/// Puts `item` in `clips` and the ones linked to them. The channels a clip plays stay its own while the
/// item has them: also the first two of several, which a clip without a choice of its own plays, when the
/// item has a choice for the clips placed from it. When its source In moves, into the subclip `item`, its
/// keys move with it.
fn put_item(s: &mut Session, seq: ItemId, clips: &[ClipId], item: ItemId) -> Res {
    let before: Vec<TrackItem> = with_links(s, clips).into_iter().filter_map(|id| clip_in(s, seq, id).cloned()).collect();
    // Whether a clip played channels of its own choice, or the first two of its media's.
    let channels = |s: &Session, item: ItemId, stream: usize| {
        s.project.resolve_media(item).and_then(|(_, media, _)| Some(media.info.audio_streams.get(stream)?.channels)).unwrap_or(0)
    };
    let chosen: Vec<bool> = before.iter().map(|old| !old.source_channels.is_empty() || channels(s, old.item, old.audio_stream) > 1).collect();
    let ids: Vec<u64> = clips.iter().map(|id| id.0).collect();
    let answer = super::premises::inner(s, "clip.replaceFromBin", json!({ "clips": ids, "item": item.0, "keepSourceIn": true }))?;
    let mut kept = Vec::new();
    for (old, chosen) in before.iter().zip(chosen) {
        let Some(new) = clip_in(s, seq, old.id) else { continue };
        let mut clip = new.clone();
        let there = channels(s, item, old.audio_stream);
        if chosen && old.source_channels.iter().all(|channel| u32::from(*channel) < there) {
            clip.source_channels.clone_from(&old.source_channels);
        } else if old.audio_stream > 0 {
            // The item's own choice of channels is of its first stream.
            clip.source_channels.clear();
        }
        let moved = new.source_in - old.source_in;
        if moved != Tick::ZERO {
            super::premises::hold_clip(old.id, ["effects".to_owned()]);
            clip.effects.iter_mut().for_each(|effect| move_keys(effect, moved));
        }
        if clip != *new {
            kept.push(clip);
        }
    }
    if !kept.is_empty() {
        s.edit("Set Clip", move |project, _| {
            let q = project.sequence_mut(seq).ok_or(EngineError::NoSequence)?;
            for clip in kept {
                let (_, it) = q.find_item_mut(clip.id).ok_or_else(|| EngineError::Other("no such clip".into()))?;
                *it = clip;
            }
            Ok(())
        })?;
    }
    Ok(answer)
}

/// Moves every key of `effect` by `by`, in the time of the clip's media.
fn move_keys(effect: &mut EffectInstance, by: Tick) {
    let masks = effect.masks.iter_mut().flat_map(|mask| [&mut mask.path, &mut mask.feather, &mut mask.opacity, &mut mask.expansion]);
    for key in effect.params.values_mut().chain(masks).flat_map(|param| &mut param.keyframes) {
        key.time += by;
    }
}

fn delete(s: &mut Session, p: &Value) -> Res {
    const C: &str = "edit.delete";
    let ids = need(C, p, "ids")?.as_array().filter(|a| !a.is_empty()).ok_or_else(|| bad(C, "`ids` is a list of ids"))?.clone();
    let ripple = bool_of(C, p, "ripple")?.unwrap_or(false);
    // What stands on a clip or a track goes before it, and the clips after the tracks and all at once: a
    // clip that goes too is in the way of no gap that closes.
    const KINDS: [&str; 6] = ["transition", "caption", "marker", "track", "clip", "item"];
    let mut named = Vec::with_capacity(ids.len());
    for v in &ids {
        let (kind, _) = number_of(C, v, "ids", &["clip", "track", "transition", "marker", "caption", "item"])?;
        named.push((KINDS.iter().position(|of| *of == kind), kind, v));
    }
    named.sort_by_key(|(rank, ..)| *rank);
    let mut clips: Vec<(ItemId, Vec<u64>)> = Vec::new();
    for (_, _, v) in named.iter().filter(|(_, kind, _)| kind == "clip") {
        let (seq, _, id, _) = clip(s, C, v, "ids")?;
        match clips.iter_mut().find(|(of, _)| *of == seq) {
            Some((_, list)) if list.contains(&id.0) => {}
            Some((_, list)) => list.push(id.0),
            None => clips.push((seq, vec![id.0])),
        }
    }
    // What the call names itself: a clip linked to one of them is not named for its track's lock.
    let said = clips.clone();
    // The captions go at once too, each where the call found it. What they leave open beside clips that
    // ripple closes with the clips: time that both covered closes once.
    let mut captions: Vec<(ItemId, Vec<ClipId>)> = Vec::new();
    for (_, _, v) in named.iter().filter(|(_, kind, _)| kind == "caption") {
        let (seq, id) = caption(s, C, v, "ids")?;
        match captions.iter_mut().find(|(of, _)| *of == seq) {
            Some((_, list)) if list.contains(&id) => {}
            Some((_, list)) => list.push(id),
            None => captions.push((seq, vec![id])),
        }
    }
    let mut left: Vec<(ItemId, Vec<(TrackId, TimeRange)>)> = Vec::new();
    let mut open = Vec::new();
    for (_, kind, v) in named {
        match kind.as_str() {
            "clip" => {
                for (seq, mut list) in std::mem::take(&mut clips) {
                    list.retain(|id| clip_in(s, seq, ClipId(*id)).is_some());
                    let mut closed = Vec::new();
                    if !list.is_empty() {
                        focus(s, seq);
                        let these: Vec<ClipId> = list.iter().copied().map(ClipId).collect();
                        let deleted = with_links(s, &these);
                        unlocked(s, C, seq, &these, &deleted)?;
                        if let Some(q) = s.project.sequence(seq).filter(|_| ripple) {
                            closed = kition_film_edit::ripple_delete_spans(q, &deleted);
                            open.extend(kition_film_edit::ripple_delete_gaps(q, &deleted).into_iter().map(|(track, gap)| {
                                json!({ "track": typed("track", track.0), "start": tick_json(gap.start), "duration": tick_json(gap.duration) })
                            }));
                        }
                        super::premises::inner(s, if ripple { "edit.rippleDelete" } else { "edit.delete" }, json!({ "clips": list }))?;
                    }
                    for (_, times) in left.iter().filter(|(of, _)| *of == seq) {
                        s.edit("Ripple Delete Captions", |project, _| {
                            let q = project.sequence_mut(seq).ok_or(EngineError::NoSequence)?;
                            kition_film_edit::captions::close_deleted(q, times, &closed);
                            Ok(())
                        })?;
                    }
                }
            }
            "track" => {
                let (seq, id, of) = track(s, C, v, "ids")?;
                let going: Vec<u64> = said.iter().filter(|(of, _)| *of == seq).flat_map(|(_, list)| list.iter().copied()).collect();
                empty_or_unlocked(s, C, seq, id, &going)?;
                focus(s, seq);
                if of == TrackOf::Captions {
                    super::premises::inner(s, "caption.deleteTrack", json!({ "track": id.0 }))?;
                } else {
                    let track = s.project.sequence(seq).and_then(|q| q.track(id)).filter(|track| track.locked);
                    let on_it: Option<Vec<ClipId>> = track.map(|track| track.items.iter().map(|clip| clip.id).collect());
                    let params = json!({ "track": id.0 });
                    if let Some(on_it) = on_it {
                        // Its clips are all named and go here, so what is linked to them is named for the
                        // clips' turn.
                        let linked = with_links(s, &on_it);
                        if let Some((_, list)) = clips.iter_mut().find(|(of, _)| *of == seq) {
                            list.extend(linked.iter().map(|clip| clip.0).filter(|clip| !on_it.contains(&ClipId(*clip))));
                        }
                        super::premises::as_editor(s, "sequence.deleteTrack", params, &[]);
                        s.edit_sequence("Delete Track", |q, _, _| {
                            q.video_tracks.retain(|track| track.id != id);
                            q.audio_tracks.retain(|track| track.id != id);
                            Ok(())
                        })?;
                    } else {
                        super::premises::inner(s, "sequence.deleteTrack", params)?;
                    }
                }
            }
            "transition" => {
                let (seq, _, id) = transition(s, C, v, "ids")?;
                focus(s, seq);
                super::premises::inner(s, "sequence.removeTransition", json!({ "transitions": [id.0] }))?;
            }
            "marker" => {
                let (seq, id) = marker(s, C, v, "ids")?;
                s.edit("Delete Marker", move |project, _| {
                    let q = project.sequence_mut(seq).ok_or(EngineError::NoSequence)?;
                    q.markers.retain(|m| m.id != id);
                    Ok(())
                })?;
            }
            "caption" => {
                for (seq, list) in std::mem::take(&mut captions) {
                    for id in &list {
                        caption_unlocked(s, C, seq, *id)?;
                    }
                    focus(s, seq);
                    let with_clips = ripple && clips.iter().any(|(of, _)| *of == seq);
                    if let Some(q) = s.project.sequence(seq).filter(|_| with_clips) {
                        let times = list.iter().filter_map(|id| q.find_caption(*id)).map(|(track, caption)| (track, caption.range()));
                        left.push((seq, times.collect()));
                    }
                    let ids: Vec<u64> = list.iter().map(|id| id.0).collect();
                    super::premises::inner(s, "caption.delete", json!({ "captions": ids, "ripple": ripple && !with_clips }))?;
                }
            }
            _ => {
                let it = item(s, C, v, "ids")?;
                super::premises::inner(s, "project.delete", json!({ "items": [it.0] }))?;
            }
        }
    }
    Ok(if open.is_empty() { json!({}) } else { json!({ "open": open }) })
}

// ---------- transitions ----------

const ALIGNS: [&str; 3] = ["center", "start", "end"];

/// The members of a transition besides its place, kind, length and alignment: its parameters.
fn transition_params(command: &str, p: &Value, kind: &str, video: bool) -> Result<Map<String, Value>, EngineError> {
    let ekind =
        if video { kition_film_engine::project::EffectKind::VideoTransition } else { kition_film_engine::project::EffectKind::AudioTransition };
    let def = kition_film_engine::project::vtransition::find_transition(kind, ekind).filter(|def| def.id == kind).ok_or_else(|| {
        bad(
            command,
            format!(
                "`kind` {kind:?} is no {} transition: effect.list {{kind: \"{}\"}} lists them",
                if video { "video" } else { "audio" },
                if video { "videoTransition" } else { "audioTransition" }
            ),
        )
    })?;
    let mut params = Map::new();
    for (name, value) in p.as_object().into_iter().flatten() {
        if matches!(name.as_str(), "id" | "from" | "to" | "kind" | "duration" | "align" | "reverse") {
            continue;
        }
        if def.param(name).is_none() {
            let names: Vec<&str> = def.params.iter().map(|q| q.id).collect();
            return Err(bad(command, format!("{kind} has no parameter `{name}`: it has {}", names.join(", "))));
        }
        params.insert(name.clone(), value.clone());
    }
    Ok(params)
}

fn transition_add(s: &mut Session, p: &Value) -> Res {
    const C: &str = "transition.add";
    let from = p.get("from").filter(|v| !v.is_null()).map(|v| clip(s, C, v, "from")).transpose()?;
    let to = p.get("to").filter(|v| !v.is_null()).map(|v| clip(s, C, v, "to")).transpose()?;
    let (seq, tid, clip_id, kind, edge) = match (from, to) {
        (None, None) => {
            return Err(bad(C, "give `to` (the clip it fades into), `from` (the clip it fades out of), or both for the cut between them"));
        }
        (Some(a), Some(b)) => {
            let (left, right) = (clip_in(s, a.0, a.2), clip_in(s, b.0, b.2));
            if a.1 != b.1 || left.zip(right).is_none_or(|(l, r)| l.end() != r.start) {
                return Err(bad(C, "`from` and `to` are two clips of one track, `from` ending where `to` starts"));
            }
            (b.0, b.1, b.2, b.3, "in")
        }
        (Some(a), None) => (a.0, a.1, a.2, a.3, "out"),
        (None, Some(b)) => (b.0, b.1, b.2, b.3, "in"),
    };
    let kind_word = str_of(C, p, "kind")?
        .ok_or_else(|| bad(C, "`kind` is missing: the transition's kind, such as crossDissolve (video) or constantPower (audio)"))?;
    let video = kind == TrackKind::Video;
    let params = transition_params(C, p, kind_word, video)?;
    let rate = rate_of_sequence(s, seq);
    let duration = cut_length(C, p, "duration", rate)?.unwrap_or_else(|| on_frame(rate, Tick(TICKS_PER_SECOND)));
    let align = str_of(C, p, "align")?.unwrap_or("center");
    if !ALIGNS.contains(&align) {
        return Err(bad(C, format!("`align` is center, start or end, not {align:?}")));
    }
    let before: Vec<u64> = track_in(s, seq, tid).map(|t| t.transitions.iter().map(|x| x.id.0).collect()).unwrap_or_default();
    focus(s, seq);
    let engine = json!({ "clip": clip_id.0, "edge": edge, "effect": kind_word, "duration": duration.0, "align": align, "params": params, "reverse": bool_of(C, p, "reverse")?.unwrap_or(false) });
    super::premises::inner(s, if video { "sequence.applyVideoTransition" } else { "sequence.applyAudioTransition" }, engine)?;
    let made = track_in(s, seq, tid).and_then(|t| t.transitions.iter().find(|x| !before.contains(&x.id.0)));
    let made = made.ok_or_else(|| EngineError::Other("no transition was added".into()))?;
    Ok(json!({ "id": typed("transition", made.id.0), "start": tick_json(made.start), "duration": tick_json(made.duration) }))
}

fn transition_set(s: &mut Session, p: &Value) -> Res {
    const C: &str = "transition.set";
    let (seq, tid, id) = transition(s, C, need(C, p, "id")?, "id")?;
    let (kind_word, video) = {
        let t = track_in(s, seq, tid).ok_or_else(|| bad(C, "no such track"))?;
        let x = t.transitions.iter().find(|x| x.id == id).ok_or_else(|| bad(C, "no such transition"))?;
        (x.effect.effect.clone(), t.kind == TrackKind::Video)
    };
    if p.get("kind").is_some() {
        return Err(bad(C, "a transition keeps its kind: delete it (edit.delete) and add another (transition.add)"));
    }
    let params = transition_params(C, p, &kind_word, video)?;
    let rate = rate_of_sequence(s, seq);
    let mut engine = json!({ "transition": id.0 });
    if !params.is_empty() {
        engine["params"] = Value::Object(params);
    }
    if let Some(d) = cut_length(C, p, "duration", rate)? {
        engine["duration"] = json!(d.0);
    }
    if let Some(align) = str_of(C, p, "align")? {
        if !ALIGNS.contains(&align) {
            return Err(bad(C, format!("`align` is center, start or end, not {align:?}")));
        }
        engine["align"] = json!(align);
    }
    if let Some(reverse) = bool_of(C, p, "reverse")? {
        engine["reverse"] = json!(reverse);
    }
    focus(s, seq);
    super::premises::inner(s, "sequence.setTransition", engine)?;
    let x = track_in(s, seq, tid).and_then(|t| t.transitions.iter().find(|x| x.id == id)).ok_or_else(|| bad(C, "the transition is gone"))?;
    Ok(json!({ "start": tick_json(x.start), "duration": tick_json(x.duration), "align": super::read::align_word(x.align) }))
}

// ---------- effects ----------

/// The place in the clip's `effects` list (as film_inspect reads it, titles' layers left out) of
/// effect `n`, as the index in the stored list.
fn effect_index(command: &str, it: &TrackItem, value: &Value) -> Result<usize, EngineError> {
    let listed: Vec<usize> = it.effects.iter().enumerate().filter(|(_, e)| !graphic::is_layer(e)).map(|(i, _)| i).collect();
    let n = value.as_u64().and_then(|n| usize::try_from(n).ok()).ok_or_else(|| {
        bad(command, format!("`effect` is the effect's place in the clip's `effects` as film_inspect reads it, from 0 (not {value})"))
    })?;
    listed
        .get(n)
        .copied()
        .ok_or_else(|| bad(command, format!("`effect` is {n}: the clip has {} effects, 0 to {}", listed.len(), listed.len().saturating_sub(1))))
}

fn edit_clip<T>(
    s: &mut Session,
    label: &str,
    seq: ItemId,
    id: ClipId,
    f: impl FnOnce(&mut TrackItem, FrameRate) -> Result<T, EngineError>,
) -> Result<T, EngineError> {
    s.edit(label, move |project, _| {
        let q = project.sequence_mut(seq).ok_or(EngineError::NoSequence)?;
        let rate = q.settings.frame_rate;
        let (_, it) = q.find_item_mut(id).ok_or_else(|| EngineError::Other("no such clip".into()))?;
        f(it, rate)
    })
}

/// Refuses a change of the effects of `id`, a clip of `track`, while that is locked. As clip.set: the
/// change rests on a lock that stops it, not on that of an open track, which somebody may have made
/// since and moved the clip to.
fn effects_unlocked(s: &Session, command: &str, seq: ItemId, track: TrackId, id: ClipId) -> Result<(), EngineError> {
    if track_in(s, seq, track).is_some_and(|track| track.locked) {
        unlocked(s, command, seq, &[id], &[id])?;
    }
    Ok(())
}

fn effect_apply(s: &mut Session, p: &Value) -> Res {
    const C: &str = "effect.apply";
    let (seq, track, id, kind) = clip(s, C, need(C, p, "id")?, "id")?;
    effects_unlocked(s, C, seq, track, id)?;
    let effect = need(C, p, "effect")?.as_object().ok_or_else(|| bad(C, "`effect` is an object {kind, <parameter>: value, …}"))?.clone();
    let kind_word = effect
        .get("kind")
        .and_then(Value::as_str)
        .ok_or_else(|| bad(C, "`effect.kind` is missing: the effect's kind, as effect.list names it (gaussianBlur)"))?;
    let def = kition_film_engine::project::find_effect(kind_word)
        .ok_or_else(|| bad(C, format!("`effect.kind` {kind_word:?} is no effect: effect.list names them")))?;
    if def.intrinsic {
        return Err(bad(C, format!("{kind_word} is on every clip already: change it with effect.setParam")));
    }
    // An effect is applied with values; keys are written with effect.setParam, where Kition reads
    // their times (`kdm.Keys`).
    if let Some(name) = effect.iter().find(|(_, value)| value.get("keys").is_some()).map(|(name, _)| name) {
        return Err(bad(
            C,
            format!("`{name}` takes a value here: apply the effect, then animate it with effect.setParam {{id, effect, param, keys}}"),
        ));
    }
    let wanted =
        if kind == TrackKind::Video { kition_film_engine::project::EffectKind::Video } else { kition_film_engine::project::EffectKind::Audio };
    if def.kind != wanted {
        return Err(bad(C, format!("{kind_word} is not an effect for a {} clip", if kind == TrackKind::Video { "video" } else { "audio" })));
    }
    focus(s, seq);
    super::premises::inner(s, C, json!({ "clips": [id.0], "effect": kind_word }))?;
    let index = edit_clip(s, "Apply Effect", seq, id, |it, rate| {
        let at = it.effects.iter().rposition(|e| e.effect == kind_word).ok_or_else(|| EngineError::Other("the effect was not applied".into()))?;
        let snapshot = it.clone();
        write_members(C, &snapshot, rate, &mut it.effects[at], &effect)?;
        Ok(it.effects[..at].iter().filter(|e| !graphic::is_layer(e)).count())
    })?;
    Ok(json!({ "effect": index }))
}

fn effect_set(s: &mut Session, p: &Value) -> Res {
    const C: &str = "effect.setParam";
    let (seq, track, id, _) = clip(s, C, need(C, p, "id")?, "id")?;
    effects_unlocked(s, C, seq, track, id)?;
    let param =
        str_of(C, p, "param")?.ok_or_else(|| bad(C, "`param` is missing: the parameter's id, as film_inspect reads it in the effect"))?.to_owned();
    let (value, keys) = (p.get("value").filter(|v| !v.is_null()), p.get("keys").filter(|v| !v.is_null()));
    let written = match (value, keys) {
        (Some(v), None) => v.clone(),
        (None, Some(k)) => json!({ "keys": k }),
        _ => return Err(bad(C, "give `value` (one value) or `keys` (the whole list of keys), one of the two")),
    };
    let effect = need(C, p, "effect")?.clone();
    // What the editor's effect.setParam on that parameter rests on.
    if let Some((at, animated)) = clip_in(s, seq, id).and_then(|it| {
        let at = effect_index(C, it, &effect).ok()?;
        Some((at, it.effects[at].params.get(&param).is_some_and(|q| !q.keyframes.is_empty())))
    }) {
        focus(s, seq);
        let sample = value.cloned().or_else(|| keys.and_then(|k| k.get(0)).and_then(|k| k.get("value")).cloned()).unwrap_or(Value::Null);
        super::premises::as_editor(s, "effect.setParam", json!({ "clip": id.0, "effect": at, "param": param, "value": sample }), &[]);
        // Keys (written, or already there) sit on the clip's own time, which follows where the
        // clip is: such a write rests on the clip itself.
        if keys.is_some() || animated {
            super::premises::hold_named(s, C, p);
        }
    }
    edit_clip(s, "Change Effect Parameter", seq, id, |it, rate| {
        let at = effect_index(C, it, &effect)?;
        let snapshot = it.clone();
        let e: &mut EffectInstance = &mut it.effects[at];
        if e.def().and_then(|d| d.param(&param)).is_none() && !e.params.contains_key(&param) {
            let names: Vec<&str> = e.def().map(|d| d.params.iter().map(|q| q.id).collect()).unwrap_or_default();
            return Err(bad(C, format!("{} has no parameter `{param}`: it has {}", e.effect, names.join(", "))));
        }
        if e.effect == "opacity" || e.effect == "motion" {
            e.enabled = true;
        }
        set_param(C, &snapshot, rate, e, &param, &written)
    })?;
    Ok(json!({}))
}

fn effect_remove(s: &mut Session, p: &Value) -> Res {
    const C: &str = "effect.remove";
    let (seq, track, id, _) = clip(s, C, need(C, p, "id")?, "id")?;
    effects_unlocked(s, C, seq, track, id)?;
    let it = clip_in(s, seq, id).ok_or_else(|| bad(C, "no such clip"))?;
    let at = effect_index(C, it, need(C, p, "effect")?)?;
    if it.effects[at].def().is_some_and(|d| d.intrinsic) {
        return Err(bad(
            C,
            format!("{} is part of every clip and is not removed: set its parameters back with effect.setParam", it.effects[at].effect),
        ));
    }
    focus(s, seq);
    super::premises::inner(s, C, json!({ "clip": id.0, "index": at }))?;
    Ok(json!({}))
}

/// The effects and transitions there are, as the editor's `effect.list` answers them. That command
/// finds an `effect` only by its name or by an id in lower case, and answers an empty list for any
/// other: the one asked for is picked here, by its id, then by its name, and refused when there is
/// none.
fn effect_list(s: &mut Session, p: &Value) -> Res {
    const C: &str = "effect.list";
    let mut engine = p.as_object().cloned().unwrap_or_default();
    let Some(asked) = str_of(C, p, "effect")? else { return super::premises::inner(s, C, Value::Object(engine)) };
    engine.remove("effect");
    // Naming one effect implies its parameters.
    engine.entry("detail").or_insert(json!(true));
    let listed = super::premises::inner(s, C, Value::Object(engine))?;
    let is_id = |effect: &&Value| effect["id"] == asked;
    let is_name = |effect: &&Value| !is_id(effect) && effect["name"].as_str().is_some_and(|name| name.eq_ignore_ascii_case(asked));
    let listed = listed.as_array().map(Vec::as_slice).unwrap_or_default();
    let found: Vec<Value> = listed.iter().filter(is_id).chain(listed.iter().filter(is_name)).cloned().collect();
    if !found.is_empty() {
        return Ok(Value::Array(found));
    }
    if let Some(def) = kition_film_engine::project::effect::find_effect_by_name(asked).filter(|def| !graphic::is_layer_id(def.id)) {
        return Err(bad(
            C,
            format!(
                "`effect` {asked:?} is of kind {}, folder {:?}: the `kind` or `folder` given leaves it out",
                def.kind.word(),
                def.category.join("/")
            ),
        ));
    }
    let kind = str_of(C, p, "kind")?;
    let there: Vec<String> = EffectKind::ALL
        .into_iter()
        .filter(|of| kind.is_none_or(|kind| kind == of.word()))
        .map(|of| {
            let defs = kition_film_engine::project::effect_defs().iter().filter(|def| def.kind == of && !graphic::is_layer_id(def.id));
            format!("{}: {}", of.word(), defs.map(|def| def.id).collect::<Vec<_>>().join(", "))
        })
        .collect();
    Err(bad(C, format!("`effect` {asked:?} is no effect or transition; the ids there are, by kind: {}", there.join("; "))))
}

// ---------- titles ----------

/// The definition's id of a written layer's `kind`.
fn layer_effect(command: &str, index: usize, layer: &Map<String, Value>) -> Result<&'static str, EngineError> {
    match layer.get("kind").and_then(Value::as_str) {
        Some("text") => Ok(graphic::TEXT_LAYER),
        Some("shape") => Ok(graphic::SHAPE_LAYER),
        other => Err(bad(command, format!("layer {index}: `kind` is \"text\" or \"shape\", not {other:?}"))),
    }
}

/// Which of the title's layers `old` each written layer is (`written`: its definition's id and its
/// members): the layer of its kind that has the most of what is written, the nearest in the list
/// among equals. Layers have no id for an agent, so this is what tells a changed layer from a new
/// one: a written layer that is none of them is new, and one of them that is not written is removed.
fn same_layers(it: &TrackItem, old: &[&EffectInstance], written: &[(&'static str, &Map<String, Value>)]) -> Vec<Option<usize>> {
    let mut pairs = Vec::new();
    for (w, (effect, members)) in written.iter().enumerate() {
        for (o, layer) in old.iter().enumerate().filter(|(_, layer)| layer.effect == *effect) {
            pairs.push((std::cmp::Reverse(members_alike(it, layer, members)), w.abs_diff(o), w, o));
        }
    }
    pairs.sort_unstable();
    let mut found = vec![None; written.len()];
    for (_, _, w, o) in pairs {
        if found[w].is_none() && !found.contains(&Some(o)) {
            found[w] = Some(o);
        }
    }
    found
}

/// The words a text layer of `it` shows where the clip starts.
fn layer_words(it: &TrackItem, layer: &EffectInstance) -> Option<String> {
    match layer.params.get("text")?.value_at(it.effect_time_at(it.start)) {
        ParamValue::Text(words) => Some(words),
        _ => None,
    }
}

/// The layers of a title as written: `[{kind: "text" | "shape", <parameter>: value | {keys}, …}]`.
/// A layer the title `it` has already ([`same_layers`]) keeps everything that is not written: its
/// other parameters, the styles of single characters (they follow their characters when the words
/// change), its pin and its id. A new one is its definition's defaults but for what is written.
fn build_layers(command: &str, it: &TrackItem, rate: FrameRate, frame: (u32, u32), layers: &Value) -> Result<Vec<EffectInstance>, EngineError> {
    let list = layers
        .as_array()
        .filter(|l| !l.is_empty())
        .ok_or_else(|| bad(command, "`layers` is the title's whole list of layers, back to front, at least one"))?;
    let mut written = Vec::with_capacity(list.len());
    for (index, layer) in list.iter().enumerate() {
        let members = layer.as_object().ok_or_else(|| bad(command, format!("layer {index} is an object {{kind, …}}")))?;
        written.push((layer_effect(command, index, members)?, members));
    }
    let old: Vec<&EffectInstance> = it.effects.iter().filter(|e| graphic::is_layer(e)).collect();
    let same = same_layers(it, &old, &written);
    let mut out = Vec::with_capacity(written.len());
    for (index, ((effect, members), same)) in written.into_iter().zip(same).enumerate() {
        let previous = same.map(|at| old[at]);
        let mut e = match previous {
            Some(layer) => layer.clone(),
            None => new_layer(effect)?,
        };
        write_members(command, it, rate, &mut e, members).map_err(|error| match error {
            EngineError::BadParams { cmd, msg } => EngineError::BadParams { cmd, msg: format!("layer {index}: {msg}") },
            other => other,
        })?;
        match previous {
            Some(layer) => {
                if let (Some(was), Some(now)) = (layer_words(it, layer), layer_words(it, &e))
                    && let Some(extra) = e.layer.as_mut()
                {
                    extra.runs = kition_film_engine::project::graphic_design::adjust_runs(&was, &now, &extra.runs);
                }
            }
            None => kition_film_engine::project::resolve_auto_points(&mut e, frame, frame),
        }
        out.push(e);
    }
    Ok(out)
}

/// A new layer of a title: its definition's defaults, but for a shape's fill, which is red.
fn new_layer(effect: &str) -> Result<EffectInstance, EngineError> {
    let def = kition_film_engine::project::find_effect(effect).ok_or_else(|| EngineError::Other("no layer definition".into()))?;
    let mut e = def.instance();
    if effect == graphic::SHAPE_LAYER {
        e.params.insert("fillColor".into(), kition_film_engine::project::Param::new(ParamValue::Color([0.85, 0.2, 0.25, 1.0])));
    }
    Ok(e)
}

/// Refuses a change of the title `id` of `seq` when it shows a source graphic that a title on a locked
/// track shows too, in any sequence: what is written to one of them, all of them show. The change rests
/// on the source graphic and on the layers of each of them, as the editor's own changes of a title do.
fn copies_unlocked(s: &Session, command: &str, seq: ItemId, id: ClipId) -> Result<(), EngineError> {
    let Some(item) = clip_in(s, seq, id).map(|it| it.item).filter(|item| s.project.source_graphics.contains_key(item)) else { return Ok(()) };
    super::premises::hold_source_graphic(item);
    let sequences = s.project.sequences().filter_map(|found| s.project.sequence(found.id));
    let copies: Vec<(&Sequence, &Track, &TrackItem)> = sequences
        .flat_map(|q| q.video_tracks.iter().map(move |track| (q, track)))
        .flat_map(|(q, track)| track.items.iter().map(move |it| (q, track, it)))
        .filter(|(_, _, it)| it.item == item && it.id != id)
        .collect();
    for (_, track, it) in &copies {
        let layers = it.effects.iter().enumerate().filter(|(_, e)| graphic::is_layer(e)).map(|(at, _)| format!("effects.{at}"));
        super::premises::hold_clip(it.id, ["item".to_owned(), "props.graphic".to_owned()].into_iter().chain(layers));
        if track.locked {
            super::premises::hold_lock(track.id);
        }
    }
    let Some((q, track, it)) = copies.iter().find(|(_, track, _)| track.locked) else { return Ok(()) };
    let which = format!("{}, which shows the same source graphic, is on ", typed("clip", it.id.0));
    Err(locked_track(command, q, track.id, &which))
}

fn title_add(s: &mut Session, p: &Value) -> Res {
    const C: &str = "graphics.add";
    let (seq, tid, of) = track(s, C, need(C, p, "track")?, "track")?;
    if of != TrackOf::Media(TrackKind::Video) {
        return Err(bad(C, "`track` is a video track"));
    }
    let rate = rate_of_sequence(s, seq);
    let written = written_time(C, p, "start")?.ok_or_else(|| bad(C, "`start` is missing"))?;
    let start = on_frame(rate, written);
    let duration = frame_length(C, p, "duration", rate, written)?.ok_or_else(|| bad(C, "`duration` is missing"))?;
    let layers = need(C, p, "layers")?.clone();
    let name = str_of(C, p, "name")?.unwrap_or("Title").to_owned();
    let id = s.edit("New Title", move |project, _| {
        let (w, h) = project.sequence(seq).map(|q| (q.settings.width, q.settings.height)).ok_or(EngineError::NoSequence)?;
        let source = kition_film_engine::kdm_bridge::front::title_canvas(project, w, h, rate);
        let mut it = project
            .make_track_item(source, TrackKind::Video, start, TimeRange::new(Tick::ZERO, duration), rate)
            .ok_or_else(|| EngineError::Other("the title could not be made".into()))?;
        it.name = name;
        let built = build_layers(C, &it, rate, (w, h), &layers)?;
        it.effects.extend(built);
        let id = it.id;
        let q = project.sequence_mut(seq).ok_or(EngineError::NoSequence)?;
        let t = q.track_mut(tid).ok_or_else(|| bad(C, "no such track"))?;
        if t.locked {
            return Err(bad(C, "the track is locked"));
        }
        let span = TimeRange::new(start, duration);
        if t.items.iter().any(|other| other.range().overlaps(&span)) {
            return Err(bad(C, "the track has a clip in that time: give a free span or another video track (sequence.addTracks makes one)"));
        }
        t.items.push(it);
        t.sort();
        q.check().map_err(EngineError::Other)?;
        Ok(id)
    })?;
    Ok(json!({ "id": typed("clip", id.0), "start": tick_json(start), "duration": tick_json(duration) }))
}

fn title_set(s: &mut Session, p: &Value) -> Res {
    const C: &str = "graphics.set";
    let (seq, _, id, _) = clip(s, C, need(C, p, "id")?, "id")?;
    let layers = need(C, p, "layers")?.clone();
    unlocked(s, C, seq, &[id], &[id])?;
    copies_unlocked(s, C, seq, id)?;
    let before = s.project.clone();
    let frame = s.project.sequence(seq).map(|q| (q.settings.width, q.settings.height)).ok_or(EngineError::NoSequence)?;
    edit_clip(s, "Set Title", seq, id, |it, rate| {
        let first = it.effects.iter().position(graphic::is_layer).ok_or_else(|| bad(C, "the clip is no title: graphics.add makes one"))?;
        let built = build_layers(C, it, rate, frame, &layers)?;
        it.effects.retain(|e| !graphic::is_layer(e));
        for (offset, layer) in built.into_iter().enumerate() {
            it.effects.insert((first + offset).min(it.effects.len()), layer);
        }
        Ok(())
    })?;
    // As after the editor's own changes of a title: the other copies of its source graphic follow.
    kition_film_engine::graphic_presets::sync_source_graphics(s, &before);
    let it = clip_in(s, seq, id).ok_or_else(|| bad(C, "the clip is gone"))?;
    Ok(json!({ "layers": layers_json(it).len() }))
}

// ---------- captions ----------

fn caption_track(s: &mut Session, p: &Value) -> Res {
    const C: &str = "caption.newTrack";
    let seq = sequence(s, C, need(C, p, "sequence")?, "sequence")?;
    let mut engine = json!({ "format": "subtitle" });
    if let Some(name) = str_of(C, p, "name")? {
        engine["name"] = json!(name);
    }
    if let Some(language) = str_of(C, p, "language")? {
        engine["language"] = json!(language);
    }
    focus(s, seq);
    let answer = super::premises::inner(s, C, engine)?;
    Ok(json!({ "id": typed("track", answer["track"].as_u64().unwrap_or_default()) }))
}

fn caption_add(s: &mut Session, p: &Value) -> Res {
    const C: &str = "caption.add";
    let (seq, tid, of) = track(s, C, need(C, p, "track")?, "track")?;
    if of != TrackOf::Captions {
        return Err(bad(C, "`track` is a caption track (caption.newTrack makes one)"));
    }
    captions_unlocked(s, C, seq, tid, "the caption is for ")?;
    let rate = rate_of_sequence(s, seq);
    let written = written_time(C, p, "start")?.ok_or_else(|| bad(C, "`start` is missing"))?;
    let start = on_frame(rate, written);
    let duration = frame_length(C, p, "duration", rate, written)?.ok_or_else(|| bad(C, "`duration` is missing"))?;
    let words = str_of(C, p, "text")?.ok_or_else(|| bad(C, "`text` is missing"))?;
    focus(s, seq);
    let answer = super::premises::inner(s, C, json!({ "track": tid.0, "text": words, "time": start.0, "duration": duration.0 }))?;
    // A caption ends at the latest where the next one starts.
    let id = answer["caption"].as_u64().map(ClipId).ok_or_else(|| bad(C, "the caption is gone"))?;
    let (start, duration) = caption_times(s, C, seq, id)?;
    Ok(json!({ "id": typed("caption", id.0), "start": tick_json(start), "duration": tick_json(duration) }))
}

/// Where the caption `id` of `seq` starts, and how long it is.
fn caption_times(s: &Session, command: &str, seq: ItemId, id: ClipId) -> Result<(Tick, Tick), EngineError> {
    let found = s.project.sequence(seq).and_then(|q| q.find_caption(id));
    found.map(|(_, caption)| (caption.start, caption.duration)).ok_or_else(|| bad(command, "the caption is gone"))
}

fn caption_set(s: &mut Session, p: &Value) -> Res {
    const C: &str = "caption.set";
    let (seq, id) = caption(s, C, need(C, p, "id")?, "id")?;
    caption_unlocked(s, C, seq, id)?;
    let rate = rate_of_sequence(s, seq);
    focus(s, seq);
    // The times first: they move the words the caption has, and a `text` given with them has its own.
    let written = written_time(C, p, "start")?;
    let current = caption_times(s, C, seq, id)?;
    let duration = frame_length(C, p, "duration", rate, written.unwrap_or(current.0))?;
    if written.is_some() || duration.is_some() {
        let start = written.map_or(current.0, |start| on_frame(rate, start));
        let end = start + duration.unwrap_or(current.1);
        super::premises::inner(s, "caption.setTimes", json!({ "caption": id.0, "start": start.0, "end": end.0 }))?;
    }
    let text_given = p.get("text").is_some_and(|v| !v.is_null());
    let speaker_given = p.get("speaker").is_some();
    if text_given || speaker_given {
        let mut engine = json!({ "caption": id.0 });
        if let Some(t) = str_of(C, p, "text")? {
            engine["text"] = json!(t);
        }
        if speaker_given {
            engine["speaker"] = p["speaker"].clone();
        }
        super::premises::inner(s, "caption.setText", engine)?;
    }
    let (start, duration) = caption_times(s, C, seq, id)?;
    Ok(json!({ "start": tick_json(start), "duration": tick_json(duration) }))
}

// ---------- markers ----------

const MARKER_KINDS: [&str; 5] = ["comment", "chapter", "segmentation", "webLink", "flashCue"];

fn marker_kind(command: &str, p: &Value) -> Result<Option<MarkerKind>, EngineError> {
    match str_of(command, p, "kind")? {
        None => Ok(None),
        Some(word) => serde_json::from_value(json!(word))
            .map(Some)
            .map_err(|_| bad(command, format!("`kind` is one of {}, not {word:?}", MARKER_KINDS.join(", ")))),
    }
}

fn marker_color(command: &str, p: &Value) -> Result<Option<Label>, EngineError> {
    str_of(command, p, "color")?
        .map(|w| Label::from_word(w).ok_or_else(|| bad(command, format!("`color` is one of {LABELS}, not {w:?}"))))
        .transpose()
}

fn marker_add(s: &mut Session, p: &Value) -> Res {
    const C: &str = "marker.add";
    let seq = sequence(s, C, need(C, p, "sequence")?, "sequence")?;
    let rate = rate_of_sequence(s, seq);
    let written = written_time(C, p, "start")?.ok_or_else(|| bad(C, "`start` is missing"))?;
    let start = on_frame(rate, written);
    let duration = written_time(C, p, "duration")?.map_or(Tick::ZERO, |duration| length_from(rate, written, duration));
    let kind = marker_kind(C, p)?;
    let color = marker_color(C, p)?;
    let mut engine = json!({ "target": "program", "time": start.0, "duration": duration.0 });
    for member in ["name", "comment"] {
        if let Some(v) = str_of(C, p, member)? {
            engine[member] = json!(v);
        }
    }
    if let Some(color) = color {
        engine["color"] = json!(color.word());
    }
    focus(s, seq);
    let answer = super::premises::inner(s, C, engine)?;
    let id = answer["marker"].as_u64().unwrap_or_default();
    if let Some(kind) = kind {
        s.edit("Marker Kind", move |project, _| {
            let q = project.sequence_mut(seq).ok_or(EngineError::NoSequence)?;
            if let Some(m) = q.markers.iter_mut().find(|m| m.id.0 == id) {
                m.kind = kind;
            }
            Ok(())
        })?;
    }
    Ok(json!({ "id": typed("marker", id), "start": tick_json(start), "duration": tick_json(duration) }))
}

fn marker_edit(s: &mut Session, p: &Value) -> Res {
    const C: &str = "marker.edit";
    let (seq, id) = marker(s, C, need(C, p, "id")?, "id")?;
    let rate = rate_of_sequence(s, seq);
    let written = written_time(C, p, "start")?;
    let start = written.map(|start| on_frame(rate, start));
    let current = s.project.sequence(seq).and_then(|q| q.markers.iter().find(|m| m.id == id)).map_or(Tick::ZERO, |m| m.start);
    let duration = written_time(C, p, "duration")?.map(|duration| length_from(rate, written.unwrap_or(current), duration));
    let kind = marker_kind(C, p)?;
    let color = marker_color(C, p)?;
    let name = str_of(C, p, "name")?.map(str::to_owned);
    let comment = str_of(C, p, "comment")?.map(str::to_owned);
    // What the editor's marker.edit of the same members rests on (that marker's fields, by id).
    {
        let mut editor = json!({ "target": "program", "marker": id.0 });
        for (given, key) in [
            (name.is_some(), "name"),
            (comment.is_some(), "comment"),
            (color.is_some() || kind.is_some(), "color"),
            (start.is_some(), "time"),
            (duration.is_some(), "duration"),
        ] {
            if given {
                editor[key] = json!(0);
            }
        }
        focus(s, seq);
        super::premises::as_editor(s, C, editor, &[]);
    }
    let (start, duration) = s.edit("Edit Marker", move |project, _| {
        let q = project.sequence_mut(seq).ok_or(EngineError::NoSequence)?;
        let m = q.markers.iter_mut().find(|m| m.id == id).ok_or_else(|| EngineError::Other("no such marker".into()))?;
        if let Some(t) = start {
            m.start = t;
        }
        if let Some(d) = duration {
            m.duration = d;
        }
        if let Some(k) = kind {
            m.kind = k;
        }
        if let Some(c) = color {
            m.color = c;
        }
        if let Some(n) = name {
            m.name = n;
        }
        if let Some(c) = comment {
            m.comment = c;
        }
        let out = (m.start, m.duration);
        q.markers.sort_by_key(|m| m.start);
        Ok(out)
    })?;
    Ok(json!({ "start": tick_json(start), "duration": tick_json(duration) }))
}

// ---------- recipes ----------

fn level_db(command: &str, p: &Value, member: &str) -> Result<Option<f64>, EngineError> {
    let level = number_member(command, p, member)?;
    if let Some(level) = level
        && !(-96.0..=15.0).contains(&level)
    {
        return Err(bad(command, format!("`{member}` is a level in dB from -96 to 15, not {level}")));
    }
    Ok(level)
}

fn length_ticks(command: &str, p: &Value, member: &str) -> Result<Option<i64>, EngineError> {
    p.get(member).filter(|v| !v.is_null()).map(|v| duration_of(v, member).map(|t| t.0).map_err(|why| bad(command, why))).transpose()
}

fn music_bed(s: &mut Session, p: &Value) -> Res {
    const C: &str = "audio.bed";
    let seq = sequence(s, C, need(C, p, "sequence")?, "sequence")?;
    let it = item(s, C, need(C, p, "item")?, "item")?;
    let rate = rate_of_sequence(s, seq);
    let mut engine = json!({ "item": it.0, "time": frame_time(C, p, "start", rate)?.unwrap_or(Tick::ZERO).0 });
    if let Some(level) = level_db(C, p, "level")? {
        engine["gain"] = json!(level);
    }
    for member in ["fadeIn", "fadeOut"] {
        if let Some(t) = length_ticks(C, p, member)? {
            engine[member] = json!(t);
        }
    }
    if let Some(duck) = p.get("duck").filter(|v| !v.is_null()) {
        let members = duck.as_object().ok_or_else(|| bad(C, "`duck` is {against?, reduce?, sensitivity?, fade?}"))?;
        let mut out = Map::new();
        for (name, value) in members {
            match name.as_str() {
                "against" | "reduce" | "sensitivity" => {
                    out.insert(name.clone(), value.clone());
                }
                "fade" => {
                    out.insert(name.clone(), json!(duration_of(value, "duck.fade").map_err(|why| bad(C, why))?.0));
                }
                other => return Err(bad(C, format!("`duck` has `{other}`: it is {{against?, reduce?, sensitivity?, fade?}}"))),
            }
        }
        engine["duck"] = Value::Object(out);
    }
    let before = clip_ids(s, seq);
    focus(s, seq);
    let answer = super::premises::inner(s, C, engine)?;
    let made = gain_to_level(s, seq, &before, "Music Bed")?;
    let mut out = json!({ "ids": typed_clips(&made) });
    // What the music dips under, and when it is down.
    if let Some(ducked) = answer["ducking"].get(0) {
        let time = |v: &Value| v.as_f64().map(Tick::from_seconds_f64).unwrap_or_default();
        let times = ducked["regions"].as_array().into_iter().flatten().map(|r| (time(&r[0]), time(&r[1])));
        out["ducking"] = json!({
            "under": typed_clips(&numbers(&ducked["triggers"])),
            "times": times.map(|(from, to)| json!({ "start": tick_json(from), "duration": tick_json(to - from) })).collect::<Vec<_>>(),
        });
    }
    Ok(out)
}

fn detect_beats(s: &mut Session, p: &Value) -> Res {
    const C: &str = "audio.detectBeats";
    let (seq, _, id, _) = clip(s, C, need(C, p, "id")?, "id")?;
    let markers = bool_of(C, p, "markers")?.unwrap_or(false);
    focus(s, seq);
    let answer = super::premises::inner(s, C, json!({ "clip": id.0, "markers": markers }))?;
    // Written beats are exact, as their sections are; found ones are only as near as a frame.
    let mut out = if let Some(sections) = answer.get("sections") {
        json!({ "times": answer["beats"], "sections": sections })
    } else {
        let rate = rate_of_sequence(s, seq);
        let times = answer["frames"].as_array().into_iter().flatten().filter_map(Value::as_i64).map(|f| tick_json(rate.tick_of(f)));
        json!({ "times": times.collect::<Vec<_>>() })
    };
    if let Some(bpm) = answer.get("bpm") {
        out["bpm"] = bpm.clone();
    }
    Ok(out)
}

const PHRASE_ITEMS: [&str; 8] = ["riser", "impact", "sparkle", "swoosh", "transition", "click", "hit", "hitAlt"];

fn sound_phrase(s: &mut Session, p: &Value) -> Res {
    const C: &str = "sound.phrase";
    let seq = sequence(s, C, need(C, p, "sequence")?, "sequence")?;
    let rate = rate_of_sequence(s, seq);
    let start = frame_time(C, p, "start", rate)?.ok_or_else(|| bad(C, "`start` is missing"))?;
    let preset = str_of(C, p, "preset")?.ok_or_else(|| bad(C, "`preset` is missing: closing, titleIn, sceneIn, click or hitRun"))?;
    let given = need(C, p, "items")?.as_object().ok_or_else(|| bad(C, "`items` is an object of sound roles and item ids"))?;
    let mut items = Map::new();
    for (role, value) in given {
        if !PHRASE_ITEMS.contains(&role.as_str()) {
            return Err(bad(C, format!("`items` has `{role}`: the roles are {}", PHRASE_ITEMS.join(", "))));
        }
        items.insert(role.clone(), json!(item(s, C, value, &format!("items.{role}"))?.0));
    }
    let mut engine = json!({ "preset": preset, "time": start.0, "items": items });
    if let Some(count) = p.get("count").filter(|v| !v.is_null()) {
        engine["count"] = json!(count.as_i64().ok_or_else(|| bad(C, "`count` is a whole number"))?);
    }
    for member in ["spacing", "endSpacing", "impactAfter", "sparkleAfter"] {
        if let Some(t) = length_ticks(C, p, member)? {
            engine[member] = json!(t);
        }
    }
    if let Some(level) = number_member(C, p, "level")? {
        engine["gainOffset"] = json!(level);
    }
    let before = clip_ids(s, seq);
    focus(s, seq);
    super::premises::inner(s, C, engine)?;
    let made = gain_to_level(s, seq, &before, "Sound Phrase")?;
    Ok(json!({ "ids": typed_clips(&made) }))
}

fn beat_cut(s: &mut Session, p: &Value) -> Res {
    const C: &str = "transition.beatCut";
    let seq = sequence(s, C, need(C, p, "sequence")?, "sequence")?;
    let rate = rate_of_sequence(s, seq);
    let mut engine = json!({});
    if let Some(ids) = p.get("ids").filter(|v| !v.is_null()) {
        let list = ids.as_array().ok_or_else(|| bad(C, "`ids` is a list of clip ids"))?;
        let mut clips = Vec::new();
        for v in list {
            let (owner, _, id, _) = clip(s, C, v, "ids")?;
            if owner != seq {
                return Err(bad(C, format!("{v} is not a clip of {}", p["sequence"])));
            }
            clips.push(id.0);
        }
        engine["clips"] = json!(clips);
    }
    if let Some(times) = p.get("times").filter(|v| !v.is_null()) {
        let list = times.as_array().ok_or_else(|| bad(C, "`times` is a list of seconds"))?;
        let frames: Result<Vec<i64>, EngineError> =
            list.iter().map(|t| time_of(t, "times").map(|t| rate.frame_at(on_frame(rate, t))).map_err(|why| bad(C, why))).collect();
        engine["at"] = json!(frames?);
    }
    if let Some(kind) = p.get("kind").filter(|v| !v.is_null()) {
        engine["effect"] = kind.clone();
    }
    if let Some(t) = length_ticks(C, p, "duration")? {
        engine["duration"] = json!(t);
    }
    if let Some(params) = p.get("params").filter(|v| !v.is_null()) {
        engine["params"] = params.clone();
    }
    if let Some(sfx) = p.get("sfx").filter(|v| !v.is_null()) {
        let list = sfx.as_array().ok_or_else(|| bad(C, "`sfx` is a list of item ids, used in turn"))?;
        let ids: Result<Vec<u64>, EngineError> = list.iter().map(|v| item(s, C, v, "sfx").map(|i| i.0)).collect();
        engine["sfx"] = json!(ids?);
    }
    if let Some(level) = level_db(C, p, "sfxLevel")? {
        engine["sfxGain"] = json!(level);
    }
    if let Some(t) = length_ticks(C, p, "tolerance")? {
        engine["tolerance"] = json!(t);
    }
    if let Some(on) = bool_of(C, p, "onBeat")? {
        engine["onBeat"] = json!(on);
    }
    let before = clip_ids(s, seq);
    focus(s, seq);
    let answer = super::premises::inner(s, C, engine)?;
    let made = gain_to_level(s, seq, &before, "Beat Cut Transitions")?;
    let mut out = json!({ "sounds": typed_clips(&made) });
    if let Some(n) = answer.get("transitions").and_then(Value::as_array) {
        out["transitions"] = json!(n.len());
    }
    Ok(out)
}

fn place_many(s: &mut Session, p: &Value) -> Res {
    const C: &str = "timeline.placeMany";
    let seq = sequence(s, C, need(C, p, "sequence")?, "sequence")?;
    let rate = rate_of_sequence(s, seq);
    let list = need(C, p, "items")?.as_array().filter(|a| !a.is_empty()).ok_or_else(|| bad(C, "`items` is a list of {item, start, …}"))?.clone();
    let mut engine_items = Vec::new();
    let mut lengths = Vec::new();
    for (index, entry) in list.iter().enumerate() {
        let members = entry.as_object().ok_or_else(|| bad(C, format!("items[{index}] is an object")))?;
        if let Some(other) =
            members.keys().find(|k| !matches!(k.as_str(), "item" | "start" | "level" | "fadeIn" | "fadeOut" | "duration" | "alignPeak"))
        {
            return Err(bad(
                C,
                format!("items[{index}] has `{other}`: an entry is {{item, start, level?, fadeIn?, fadeOut?, duration?, alignPeak?}}"),
            ));
        }
        let it = item(s, C, entry.get("item").unwrap_or(&Value::Null), "item")?;
        let start = written_time(C, entry, "start")?.ok_or_else(|| bad(C, format!("items[{index}] has no `start`")))?;
        let mut out = json!({ "item": it.0, "time": on_frame(rate, start).0 });
        if let Some(level) = level_db(C, entry, "level")? {
            out["gain"] = json!(level);
        }
        for member in ["fadeIn", "fadeOut"] {
            if let Some(t) = length_ticks(C, entry, member)? {
                out[member] = json!(t);
            }
        }
        let align = bool_of(C, entry, "alignPeak")?;
        if let Some(align) = align {
            out["alignPeak"] = json!(align);
        }
        // With `alignPeak`, `start` is where the sound is loudest: where it begins, and so ends, is
        // not written.
        let begins = if align == Some(true) { Tick::ZERO } else { start };
        let length = frame_length(C, entry, "duration", rate, begins)?;
        if let Some(d) = length {
            out["duration"] = json!(d.0);
        }
        lengths.push(length);
        engine_items.push(out);
    }
    let before = clip_ids(s, seq);
    focus(s, seq);
    let answer = super::premises::inner(s, C, json!({ "items": engine_items }))?;
    gain_to_level(s, seq, &before, "Place Sounds")?;
    // Each sound where it is and as long as it is, in the order of `items`: one that ran out before the
    // end written for it is `short` of that by what it leaves silent.
    let (mut ids, mut placed, mut short) = (Vec::new(), Vec::new(), Vec::new());
    for (sound, length) in answer["placed"].as_array().into_iter().flatten().zip(lengths) {
        for id in numbers(&sound["clips"]) {
            let Some(clip) = clip_in(s, seq, ClipId(id)) else { continue };
            ids.push(id);
            placed.push(json!({ "id": typed("clip", id), "start": tick_json(clip.start), "duration": tick_json(clip.duration) }));
            if let Some(missing) = length.map(|length| length - clip.duration).filter(|missing| *missing > Tick::ZERO) {
                short.push(json!({ "id": typed("clip", id), "duration": tick_json(missing) }));
            }
        }
    }
    Ok(json!({ "ids": typed_clips(&ids), "placed": placed, "short": short }))
}

// ---------- the set ----------

pub(crate) const SPECS: &[Spec] = &[
    Spec {
        id: "file.import",
        description: "Imports one media file of the workspace (a video, a sound or a still) into the project and answers its item's id, `{id: \"item:<n>\"}`; after this the item is named by that id only. A video nothing here can decode, such as VP8 in a WebM, is refused: its picture would be black.",
        schema: || json!({ "path": text(true, "The media file's path in the workspace, such as `footage/beach.mp4`.") }),
        run: import,
    },
    Spec {
        id: "item.newColorMatte",
        description: "Makes a colour matte, a generator of one colour, and answers its item's id. Without `duration` it has no length of its own and a place gives it one.",
        schema: || {
            json!({
                "color": { "type": "object", "x-khp-type": "kdm.Color", "required": true, "description": "The colour, a kdm.Color such as {\"rgb\": \"#1F4E8C\"}." },
                "duration": time_member(false, "Its length in seconds."),
            })
        },
        run: color_matte,
    },
    Spec {
        id: "sequence.new",
        description: "Makes a sequence (3 video and 3 audio tracks) and answers its id, `{id: \"sequence:<n>\"}`. Unset members take 1920 x 1080, 24000/1001 fps and 48000 Hz.",
        schema: || {
            json!({
                "name": text(false, "Its name."),
                "width": json!({ "type": "integer", "required": false, "description": "Frame width in pixels." }),
                "height": json!({ "type": "integer", "required": false, "description": "Frame height in pixels." }),
                "frameRate": frame_rate(false),
                "sampleRate": json!({ "type": "integer", "required": false, "description": "Audio samples a second (48000)." }),
            })
        },
        run: sequence_new,
    },
    Spec {
        id: "sequence.settings",
        description: "Changes a sequence's name, frame size, frame rate or sample rate; what it leaves out stays.",
        schema: || {
            json!({
                "id": id_of("sequence", true, "The sequence."),
                "name": text(false, "Its name."),
                "width": json!({ "type": "integer", "required": false, "description": "Frame width in pixels." }),
                "height": json!({ "type": "integer", "required": false, "description": "Frame height in pixels." }),
                "frameRate": frame_rate(false),
                "sampleRate": json!({ "type": "integer", "required": false, "description": "Audio samples a second." }),
            })
        },
        run: sequence_settings,
    },
    Spec {
        id: "sequence.addTracks",
        description: "Adds one video or audio track to a sequence and answers its id. A video track goes directly above `before` (film_inspect lists tracks top first), an audio track directly before it; without `before`, a video track goes on top and an audio track last.",
        schema: || {
            json!({
                "sequence": id_of("sequence", true, "The sequence."),
                "kind": words(true, &["video", "audio"], "The track's kind."),
                "before": id_of("track", false, "A track of the same kind it goes next to."),
            })
        },
        run: add_track,
    },
    Spec {
        id: "timeline.setTrack",
        description: "Changes tracks, caption tracks too: name, locked, enabled (shown or heard), and for an audio track muted, solo, volume (dB, -96 to 15) and pan (-1 left to 1 right). What it leaves out stays.",
        schema: || {
            json!({
                "ids": ids_of(&["track"], "The tracks."),
                "name": text(false, "Its name."),
                "locked": flag("Locked: no edit changes it."),
                "enabled": flag("Shown (video, captions) or heard (audio); what is not is in no export either."),
                "muted": flag("Muted (audio)."),
                "solo": flag("Solo (audio)."),
                "volume": json!({ "type": "number", "unit": "dB", "required": false, "description": "The track's level in dB, -96 to 15 (audio)." }),
                "pan": json!({ "type": "number", "required": false, "description": "-1 (left) to 1 (right) (audio)." }),
            })
        },
        run: set_track,
    },
    Spec {
        id: "timeline.place",
        description: "Places an item on a track at `start` and answers the new clips' ids (picture first) with the start and duration they took. On a video track, an item with sound puts its sound on the first audio track with room for it (a new one when none has); on an audio track it places the sound alone. The start lands on the nearest frame of the sequence (halfway between two, on the earlier) and so does the end, `start` + `duration`: clips that touch in seconds touch in frames, and a `duration` that covers no frame is refused. Without `duration` the clip runs to the item's end (a still or a matte: 5 s). Without `insert` it overwrites what is there. `insert` opens its length at `start` on this track and on every other one that is not locked and has its sync lock on (each has, unless a person took it off): what is later there moves along, and a clip that runs across `start`, the music too, is cut in two. The answer's `cut` lists those of the tracks other than this one ({id, rest, start, duration}: the clip, the one that goes on with the rest of it, and the time opened between them), and `unsynced`, when there are any, the linked clips that no longer play together, as only one of them moved. To keep a track whole, place without `insert`, or lock it first (timeline.setTrack {ids, locked: true}).",
        schema: || {
            json!({
                "item": id_of("item", true, "The item placed."),
                "track": id_of("track", true, "The video or audio track."),
                "start": time_member(true, "Where the clip starts on the sequence."),
                "sourceIn": time_member(false, "The item's own time the clip starts showing (its start by default; for a subclip, a time in its media). Without `duration` it lies before the item's end, and not before a subclip's start."),
                "duration": time_member(false, "The clip's length. Without it the clip goes to the item's end, past an Out point a person marked on it."),
                "insert": flag("Open room at `start`, on this track and every other one that is unlocked and synced, instead of overwriting."),
            })
        },
        run: place,
    },
    Spec {
        id: "timeline.move",
        description: "Moves clips to new starts, and to another track of their kind with `track`; their linked sound or picture moves with them by as much, on its own track. Each `start` lands on the nearest frame; the answer gives the starts taken, in the order of `moves`, and in `unsynced`, when there are any, the linked clips that no longer play together, as the track of one is locked and it stayed. All the clips are of one sequence. Without `insert` the move overwrites what is there. `insert` opens room at the first new start as timeline.place does, on the tracks moved to and on every other one that is not locked and has its sync lock on: a clip that runs across it there, the music too, is cut in two, and the answer's `cut` lists those of the tracks other than the ones moved to ({id, rest, start, duration}); move without `insert`, or lock that track first (timeline.setTrack {ids, locked: true}), to keep it whole.",
        schema: || {
            json!({
                "moves": json!({ "type": "array", "required": true, "description": "[{id, track?, start}]: a clip, the track it moves to (its own by default) and its new start.", "items": { "type": "object", "additionalProperties": false, "properties": { "id": { "type": "string", "required": true }, "track": { "type": "string" }, "start": time_member(true, "Its new start on the sequence.") } } }),
                "insert": flag("Open room there, on the tracks moved to and every other one that is unlocked and synced, instead of overwriting."),
            })
        },
        run: move_clips,
    },
    Spec {
        id: "timeline.trim",
        description: "Trims a clip by `delta` seconds (a whole number of frames; it is rounded to the nearest), one `mode`: regular moves its `edge` (\"in\" its start, \"out\" its end) and leaves a gap or covers; ripple moves the edge and the clips after it with it; roll moves the cut at its `edge` with the clip against it, on this track alone; slip changes what it shows, not where it is; slide moves it between its neighbours; rate changes its speed so the `edge` moves. Linked sound or picture is trimmed along by the same `delta`, at its own edge, in every mode but roll, whatever Linked Selection a person has set; it is refused when one of them is on a locked track. After a roll, which leaves the linked clips' cut where it was (a J or an L cut), roll that cut by the same `delta` too, or move the cut with two regular trims instead, first of the clip that gives way. regular, ripple, roll and rate need `edge`; slip and slide take none. Answers the clip's start, duration, sourceIn and speed after.",
        schema: || {
            json!({
                "id": id_of("clip", true, "The clip."),
                "mode": words(false, &["regular", "ripple", "roll", "slip", "slide", "rate"], "How it trims (regular by default)."),
                "edge": words(false, &["in", "out"], "The clip's start (in) or end (out)."),
                "delta": time_member(true, "How far, in seconds: later is positive."),
            })
        },
        run: trim,
    },
    Spec {
        id: "timeline.razor",
        description: "Cuts at `time` (on the nearest frame): the clip `id` names, or every clip under that time on the track `id` names. A clip linked to the one named is cut too; on a locked track it stays whole and is named in `uncut`. What `id` names must not be locked. Answers the clips that start at the cut.",
        schema: || {
            json!({
                "id": json!({ "type": "string", "pattern": "^(clip|track):[0-9]+$", "required": true, "description": "A clip, or a video or audio track." }),
                "time": time_member(true, "Where it cuts, on the sequence."),
            })
        },
        run: razor,
    },
    Spec {
        id: "clip.set",
        description: "Changes clips: name, enabled (shown or heard), label (a colour word), speed (a ratio, 1 normal, 0.5 half) and reverse; a speed change keeps the clips' starts and changes their lengths. `item` has them play another item from the same source In, as after a new version of a song: their places, lengths, effects and levels stay, and the channels they play where the item has them, the item's name and label come with it, and the answer's `short` lists the clips ({id, duration}) whose last `duration` the item does not reach (`sourceInClamped`: the clips whose source In lay outside the subclip `item` and went to its nearest frame). `item`, speed and reverse change the clips linked to these too, whatever Linked Selection a person has set, and nothing changes when one of them is on a locked track or cannot play the item; name, enabled and label change the clips named alone. What it leaves out stays.",
        schema: || {
            json!({
                "ids": ids_of(&["clip"], "The clips."),
                "item": id_of("item", false, "The item they play."),
                "name": text(false, "Its name."),
                "enabled": flag("Shown or heard."),
                "label": words(false, &["violet", "iris", "caribbean", "lavender", "cerulean", "forest", "rose", "mango", "purple", "blue", "teal", "magenta", "tan", "green", "brown", "yellow"], "Its label colour."),
                "speed": json!({ "type": "number", "required": false, "description": "Playback speed, a ratio from 0.01 to 100 (1 normal)." }),
                "reverse": flag("Played backwards."),
            })
        },
        run: clip_set,
    },
    Spec {
        id: "edit.delete",
        description: "Deletes the objects named: clips and what is linked to them (with `ripple`, the clips after them close the gaps, of all of them at once, and the answer's `open` lists the gaps ({track, start, duration}) that stay, where a clip not deleted plays on another of these tracks), tracks, transitions, markers, captions (`ripple` closes their gap too) and items. An unknown id is refused, and so are a clip or caption on a locked track, a clip linked to one there, and a locked track with a caption or with a clip not named beside it: then nothing is deleted.",
        schema: || {
            json!({
                "ids": ids_of(&["clip", "track", "transition", "marker", "caption", "item"], "What is deleted."),
                "ripple": flag("Clips and captions after a deleted one move up to close its gap."),
            })
        },
        run: delete,
    },
    Spec {
        id: "transition.add",
        description: "Adds a transition of `kind` (crossDissolve, dipToBlack, …; constantPower for sound; effect.list {kind: \"videoTransition\"} lists them) where `to` starts (fading in from nothing, or from the clip before it), where `from` ends, or on the cut between `from` and `to` (two clips of a track, one ending where the other starts). `duration` (1 s by default) is on the nearest frame and shortened to fit the clips; `align` center, start or end at the cut. Its other members are the kind's parameters. Answers its id, start and duration.",
        schema: || {
            json!({
                "from": id_of("clip", false, "The clip it fades out of."),
                "to": id_of("clip", false, "The clip it fades into."),
                "kind": text(true, "The transition's kind."),
                "duration": time_member(false, "Its length."),
                "align": words(false, &ALIGNS, "Where it sits on the cut."),
                "reverse": flag("Reversed."),
            })
        },
        run: transition_add,
    },
    Spec {
        id: "transition.set",
        description: "Changes a transition's duration (on the nearest frame), align, reverse or parameters; what it leaves out stays. Its kind does not change.",
        schema: || {
            json!({
                "id": id_of("transition", true, "The transition."),
                "duration": time_member(false, "Its length."),
                "align": words(false, &ALIGNS, "Where it sits on the cut."),
                "reverse": flag("Reversed."),
            })
        },
        run: transition_set,
    },
    Spec {
        id: "effect.apply",
        description: "Adds an effect to a clip, last in its `effects`, written as film_inspect reads one, with values: {kind, enabled?, <parameter>: value}; effect.setParam animates a parameter with keys; effect.list {effect: \"<kind>\", detail: true} lists a kind's parameters. Answers its place in the clip's `effects`, from 0. Motion, opacity and volume are on every clip already: effect.setParam changes them.",
        schema: || {
            json!({
                "id": id_of("clip", true, "The clip."),
                "effect": json!({ "type": "object", "required": true, "description": "{kind, enabled?, <parameter>: value}" }),
            })
        },
        run: effect_apply,
    },
    Spec {
        id: "effect.setParam",
        description: "Sets one parameter of an effect of a clip (`effect`: its place in the clip's `effects`, from 0): `value` makes it one value, `keys` animates it with the whole list of keys [{time, value, easing?}] (times in seconds on the sequence, within the clip, on frames). easing is the segment to the next key: left out linear, \"hold\", or [x1, 0, x2, 1] (the project stores flat handles only). A clip's loudness is its volume effect's `level` in dB.",
        schema: || {
            json!({
                "id": id_of("clip", true, "The clip."),
                "effect": json!({ "type": "integer", "required": true, "description": "The effect's place in the clip's `effects`, from 0." }),
                "param": text(true, "The parameter's id, as the effect reads it (`level`, `opacity`, `scale`)."),
                "value": json!({ "type": "json", "required": false, "description": "One value: a number, [x, y], a kdm.Color, true or false, or an option word." }),
                "keys": json!({ "type": "array", "x-khp-type": "kdm.Keys", "required": false, "description": "[{time, value, easing?}]: the whole list of keys." }),
            })
        },
        run: effect_set,
    },
    Spec {
        id: "effect.list",
        description: "Lists the effects and transitions there are: all, those of one `kind`, those in one `folder`, or one `effect` by its id (gaussianBlur, the word effect.apply and transition.add take as `kind`) or its name. Each has its id, name, kind, folder path and the ids of its parameters; `detail` (implied by `effect`) adds `paramInfo`: each parameter's id, `kind`, default, min / max / unit, choice `options` ({value: the option's word, label}), and `accepts` (the values it takes). An `effect` that is none is refused with the ids there are.",
        schema: || {
            json!({
                "kind": words(false, &["video", "audio", "videoTransition", "audioTransition"], "Only these."),
                "folder": text(false, "Only those in this folder, like Video Transitions/Wipe."),
                "effect": text(false, "Only this one: an effect's id, like push, or its name."),
                "detail": flag("With each parameter's `paramInfo`."),
            })
        },
        run: effect_list,
    },
    Spec {
        id: "effect.remove",
        description: "Removes an effect from a clip (`effect`: its place in the clip's `effects`, from 0). Motion, opacity, volume and the others every clip has stay.",
        schema: || {
            json!({
                "id": id_of("clip", true, "The clip."),
                "effect": json!({ "type": "integer", "required": true, "description": "The effect's place in the clip's `effects`, from 0." }),
            })
        },
        run: effect_remove,
    },
    Spec {
        id: "graphics.add",
        description: "Makes a title on a video track from `start` for `duration` (its start and its end on the nearest frames; the span must be free) with its whole list of `layers`, back to front: [{kind: \"text\" | \"shape\", <parameter>: value | {keys}}] (text: text, fontSize px, fontFamily, fillColor, position [x, y] px, align; shape: shape, width, height, fillColor, position). Answers the title's clip id.",
        schema: || {
            json!({
                "track": id_of("track", true, "A video track."),
                "start": time_member(true, "Where it starts."),
                "duration": time_member(true, "Its length."),
                "layers": layers_schema("The title's layers, back to front."),
                "name": text(false, "The clip's name."),
            })
        },
        run: title_add,
    },
    Spec {
        id: "graphics.set",
        description: "Sets a title's whole list of layers to `layers`, back to front, written as film_inspect reads them. A layer the title has already keeps each member that is left out (write a default to set it back), and the styles of single characters and the pins, which are not read; a layer that is new starts at the defaults, and one that is not in the list is removed. The other titles that show the same source graphic change with it.",
        schema: || {
            json!({
                "id": id_of("clip", true, "The title's clip."),
                "layers": layers_schema("The title's layers, back to front."),
            })
        },
        run: title_set,
    },
    Spec {
        id: "caption.newTrack",
        description: "Adds a caption track (subtitles) to a sequence and answers its id.",
        schema: || {
            json!({
                "sequence": id_of("sequence", true, "The sequence."),
                "name": text(false, "Its name."),
                "language": text(false, "A BCP-47 language tag, such as `en`."),
            })
        },
        run: caption_track,
    },
    Spec {
        id: "caption.add",
        description: "Adds a caption to a caption track from `start` for `duration` (its start and its end on the nearest frames) and answers its id with the start and duration it has: it ends at the latest where the next caption of the track starts.",
        schema: || {
            json!({
                "track": id_of("track", true, "A caption track."),
                "text": text(true, "Its text; lines separated by \\n."),
                "start": time_member(true, "Where it starts."),
                "duration": time_member(true, "Its length."),
            })
        },
        run: caption_add,
    },
    Spec {
        id: "caption.set",
        description: "Changes a caption's text, speaker, start or duration (its start and its end on the nearest frames); what it leaves out stays. Answers its start and duration.",
        schema: || {
            json!({
                "id": id_of("caption", true, "The caption."),
                "text": text(false, "Its text."),
                "speaker": text(false, "Its speaker."),
                "start": time_member(false, "Where it starts."),
                "duration": time_member(false, "Its length."),
            })
        },
        run: caption_set,
    },
    Spec {
        id: "marker.add",
        description: "Adds a marker to a sequence at `start` (on the nearest frame), optionally spanning `duration`, and answers its id. `color` is one of violet, iris, caribbean, lavender, cerulean, forest, rose, mango, purple, blue, teal, magenta, tan, green (the default), brown, yellow.",
        schema: || {
            json!({
                "sequence": id_of("sequence", true, "The sequence."),
                "start": time_member(true, "Where it is."),
                "duration": time_member(false, "How long it spans (0 by default)."),
                "name": text(false, "Its name."),
                "comment": text(false, "Its comment."),
                "color": words(false, &["violet", "iris", "caribbean", "lavender", "cerulean", "forest", "rose", "mango", "purple", "blue", "teal", "magenta", "tan", "green", "brown", "yellow"], "Its colour."),
                "kind": words(false, &MARKER_KINDS, "Its kind (comment by default)."),
            })
        },
        run: marker_add,
    },
    Spec {
        id: "marker.edit",
        description: "Changes a marker's start, duration (on frames), name, comment, color or kind; what it leaves out stays.",
        schema: || {
            json!({
                "id": id_of("marker", true, "The marker."),
                "start": time_member(false, "Where it is."),
                "duration": time_member(false, "How long it spans."),
                "name": text(false, "Its name."),
                "comment": text(false, "Its comment."),
                "color": words(false, &["violet", "iris", "caribbean", "lavender", "cerulean", "forest", "rose", "mango", "purple", "blue", "teal", "magenta", "tan", "green", "brown", "yellow"], "Its colour."),
                "kind": words(false, &MARKER_KINDS, "Its kind."),
            })
        },
        run: marker_edit,
    },
    Spec {
        id: "audio.bed",
        description: "Recipe: lays a music item from `start` (0) to the end of the picture at `level` dB (-9.4) with a 1 s fade in and 1.7 s fade out; `duck` {against: \"dialogue\", reduce: -15 dB, sensitivity 0-10, fade s} dips it under the voice: the clips a person marked as dialogue or, where none is marked, every clip that sounds while it plays, so place the voice before it and sound effects after it. With nothing to dip under it is refused. Do the picture first. Answers the clips made, each one's loudness its volume effect's `level`, and with `duck` `ducking`: the clips it dips `under` and the `times` it is down.",
        schema: || {
            json!({
                "sequence": id_of("sequence", true, "The sequence."),
                "item": id_of("item", true, "The music."),
                "start": time_member(false, "Where it starts."),
                "level": json!({ "type": "number", "unit": "dB", "required": false, "description": "Its level in dB." }),
                "fadeIn": time_member(false, "Fade in length."),
                "fadeOut": time_member(false, "Fade out length."),
                "duck": json!({ "type": "object", "required": false, "additionalProperties": false, "description": "{against?, reduce? dB, sensitivity? 0-10, fade? seconds}", "properties": { "against": { "type": "string" }, "reduce": { "type": "number", "unit": "dB" }, "sensitivity": { "type": "number" }, "fade": time_member(false, "How long the dip takes.") } }),
            })
        },
        run: music_bed,
    },
    Spec {
        id: "audio.detectBeats",
        description: "Recipe: finds the beats of a music clip and answers their `times` on the sequence (and `bpm`); a file that says the music it was written with answers its own exact beats and its `sections` ({name, start, duration}). `markers: true` also marks the beats on the sequence.",
        schema: || {
            json!({
                "id": id_of("clip", true, "The music clip."),
                "markers": flag("Also add a marker on each beat."),
            })
        },
        run: detect_beats,
    },
    Spec {
        id: "sound.phrase",
        description: "Recipe: places a stock sound phrase from `start`: closing (items riser, impact, sparkle; the impact `impactAfter` after the start, 35 frames, the sparkle `sparkleAfter` after it, 25 frames), titleIn (swoosh), sceneIn (transition), click (click), hitRun (hit, hitAlt?, swoosh?; `count` hits `spacing` apart, tightening to `endSpacing`). `level` (dB) shifts every sound's level. Answers the clips made.",
        schema: || {
            json!({
                "sequence": id_of("sequence", true, "The sequence."),
                "preset": words(true, &["closing", "titleIn", "sceneIn", "click", "hitRun"], "The phrase."),
                "start": time_member(true, "Where it starts."),
                "items": json!({ "type": "object", "required": true, "description": "The sounds by role: {riser, impact, sparkle} | {swoosh} | {transition} | {click} | {hit, hitAlt?, swoosh?}, each an item id." }),
                "count": json!({ "type": "integer", "required": false, "description": "hitRun: how many hits (6)." }),
                "spacing": time_member(false, "hitRun: the first gap between hits."),
                "endSpacing": time_member(false, "hitRun: the last gap."),
                "impactAfter": time_member(false, "closing: the impact after the start."),
                "sparkleAfter": time_member(false, "closing: the sparkle after the impact."),
                "level": json!({ "type": "number", "unit": "dB", "required": false, "description": "Added to every sound's level, in dB." }),
            })
        },
        run: sound_phrase,
    },
    Spec {
        id: "transition.beatCut",
        description: "Recipe: puts a transition centred on every cut of a sequence that lies on a beat (or on the cuts into `ids`, or at `times`), the `kind`s used in turn (whip, flash, push, crossZoom, cut; or a transition kind), and lands each `sfx` sound's peak on its cut at `sfxLevel` dB. Answers the sounds placed.",
        schema: || {
            json!({
                "sequence": id_of("sequence", true, "The sequence."),
                "ids": json!({ "type": "array", "required": false, "description": "The clips whose cuts in it uses." }),
                "times": json!({ "type": "array", "required": false, "description": "The cuts it uses, seconds on the sequence.", "items": time_member(false, "A cut.") }),
                "kind": json!({ "type": "json", "required": false, "description": "A kind, or a list used in turn (whip by default)." }),
                "duration": time_member(false, "Each transition's length."),
                "params": json!({ "type": "object", "required": false, "description": "The transitions' parameters." }),
                "sfx": json!({ "type": "array", "required": false, "description": "Sound items, used in turn." }),
                "sfxLevel": json!({ "type": "number", "unit": "dB", "required": false, "description": "The sounds' level (-6.9 dB)." }),
                "tolerance": time_member(false, "How far off a beat a cut may be (1 frame)."),
                "onBeat": flag("Only cuts on a beat (true)."),
            })
        },
        run: beat_cut,
    },
    Spec {
        id: "timeline.placeMany",
        description: "Recipe: places sounds, each on the first audio track with room for it, never over another sound: [{item, start, level? dB, fadeIn?, fadeOut?, duration?, alignPeak?}]; `alignPeak` lands the sound's loudest moment on `start`. Answers the clips made (`ids`), where each is and how long (`placed`: [{id, start, duration}], in the order of `items`) and those shorter than the `duration` written (`short`: [{id, duration}], by how much); each one's loudness is its volume effect's `level`.",
        schema: || {
            json!({
                "sequence": id_of("sequence", true, "The sequence."),
                "items": json!({ "type": "array", "required": true, "description": "[{item, start, level?, fadeIn?, fadeOut?, duration?, alignPeak?}]", "items": { "type": "object", "additionalProperties": false, "properties": {
                    "item": { "type": "string", "required": true },
                    "start": time_member(true, "Where it starts."),
                    "level": { "type": "number", "unit": "dB" },
                    "fadeIn": time_member(false, "Fade in length."),
                    "fadeOut": time_member(false, "Fade out length."),
                    "duration": time_member(false, "Its length."),
                    "alignPeak": { "type": "boolean" },
                } } }),
            })
        },
        run: place_many,
    },
];

/// What a command of the agent's set answers, where its answer holds times (KHP A1
/// `output.schema`): each time `"unit": "tick"`, which Kition gives the agent in seconds.
pub(crate) fn output(id: &str) -> Option<Value> {
    let tick = || json!({ "type": "integer", "unit": "tick" });
    let ids = || json!({ "type": "array", "items": { "type": "string" } });
    let id_member = || json!({ "type": "string" });
    let span = |extra: Map<String, Value>| {
        let mut properties = Map::new();
        properties.insert("start".into(), tick());
        properties.insert("duration".into(), tick());
        properties.extend(extra);
        json!({ "type": "object", "additionalProperties": true, "properties": properties })
    };
    // The clips an insert cut in two ([`cut_json`]).
    let cut = || json!({ "type": "array", "items": span([("id", id_member()), ("rest", id_member())].into_iter().map(|(key, value)| (key.to_owned(), value)).collect()) });
    // The clips whose media ends before they do, and by how much.
    let short = || json!({ "type": "array", "items": { "type": "object", "additionalProperties": true, "properties": { "id": id_member(), "duration": tick() } } });
    let with = |pairs: &[(&str, Value)]| pairs.iter().map(|(key, value)| ((*key).to_owned(), value.clone())).collect::<Map<String, Value>>();
    Some(match id {
        "timeline.place" => span(with(&[("ids", ids()), ("cut", cut()), ("unsynced", ids())])),
        "timeline.trim" => span(with(&[("sourceIn", tick()), ("speed", json!({ "type": "number" }))])),
        "transition.add" | "graphics.add" | "caption.add" | "marker.add" => span(with(&[("id", id_member())])),
        "transition.set" => span(with(&[("align", json!({ "type": "string" }))])),
        "caption.set" | "marker.edit" => span(Map::new()),
        "timeline.move" => {
            json!({ "type": "object", "additionalProperties": true, "properties": {
                "starts": { "type": "array", "items": tick() },
                "cut": cut(),
                "unsynced": ids(),
            } })
        }
        "timeline.razor" => json!({ "type": "object", "additionalProperties": true, "properties": { "ids": ids(), "time": tick(), "uncut": ids() } }),
        "edit.delete" => json!({ "type": "object", "additionalProperties": true, "properties": {
            "open": { "type": "array", "items": span(with(&[("track", id_member())])) },
        } }),
        "clip.set" => json!({ "type": "object", "additionalProperties": true, "properties": {
            "short": short(),
            "sourceInClamped": ids(),
        } }),
        "timeline.placeMany" => json!({ "type": "object", "additionalProperties": true, "properties": {
            "ids": ids(),
            "placed": { "type": "array", "items": span(with(&[("id", id_member())])) },
            "short": short(),
        } }),
        "audio.bed" => json!({ "type": "object", "additionalProperties": true, "properties": {
            "ids": ids(),
            "ducking": { "type": "object", "additionalProperties": true, "properties": {
                "under": ids(),
                "times": { "type": "array", "items": span(Map::new()) },
            } },
        } }),
        "audio.detectBeats" => {
            json!({ "type": "object", "additionalProperties": true, "properties": {
                "times": { "type": "array", "items": tick() },
                "bpm": { "type": "number" },
                "sections": { "type": "array", "items": span(with(&[("name", json!({ "type": "string" }))])) },
            } })
        }
        "effect.list" => return crate::output_schema(id, false),
        _ => return None,
    })
}
