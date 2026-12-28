//! Effects and their values as an agent reads and writes them: an effect is one flat object
//! `{kind, enabled?, <parameter>: value, …}` (the parameter ids of the effect's definition, a choice
//! by its option word), and an animated parameter's value is its whole list of keys,
//! `{"keys": [{time, value, easing?}]}` (`kdm.Keys`), times on the sequence's time: the kit takes
//! and reads ticks, which Kition converts from and to the agent's seconds.
//!
//! `easing` is the segment from a key to the next: absent is linear, `"hold"` holds the value, and
//! a cubic Bézier `[x1, y1, x2, y2]` eases it. The project stores an ease as two influences with
//! flat handles, so a Bézier has `y1` 0 and `y2` 1 (`[x1, 0, x2, 1]`, eased at both ends), or is
//! eased at one end only (`[x1, 0, 2/3, 2/3]`, `[1/3, 1/3, x2, 1]`); any other curve is refused
//! saying so.

use kition_film_engine::project::{EffectInstance, Interpolation, Keyframe, Param, ParamKind, ParamValue, TrackItem};
use kition_film_engine::time::FrameRate;
use kition_film_engine::{EngineError, commands};
use serde_json::{Map, Value, json};

use kition_kit::kdm::time::{Easing, Key};

use super::{bad, time};

const THIRD: f64 = 1.0 / 3.0;
const TWO_THIRDS: f64 = 2.0 / 3.0;

/// The effect `e` of clip `it` as an agent reads it.
pub(crate) fn effect_json(it: &TrackItem, e: &EffectInstance) -> Value {
    let mut out = Map::new();
    out.insert("kind".into(), json!(e.effect));
    if !e.enabled {
        out.insert("enabled".into(), json!(false));
    }
    // A parameter at its definition's default, not animated, is left out: written or not, it is
    // the default.
    for (id, param) in &e.params {
        let default = e.def().and_then(|d| d.param(id)).map(|d| &d.default);
        if param.keyframes.is_empty() && default == Some(&param.value) {
            continue;
        }
        out.insert(id.clone(), param_json(it, e, id, param));
    }
    Value::Object(out)
}

/// One parameter: its value, or `{keys}` when it is animated.
pub(crate) fn param_json(it: &TrackItem, e: &EffectInstance, id: &str, param: &Param) -> Value {
    let def = e.def().and_then(|d| d.param(id));
    if param.keyframes.is_empty() {
        return word_out(commands::param_json(def, &param.value));
    }
    let keys = &param.keyframes;
    let list: Vec<Value> = keys
        .iter()
        .enumerate()
        .map(|(i, k)| {
            let mut key = json!({
                "time": time::tick_json(commands::timeline_time_of(it, k.time)),
                "value": word_out(commands::param_json(def, &k.value)),
            });
            if let Some(next) = keys.get(i + 1)
                && let Some(easing) = easing_json(k, next)
            {
                key["easing"] = easing;
            }
            key
        })
        .collect();
    json!({ "keys": list })
}

/// The choice words an agent reads and writes where the editor's stored word is longer: the
/// agent's word, then the editor's (`Linear Dodge (Add)` is `linearDodge` to an agent).
const WORDS: &[(&str, &str)] = &[("linearDodge", "linearDodgeAdd")];

/// A value as the agent reads it: a stored choice word in the agent's word.
fn word_out(value: Value) -> Value {
    match value.as_str().and_then(|text| WORDS.iter().find(|(_, stored)| *stored == text)) {
        Some((agent, _)) => json!(agent),
        None => value,
    }
}

/// The blend modes the kit draws (the Opacity effect's `blend`), in the shared words
/// (`kdm.BlendMode`); `kit.json` declares the same subset in `agent.values`.
pub(crate) const BLENDS: &[&str] = &[
    "normal",
    "dissolve",
    "darken",
    "multiply",
    "colorBurn",
    "linearBurn",
    "darkerColor",
    "lighten",
    "screen",
    "colorDodge",
    "linearDodge",
    "lighterColor",
    "overlay",
    "softLight",
    "hardLight",
    "vividLight",
    "linearLight",
    "pinLight",
    "hardMix",
    "difference",
    "exclusion",
    "subtract",
    "divide",
    "hue",
    "saturation",
    "color",
    "luminosity",
];

