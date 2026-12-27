//! Comment threads on a project (KitModel M23, KitCommon CM-C): the shared `CommentThread` and
//! `Comment` objects of `kition_kit::kdm::comment`, beside the project's content (nothing in the
//! content points at a thread). They are not markers: a marker's comment is part of the edit, a
//! thread is people talking about it.
//!
//! The commands are the SDK's shared ones (`kition_kit::comments`): their ids, parameters, answers,
//! the author and time of a comment, who may change it, and the people it mentions. Film gives the
//! anchor ([`FilmAnchors`]), which has two forms (KitCommon CM-C3):
//! - on clips: `{ ids: [clip, ...], page: sequence, label? }`, one or more clips of one sequence; the
//!   thread follows them when they move, are trimmed or go to another track. It shows at the earliest
//!   start of those still there, and loses its place (`orphaned`) only when all of them are gone;
//! - at a time of a sequence: `{ page: sequence, time, label? }`, `time` a `kdm.Tick` on the sequence
//!   (an agent writes and reads it in seconds, as every time).
//!
//! `ids` and `page` are the KDM state's object ids, so a thread keeps its place in every session.
//! A caller may name them by the engine's ids instead: `clip:<clip id>` and `sequence:<item id>`.
//! `comment.list` answers both.
//!
//! Every write is one transaction of its caller: one undo step of whoever wrote it, which takes
//! back only the thread (the project is unchanged).

use kdm_model::kition_kit::comments::{self, Anchors, COMMENT, Restoration};
use kdm_model::kition_kit::kdm::comment::{self, CommentAnchor};
use kdm_model::kition_kit::kdm::{ObjectId, Origin, Tx};
use kdm_model::kition_kit::session::KitError;
use kition_film_project::{ClipId, ItemId};
use kition_media_time::Tick;
use serde_json::{Value, json};

use crate::kdm_bridge::scope_of;
use crate::{EngineError, Result, Session};

pub use kdm_model::kition_kit::comments::{COMMANDS, Caller};

/// The label of a comment command's step in the history.
pub(crate) const STEP: &str = "Comment";
/// The longest anchor label, in characters.
pub const MAX_LABEL: usize = 200;

/// The anchors a caller can copy.
const FORM: &str =
    "{ ids: [\"clip:<n>\", ...], label? } on clips of one sequence, or { page: \"sequence:<n>\", time, label? } at a time of a sequence";

fn invalid(command: &str, message: impl Into<String>) -> EngineError {
    EngineError::BadParams { cmd: command.to_owned(), msg: message.into() }
}

fn bad_anchor(message: impl std::fmt::Display) -> EngineError {
    EngineError::Other(format!("invalid-params: {message}"))
}

/// Where a thread may be, for the SDK's commands. The place a call names is found in the project
/// ([`Session::anchor`]) before the transaction that writes the thread.
#[derive(Default)]
pub struct FilmAnchors(Option<std::result::Result<CommentAnchor, String>>);

impl Anchors for FilmAnchors {
    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "x-khp-type": "kdm.CommentAnchor",
            "additionalProperties": false,
            "description": format!("Where the thread is: {FORM}. A thread on clips follows them and shows at the earliest start of those still there; one at a time stays there whatever happens to the clips around it."),
            "properties": {
                "ids": { "type": "array", "items": { "type": "string" }, "description": "The clips, one or more of one sequence: `clip:<n>`." },
                "page": { "type": "string", "description": "The sequence, `sequence:<n>`; filled in from the clips." },
                "time": { "type": "integer", "unit": "tick", "minimum": 0, "description": "The time on the sequence, for a thread on no clip." },
                "label": { "type": "string", "description": "A short name of the place." }
            }
        })
    }

    fn notation(&self) -> String {
        "{ ids?: [\"clip:<n>\", ...], page?: \"sequence:<n>\", time?: number, label?: string }".to_owned()
    }

    fn check(&self, _tx: &Tx<'_>, _value: &Value) -> kdm_model::kition_kit::session::Result<CommentAnchor> {
        self.0.clone().unwrap_or_else(|| Err(format!("invalid-params: `anchor` is missing: {FORM}"))).map_err(KitError::new)
    }
}

/// A place in the project, resolved: the objects the anchor names and the engine's ids for them.
struct Place {
    clips: Vec<(ObjectId, ClipId)>,
    sequence: (ObjectId, ItemId),
}

