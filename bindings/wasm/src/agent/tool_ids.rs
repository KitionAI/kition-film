//! The tool ids the premise guard reads others' changes by: the model's `toolId` of a project item,
//! a track, a clip and a transition carries its prefix (`item:7`, `track:4`, `clip:9`,
//! `transition:30`; a project item that is a sequence `sequence:7`, by its `kind`, `prefixBy`), so
//! a change set names `clip:9`, not `9`. Every premise answer the kit gives
//! the guard in a process that serves agents ([`crate::serving_agents`]) goes through [`typed_under`],
//! [`typed_covered`] or [`typed_derived`], and every id the guard asks about goes through
//! [`untyped`] before the kit's own code reads it, so the guard and the kit name an object alike.
//!
//! The project numbers every object from one counter, so a number names one object: its kind is
//! found by looking it up. A number the project no longer has (an object deleted since) keeps the
//! kind the call named it by (`hints`), else stays bare (the guard reads a bare id that names
//! nothing as an absence). A sequence is a project item of kind `sequence`: it and what it holds
//! that has no tool id of its own (markers, captions) are named `sequence:<n>`.

use kition_film_engine::Session;
use kition_film_engine::project::ItemId;
use serde_json::{Value, json};
use std::collections::HashMap;

/// The prefixes of the model's tool ids, by the kind word an agent writes.
const PREFIXED: &[&str] = &["item", "sequence", "track", "clip", "transition"];

/// The kind of the object numbered `n` whose tool id carries a prefix: `item` (media, a generator,
/// a subclip), `sequence`, `track`, `clip` or `transition`; `None` for any other number.
fn kind_of(s: &Session, n: u64) -> Option<&'static str> {
    if let Some(item) = s.project.item(ItemId(n)) {
        return Some(if item.as_sequence().is_some() { "sequence" } else { "item" });
    }
    timeline_kinds(s).find_map(|(id, kind)| (n == id).then_some(kind))
}

fn timeline_kinds(s: &Session) -> impl Iterator<Item = (u64, &'static str)> + '_ {
    s.project.items.values().filter_map(|item| item.as_sequence()).flat_map(|q| q.all_tracks().chain(&q.submix_tracks)).flat_map(|track| {
        std::iter::once((track.id.0, "track"))
            .chain(track.items.iter().map(|clip| (clip.id.0, "clip")))
            .chain(track.transitions.iter().map(|tr| (tr.id.0, "transition")))
    })
}

pub(crate) fn number(value: &Value) -> Option<u64> {
    match value {
        Value::Number(number) => number.as_u64(),
        Value::String(text) if !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()) => text.parse().ok(),
        _ => None,
    }
}

/// Turn a clip id like `9` or `"9"` into `"clip:9"`. Keep other keys as they are.
pub(crate) fn typed_id(s: &Session, hints: &[(String, u64)], value: &mut Value) {
    let Some(n) = number(value) else { return };
    let kind = kind_of(s, n).or_else(|| {
        hints.iter().find(|(kind, number)| *number == n && PREFIXED.contains(&kind.as_str())).map(|(kind, _)| match kind.as_str() {
            "sequence" => "sequence",
            "track" => "track",
            "clip" => "clip",
            "transition" => "transition",
            _ => "item",
        })
    });
    if let Some(kind) = kind {
        *value = json!(format!("{kind}:{n}"));
    }
}

/// An id the guard gives (`"clip:9"`) as the kit's own code reads it (`9`); any other value stays.
pub(crate) fn untyped(value: &Value) -> Value {
    if let Some((kind, number)) = value.as_str().and_then(|text| text.split_once(':'))
        && PREFIXED.contains(&kind)
        && !number.starts_with('+')
        && let Ok(n) = number.parse::<u64>()
    {
        return json!(n);
    }
    value.clone()
}

/// What a call depends on, each object by the tool id the guard reads.
pub(crate) fn typed_under(s: &Session, hints: &[(String, u64)], mut under: kition_kit::Under) -> kition_kit::Under {
    for premise in &mut under.premises {
        typed_id(s, hints, &mut premise.id);
    }
    for object in &mut under.objects {
        typed_id(s, hints, object);
    }
    for window in &mut under.within {
        typed_id(s, hints, &mut window.parent);
    }
    for order in &mut under.orders {
        typed_id(s, hints, &mut order.parent);
        order.objects.iter_mut().for_each(|object| typed_id(s, hints, object));
    }
    for content in &mut under.content {
        typed_id(s, hints, &mut content.id);
    }
    under
}

/// What a place named at `basis` held, each object by its tool id.
pub(crate) fn typed_covered(s: &Session, mut at: kition_kit::CoveredAt) -> kition_kit::CoveredAt {
    at.under.iter_mut().for_each(|object| typed_id(s, &[], object));
    for entry in &mut at.covered {
        typed_id(s, &[], &mut entry.id);
    }
    at
}