/// A value the agent wrote, with its choice word in the editor's stored word; the stored word
/// itself is refused, naming the agent's. A blend mode is one word of the shared list the kit
/// draws (`kdm.BlendMode`, refused in the SDK's words otherwise).
fn word_in(command: &str, effect: &str, id: &str, value: &Value) -> Result<Value, EngineError> {
    let Some(text) = value.as_str() else { return Ok(value.clone()) };
    if effect == "opacity" && id == "blend" {
        use kition_kit::kdm::words;
        words::word(value, words::BLEND_MODE_TYPE, words::BLEND_MODES, Some(BLENDS)).map_err(|why| bad(command, format!("`{id}`: {why}")))?;
    }
    if let Some((agent, _)) = WORDS.iter().find(|(_, stored)| *stored == text) {
        return Err(bad(command, format!("`{id}` is \"{agent}\", not \"{text}\"")));
    }
    Ok(WORDS.iter().find(|(agent, _)| *agent == text).map_or_else(|| value.clone(), |(_, stored)| json!(stored)))
}

/// The easing of the segment from `a` to `b`, as the renderer draws it (`None`: linear), each
/// whole number of a bezier written as an integer, as an agent writes it (`[0.4, 0, 0.6, 1]`).
fn easing_json(a: &Keyframe, b: &Keyframe) -> Option<Value> {
    easing_of(a, b).map(|value| match value {
        Value::Array(points) => Value::Array(
            points
                .into_iter()
                .map(|point| match point.as_f64() {
                    Some(n) if n.fract() == 0.0 && n.abs() < 1e15 => json!(n as i64),
                    _ => point,
                })
                .collect(),
        ),
        other => other,
    })
}

fn easing_of(a: &Keyframe, b: &Keyframe) -> Option<Value> {
    // A text, a choice or a switch holds whatever its interpolation says: it has no easing.
    if !a.value.interpolates() {
        return None;
    }
    if a.interp == Interpolation::Hold {
        return Easing::Hold.to_value();
    }
    let out_ease = out_eased(a.interp);
    let in_ease = in_eased(b.interp) || forces_in(a.interp);
    let x1 = a.out_influence.clamp(0.01, 1.0);
    let x2 = 1.0 - b.in_influence.clamp(0.01, 1.0);
    match (out_ease, in_ease) {
        (false, false) => Easing::Linear.to_value(),
        (true, true) => Easing::Bezier([x1, 0.0, x2, 1.0]).to_value(),
        (true, false) => Easing::Bezier([x1, 0.0, TWO_THIRDS, TWO_THIRDS]).to_value(),
        (false, true) => Easing::Bezier([THIRD, THIRD, x2, 1.0]).to_value(),
    }
}

fn out_eased(i: Interpolation) -> bool {
    matches!(i, Interpolation::Bezier | Interpolation::AutoBezier | Interpolation::ContinuousBezier | Interpolation::EaseOut)
}

fn in_eased(i: Interpolation) -> bool {
    matches!(i, Interpolation::Bezier | Interpolation::AutoBezier | Interpolation::ContinuousBezier | Interpolation::EaseIn)
}

fn forces_in(i: Interpolation) -> bool {
    matches!(i, Interpolation::Bezier | Interpolation::ContinuousBezier)
}

/// The kind of a written segment.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Segment {
    Linear,
    Hold,
    /// Eased at both ends: the outgoing and incoming influences.
    Both(f64, f64),
    /// Eased leaving the key only.
    Out(f64),
    /// Eased arriving at the next key only.
    In(f64),
}

const EASING_FORMS: &str = "`easing` is left out (linear), \"hold\", or a cubic Bézier [x1, y1, x2, y2] with flat handles: [x1, 0, x2, 1] \
     (eased at both ends, x1 from 0.01 to 1, x2 from 0 to 0.99), [x1, 0, 0.6666666666666666, 0.6666666666666666] (eased leaving \
     the key) or [0.3333333333333333, 0.3333333333333333, x2, 1] (eased arriving at the next); the project stores no other curve";

