//! A time on an agent's side: one JSON number of seconds on the sequence's time (0 at its first
//! frame), in every command, read, answer and preview. The project stores ticks
//! ([`TICKS_PER_SECOND`] a second); the conversion happens here, at the boundary, and is exact:
//!
//! - **written:** the decimal the agent wrote is read as a decimal, never multiplied as a float,
//!   and becomes the nearest tick. The JSON layer of the host hands the kit a parsed number, so
//!   the decimal is the shortest one that parses to it (what an agent writes, up to 15 significant
//!   digits); [`ticks_of`] works on that text with integers.
//! - **read:** [`seconds`] answers the shortest decimal that [`ticks_of`] takes back to the same
//!   tick, so a time read and written back is the time it was, also past 2^50 ticks (about 74
//!   minutes), where a float multiplication would miss.
//!
//! Times of things that sit on frames are snapped to the nearest frame of the sequence
//! ([`on_frame`]); the command's description says so and its answer gives the time it took.

use kition_film_time::{FrameRate, TICKS_PER_SECOND, Tick};
use serde_json::{Value, json};

/// The most decimal places a written time keeps: 10^-24 s is far below a tick (about 4e-12 s).
const MAX_PLACES: usize = 24;

/// `value`, a JSON number of seconds, as the nearest tick. `member` names it in the refusal.
pub fn ticks_of(value: &Value, member: &str) -> Result<Tick, String> {
    let refuse = || format!("`{member}` is a time: a number of seconds on the sequence's time, like 1.5 (not {value})");
    let Value::Number(number) = value else { return Err(refuse()) };
    let text = if let Some(whole) = number.as_i64() {
        whole.to_string()
    } else if let Some(whole) = number.as_u64() {
        whole.to_string()
    } else {
        let float = number.as_f64().filter(|float| float.is_finite()).ok_or_else(refuse)?;
        // Rust prints a float as the shortest decimal that parses back to it, without an exponent.
        format!("{float}")
    };
    let ticks = decimal_ticks(&text).ok_or_else(refuse)?;
    if !(Tick::MIN.0..=Tick::MAX.0).contains(&ticks) {
        return Err(format!("`{member}` is {value} seconds: a time lies within about 9.85 hours either way"));
    }
    Ok(Tick(ticks))
}

/// `value` as [`ticks_of`] reads it, refused below 0.
pub fn time_of(value: &Value, member: &str) -> Result<Tick, String> {
    let tick = ticks_of(value, member)?;
    if tick < Tick::ZERO {
        return Err(format!("`{member}` is a time on the sequence, 0 or later, not {value}"));
    }
    Ok(tick)
}

/// `value` as [`ticks_of`] reads it, a length: more than 0.
pub fn duration_of(value: &Value, member: &str) -> Result<Tick, String> {
    let tick = ticks_of(value, member)?;
    if tick <= Tick::ZERO {
        return Err(format!("`{member}` is a length in seconds, more than 0, not {value}"));
    }
    Ok(tick)
}

/// A decimal number of seconds (`-12.5`, `3`, `0.000001`) as the nearest whole tick, rounding a
/// half away from zero; `None` when it is no decimal or lies out of range.
fn decimal_ticks(text: &str) -> Option<i64> {
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    if whole.is_empty() || !whole.bytes().all(|byte| byte.is_ascii_digit()) || !fraction.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let fraction = &fraction[..fraction.len().min(MAX_PLACES)];
    let whole: i128 = whole.parse().ok()?;
    let scale = 10i128.checked_pow(u32::try_from(fraction.len()).ok()?)?;
    let parts: i128 = if fraction.is_empty() { 0 } else { fraction.parse().ok()? };
    // seconds = (whole * scale + parts) / scale; ticks = seconds * TICKS_PER_SECOND, rounded.
    let numerator = whole.checked_mul(scale)?.checked_add(parts)?.checked_mul(i128::from(TICKS_PER_SECOND))?;
    let ticks = (numerator + scale / 2) / scale;
    let ticks = if negative { -ticks } else { ticks };
    i64::try_from(ticks).ok()
}