/// Derived values keyed by each object's tool id, the id change sets name it by.
pub(crate) fn typed_derived(s: &Session, mut values: Vec<kition_kit::DerivedValues>) -> Vec<kition_kit::DerivedValues> {
    // A full answer has one row per object. Walk the timelines once for the whole batch.
    let items = s.project.items.values().map(|item| (item.id.0, if item.as_sequence().is_some() { "sequence" } else { "item" }));
    let kinds: HashMap<_, _> = items.chain(timeline_kinds(s)).collect();
    for object in &mut values {
        if let Some(id) = number(&object.id)
            && let Some(kind) = kinds.get(&id)
        {
            object.id = json!(format!("{kind}:{id}"));
        }
    }
    values
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_id_is_read_as_its_number_and_other_values_stay() {
        assert_eq!(untyped(&json!("clip:9")), json!(9));
        assert_eq!(untyped(&json!("item:7")), json!(7));
        assert_eq!(untyped(&json!("sequence:7")), json!(7));
        assert_eq!(untyped(&json!("marker:3")), json!("marker:3"));
        assert_eq!(untyped(&json!(4)), json!(4));
        assert_eq!(untyped(&json!("clip:+4")), json!("clip:+4"));
    }

    #[test]
    fn a_number_is_typed_by_the_object_it_names_or_by_the_calls_hint() {
        let mut doc = <crate::FilmDocument as kition_kit::KitDocument>::create("t.kfilm", 320, 180).unwrap_or_else(|error| panic!("{error}"));
        let matte =
            kition_kit::KitDocument::execute(&mut doc, "item.newColorMatte", json!({ "color": {"rgb": "#FF0000"}, "duration": 254_016_000_000_i64 }))
                .unwrap_or_else(|error| panic!("{error}"));
        let item = matte["item"].as_u64().unwrap_or_default();
        let placed = kition_kit::KitDocument::execute(&mut doc, "timeline.place", json!({ "item": item, "track": "V1", "time": 0 }))
            .unwrap_or_else(|error| panic!("{error}"));
        let clip = placed["clips"][0].as_u64().unwrap_or_default();
        let s = &doc.session;
        let sequence = s.project.sequences().next().map(|item| item.id.0).unwrap_or_else(|| panic!("a new project has a sequence"));
        for (given, want) in [
            (json!(item), json!(format!("item:{item}"))),
            (json!(sequence), json!(format!("sequence:{sequence}"))),
            (json!(clip), json!(format!("clip:{clip}"))),
            (json!(clip.to_string()), json!(format!("clip:{clip}"))),
        ] {
            let mut value = given;
            typed_id(s, &[], &mut value);
            assert_eq!(value, want);
        }
        let mut gone = json!(999_999);
        typed_id(s, &[("clip".into(), 999_999)], &mut gone);
        assert_eq!(gone, json!("clip:999999"));
        let mut gone = json!(999_997);
        typed_id(s, &[("sequence".into(), 999_997)], &mut gone);
        assert_eq!(gone, json!("sequence:999997"));
        let mut unknown = json!(999_998);
        typed_id(s, &[], &mut unknown);
        assert_eq!(unknown, json!(999_998));
        let mut key = json!("project");
        typed_id(s, &[], &mut key);
        assert_eq!(key, json!("project"));
    }

    /// A shared comment write is held once: what Kition states for every kit (the thread's or the
    /// comment's premise, `kition_kit::premise::under`) and what the kit states name no object twice.
    #[test]
    fn a_comment_write_names_each_object_once() {
        let mut doc = <crate::FilmDocument as kition_kit::KitDocument>::create("t.kfilm", 320, 180).unwrap_or_else(|error| panic!("{error}"));
        let matte =
            kition_kit::KitDocument::execute(&mut doc, "item.newColorMatte", json!({ "color": {"rgb": "#FF0000"}, "duration": 254_016_000_000_i64 }))
                .unwrap_or_else(|error| panic!("{error}"));
        let placed = kition_kit::KitDocument::execute(&mut doc, "timeline.place", json!({ "item": matte["item"], "track": "V1", "time": 0 }))
            .unwrap_or_else(|error| panic!("{error}"));
        let clip = placed["clips"][0].as_u64().unwrap_or_default();
        let added = kition_kit::KitDocument::execute(&mut doc, "comment.add", json!({ "anchor": { "ids": [format!("clip:{clip}")] }, "body": "Hi" }))
            .unwrap_or_else(|error| panic!("{error}"));
        let thread = added["id"].clone();
        let listed = kition_kit::KitDocument::execute(&mut doc, "comment.list", json!({})).unwrap_or_else(|error| panic!("{error}"));
        let comment = listed["threads"][0]["comments"][0]["id"].clone();
        for (command, params) in [
            ("comment.reply", json!({ "id": thread, "body": "Yes" })),
            ("comment.edit", json!({ "id": comment, "body": "Hello" })),
            ("comment.resolve", json!({ "id": thread })),
            ("comment.move", json!({ "id": thread, "anchor": { "ids": [format!("clip:{clip}")] } })),
            ("comment.delete", json!({ "id": comment })),
            ("comment.delete", json!({ "id": thread })),
        ] {
            let under =
                kition_kit::premise::under(&doc, command, &params, &kition_kit::PremiseStep::default()).unwrap_or_else(|error| panic!("{error}"));
            let ids: Vec<Value> = under.into_iter().flat_map(|under| under.premises).map(|premise| premise.id).collect();
            let mut unique = ids.clone();
            unique.sort_by_key(Value::to_string);
            unique.dedup();
            assert_eq!(unique.len(), ids.len(), "{command}: {ids:?}");
        }
    }
}
