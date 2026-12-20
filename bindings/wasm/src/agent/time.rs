//! A time on an agent's side. An agent writes and reads every time as one JSON number of seconds
//! on the sequence's time (0 at its first frame); Kition converts it at the agent boundary, exactly
//! from and to the decimal text (kition-sdk `tools::time`, M29). The kit takes and answers ticks
//! (`kdm.Tick`, 254,016,000,000 a second): each time member of the agent's commands and of their
//! answers is declared `"unit": "tick"` ([`tick_member`]) or a shared type holding times
//! (`kdm.Keys`), and the model's time fields `unit: tick`.
//!
//! Kition converts every time an agent reads or writes, the kit's answers included: command
//! answers by their output schemas, receipts by the model's fields, `film_inspect`'s details by
//! `agent.details`, a check's fix by the command's parameters and a preview's target and frames by
//! `file.render`'s schemas. The kit has no conversion of its own; a sentence an agent reads gives
//! a time with the SDK's text ([`text`]).
//!
//! Times of things that sit on frames are snapped to the nearest frame of the sequence
//! ([`on_frame`]); the command's description says so and its answer gives the time it took.

use kition_media_time::{FrameRate, Tick};
use serde_json::{Value, json};

/// `value`, a time as the kit takes it (whole ticks, `kdm.Tick`). `member` names it in the refusal.
pub fn ticks_of(value: &Value, member: &str) -> Result<Tick, String> {
    kition_kit::kdm::tick::Tick::from_value(value).map(|tick| Tick(tick.ticks())).map_err(|why| format!("`{member}` is a time: {why}"))
}

/// `value` as [`ticks_of`] reads it, refused below 0.
pub fn time_of(value: &Value, member: &str) -> Result<Tick, String> {
    let tick = ticks_of(value, member)?;
    if tick < Tick::ZERO {
        return Err(format!("`{member}` is a time on the sequence, 0 or later, not {}", text(tick)));
    }
    Ok(tick)
}

/// `value` as [`ticks_of`] reads it, a length: more than 0.
pub fn duration_of(value: &Value, member: &str) -> Result<Tick, String> {
    let tick = ticks_of(value, member)?;
    if tick <= Tick::ZERO {
        return Err(format!("`{member}` is a length, more than 0 seconds, not {}", text(tick)));
    }
    Ok(tick)
}

/// `tick` as the kit answers it: whole ticks (Kition gives the agent seconds).
pub fn tick_json(tick: Tick) -> Value {
    json!(tick.0)
}

/// `tick` in seconds as text, for a sentence an agent reads (`1.5 s`).
pub fn text(tick: Tick) -> String {
    kition_kit::kdm::tick::Tick::new(tick.0).map_or_else(|_| format!("{} ticks", tick.0), |tick| format!("{} s", tick.seconds_text()))
}

/// The JSON Schema of a time member of an agent's command or answer: whole ticks, which Kition
/// shows an agent and reads from it as seconds.
pub fn tick_member(required: bool, description: &str) -> Value {
    let mut node = json!({ "type": "integer", "unit": "tick", "description": description });
    if required {
        node["required"] = json!(true);
    }
    node
}

/// `tick` on the nearest frame of `rate` (a half frame goes to the later one): a written time of
/// a thing that sits on frames (a clip's start, a cut, a marker).
pub fn on_frame(rate: FrameRate, tick: Tick) -> Tick {
    rate.snap_nearest(tick)
}

/// A frame rate as an agent reads and writes it: `kdm.FrameRate` `{numerator, denominator}`.
pub fn rate_json(rate: FrameRate) -> Value {
    match (u32::try_from(rate.num), u32::try_from(rate.den)) {
        (Ok(num), Ok(den)) => kition_kit::kdm::time::FrameRate { numerator: num, denominator: den }.to_value(),
        _ => json!({ "numerator": rate.num, "denominator": rate.den }),
    }
}

/// `value`, a frame rate `kdm.FrameRate` `{numerator, denominator}`, refused otherwise with the two common
/// examples (the SDK's words).
pub fn rate_of(value: &Value, member: &str) -> Result<FrameRate, String> {
    let rate = kition_kit::kdm::time::FrameRate::from_value(value).map_err(|why| format!("`{member}`: {why}"))?;
    let rate = FrameRate::new(i64::from(rate.numerator), i64::from(rate.denominator));
    if rate.frame_duration() <= Tick::ZERO {
        return Err(format!("`{member}` {}/{} is faster than the kit's ticks", rate.num, rate.den));
    }
    Ok(rate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kition_media_time::TICKS_PER_SECOND;

    #[test]
    fn a_time_is_whole_ticks_and_reads_as_the_sdks_seconds() {
        assert_eq!(ticks_of(&json!(TICKS_PER_SECOND * 3 / 2), "t").unwrap(), Tick(TICKS_PER_SECOND * 3 / 2));
        assert!(ticks_of(&json!(1.5), "t").is_err());
        assert!(ticks_of(&json!({"seconds": 1}), "t").is_err());
        assert!(time_of(&json!(-1), "t").is_err());
        assert!(duration_of(&json!(0), "t").is_err());
        assert_eq!(tick_json(Tick(TICKS_PER_SECOND * 3)), json!(TICKS_PER_SECOND * 3));
        assert_eq!(text(Tick(TICKS_PER_SECOND * 3)), "3 s");
        assert_eq!(text(Tick(TICKS_PER_SECOND / 2)), "0.5 s");
        assert_eq!(text(Tick(TICKS_PER_SECOND / 4)), "0.25 s");
    }

    #[test]
    fn a_frame_rate_is_num_and_den() {
        assert_eq!(rate_of(&json!({"numerator": 30000, "denominator": 1001}), "frameRate").unwrap(), FrameRate::FPS_29_97);
        assert!(rate_of(&json!(29.97), "frameRate").unwrap_err().contains("30000"));
        assert_eq!(rate_json(FrameRate::FPS_23_976), json!({"numerator": 24000, "denominator": 1001}));
    }
}
