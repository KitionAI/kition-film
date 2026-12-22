//! `file.render`, the kit's agent preview (`agent.render` in kit.json; KHP A24, A39): what the
//! Program monitor shows of an explicit sequence at an explicit time, or a contact sheet of frames
//! over a range, each labelled with its time. It is a function of the project and the call alone:
//! it never reads or moves the playhead, never opens a sequence, never selects, and never makes
//! the document dirty, so the same call answers the same picture whatever the editor is doing.
//!
//! Which sequence: `target.id` (`sequence:<n>`, or `clip:<n>` for that clip's sequence), or a
//! diagnostic's `target.objectId` and `target.path`; without one, the project's main sequence, the only sequence no other sequence
//! holds (a nested sequence is part of the one it is in). A project with several such sequences
//! has no main one, and the call must name it; the refusal lists them.

use kition_film_engine::Session;
use kition_film_engine::project::{ClipId, ItemId, Project, Sequence};
use kition_film_engine::render::image::Image;
use kition_kit::KitCommand;
use kition_kit::schema::{ParamError, refusal};
use kition_media_time::Tick;
use serde_json::{Value, json};

/// The command's id.
pub const RENDER: &str = "file.render";

/// The largest `scale` (picture pixels per sequence pixel), and `maxSize`'s range (pixels on the
/// picture's longer side). Without `maxSize` the picture is as large as `scale` asks for, up to the
/// largest (KHP A39).
const MAX_SCALE: f64 = 2.0;
const MIN_SIZE: u64 = 16;
const MAX_SIZE: u64 = 4096;
/// How many frames a contact sheet holds, and how many a whole sequence's preview shows.
const MIN_FRAMES: u64 = 2;
const MAX_FRAMES: u64 = 12;
const WHOLE_FRAMES: u64 = 6;
/// Black sequence pixels between a contact sheet's frames, drawn at the picture's scale (at least 1).
const GAP: f64 = 2.0;

/// The command as the catalog lists it.
pub fn command() -> KitCommand {
    KitCommand {
        id: RENDER.to_owned(),
        title: "Render Preview".to_owned(),
        description: "Renders what the Program monitor shows of a sequence at a time, as a PNG, without moving the playhead or opening the sequence: `target.id` names the sequence (`sequence:<n>`) or a clip (`clip:<n>`, its middle unless a time is given); `target.time` (seconds on the sequence) one frame, or `target.range` {start, duration} with `target.frames` (2 to 12) a contact sheet of frames laid out in a grid, each labelled with its time. Without `id`, the project's main sequence (the only one no other sequence holds); without a time, a contact sheet of the whole sequence. Changes nothing.".to_owned(),
        params: Some(
            "{target?: {id?: \"sequence:<n>\" | \"clip:<n>\", time?: seconds, range?: {start, duration} seconds, frames?: 2-12, objectId?, path?: a diagnostic's target}, scale?: >0-2 (default 1), maxSize?: 16-4096 (default 4096)} → {png (base64), mimeType, width, height, scale, sequence, frames: [{time, label}], columns, rows}".to_owned(),
        ),
        schema: Some(json!({
            "target": {
                "type": "object",
                "additionalProperties": false,
                "description": "What to show. `time` alone shows one frame; `range` with `frames` a contact sheet; neither, the whole sequence as a contact sheet.",
                "properties": {
                    "id": { "type": "string", "description": "The sequence (`sequence:<n>`), or a clip (`clip:<n>`: its sequence, at the clip's middle unless `time` or `range` is given). Needed when the project has several sequences that no other sequence holds." },
                    "time": { "type": "integer", "unit": "tick", "description": "A time on the sequence, from 0 to before its end. The frame showing at that time is drawn." },
                    "range": { "type": "object", "additionalProperties": false, "description": "{start, duration}: a span of the sequence, within it. The frames are spread evenly from `start` to `start + duration`, both included; an end at the sequence's end shows its last frame.", "properties": { "start": { "type": "integer", "unit": "tick", "required": true }, "duration": { "type": "integer", "unit": "tick", "required": true } } },
                    "frames": { "type": "integer", "description": "How many frames the contact sheet of `range` shows, 2 to 12 (default 6)." },
                    "objectId": { "type": "string", "description": "A diagnostic's object, `sequence:<n>` or `clip:<n>`, shown as `id` shows it." },
                    "path": { "type": "string", "description": "A diagnostic's target: `sequence:<id>` names the sequence, `sequence:<id>/clip:<id>` shows the middle of that clip unless `time` or `range` is given." },
                },
            },
            "scale": { "type": "number", "description": "Picture pixels per sequence pixel, above 0 and at most 2 (default 1). A contact sheet's frames are each drawn at this scale. Reduced so the picture fits `maxSize`." },
            "maxSize": { "type": "integer", "description": "The most pixels on the picture's longer side, 16 to 4096 (default 4096)." },
        })),
        output_schema: Some(json!({
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "png": { "type": "string", "required": true, "description": "The picture as base64 PNG." },
                "mimeType": { "type": "string", "required": true },
                "width": { "type": "integer", "required": true },
                "height": { "type": "integer", "required": true },
                "scale": { "type": "number", "required": true, "description": "The scale each frame was drawn at, after `maxSize`." },
                "sequence": { "type": "string", "required": true, "description": "The sequence drawn, `sequence:<n>`." },
                "frames": { "type": "array", "required": true, "items": { "type": "object", "additionalProperties": false, "properties": { "time": { "type": "integer", "unit": "tick", "required": true, "description": "The time of the frame's start." }, "label": { "type": "string", "required": true, "description": "The time burned into the frame." } } }, "description": "Each frame drawn, in reading order: {time, label}." },
                "columns": { "type": "integer", "required": true },
                "rows": { "type": "integer", "required": true },
            },
        })),
        mutates: false,
        enabled: true,
        ..Default::default()
    }
}