/// The segment an easing (`kdm.Easing`) draws, as the project can store it.
fn segment(command: &str, easing: Easing) -> Result<Segment, EngineError> {
    let points = match easing {
        Easing::Linear => return Ok(Segment::Linear),
        Easing::Hold => return Ok(Segment::Hold),
        Easing::Bezier(points) => points,
    };
    let refuse = || bad(command, format!("{EASING_FORMS} (not {})", json!(points)));
    let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
    let (x1, y1, x2, y2) = (points[0], points[1], points[2], points[3]);
    let out_influence = |x1: f64| (0.01..=1.0).contains(&x1).then_some(x1);
    let in_influence = |x2: f64| (0.0..=0.99).contains(&x2).then_some(1.0 - x2);
    if near(y1, 0.0) && near(y2, 1.0) {
        return Ok(Segment::Both(out_influence(x1).ok_or_else(refuse)?, in_influence(x2).ok_or_else(refuse)?));
    }
    if near(y1, 0.0) && near(x2, TWO_THIRDS) && near(y2, TWO_THIRDS) {
        return Ok(Segment::Out(out_influence(x1).ok_or_else(refuse)?));
    }
    if near(x1, THIRD) && near(y1, THIRD) && near(y2, 1.0) {
        return Ok(Segment::In(in_influence(x2).ok_or_else(refuse)?));
    }
    if near(x1, THIRD) && near(y1, THIRD) && near(x2, TWO_THIRDS) && near(y2, TWO_THIRDS) {
        return Ok(Segment::Linear);
    }
    Err(refuse())
}

/// The keyframes a written `keys` list stores on clip `it` for a parameter: times on the
/// sequence's frames within the clip, values as the parameter takes them, and each segment's
/// easing as the interpolation and influences that draw it.
pub(crate) fn keyframes(
    command: &str,
    it: &TrackItem,
    rate: FrameRate,
    keys: &Value,
    parse: &dyn Fn(&Value) -> Result<ParamValue, EngineError>,
) -> Result<Vec<Keyframe>, EngineError> {
    // The one form of a property's keys (`kdm.Keys`): its refusals are the SDK's.
    let list = Key::list_from_value(keys).map_err(|why| bad(command, format!("`keys`: {why}")))?;
    if list.is_empty() {
        return Err(bad(command, "`keys` is a list of at least one key [{time, value, easing?}]"));
    }
    let mut times = Vec::new();
    let mut values = Vec::new();
    let mut segments = Vec::new();
    for (index, key) in list.iter().enumerate() {
        let t = time::time_of(&json!(key.time.ticks()), "time").map_err(|why| bad(command, format!("key {index}: {why}")))?;
        let t = time::on_frame(rate, t);
        if t < it.start || t > it.end() {
            return Err(bad(
                command,
                format!("key {index} is at {}: a key lies within its clip, from {} to {}", time::text(t), time::text(it.start), time::text(it.end())),
            ));
        }
        if times.last().is_some_and(|last| *last >= t) {
            return Err(bad(command, format!("key {index} is at {}: keys are listed in time order, each on its own frame", time::text(t))));
        }
        times.push(t);
        values.push(parse(&key.value)?);
        segments.push(segment(command, key.easing)?);
    }
    // Each key's interpolation, chosen so that each segment is drawn as written: a key's
    // interpolation is both how its outgoing segment leaves it and whether its incoming segment
    // eases into it (the renderer's `ease`).
    let mut out = Vec::with_capacity(times.len());
    let mut forbid_in = false;
    let mut require_in = false;
    let last = times.len() - 1;
    for (i, (t, value)) in times.iter().zip(values).enumerate() {
        let holds = !value.interpolates();
        if holds && i != last && !matches!(segments[i], Segment::Linear) {
            return Err(bad(command, format!("key {i}: a text, choice or switch value holds until the next key: leave `easing` out")));
        }
        let mut key = Keyframe::new(*t, value);
        let mut next_forbid = false;
        let mut next_require = false;
        let written = if i == last { None } else { Some(segments[i]) };
        key.interp = match written {
            None if require_in => Interpolation::EaseIn,
            None => Interpolation::Linear,
            Some(Segment::Hold) if require_in => {
                return Err(bad(
                    command,
                    format!("key {i}: a held segment cannot follow one eased into it; ease the segment before it at both ends"),
                ));
            }
            Some(Segment::Hold) => Interpolation::Hold,
            Some(Segment::Both(out_influence, _)) => {
                key.out_influence = out_influence;
                if forbid_in {
                    next_require = true;
                    Interpolation::EaseOut
                } else {
                    Interpolation::Bezier
                }
            }
            Some(Segment::Out(out_influence)) => {
                key.out_influence = out_influence;
                next_forbid = true;
                if require_in { Interpolation::AutoBezier } else { Interpolation::EaseOut }
            }
            Some(Segment::In(_)) => {
                next_require = true;
                if require_in { Interpolation::EaseIn } else { Interpolation::Linear }
            }
            Some(Segment::Linear) => {
                next_forbid = true;
                if require_in { Interpolation::EaseIn } else { Interpolation::Linear }
            }
        };
        if holds {
            key.interp = Interpolation::Hold;
            next_forbid = false;
            next_require = false;
        }
        if forbid_in && in_eased(key.interp) {
            return Err(bad(command, format!("key {i}: a segment eased leaving key {i} cannot follow a linear one into it; ease both")));
        }
        if i > 0
            && let Some(Segment::Both(_, influence) | Segment::In(influence)) = segments.get(i - 1).copied()
        {
            key.in_influence = influence;
        }
        forbid_in = next_forbid;
        require_in = next_require;
        out.push(key);
    }
    Ok(out)
}

