//! The tick registers the repair pass and concurrent trims reason about exactly
//! (`Clip.start`/`duration`/`sourceIn`, `Transition.start`/`duration`, a marker's and a caption's
//! `start`/`duration`, a sequence's `duration`): each is a KDM `integer`, the shared `kdm.Tick`
//! form (a JSON integer within ±2^53). A tick outside that range is not written.

use kition_kit::kdm::KdmError;
use kition_media_time::Tick;
use serde_json::Value;

use crate::kdm_err;

type KdmResult<T> = Result<T, KdmError>;

pub(crate) fn to_value(t: Tick) -> KdmResult<Value> {
    serde_json::to_value(t).map_err(kdm_err)
}

/// Reads a tick register, treating a missing or malformed value as corrupt input (an error the
/// caller reports, never a panic).
pub(crate) fn from_value(value: &Value) -> KdmResult<Tick> {
    Tick::from_value(value).map_err(kdm_err)
}