/// What a refusal of the shared commands is: it says itself what is wrong with the call.
fn refused(error: &impl std::fmt::Display) -> EngineError {
    EngineError::Other(error.to_string())
}

impl Session {
    /// Runs comment command `command` as `origin` (see the module docs).
    pub fn comment(&mut self, command: &str, params: &Value, origin: &Origin, caller: &Caller) -> Result<Value> {
        if !params.is_object() && !params.is_null() {
            return Err(invalid(command, "params must be an object"));
        }
        if command == "comment.list" {
            self.flush_but_trim();
            return self.listed_comments(params);
        }
        if !COMMANDS.contains(&command) {
            return Err(EngineError::UnknownCommand(command.to_owned()));
        }
        self.flush_but_trim();
        let named = params.get("anchor").filter(|anchor| !anchor.is_null());
        let anchors = FilmAnchors(named.map(|anchor| self.anchor(anchor).map_err(|error| error.to_string())));
        let none = || EngineError::Other("no project KDM state yet and none could be made".into());
        // Before the caller's history is taken up: a refusal here leaves the person's in use.
        self.ensure_kdm().ok_or_else(none)?;
        let own = scope_of(&self.origin());
        self.use_scope(scope_of(origin));
        let kdm = self.ensure_kdm().ok_or_else(none)?;
        let outcome = match kdm.write(origin, |tx| comments::write(tx, command, params, caller, &anchors)) {
            Ok((value, steps)) => {
                if steps > 0 {
                    self.history.merge_key = None;
                    self.history.push((STEP.to_owned(), self.project.clone(), steps));
                }
                self.bump();
                Ok(value)
            }
            Err(error) => Err(refused(&error)),
        };
        self.use_scope(own);
        self.sync_persistence();
        outcome
    }

    /// `comment.list { resolved?, author?, sequence? }` → `{ threads }`: the threads as
    /// `kition_kit::comments::list` gives them, each with where it shows now: `sequence` (the engine's
    /// item id), `clips` (the engine's ids of its clips still there, for a thread on clips) and `clip`
    /// (the first of them), `time` (ticks on the sequence), or `orphaned` when all its clips or its
    /// sequence are gone. As the KDM state reads now, without first bringing the project's pending
    /// edits into it (they move no comment; only where a thread shows may lag).
    pub fn listed_comments(&self, params: &Value) -> Result<Value> {
        let mut shared = params.clone();
        let sequence = match shared.as_object_mut().and_then(|params| params.remove("sequence")) {
            None | Some(Value::Null) => None,
            Some(value) => Some(ItemId(value.as_u64().ok_or_else(|| invalid("comment.list", "`sequence` must be a sequence's item id"))?)),
        };
        let Some(kdm) = self.held_kdm() else { return Ok(json!({ "threads": [] })) };
        let mut listed = comments::list(kdm.kdm_state(), &shared).map_err(|error| refused(&error))?;
        let Some(threads) = listed.get_mut("threads").and_then(Value::as_array_mut) else { return Ok(listed) };
        for thread in threads.iter_mut() {
            let place = thread.get("anchor").and_then(|anchor| serde_json::from_value(anchor.clone()).ok()).and_then(|anchor| self.shown(&anchor));
            let Some(fields) = thread.as_object_mut() else { continue };
            match place {
                Some((item, clips, time)) => {
                    fields.insert("sequence".into(), json!(item.0));
                    fields.insert("time".into(), json!(time.0));
                    if let Some(first) = clips.first() {
                        fields.insert("clip".into(), json!(first.0));
                        fields.insert("clips".into(), json!(clips.iter().map(|clip| clip.0).collect::<Vec<_>>()));
                    }
                }
                None => {
                    fields.insert("orphaned".into(), json!(true));
                }
            }
        }
        if let Some(wanted) = sequence {
            threads.retain(|thread| thread.get("sequence").and_then(Value::as_u64) == Some(wanted.0));
        }
        Ok(listed)
    }