/// `tick` as an agent reads it: the shortest decimal number of seconds that [`ticks_of`] takes back
/// to the same tick (a whole number of seconds is a JSON integer).
pub fn seconds(tick: Tick) -> Value {
    let ticks = i128::from(tick.0);
    for places in 0..=18u32 {
        let scale = 10i128.pow(places);
        // The decimal with `places` places nearest to the tick's time.
        let scaled = ticks * scale;
        let per = i128::from(TICKS_PER_SECOND);
        let nearest = if scaled >= 0 { (scaled + per / 2) / per } else { -((-scaled + per / 2) / per) };
        let value = if places == 0 {
            i64::try_from(nearest).map(Value::from).ok()
        } else {
            decimal_text(nearest, places).parse::<f64>().ok().map(|float| json!(float))
        };
        if let Some(value) = value
            && ticks_of(&value, "time").ok() == Some(tick)
        {
            return value;
        }
    }
    json!(tick.seconds())
}

/// `units` / 10^`places` as decimal text.
fn decimal_text(units: i128, places: u32) -> String {
    let sign = if units < 0 { "-" } else { "" };
    let digits = units.unsigned_abs().to_string();
    let places = places as usize;
    let padded = if digits.len() <= places { format!("{}{digits}", "0".repeat(places + 1 - digits.len())) } else { digits };
    let (whole, fraction) = padded.split_at(padded.len() - places);
    format!("{sign}{whole}.{fraction}")
}

/// `tick` on the nearest frame of `rate` (a half frame goes to the later one): a written time of
/// a thing that sits on frames (a clip's start, a cut, a marker).
pub fn on_frame(rate: FrameRate, tick: Tick) -> Tick {
    rate.snap_nearest(tick)
}

/// A frame rate as an agent reads and writes it: `{num, den}`.
pub fn rate_json(rate: FrameRate) -> Value {
    json!({ "num": rate.num, "den": rate.den })
}

/// `value`, a frame rate `{num, den}` (whole numbers, more than 0), refusing anything else with
/// the two common examples.
pub fn rate_of(value: &Value, member: &str) -> Result<FrameRate, String> {
    let refuse = || {
        format!(
            "`{member}` is a frame rate {{num, den}}: {{\"num\": 25, \"den\": 1}} for 25 fps, {{\"num\": 30000, \"den\": 1001}} for 29.97 fps (not {value})"
        )
    };
    let members = value.as_object().filter(|members| members.len() == 2).ok_or_else(refuse)?;
    let num = members.get("num").and_then(Value::as_i64).filter(|num| *num > 0 && *num <= 1_000_000).ok_or_else(refuse)?;
    let den = members.get("den").and_then(Value::as_i64).filter(|den| *den > 0 && *den <= 1_000_000).ok_or_else(refuse)?;
    let rate = FrameRate::new(num, den);
    if rate.frame_duration() <= Tick::ZERO {
        return Err(refuse());
    }
    Ok(rate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_decimal_is_read_exactly() {
        assert_eq!(ticks_of(&json!(1.5), "t").unwrap(), Tick(TICKS_PER_SECOND * 3 / 2));
        assert_eq!(ticks_of(&json!(2), "t").unwrap(), Tick(TICKS_PER_SECOND * 2));
        assert_eq!(ticks_of(&json!(0.1), "t").unwrap(), Tick(TICKS_PER_SECOND / 10));
        assert_eq!(ticks_of(&json!(-0.25), "t").unwrap(), Tick(-TICKS_PER_SECOND / 4));
        assert!(ticks_of(&json!("1.5"), "t").unwrap_err().contains("number of seconds"));
        assert!(ticks_of(&json!({"seconds": 1}), "t").is_err());
    }

    #[test]
    fn a_read_time_goes_back_to_its_tick() {
        for rate in FrameRate::COMMON {
            // Frames up to two hours and a half, past 2^50 ticks.
            for frame in [0i64, 1, 2, 17, 1001, 83_917, 107_892, 215_784, 269_730, 323_676] {
                let tick = rate.tick_of(frame);
                let read = seconds(tick);
                assert_eq!(ticks_of(&read, "t").unwrap(), tick, "{rate:?} frame {frame} read {read}");
            }
        }
        assert_eq!(seconds(Tick(TICKS_PER_SECOND * 3)), json!(3));
        assert_eq!(seconds(Tick(TICKS_PER_SECOND / 2)), json!(0.5));
    }

    #[test]
    fn a_frame_rate_is_num_and_den() {
        assert_eq!(rate_of(&json!({"num": 30000, "den": 1001}), "frameRate").unwrap(), FrameRate::FPS_29_97);
        assert!(rate_of(&json!(29.97), "frameRate").unwrap_err().contains("30000"));
        assert_eq!(rate_json(FrameRate::FPS_23_976), json!({"num": 24000, "den": 1001}));
    }
}
