//! A time on an agent's side. An agent writes and reads every time as one JSON number of seconds
//! on the sequence's time (0 at its first frame); Kition converts it at the agent boundary, exactly
//! from and to the decimal text (kition-sdk `tools::time`, M29). The kit takes and answers ticks
//! (`kdm.Tick`, 254,016,000,000 a second): each time member of the agent's commands and of their
//! answers is declared `"unit": "tick"` ([`tick_member`]) or a shared type holding times
//! (`kdm.Keys`), and the model's time fields `unit: tick`.
//!
//! Where Kition does not convert (what `film_inspect` reads, a check's fix, a preview's target),
//! the kit writes and reads seconds with the SDK's own conversion ([`read_seconds`],
//! [`kition_kit::kdm::tick::Tick::from_seconds_value`]): the kit has no conversion of its own.
//!
//! Times of things that sit on frames are snapped to the nearest frame of the sequence
//! ([`on_frame`]); the command's description says so and its answer gives the time it took.

use kition_film_time::{FrameRate, Tick};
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

/// `tick` in seconds, as an agent reads it where Kition does not convert (`film_inspect`, a
/// check's fix): the SDK's shortest decimal that reads back as the same tick.
pub fn read_seconds(tick: Tick) -> Value {
    kition_kit::kdm::tick::Tick::new(tick.0).map_or(Value::Null, kition_kit::kdm::tick::Tick::seconds_value)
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

/// A frame rate as an agent reads and writes it: `kdm.FrameRate` `{num, den}`.
pub fn rate_json(rate: FrameRate) -> Value {
    match (u32::try_from(rate.num), u32::try_from(rate.den)) {
        (Ok(num), Ok(den)) => kition_kit::kdm::time::FrameRate { num, den }.to_value(),
        _ => json!({ "num": rate.num, "den": rate.den }),
    }
}

/// `value`, a frame rate `kdm.FrameRate` `{num, den}`, refused otherwise with the two common
/// examples (the SDK's words).
pub fn rate_of(value: &Value, member: &str) -> Result<FrameRate, String> {
    let rate = kition_kit::kdm::time::FrameRate::from_value(value).map_err(|why| format!("`{member}`: {why}"))?;
    let rate = FrameRate::new(i64::from(rate.num), i64::from(rate.den));
    if rate.frame_duration() <= Tick::ZERO {
        return Err(format!("`{member}` {}/{} is faster than the kit's ticks", rate.num, rate.den));
    }
    Ok(rate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kition_film_time::TICKS_PER_SECOND;

    #[test]
    fn a_time_is_whole_ticks_and_reads_as_the_sdks_seconds() {
        assert_eq!(ticks_of(&json!(TICKS_PER_SECOND * 3 / 2), "t").unwrap(), Tick(TICKS_PER_SECOND * 3 / 2));
        assert!(ticks_of(&json!(1.5), "t").is_err());
        assert!(ticks_of(&json!({"seconds": 1}), "t").is_err());
        assert!(time_of(&json!(-1), "t").is_err());
        assert!(duration_of(&json!(0), "t").is_err());
        assert_eq!(read_seconds(Tick(TICKS_PER_SECOND * 3)), json!(3));
        assert_eq!(read_seconds(Tick(TICKS_PER_SECOND / 2)), json!(0.5));
        assert_eq!(text(Tick(TICKS_PER_SECOND / 4)), "0.25 s");
    }

    #[test]
    fn a_frame_rate_is_num_and_den() {
        assert_eq!(rate_of(&json!({"num": 30000, "den": 1001}), "frameRate").unwrap(), FrameRate::FPS_29_97);
        assert!(rate_of(&json!(29.97), "frameRate").unwrap_err().contains("30000"));
        assert_eq!(rate_json(FrameRate::FPS_23_976), json!({"num": 24000, "den": 1001}));
    }
}
