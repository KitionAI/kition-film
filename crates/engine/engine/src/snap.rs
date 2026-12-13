//! `snap` of programmatic edits: `timeline.place` and `timeline.move` land a clip's start, and
//! `timeline.trim` the trimmed edge, on the nearest sequence marker or music beat within
//! `tolerance` (a time; three frames of the sequence by default), the way a drag snaps in the Timeline.
//!
//! | `snap` | targets |
//! |---|---|
//! | `"markers"` | the start (and a range marker's end) of every sequence marker |
//! | `"beats"` | the beats of the sequence's audio clips that have one ([`crate::beats::sequence_beats`]) |
//! | `["markers", "beats"]` | both |
//!
//! Nothing within the tolerance: the edit happens where it was asked for, and the answer's
//! `snapped` is null. Asking to snap when the sequence has none of the targets is an error.

use kition_media_time::Tick;
use serde_json::{Value, json};

use crate::commands::bad;
use crate::{EngineError, Result, Session};

/// The largest `tolerance`: an hour.
pub(crate) const MAX_TOLERANCE: Tick = Tick(3600 * kition_media_time::TICKS_PER_SECOND);
/// `tolerance` when the call does not say, in frames of the sequence.
pub(crate) const DEFAULT_TOLERANCE_FRAMES: i64 = 3;

/// The `tolerance` of a snapping edit (ticks or `{"seconds": x}`; three frames of the sequence
/// when not given), or why it is refused.
pub(crate) fn tolerance(s: &Session, p: &Value, cmd: &str) -> Result<Tick> {
    match p.get("tolerance") {
        None | Some(Value::Null) => Ok(s.sequence_rate().tick_of(DEFAULT_TOLERANCE_FRAMES)),
        Some(v) => Tick::from_sequence_param(v)
            .ok()
            .filter(|t| (Tick::ZERO..=MAX_TOLERANCE).contains(t))
            .ok_or_else(|| bad(cmd, format!("`tolerance` is a time from 0 to an hour, ticks or {{\"seconds\": x}}, got {v}"))),
    }
}

/// Snap targets of one edit, sorted, and how far a time may move to reach one.
pub(crate) struct Snap {
    targets: Vec<Tick>,
    tolerance: i128,
}

impl Snap {
    /// The `snap` and `tolerance` parameters of `p` (None without `snap`).
    pub(crate) fn from_params(s: &Session, p: &Value, cmd: &str) -> Result<Option<Snap>> {
        let kinds: Vec<&str> = match p.get("snap") {
            None | Some(Value::Null) => return Ok(None),
            Some(Value::String(k)) => vec![k.as_str()],
            Some(Value::Array(a)) => {
                a.iter().map(|v| v.as_str().ok_or_else(|| bad(cmd, "`snap` lists \"markers\" and/or \"beats\""))).collect::<Result<_>>()?
            }
            Some(_) => return Err(bad(cmd, "`snap` is \"markers\", \"beats\" or a list of them")),
        };
        let tolerance = tolerance(s, p, cmd)?;
        let seq = s.active_sequence().ok_or(EngineError::NoSequence)?;
        let mut targets = Vec::new();
        for kind in &kinds {
            match *kind {
                "markers" => {
                    for m in &seq.markers {
                        targets.push(m.start);
                        if m.duration > Tick::ZERO {
                            targets.push(Tick(m.start.0.saturating_add(m.duration.0)));
                        }
                    }
                }
                "beats" => targets.extend(crate::beats::sequence_beats(s)),
                other => return Err(bad(cmd, format!("`snap`: unknown target {other:?} (markers, beats)"))),
            }
        }
        if targets.is_empty() {
            return Err(bad(
                cmd,
                format!(
                    "nothing to snap to: the sequence has no {} (beats come from audio clips with a beat, see audio.detectBeats)",
                    kinds.join(" or ")
                ),
            ));
        }
        targets.sort();
        targets.dedup();
        Ok(Some(Snap { targets, tolerance: i128::from(tolerance.0) }))
    }

    /// The target nearest `t` within the tolerance (the earlier one of two as near).
    pub(crate) fn nearest(&self, t: Tick) -> Option<Tick> {
        let i = self.targets.partition_point(|x| *x < t);
        let dist = |x: Tick| (i128::from(x.0) - i128::from(t.0)).abs();
        [i.checked_sub(1).and_then(|k| self.targets.get(k)), self.targets.get(i)]
            .into_iter()
            .flatten()
            .copied()
            .filter(|x| dist(*x) <= self.tolerance)
            .min_by_key(|x| (dist(*x), *x))
    }
}

/// Where `t` lands with the call's snap (unchanged without one), and the answer's `snapped`:
/// `{from, to}` in ticks when it moved to a target, else null.
pub(crate) fn apply(snap: Option<&Snap>, t: Tick) -> (Tick, Value) {
    match snap.and_then(|sn| sn.nearest(t)) {
        Some(to) => (to, json!({"from": t.0, "to": to.0})),
        None => (t, Value::Null),
    }
}
