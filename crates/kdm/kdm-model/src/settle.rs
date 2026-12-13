//! Settle file precision before batch receipts, and enforce the engine's hard parameter limits.
use kition_film_project::{Param, ParamKind, ParamValue};
use kition_kit::kdm::{KdmError, ObjectId, Tx};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::{kdm_err, props, tick};

fn normalize<T: DeserializeOwned + Serialize>(tx: &mut Tx<'_>, object: &ObjectId, field: &str) -> Result<(), KdmError> {
    let before = tx.get(object, field)?;
    if before.is_null() {
        return Ok(());
    }
    let value: T = crate::big::from_value(before.clone())?;
    let after = crate::big::to_value(value)?;
    if before != after {
        tx.set(object, field, after)?;
    }
    Ok(())
}

/// Refuses a parameter of a known effect whose value is out of its range.
fn check_effect(def: &str, params: &[(String, Param)]) -> Result<(), KdmError> {
    let Some(definition) = kition_film_project::find_effect(def) else { return Ok(()) };
    for (name, param) in params {
        let Some(ParamKind::Float { min, max, .. }) = definition.param(name).map(|param| &param.kind) else { continue };
        for value in std::iter::once(&param.value).chain(param.keyframes.iter().map(|key| &key.value)) {
            if let ParamValue::Float(value) = value
                && (!value.is_finite() || value < min || value > max)
            {
                return Err(kdm_err(format!("{def}.{name} must be between {min} and {max}")));
            }
        }
    }
    Ok(())
}

pub fn settle_batch(tx: &mut Tx<'_>) -> Result<(), KdmError> {
    for object in tx.objects_of_type("Clip") {
        if tx.get(&object, "speed")?.as_f64().is_some_and(|speed| !speed.is_finite() || speed <= 0.0) {
            return Err(kdm_err("clip speed must be finite and greater than zero"));
        }
        normalize::<props::ClipProps>(tx, &object, "props")?;
    }
    for object in tx.objects_of_type("Effect") {
        let def = tx.get(&object, "def")?.as_str().unwrap_or_default().to_owned();
        let mut params = Vec::new();
        for (name, child) in crate::objects::param_objects(tx, &object)? {
            let param_def = kition_film_project::find_effect(&def).and_then(|d| d.param(&name));
            let before = crate::objects::stored_param_registers(tx, &child)?;
            let param: Param = crate::big::read_with(Value::Object(before.clone()), |json| kition_film_project::param_from_stored(param_def, json))?;
            let after = crate::objects::param_registers(param_def, &param)?;
            for (field, value) in &after {
                if before.get(field) != Some(value) {
                    tx.set(&child, field, value.clone())?;
                }
            }
            for field in before.keys() {
                if !after.contains_key(field) {
                    crate::unset(tx, &child, field)?;
                }
            }
            params.push((name, param));
        }
        check_effect(&def, &params)?;
        normalize::<Vec<kition_film_project::Mask>>(tx, &object, "masks")?;
        normalize::<kition_film_project::LayerExtra>(tx, &object, "layer")?;
    }
    for object in tx.objects_of_type("Sequence") {
        let mut end = 0i64;
        for field in ["videoTracks", "audioTracks"] {
            for track in tx.list_items(&object, field)? {
                for clip in tx.list_items(&track, "clips")? {
                    let start = tick::from_value(&tx.get(&clip, "start")?)?.0;
                    let duration = tick::from_value(&tx.get(&clip, "duration")?)?.0;
                    end = end.max(start.saturating_add(duration));
                }
            }
        }
        for caption in tx.list_items(&object, "captions")? {
            if !tx.exists(&caption) {
                continue;
            }
            let start = tick::from_value(&tx.get(&caption, "start")?)?.0;
            let duration = tick::from_value(&tx.get(&caption, "duration")?)?.0;
            end = end.max(start.saturating_add(duration));
        }
        let duration = tick::to_value(kition_media_time::Tick(end))?;
        if tx.get(&object, "duration")? != duration {
            tx.set(&object, "duration", duration)?;
        }
        normalize::<kition_film_project::MixerStrip>(tx, &object, "mixer")?;
    }
    for object in tx.objects_of_type("Track") {
        normalize::<props::TrackProps>(tx, &object, "props")?;
    }
    for object in tx.objects_of_type("Item") {
        if tx.get(&object, "kind")? == Value::String("media".to_owned()) {
            normalize::<props::MediaProps>(tx, &object, "props")?;
        }
    }
    Ok(())
}