    /// Where a thread at `anchor` shows now: its sequence, the clips still on it in the anchor's order,
    /// and the time; `None` when its place is gone.
    fn shown(&self, anchor: &CommentAnchor) -> Option<(ItemId, Vec<ClipId>, Tick)> {
        let ids = self.held_kdm()?.model().ids();
        let item = ids.items.local(&ObjectId::from_string(anchor.page.as_deref()?))?;
        let sequence = self.project.sequence(item)?;
        if anchor.ids.is_empty() {
            return Some((item, Vec::new(), Tick(anchor.time?)));
        }
        let mut present: Vec<(ClipId, Tick)> = Vec::new();
        for id in &anchor.ids {
            let Some((_, clip)) = ids.clips.local(&ObjectId::from_string(id)).and_then(|local| sequence.find_item(local)) else { continue };
            if !present.iter().any(|(seen, _)| *seen == clip.id) {
                present.push((clip.id, clip.start));
            }
        }
        let earliest = present.iter().map(|(_, start)| *start).min()?;
        Some((item, present.into_iter().map(|(clip, _)| clip).collect(), earliest))
    }

    /// Gives back what a `mirror` comments part restores (`kition_kit::comments::reconcile_own`):
    /// each comment's author's user id and its mentioned people's ids, as one `system` change
    /// labelled `comments`, which no undo takes back. Each restoration names a comment by the id
    /// `comment.list` gives it.
    pub fn restore_comments(&mut self, restorations: &[Restoration]) -> Result<()> {
        if restorations.is_empty() {
            return Ok(());
        }
        self.flush_but_trim();
        let kdm = self.ensure_kdm().ok_or_else(|| EngineError::Other("no project KDM state yet and none could be made".into()))?;
        let fail = |error: kdm_model::kition_kit::kdm::KdmError| kdm_model::kition_kit::session::KitError::new(error.to_string());
        kdm.write(&Origin::system("comments"), |tx| {
            for restored in restorations {
                let Some(id) = restored.id.strip_prefix(COMMENT).map(ObjectId::from_string) else {
                    return Err(kdm_model::kition_kit::session::KitError::new(format!("{:?} is not a comment's id (comment:<id>)", restored.id)));
                };
                if tx.object_type(&id).ok().as_deref() != Some(comment::COMMENT_TYPE) {
                    return Err(kdm_model::kition_kit::session::KitError::new(format!("{:?} is not a comment", restored.id)));
                }
                if let Some(author) = &restored.author {
                    tx.set(&id, "author", json!(author)).map_err(fail)?;
                }
                if let Some(mentions) = &restored.mentions {
                    comment::set_mentions(tx, &id, mentions).map_err(fail)?;
                }
            }
            Ok(())
        })
        .map_err(|error| EngineError::Other(error.to_string()))?;
        self.bump();
        Ok(())
    }