/// Reads `value` for parameter `id` of effect `e` (its definition's kind), refusing a number out
/// of the parameter's range.
pub(crate) fn param_value(command: &str, e: &EffectInstance, id: &str, value: &Value) -> Result<ParamValue, EngineError> {
    let value = &word_in(command, &e.effect, id, value)?;
    let def = e.def().and_then(|d| d.param(id));
    let like = e.params.get(id).map(|p| p.value.clone()).or_else(|| def.map(|d| d.default.clone())).ok_or_else(|| no_param(command, e, id))?;
    let parsed = if kition_film_engine::project::graphic::is_layer(e) {
        kition_film_engine::kdm_bridge::front::layer_param_of(&like, id, value)
            .ok_or_else(|| bad(command, format!("`{id}` of a {} layer takes the form it reads as, not {value}", layer_word(&e.effect))))?
    } else {
        kition_film_engine::kdm_bridge::front::param_of(&like, def, value, command).map_err(|error| match error {
            EngineError::BadParams { msg, .. } => bad(command, msg.replacen("`value`", &format!("`{id}`"), 1)),
            other => other,
        })?
    };
    if let (ParamValue::Float(n), Some(ParamKind::Float { min, max, unit, .. })) = (&parsed, def.map(|d| &d.kind))
        && !(min..=max).contains(&n)
    {
        let unit = if unit.is_empty() { String::new() } else { format!(" {unit}") };
        return Err(bad(command, format!("`{id}` is from {min} to {max}{unit}, not {n}")));
    }
    Ok(parsed)
}

fn no_param(command: &str, e: &EffectInstance, id: &str) -> EngineError {
    let names: Vec<&str> = e.def().map(|d| d.params.iter().map(|p| p.id).collect()).unwrap_or_default();
    bad(command, format!("{} has no parameter `{id}`: it has {}", e.effect, names.join(", ")))
}

/// What a layer's kind is called: `text` or `shape`.
pub(crate) fn layer_word(effect: &str) -> &'static str {
    if effect == kition_film_engine::project::graphic::SHAPE_LAYER { "shape" } else { "text" }
}

