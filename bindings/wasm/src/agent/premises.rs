//! What an agent's write rests on (`context.under`'s premises) when it names its objects by
//! typed id (`clip:9`, `track:4`, `sequence:7`, `item:5`, `transition:30`, `marker:12`,
//! `caption:3`).
//!
//! The guard reads others' changes by the tool ids the object model gives (`clipId`, `trackId`,
//! `itemId`, `transitionId`: bare numbers), so each premise names the object by that number,
//! never by the typed id the agent wrote: a premise in another form than the changes would hold
//! nothing. A clip, track, item, sequence or transition the call names keeps every field and
//! position (what a step by id rests on when the kit states no narrower premise); a marker or a
//! caption, which has no tool id, rests on its sequence's markers or captions.

use kition_film_engine::Session;
use kition_kit::{Premise, Under};
use serde_json::{Value, json};

/// The premises of `command` with `params` when it is a call of the agent's set in the agent's
/// form (its parameters are the agent's and name at least one object by typed id); `None` for
/// the editor's form of a command (the editor's own premises answer it).
pub(crate) fn under(s: &Session, command: &str, params: &Value) -> Option<Under> {
    let spec = super::find(command)?;
    super::unknown_members(spec, params).ok()?;
    let mut named = Vec::new();
    typed_ids(params, &mut named);
    if named.is_empty() {
        return None;
    }
    let mut premises: Vec<Premise> = Vec::new();
    for (kind, n) in named {
        let premise = match kind.as_str() {
            "clip" | "track" | "item" | "sequence" | "transition" => Premise::on(json!(n)),
            "marker" => {
                let (sequence, _) = super::marker(s, command, &json!(format!("marker:{n}")), "marker").ok()?;
                Premise::on(json!(sequence.0)).fields(["sequence.markers"])
            }
            "caption" => {
                let (sequence, _) = super::caption(s, command, &json!(format!("caption:{n}")), "caption").ok()?;
                Premise::on(json!(sequence.0)).fields(["sequence.captionTracks", "sequence.captions"])
            }
            _ => continue,
        };
        if !premises.contains(&premise) {
            premises.push(premise);
        }
    }
    Some(Under { premises, ..Default::default() })
}

/// The kinds a typed id may name.
const KINDS: &[&str] = &["clip", "track", "item", "sequence", "transition", "marker", "caption"];

/// Every `kind:n` string in `value`, in order.
fn typed_ids(value: &Value, out: &mut Vec<(String, u64)>) {
    match value {
        Value::String(text) => {
            if let Some((kind, number)) = text.split_once(':')
                && KINDS.contains(&kind)
                && !number.starts_with('+')
                && let Ok(n) = number.parse::<u64>()
            {
                out.push((kind.to_owned(), n));
            }
        }
        Value::Array(values) => values.iter().for_each(|value| typed_ids(value, out)),
        Value::Object(members) => members.values().for_each(|value| typed_ids(value, out)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The premises name objects by the bare tool id the guard reads changes by, not the typed id.
    #[test]
    fn premises_name_the_tool_id_the_guard_reads() {
        let mut ids = Vec::new();
        typed_ids(&json!({"clip": "clip:9", "to": {"track": "track:4"}, "label": "clip:x", "n": 3}), &mut ids);
        assert_eq!(ids, vec![("clip".to_owned(), 9), ("track".to_owned(), 4)]);
    }
}