/// A refusal of the parameter at `path` (a JSON Pointer), typed for the host (`invalid_params`).
fn wrong(path: &str, message: String, expected: &str) -> String {
    refusal(&[ParamError { path: path.to_owned(), message, expected: expected.to_owned() }])
}

/// A time of the preview's `target`: whole ticks, which Kition reads from the agent's seconds by
/// the target's schema.
fn ticks_in(value: &Value, member: &str) -> Result<Tick, String> {
    crate::agent::time::ticks_of(value, member)
}

/// Seconds as a short label: at most three decimals, no trailing zeros.
fn seconds(t: Tick) -> String {
    let text = format!("{:.3}", t.seconds());
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0".to_owned() } else { text.to_owned() }
}

/// The sequences, by id, with their names and lengths, for a refusal.
fn listing(project: &Project, ids: &[ItemId]) -> String {
    ids.iter()
        .map(|id| {
            let name = project.item(*id).map_or("", |item| item.name.as_str());
            let length = project.sequence(*id).map_or(Tick::ZERO, Sequence::duration);
            format!("sequence:{} \"{name}\" ({} s)", id.0, seconds(length))
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn all_sequences(project: &Project) -> Vec<ItemId> {
    project.sequences().map(|item| item.id).collect()
}

/// The sequences no other sequence holds as a clip.
fn top_level(project: &Project) -> Vec<ItemId> {
    let ids = all_sequences(project);
    let nested: std::collections::BTreeSet<ItemId> = ids
        .iter()
        .filter_map(|id| Some((*id, project.sequence(*id)?)))
        .flat_map(|(id, seq)| seq.all_tracks().flat_map(|track| track.items.iter()).map(|clip| clip.item).filter(move |item| *item != id))
        .filter(|item| project.sequence(*item).is_some())
        .collect();
    ids.into_iter().filter(|id| !nested.contains(id)).collect()
}

/// The main sequence: the only one no other sequence holds.
pub(super) fn main_sequence(project: &Project) -> Result<ItemId, String> {
    let top = top_level(project);
    match top[..] {
        [one] => Ok(one),
        [] if all_sequences(project).is_empty() => {
            Err(wrong("/target/id", "the project has no sequence to render: make one with sequence.new".to_owned(), "a sequence's id"))
        }
        _ => {
            let candidates = if top.is_empty() { all_sequences(project) } else { top };
            Err(wrong(
                "/target/id",
                format!(
                    "the project has {} sequences that no other sequence holds, so none is its main one: pass `target.id`, one of {}",
                    candidates.len(),
                    listing(project, &candidates)
                ),
                "a sequence's id",
            ))
        }
    }
}

fn whole(value: &Value, path: &str, what: &str) -> Result<u64, String> {
    value
        .as_u64()
        .or_else(|| value.as_f64().filter(|n| n.fract() == 0.0 && (0.0..=9.0e15).contains(n)).map(|n| n as u64))
        .ok_or_else(|| wrong(path, format!("`{}` is {value}: {what}", path.trim_start_matches('/').replace('/', ".")), what))
}

/// `sequence:<id>` or `sequence:<id>/clip:<id>`.
fn parse_path(path: &str) -> Result<(ItemId, Option<ClipId>), String> {
    let refuse = || {
        wrong(
            "/target/path",
            format!(
                "`target.path` is {path:?}: this kit draws a sequence's frames, named `sequence:<id>` or `sequence:<id>/clip:<id>` (a diagnostic's target); for another target pass `target.id` and `target.time`"
            ),
            "sequence:<id>[/clip:<id>]",
        )
    };
    let (sequence, clip) = match path.split_once('/') {
        Some((sequence, clip)) => (sequence, Some(clip)),
        None => (path, None),
    };
    let sequence = sequence.strip_prefix("sequence:").and_then(|id| id.parse().ok()).map(ItemId).ok_or_else(refuse)?;
    let clip = match clip {
        Some(clip) => Some(clip.strip_prefix("clip:").and_then(|id| id.parse().ok()).map(ClipId).ok_or_else(refuse)?),
        None => None,
    };
    Ok((sequence, clip))
}

/// What a call asks for: the sequence and the times of its frames (one, or a contact sheet's).
struct View {
    sequence: ItemId,
    times: Vec<Tick>,
    sheet: bool,
}

/// `seconds` as a time on `seq`, from 0 to before its end (0 on an empty sequence).
fn time_on(seq: &Sequence, id: ItemId, name: &str, t: Tick, path: &str) -> Result<Tick, String> {
    let duration = seq.duration();
    let seconds_given = seconds(t);
    if t >= Tick::ZERO && (t < duration || (t == Tick::ZERO && duration == Tick::ZERO)) {
        return Ok(t);
    }
    let message = if duration <= Tick::ZERO {
        format!("{} s is outside sequence {} \"{name}\", which is empty: its only frame is at 0 s", seconds_given, id.0)
    } else {
        let last = seq.settings.frame_rate.snap(duration - Tick(1));
        format!(
            "{} s is outside sequence {} \"{name}\", which runs from 0 to {} s: pass a time from 0 to {} s (where its last frame starts)",
            seconds_given,
            id.0,
            seconds(duration),
            seconds(last)
        )
    };
    Err(wrong(path, message, "seconds from the start of the sequence"))
}

/// `n` times spread evenly from `from` to `to`, both included; a time at the sequence's end is
/// its last frame.
fn spread(from: Tick, to: Tick, n: u64, duration: Tick) -> Vec<Tick> {
    let span = i128::from(to.0) - i128::from(from.0);
    let steps = i128::from(n.saturating_sub(1).max(1));
    (0..n)
        .map(|i| {
            let t = i128::from(from.0) + span * i128::from(i) / steps;
            let t = Tick(i64::try_from(t).unwrap_or(i64::MAX));
            if t >= duration { Tick((duration.0 - 1).max(0)) } else { t }
        })
        .collect()
}

fn view(project: &Project, params: &Value) -> Result<View, String> {
    let target = match params.get("target") {
        None | Some(Value::Null) => serde_json::Map::new(),
        Some(Value::Object(target)) => target.clone(),
        Some(other) => return Err(wrong("/target", format!("`target` is {other}: an object such as {{\"time\": 1.5}}"), "an object")),
    };
    const KEYS: [&str; 6] = ["id", "objectId", "time", "range", "frames", "path"];
    if let Some(key) = target.keys().find(|key| !KEYS.contains(&key.as_str())) {
        return Err(wrong(
            &format!("/target/{key}"),
            format!(
                "this kit draws a sequence's frames and takes no `target.{key}`: it takes `id`, `objectId`, `time`, `range`, `frames` and `path`"
            ),
            "id, objectId, time, range, frames or path",
        ));
    }
    // An object by its typed id, as the agent names one (`id`) or as a diagnostic gives it (`objectId`).
    let object = |key: &str| -> Result<Option<(ItemId, Option<ClipId>)>, String> {
        let at = format!("/target/{key}");
        let refuse = |given: &str| wrong(&at, format!("`target.{key}` is {given}: \"sequence:<n>\" or \"clip:<n>\""), "sequence:<n> or clip:<n>");
        let id = match target.get(key).filter(|v| !v.is_null()) {
            None => return Ok(None),
            Some(Value::String(id)) => id,
            Some(other) => return Err(refuse(&other.to_string())),
        };
        match id.split_once(':').map(|(kind, n)| (kind, n.parse::<u64>())) {
            Some(("sequence", Ok(n))) => Ok(Some((ItemId(n), None))),
            Some(("clip", Ok(n))) => {
                let owner = all_sequences(project)
                    .into_iter()
                    .find(|seq| project.sequence(*seq).is_some_and(|q| q.all_tracks().any(|t| t.items.iter().any(|i| i.id == ClipId(n)))));
                let owner = owner.ok_or_else(|| wrong(&at, format!("no sequence has clip {n}"), "a clip film_inspect lists"))?;
                Ok(Some((owner, Some(ClipId(n)))))
            }
            _ => Err(refuse(&format!("{id:?}"))),
        }
    };
    let (by_id, by_object) = (object("id")?, object("objectId")?);
    if by_id.is_some() && by_object.is_some() {
        return Err(wrong("/target/objectId", "give `id` or a diagnostic's `objectId`, not both".to_owned(), "id or objectId"));
    }
    let given_object = if by_object.is_some() { "/target/objectId" } else { "/target/id" };
    let (from_path, path_clip) = match target.get("path").filter(|v| !v.is_null()) {
        Some(Value::String(path)) => {
            let (sequence, clip) = parse_path(path)?;
            (Some(sequence), clip)
        }
        Some(other) => {
            return Err(wrong("/target/path", format!("`target.path` is {other}: a string such as \"sequence:7\""), "sequence:<id>[/clip:<id>]"));
        }
        None => (None, None),
    };
    if by_id.is_some() && from_path.is_some() {
        return Err(wrong("/target/path", "give `id` or a diagnostic's `path`, not both".to_owned(), "id or path"));
    }
    // A diagnostic gives both: its object, and the path to it.
    if let (Some((_, clip)), Some(path)) = (by_object, from_path)
        && by_object != Some((path, path_clip))
    {
        let object = clip.map_or("sequence", |_| "clip");
        return Err(wrong(
            "/target/objectId",
            format!("`target.path` names another {object} than `target.objectId`: give one of them"),
            "objectId or path",
        ));
    }
    let (named, named_clip) = by_id.or(by_object).map_or((None, None), |(sequence, clip)| (Some(sequence), clip));
    let clip = named_clip.or(path_clip);
    // A refusal names the member the call gave: `id`, or a diagnostic's `objectId` or `path`.
    let given = if named.is_none() && from_path.is_some() { "/target/path" } else { given_object };
    let sequence = match named.or(from_path) {
        Some(id) => {
            if project.sequence(id).is_none() {
                return Err(wrong(
                    given,
                    format!("there is no sequence:{}: the project's sequences are {}", id.0, listing(project, &all_sequences(project))),
                    "a sequence's id",
                ));
            }
            id
        }
        None => main_sequence(project)?,
    };
    let Some(seq) = project.sequence(sequence) else {
        return Err(wrong("/target/id", format!("there is no sequence:{}", sequence.0), "a sequence's id"));
    };
    let name = project.item(sequence).map_or("", |item| item.name.as_str());
    let duration = seq.duration();
    let time = target.get("time").filter(|v| !v.is_null());
    let range = target.get("range").filter(|v| !v.is_null());
    let frames = target.get("frames").filter(|v| !v.is_null());
    if time.is_some() && range.is_some() {
        return Err(wrong(
            "/target/time",
            "give `time` for one frame, or `range` (with `frames`) for a contact sheet, not both".to_owned(),
            "time or range",
        ));
    }
    if frames.is_some() && range.is_none() {
        return Err(wrong("/target/frames", "`frames` counts the frames of a `range`: give `range` {start, duration} too".to_owned(), "range"));
    }
    if let Some(time) = time {
        let given = ticks_in(time, "time").map_err(|why| wrong("/target/time", why, "seconds on the sequence"))?;
        let t = time_on(seq, sequence, name, given, "/target/time")?;
        return Ok(View { sequence, times: vec![t], sheet: false });
    }
    if let Some(range) = range {
        let members = range.as_object().filter(|m| m.len() == 2 && m.contains_key("start") && m.contains_key("duration")).ok_or_else(|| {
            wrong("/target/range", format!("`target.range` is {range}: {{start, duration}} in seconds on the sequence"), "{start, duration}")
        })?;
        let a = ticks_in(&members["start"], "range.start").map_err(|why| wrong("/target/range", why, "{start, duration}"))?;
        let span = ticks_in(&members["duration"], "range.duration").map_err(|why| wrong("/target/range", why, "{start, duration}"))?;
        // The one form of a range (`kdm.TimeRange`), in ticks.
        let checked = kition_kit::kdm::time::TimeRange::from_value(&json!({ "start": a.0, "duration": span.0 }))
            .map_err(|why| wrong("/target/range", why, "{start, duration}"))?;
        let (a, span) = (Tick(checked.start.ticks()), Tick(checked.duration.ticks()));
        let b = a + span;
        if !(a >= Tick::ZERO && a < b && b <= duration) {
            return Err(wrong(
                "/target/range",
                format!(
                    "`target.range` {{start: {}, duration: {}}} is not a span of sequence:{} \"{name}\", which runs from 0 to {} s: pass start >= 0, duration > 0 and start + duration <= {}",
                    crate::agent::time::text(a).trim_end_matches(" s"),
                    crate::agent::time::text(span).trim_end_matches(" s"),
                    sequence.0,
                    seconds(duration),
                    seconds(duration)
                ),
                "{start, duration} within the sequence",
            ));
        }
        let n = match frames {
            Some(frames) => whole(frames, "/target/frames", "a whole number from 2 to 12")?,
            None => WHOLE_FRAMES,
        };
        if !(MIN_FRAMES..=MAX_FRAMES).contains(&n) {
            return Err(wrong(
                "/target/frames",
                format!("`target.frames` is {n}: a contact sheet shows {MIN_FRAMES} to {MAX_FRAMES} frames"),
                "2 to 12",
            ));
        }
        return Ok(View { sequence, times: spread(a, b, n, duration), sheet: true });
    }
    if let Some(clip) = clip {
        let Some(item) = seq.all_tracks().flat_map(|track| track.items.iter()).find(|item| item.id == clip) else {
            return Err(wrong(given, format!("sequence:{} \"{name}\" has no clip:{}", sequence.0, clip.0), "a clip of the sequence"));
        };
        let middle = Tick(item.start.0.saturating_add(item.duration.0 / 2));
        let t = if middle >= duration { Tick((duration.0 - 1).max(0)) } else { middle.max(Tick::ZERO) };
        return Ok(View { sequence, times: vec![t], sheet: false });
    }
    // The whole sequence: a contact sheet of it, or its one frame.
    let count =
        if duration > Tick::ZERO { u64::try_from(seq.settings.frame_rate.frame_at(duration - Tick(1))).unwrap_or(0).saturating_add(1) } else { 1 };
    let n = count.min(WHOLE_FRAMES);
    if n < MIN_FRAMES {
        return Ok(View { sequence, times: vec![Tick::ZERO], sheet: false });
    }
    Ok(View { sequence, times: spread(Tick::ZERO, duration, n, duration), sheet: true })
}

fn scale_of(params: &Value) -> Result<f64, String> {
    match params.get("scale") {
        None | Some(Value::Null) => Ok(1.0),
        Some(value) => value.as_f64().filter(|s| s.is_finite() && *s > 0.0 && *s <= MAX_SCALE).ok_or_else(|| {
            wrong("/scale", format!("`scale` is {value}: picture pixels per sequence pixel, above 0 and at most {MAX_SCALE}"), "above 0, at most 2")
        }),
    }
}

fn max_size_of(params: &Value) -> Result<u64, String> {
    match params.get("maxSize") {
        None | Some(Value::Null) => Ok(MAX_SIZE),
        Some(value) => value.as_u64().filter(|size| (MIN_SIZE..=MAX_SIZE).contains(size)).ok_or_else(|| {
            wrong("/maxSize", format!("`maxSize` is {value}: the most pixels on the picture's longer side, {MIN_SIZE} to {MAX_SIZE}"), "16 to 4096")
        }),
    }
}

/// One frame of `sequence` at `t` and `scale`, as opaque sRGB RGBA8, with `label` burned in when
/// given.
fn frame(session: &Session, sequence: ItemId, scale: f64, t: Tick, label: Option<&str>) -> Result<(Vec<u8>, u32, u32), String> {
    let mut image: Image = session.try_render_sequence_at(sequence, scale as f32, t).map_err(|error| error.to_string())?;
    if let Some(label) = label {
        kition_film_engine::render::label::burn_label(&mut image, label);
    }
    let (w, h) = (u32::try_from(image.w).map_err(|_| "frame too wide")?, u32::try_from(image.h).map_err(|_| "frame too tall")?);
    Ok((image.over_black_rgba8(), w, h))
}

/// Runs `file.render` on `session`'s project: see the module.
pub fn render(session: &Session, params: &Value) -> Result<Value, String> {
    let scale = scale_of(params)?;
    let max_size = max_size_of(params)? as f64;
    let project = &session.project;
    let view = view(project, params)?;
    let Some(seq) = project.sequence(view.sequence) else { return Err(format!("there is no sequence {}", view.sequence.0)) };
    let rate = seq.settings.frame_rate;
    let (sw, sh) = (f64::from(seq.settings.width.max(1)), f64::from(seq.settings.height.max(1)));
    let count = view.times.len().max(1);
    let columns = if view.sheet { (count as f64).sqrt().ceil().max(1.0) as usize } else { 1 };
    let rows = count.div_ceil(columns);
    // Room for the gaps, and a pixel per frame for rounding, within maxSize.
    let gap_at = |scale: f64| (GAP * scale).round().max(1.0) as u32;
    let room = |cells: usize| max_size - f64::from(gap_at(scale)) * (cells.saturating_sub(1)) as f64 - if view.sheet { cells as f64 } else { 0.0 };
    let fitted = scale.min(room(columns) / (columns as f64 * sw)).min(room(rows) / (rows as f64 * sh));
    if !(fitted.is_finite() && fitted > 0.0) {
        return Err(wrong("/maxSize", format!("`maxSize` {max_size} is too small for {count} frames: give a larger one"), "a larger maxSize"));
    }
    let gap = gap_at(fitted);
    let frames: Vec<Value> = view
        .times
        .iter()
        .map(|t| {
            let at = rate.snap(*t);
            json!({ "time": crate::agent::time::tick_json(at), "label": format!("{} s", seconds(at)) })
        })
        .collect();
    let (rgba, width, height) = if view.sheet {
        let mut cells = Vec::with_capacity(count);
        for (t, info) in view.times.iter().zip(&frames) {
            cells.push(frame(session, view.sequence, fitted, *t, info["label"].as_str())?);
        }
        let (cw, ch) = cells.first().map_or((1, 1), |(_, w, h)| (*w, *h));
        let width = cw.saturating_mul(columns as u32).saturating_add(gap.saturating_mul(columns as u32 - 1));
        let height = ch.saturating_mul(rows as u32).saturating_add(gap.saturating_mul(rows as u32 - 1));
        let mut sheet = [0u8, 0, 0, 255].repeat(width as usize * height as usize);
        for (index, (pixels, w, h)) in cells.iter().enumerate() {
            let (x0, y0) = ((index % columns) as u32 * (cw + gap), (index / columns) as u32 * (ch + gap));
            for y in 0..(*h).min(height.saturating_sub(y0)) {
                let row = (y * w * 4) as usize;
                let take = ((*w).min(width.saturating_sub(x0)) * 4) as usize;
                let at = (((y0 + y) * width + x0) * 4) as usize;
                if let (Some(to), Some(from)) = (sheet.get_mut(at..at + take), pixels.get(row..row + take)) {
                    to.copy_from_slice(from);
                }
            }
        }
        (sheet, width, height)
    } else {
        let t = view.times.first().copied().unwrap_or(Tick::ZERO);
        frame(session, view.sequence, fitted, t, None)?
    };
    let png = kition_film_engine::export::encode_png(rgba, width, height).map_err(|error| error.to_string())?;
    Ok(json!({
        "png": kition_film_engine::project::graphic_preset::base64_encode(&png),
        "mimeType": "image/png",
        "width": width,
        "height": height,
        "scale": fitted,
        "sequence": format!("sequence:{}", view.sequence.0),
        "frames": frames,
        "columns": columns,
        "rows": rows,
    }))
}