    /// The anchor `value` names (see the module docs), checked against the project, in the
    /// KDM state's ids.
    fn anchor(&mut self, value: &Value) -> Result<CommentAnchor> {
        let Value::Object(fields) = value else { return Err(bad_anchor(format!("`anchor` is {value}: {FORM}"))) };
        if let Some(key) = fields.keys().find(|key| !matches!(key.as_str(), "ids" | "page" | "time" | "label")) {
            return Err(bad_anchor(format!("`anchor.{key}` is no part of a Film anchor: {FORM}")));
        }
        let clips: Vec<String> = match fields.get("ids") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(items)) => items
                .iter()
                .map(|item| item.as_str().map(str::to_owned).ok_or_else(|| bad_anchor(format!("`anchor.ids` holds {item}, no clip's id: {FORM}"))))
                .collect::<Result<_>>()?,
            Some(other) => return Err(bad_anchor(format!("`anchor.ids` is {other}: {FORM}"))),
        };
        let page = match fields.get("page") {
            None | Some(Value::Null) => None,
            Some(Value::String(page)) => Some(page.clone()),
            Some(other) => return Err(bad_anchor(format!("`anchor.page` is {other}, no sequence's id: {FORM}"))),
        };
        let time = match fields.get("time") {
            None | Some(Value::Null) => None,
            Some(time) => match Tick::from_value(time) {
                Ok(time) if time >= Tick::ZERO => Some(time),
                Ok(_) => return Err(bad_anchor("`anchor.time` is a time of the sequence, 0 or more")),
                Err(why) => return Err(bad_anchor(format!("`anchor.time`: {why}"))),
            },
        };
        let label = match fields.get("label") {
            None | Some(Value::Null) => None,
            Some(Value::String(label)) if label.chars().count() <= MAX_LABEL => Some(label.clone()).filter(|label| !label.trim().is_empty()),
            Some(other) => return Err(bad_anchor(format!("`anchor.label` is {other}: text of at most {MAX_LABEL} characters"))),
        };
        let place = self.place(&clips, page.as_deref())?;
        if place.clips.is_empty() == time.is_none() {
            return Err(bad_anchor(if time.is_none() {
                format!("`anchor.time` is needed for a thread on a sequence and on no clip: {FORM}")
            } else {
                format!("`anchor` has clips and a time: a thread on clips shows where they start; {FORM}")
            }));
        }
        Ok(CommentAnchor {
            ids: place.clips.iter().map(|(object, _)| object.as_str().to_owned()).collect(),
            page: Some(place.sequence.0.as_str().to_owned()),
            time: time.map(|time| time.0),
            label,
            ..CommentAnchor::default()
        })
    }

    /// The clips and the sequence an anchor names, by the KDM state's ids or the engine's
    /// (`clip:<id>`, `sequence:<id>`): the clips all of one sequence, each once.
    fn place(&mut self, clips: &[String], page: Option<&str>) -> Result<Place> {
        let kdm = self.ensure_kdm().ok_or_else(|| EngineError::Other("no project KDM state yet and none could be made".into()))?;
        let ids = kdm.model().ids().clone();
        let engine_id = |text: &str, prefix: &str| text.strip_prefix(prefix).and_then(|id| id.parse::<u64>().ok());
        let mut named: Vec<(ObjectId, ClipId)> = Vec::new();
        for text in clips {
            let local = match engine_id(text, "clip:") {
                Some(id) => ClipId(id),
                None => ids.clips.local(&ObjectId::from_string(text)).ok_or_else(|| EngineError::Other(format!("not-found: no clip {text}")))?,
            };
            let object = ids.clips.object(local).cloned().ok_or_else(|| EngineError::Other(format!("not-found: no clip {text}")))?;
            if !named.iter().any(|(_, seen)| *seen == local) {
                named.push((object, local));
            }
        }
        let item = match page {
            Some(text) => match engine_id(text, "sequence:") {
                Some(id) => ItemId(id),
                None => ids.items.local(&ObjectId::from_string(text)).ok_or_else(|| EngineError::Other(format!("not-found: no sequence {text}")))?,
            },
            None => {
                let (_, clip) = named.first().ok_or_else(|| bad_anchor(format!("`anchor` names no clip and no sequence: {FORM}")))?;
                self.project
                    .sequences()
                    .find(|item| item.as_sequence().is_some_and(|sequence| sequence.find_item(*clip).is_some()))
                    .map(|item| item.id)
                    .ok_or_else(|| EngineError::Other("not-found: the clip is on no sequence".into()))?
            }
        };
        let sequence = self.project.sequence(item).ok_or_else(|| EngineError::Other(format!("not-found: no sequence {}", item.0)))?;
        if named.iter().any(|(_, local)| sequence.find_item(*local).is_none()) {
            let why = if page.is_some() { "`anchor.page` is not the sequence of the clips" } else { "the clips are not all on one sequence" };
            return Err(bad_anchor(why));
        }
        let object = ids.items.object(item).cloned().ok_or_else(|| EngineError::Other(format!("not-found: no sequence {}", item.0)))?;
        Ok(Place { clips: named, sequence: (object, item) })
    }
}

/// Writes `body` as a new thread on `clip` of the active sequence, for a test.
#[cfg(test)]
pub(crate) fn say(s: &mut Session, clip: u64, body: &str) {
    say_on(s, &json!({ "ids": [format!("clip:{clip}")] }), body);
}

/// Writes `body` as a new thread at `anchor`, for a test.
#[cfg(test)]
pub(crate) fn say_on(s: &mut Session, anchor: &Value, body: &str) {
    let me = Origin::person("person:local");
    let caller = Caller::at(&me, "2026-12-26T10:00:00Z");
    let params = json!({ "anchor": anchor, "body": body });
    s.comment("comment.add", &params, &me, &caller).unwrap_or_else(|error| panic!("{error}"));
}

/// The first comment of every thread of the project saved at `path`, sorted, for a test.
#[cfg(test)]
pub(crate) fn said_in(path: &str) -> Vec<String> {
    let mut s = Session::default();
    s.execute("file.open", json!({ "path": path })).unwrap_or_else(|error| panic!("{path}: {error}"));
    let threads = s.listed_comments(&json!({})).unwrap_or_else(|error| panic!("{path}: {error}"))["threads"].clone();
    let first = |thread: &Value| thread["comments"][0]["body"].as_str().unwrap_or_default().to_owned();
    let mut said: Vec<String> = threads.as_array().into_iter().flatten().map(first).collect();
    said.sort();
    said
}
