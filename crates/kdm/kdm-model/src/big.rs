//! Integers beyond the exact range of the KDM content (±2^53), inside the `json` registers and the
//! other fields this crate writes from an engine struct (`Item.props`, `Sequence.settings`…), are
//! stored as decimal strings and read back exactly. Times are not among them: a tick is
//! `kdm.Tick`, which refuses a value beyond the range (`kition_media_time::Tick`'s serialization),
//! so a time is never written as a string.
//!
//! Writing turns every integer beyond the range, at any depth, into its decimal string. Reading
//! first takes the value as it is; only when that fails does it turn back every string that is the
//! decimal form of an integer beyond the range (the exact form writing produces) into the number,
//! and read again. So a text field that happens to hold such digits reads as text, unless the same
//! value also holds an integer beyond the range and the text sits where the engine wants text.

use kition_kit::kdm::KdmError;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Number, Value};

use crate::kdm_err;

/// The largest magnitude every implementation of the KDM content reads exactly.
const MAX_EXACT: u64 = 1 << 53;

fn beyond(number: &Number) -> bool {
    match (number.as_i64(), number.as_u64()) {
        (Some(integer), _) => integer.unsigned_abs() > MAX_EXACT,
        (None, Some(integer)) => integer > MAX_EXACT,
        (None, None) => false,
    }
}

/// `value` with every integer beyond ±2^53, at any depth, as its decimal string.
pub(crate) fn encode(value: Value) -> Value {
    match value {
        Value::Number(number) if beyond(&number) => Value::String(number.to_string()),
        Value::Array(items) => Value::Array(items.into_iter().map(encode).collect()),
        Value::Object(fields) => Value::Object(fields.into_iter().map(|(key, value)| (key, encode(value))).collect()),
        value => value,
    }
}

/// The integer `text` is the decimal string of, if [`encode`] would have written it.
fn restored(text: &str) -> Option<Number> {
    let number = if text.starts_with('-') { Number::from(text.parse::<i64>().ok()?) } else { Number::from(text.parse::<u64>().ok()?) };
    (beyond(&number) && number.to_string() == text).then_some(number)
}

/// `value` with every string [`encode`] writes for an integer beyond the range back as the number;
/// `None` when it holds none.
fn decode(value: &Value) -> Option<Value> {
    match value {
        Value::String(text) => restored(text).map(Value::Number),
        Value::Array(items) => {
            let changed: Vec<Option<Value>> = items.iter().map(decode).collect();
            changed
                .iter()
                .any(Option::is_some)
                .then(|| Value::Array(changed.into_iter().zip(items).map(|(new, old)| new.unwrap_or_else(|| old.clone())).collect()))
        }
        Value::Object(fields) => {
            let changed: Vec<Option<Value>> = fields.values().map(decode).collect();
            changed.iter().any(Option::is_some).then(|| {
                Value::Object(changed.into_iter().zip(fields).map(|(new, (key, old))| (key.clone(), new.unwrap_or_else(|| old.clone()))).collect())
            })
        }
        _ => None,
    }
}

/// `value` as the JSON the KDM content holds: integers beyond ±2^53 as decimal strings.
pub(crate) fn to_value<T: Serialize>(value: T) -> Result<Value, KdmError> {
    serde_json::to_value(value).map(encode).map_err(kdm_err)
}

/// Reads `value` with `read`, as [`from_value`] reads: as it is, then with its integers beyond
/// ±2^53 restored.
pub(crate) fn read_with<T>(value: Value, read: impl Fn(Value) -> Result<T, String>) -> Result<T, KdmError> {
    match read(value.clone()) {
        Ok(read) => Ok(read),
        Err(error) => match decode(&value) {
            Some(restored) => read(restored).map_err(kdm_err),
            None => Err(kdm_err(error)),
        },
    }
}

/// Reads what [`to_value`] wrote, with its integers beyond ±2^53 exact.
pub(crate) fn from_value<T: DeserializeOwned>(value: Value) -> Result<T, KdmError> {
    match serde_json::from_value(value.clone()) {
        Ok(read) => Ok(read),
        Err(error) => match decode(&value) {
            Some(restored) => serde_json::from_value(restored).map_err(kdm_err),
            None => Err(kdm_err(error)),
        },
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn integers_beyond_the_exact_range_become_decimal_strings_and_read_back_exactly() {
        let big = (1i64 << 53) + 1;
        let value = to_value(json!({"time": big, "low": -big, "small": 12, "edge": 1u64 << 53, "words": [{"at": u64::MAX}]})).unwrap();
        assert_eq!(
            value,
            json!({"time": big.to_string(), "low": (-big).to_string(), "small": 12, "edge": 1u64 << 53, "words": [{"at": u64::MAX.to_string()}]})
        );
        #[derive(serde::Deserialize, PartialEq, Debug)]
        struct Read {
            time: i64,
            low: i64,
            small: i64,
            edge: u64,
            name: String,
        }
        let mut stored = value.as_object().unwrap().clone();
        stored.remove("words");
        stored.insert("name".into(), json!("Clip"));
        let read: Read = from_value(Value::Object(stored)).unwrap();
        assert_eq!(read, Read { time: big, low: -big, small: 12, edge: 1 << 53, name: "Clip".into() });
    }

    #[test]
    fn text_that_looks_like_a_big_integer_stays_text() {
        let text = ((1u64 << 53) + 7).to_string();
        let read: Vec<String> = from_value(json!([text])).unwrap();
        assert_eq!(read, vec![text]);
        // Leading zeros or a plus sign are not the form writing produces.
        assert!(from_value::<u64>(json!("09007199254740999")).is_err());
    }
}