/// A client can spell an inspected coordinate as 120 instead of 120.0. Compare without
/// rounding large integer ticks or allowing any tolerance for a changed key.
fn same_reading(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same_reading(x, y)),
        (Value::Object(a), Value::Object(b)) => a.len() == b.len() && a.iter().all(|(k, x)| b.get(k).is_some_and(|y| same_reading(x, y))),
        (Value::Number(a), Value::Number(b)) if a.is_f64() != b.is_f64() => {
            let integer = if a.is_f64() { b } else { a };
            integer.as_i64().is_some_and(|n| n.unsigned_abs() <= 1 << 53) && a.as_f64() == b.as_f64()
        }
        _ => a == b,
    }
}

/// Whether member `name` of a written effect is `value` in `e` of clip `it` already, as an agent reads it.
fn reads_as(it: &TrackItem, e: &EffectInstance, name: &str, value: &Value) -> bool {
    if name == "enabled" {
        return *value == json!(e.enabled);
    }
    e.params.get(name).is_some_and(|param| same_reading(&param_json(it, e, name, param), value))
}

/// How many of the written `members` (the kind aside) `e` of clip `it` has as they are written.
pub(crate) fn members_alike(it: &TrackItem, e: &EffectInstance, members: &Map<String, Value>) -> usize {
    members.iter().filter(|(name, value)| *name != "kind" && reads_as(it, e, name, value)).count()
}

/// Writes the members of a written effect (`{kind, enabled?, <parameter>: value | {keys}}`) onto
/// `e` of clip `it`: each named parameter takes its value (and loses its keys) or its keys, and the
/// others stay as they are in `e`.
pub(crate) fn write_members(
    command: &str,
    it: &TrackItem,
    rate: FrameRate,
    e: &mut EffectInstance,
    members: &Map<String, Value>,
) -> Result<(), EngineError> {
    for (name, value) in members {
        match name.as_str() {
            "kind" => continue,
            "enabled" => {
                e.enabled = value.as_bool().ok_or_else(|| bad(command, format!("`enabled` is true or false, not {value}")))?;
                continue;
            }
            _ => {}
        }
        if e.def().and_then(|d| d.param(name)).is_none() && !e.params.contains_key(name) {
            return Err(no_param(command, e, name));
        }
        // Written as it reads, a parameter stays as it is stored. A trim or razor cut keeps the
        // original source keys, including keys outside the visible range, which cannot be written:
        // the stored curve stays only when every inspected key matches.
        if reads_as(it, e, name, value) {
            continue;
        }
        set_param(command, it, rate, e, name, value)?;
    }
    Ok(())
}

/// Sets parameter `id` of `e` (on clip `it`) to `value`: a value, or `{keys: [...]}`.
pub(crate) fn set_param(command: &str, it: &TrackItem, rate: FrameRate, e: &mut EffectInstance, id: &str, value: &Value) -> Result<(), EngineError> {
    let animatable = e.def().and_then(|d| d.param(id)).is_none_or(|d| d.animatable);
    let keys = value.as_object().filter(|members| members.contains_key("keys"));
    let param = if let Some(keys) = keys {
        if keys.len() != 1 {
            return Err(bad(command, format!("`{id}` is a value or {{\"keys\": [...]}} alone, not {value}")));
        }
        if !animatable {
            return Err(bad(command, format!("`{id}` does not animate: give it a value")));
        }
        let parse = |v: &Value| param_value(command, e, id, v);
        let frames = keyframes(command, it, rate, &keys["keys"], &parse)?;
        let stored: Vec<Keyframe> = frames
            .into_iter()
            .map(|mut k| {
                k.time = it.moving_source_time_at(k.time);
                k
            })
            .collect();
        let first = stored.first().map(|k| k.value.clone()).ok_or_else(|| bad(command, "`keys` is empty"))?;
        // An animated parameter is its keys; the static value under them stays as it was (the
        // first key's when it had none), as the editor's keyframe commands leave it.
        let value = e
            .params
            .get(id)
            .filter(|existing| std::mem::discriminant(&existing.value) == std::mem::discriminant(&first))
            .map_or(first, |existing| existing.value.clone());
        Param { value, keyframes: stored }
    } else {
        Param::new(param_value(command, e, id, value)?)
    };
    e.params.insert(id.to_owned(), param);
    Ok(())
}
