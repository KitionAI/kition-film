//! How far a Timeline drag can go: the limits `timeline.trim`, `timeline.roll`, `timeline.slip`,
//! `timeline.slide` and `timeline.rateStretch` apply on release, read without editing anything.
//! The editor asks once when a drag begins and keeps the drag inside them, so the release changes
//! nothing the person has not already seen. The commands clamp through the same functions.

use kition_film_edit::{self as edit, Edge, EditCtx, TrimMode};
use kition_film_project::{ClipId, ItemId, Sequence};
use kition_media_time::Tick;
use serde_json::{Value, json};

use crate::commands::{bad, clip_p, with_links};
use crate::{EngineError, Result, Session};

/// The common delta `clips` (a clip and its linked partners) can all take, as `clamp` limits each.
fn common(clips: &[ClipId], delta: Tick, clamp: impl Fn(ClipId, Tick) -> edit::Result<Tick>) -> edit::Result<Tick> {
    let mut d = delta;
    for c in clips {
        let x = clamp(*c, d)?;
        if x.abs() < d.abs() {
            d = x;
        }
    }
    Ok(d)
}

/// The delta a trim of `clips` applies to every one of them.
pub(crate) fn trim_delta(q: &Sequence, clips: &[ClipId], edge: Edge, mode: TrimMode, delta: Tick, ctx: &EditCtx) -> edit::Result<Tick> {
    common(clips, delta, |c, d| edit::clamp_trim(q, c, edge, mode, d, ctx))
}

/// The delta a slide of `clips` applies to every one of them.
pub(crate) fn slide_delta(q: &Sequence, clips: &[ClipId], delta: Tick, ctx: &EditCtx) -> edit::Result<Tick> {
    common(clips, delta, |c, d| edit::clamp_slide(q, c, d, ctx))
}

/// The limits of the drag `p` names, `{"clips": [{"clip", "min", "max"}]}`: every clip the release
/// changes by the drag's delta, with the least and the most delta it takes (ticks; null: no limit).
/// `p`: `kind` `trim` or `ripple` (with `clip`, `edge`), `roll` (`left`, `right`), `slip`, `slide`
/// (`clip`) or `stretch` (`clip`, `edge`). A trim, a roll and a slide move their clips together, so
/// those share one range; a slip and a stretch limit each linked clip by itself.
pub fn drag_limits(s: &Session, p: &Value) -> Result<Value> {
    const WHAT: &str = "dragLimits";
    let q = s.active_sequence().ok_or(EngineError::NoSequence)?;
    let durations = |id: ItemId| crate::media_duration(&s.project, &s.media, id);
    let starts = |id: ItemId| crate::media_start(&s.project, id);
    let mut next = s.project.next_id;
    let ctx = EditCtx { next_id: &mut next, media_duration: &durations, media_start: &starts, min_duration: q.settings.frame_rate.frame_duration() };
    let clip = |key: &str| clip_p(p, key).ok_or_else(|| bad(WHAT, format!("need `{key}`")));
    let edge = || match p.get("edge").and_then(Value::as_str) {
        Some("in") => Ok(Edge::In),
        Some("out") => Ok(Edge::Out),
        _ => Err(bad(WHAT, "`edge` must be `in` or `out`")),
    };
    let ends = |clamp: &dyn Fn(Tick) -> edit::Result<Tick>| -> Result<(Tick, Tick)> { Ok((clamp(Tick::MIN)?, clamp(Tick::MAX)?)) };
    let mut out: Vec<(ClipId, (Tick, Tick))> = Vec::new();
    match p.get("kind").and_then(Value::as_str) {
        Some(kind @ ("trim" | "ripple")) => {
            let (clips, edge) = (with_links(s, &[clip("clip")?]), edge()?);
            let mode = if kind == "ripple" { TrimMode::Ripple } else { TrimMode::Regular };
            let range = ends(&|d| trim_delta(q, &clips, edge, mode, d, &ctx))?;
            out.extend(clips.into_iter().map(|c| (c, range)));
        }
        Some("roll") => {
            let (left, right) = (clip("left")?, clip("right")?);
            let range = ends(&|d| edit::clamp_roll(q, left, right, d, &ctx))?;
            out.extend([(left, range), (right, range)]);
        }
        Some("slide") => {
            let clips = with_links(s, &[clip("clip")?]);
            let range = ends(&|d| slide_delta(q, &clips, d, &ctx))?;
            out.extend(clips.into_iter().map(|c| (c, range)));
        }
        Some("slip") => {
            for c in with_links(s, &[clip("clip")?]) {
                out.push((c, ends(&|d| edit::clamp_slip(q, c, d, &ctx))?));
            }
        }
        Some("stretch") => {
            let edge = edge()?;
            for c in with_links(s, &[clip("clip")?]) {
                out.push((c, ends(&|d| edit::clamp_stretch(q, c, edge, d, &ctx))?));
            }
        }
        _ => return Err(bad(WHAT, "`kind` must be `trim`, `ripple`, `roll`, `slip`, `slide` or `stretch`")),
    }
    // a limit no timeline reaches (still pictures, the last clip of a track) is no limit
    let limit = |t: Tick| (t.abs() < Tick(Tick::MAX.0 / 2)).then_some(t.0);
    let clips: Vec<Value> = out.into_iter().map(|(c, (min, max))| json!({"clip": c.0, "min": limit(min), "max": limit(max)})).collect();
    Ok(json!({ "clips": clips }))
}
