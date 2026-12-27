//! Comment threads on a project (KitModel M23, KitCommon CM-C): the shared `CommentThread` and
//! `Comment` objects of `kition_kit::kdm::comment`, beside the project's content (nothing in the
//! content points at a thread). They are not markers: a marker's comment is part of the edit, a
//! thread is people talking about it.
//!
//! A Film anchor has two forms (KitCommon's anchor, CM-C3):
//! - on clips: `{ ids: [clip, ...], page: sequence, point?: { x: seconds into the clip, y: 0 }, label? }`,
//!   one or more clips of one sequence; the thread follows them when they move, are trimmed or go to
//!   another track. It shows at the earliest start of those still there (plus `point.x`, at most the
//!   clip's length), and loses its place (`orphaned`) only when all of them are gone;
//! - at a time of a sequence: `{ page: sequence, point: { x: seconds on the sequence, y: 0 }, label? }`.
//!
//! `ids` and `page` are the KDM state's object ids, so a thread keeps its place in every session.
//! A caller may name them by the engine's ids instead: `clip:<clip id>` and `sequence:<item id>`.
//! `comment.list` answers both.
//!
//! Every write is one transaction of its caller: one undo step of whoever wrote it, which takes
//! back only the thread (the project is unchanged). A comment is written as its caller; only its
//! author changes its text. What else a caller may change follows the one permission rule by the
//! person's role (KitCommon CM-C12, [`Role`]): one who may edit deletes and moves any comment or
//! thread; one who may only comment deletes only their own comments, and deletes or moves a thread
//! only when every comment in it is theirs; one who may only view changes nothing (`read-only`).
//!
//! `comment.add`, `comment.reply` and `comment.edit` take the people the text mentions (`mentions`,
//! `kdm.CommentMentions`, KitCommon CM-C13), checked against the body as the SDK checks them; an
//! edit replaces them. `comment.list` gives them back.

use kdm_model::kition_kit::comments::{COMMENT, Restoration, Role, THREAD, comment_id, mentions_problem, thread_id};
use kdm_model::kition_kit::kdm::comment::{self, AnchorPoint, CommentAnchor, CommentMention, NewComment};
use kdm_model::kition_kit::kdm::{ObjectId, Origin, Tx};
use kition_film_project::{ClipId, ItemId};
use kition_media_time::{TICKS_PER_SECOND, Tick};
use serde_json::{Value, json};

use crate::kdm_bridge::{kdm_error, scope_of};
use crate::{EngineError, Result, Session};

/// The comment commands, in the order `kit.json` lists the writing ones.
pub const COMMANDS: [&str; 7] = ["comment.list", "comment.add", "comment.reply", "comment.edit", "comment.resolve", "comment.move", "comment.delete"];
/// The label of a comment command's step in the history.
pub(crate) const STEP: &str = "Comment";
/// The longest comment, in characters.
pub const MAX_BODY: usize = 10_000;
/// The longest anchor label and display name, in characters.
pub const MAX_LABEL: usize = 200;

/// Who runs a comment command and when.
pub struct Caller<'a> {
    /// The caller's principal: a comment is written as them.
    pub principal: &'a str,
    /// The page's own person, whose principal the host knows and passes as `author`.
    pub local: bool,
    /// Now, ISO 8601 UTC, for a comment written without `created`.
    pub now: &'a str,
    /// What the person the session serves may do with comments (KitCommon CM-C12): the host's
    /// permission, `setCommentRole`.
    pub role: Role,
    /// The caller's display name, written on a comment given no `name` and by which a comment whose
    /// author is only a name is theirs (CM-C12): the page's person's (the host's
    /// `document.comments.name`, `setCommentName`), also for a step the editor runs for them, or an
    /// agent's own (`kition_kit::comments::Caller::serving`).
    pub name: Option<&'a str>,
}

fn invalid(command: &str, message: impl Into<String>) -> EngineError {
    EngineError::BadParams { cmd: command.to_owned(), msg: message.into() }
}

fn opt_str<'a>(command: &str, params: &'a Value, key: &str) -> Result<Option<&'a str>> {
    match params.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.as_str())),
        Some(_) => Err(invalid(command, format!("`{key}` must be a string"))),
    }
}

/// A place in the project, resolved: the objects the anchor names and the engine's ids for them.
struct Place {
    clips: Vec<(ObjectId, ClipId)>,
    sequence: (ObjectId, ItemId),
}

impl Session {
    /// Runs comment command `command` as `origin` (see the module docs).
    pub fn comment(&mut self, command: &str, params: &Value, origin: &Origin, caller: &Caller<'_>) -> Result<Value> {
        if !params.is_object() && !params.is_null() {
            return Err(invalid(command, "params must be an object"));
        }
        if command == "comment.list" {
            return self.comment_list(params);
        }
        if !COMMANDS.contains(&command) {
            return Err(EngineError::UnknownCommand(command.to_owned()));
        }
        if caller.role == Role::View {
            return Err(EngineError::Other(format!("read-only: {command} changes comments, and this document is open to view only")));
        }
        self.flush_but_trim();
        let anchor = match command {
            "comment.add" | "comment.move" => Some(self.anchor(command, params.get("anchor"))?),
            _ => None,
        };
        let own = scope_of(&self.origin());
        self.use_scope(scope_of(origin));
        let kdm = self.ensure_kdm().ok_or_else(|| EngineError::Other("no project KDM state yet and none could be made".into()))?;
        let result = kdm.write(origin, |tx| {
            write(tx, command, params, anchor.as_ref(), caller).map_err(|error| kdm_model::kition_kit::session::KitError::new(error.to_string()))
        });
        let outcome = match result {
            Ok((value, steps)) => {
                if steps > 0 {
                    self.history.merge_key = None;
                    self.history.push((STEP.to_owned(), self.project.clone(), steps));
                }
                self.bump();
                Ok(value)
            }
            Err(error) => Err(EngineError::Other(error.to_string())),
        };
        self.use_scope(own);
        self.sync_persistence();
        outcome
    }

    /// `comment.list { resolved?, author?, sequence? }` → `{ threads }`: each thread with its anchor
    /// as written, its comments in order, and where it shows now: `sequence` (the engine's item
    /// id), `clips` (the engine's ids of its clips still there, for a thread on clips) and `clip`
    /// (the first of them), `time` (ticks on the sequence), or `orphaned` when all its clips or its
    /// sequence are gone.
    fn comment_list(&mut self, params: &Value) -> Result<Value> {
        self.flush_but_trim();
        self.listed_comments(params)
    }

    /// [`Session::comment_list`] as the KDM state reads now, without first bringing the project's
    /// pending edits into it (they move no comment; only where a thread shows may lag).
    pub fn listed_comments(&self, params: &Value) -> Result<Value> {
        let command = "comment.list";
        let resolved = match params.get("resolved") {
            None | Some(Value::Null) => None,
            Some(Value::Bool(flag)) => Some(*flag),
            Some(_) => return Err(invalid(command, "`resolved` must be true or false")),
        };
        let author = opt_str(command, params, "author")?;
        let sequence = match params.get("sequence") {
            None | Some(Value::Null) => None,
            Some(value) => Some(ItemId(value.as_u64().ok_or_else(|| invalid(command, "`sequence` must be a sequence's item id"))?)),
        };
        let Some(kdm) = self.held_kdm() else { return Ok(json!({ "threads": [] })) };
        let threads = comment::threads(kdm.kdm_state()).map_err(kdm_error)?;
        let ids = kdm.model().ids();
        let mut listed = Vec::new();
        for thread in &threads {
            if resolved.is_some_and(|wanted| thread.resolved != wanted)
                || author.is_some_and(|author| !thread.comments.iter().any(|comment| comment.author == author))
            {
                continue;
            }
            let anchor = thread.anchor();
            let on_sequence =
                anchor.as_ref().and_then(|anchor| anchor.page.as_deref()).and_then(|page| ids.items.local(&ObjectId::from_string(page)));
            let located = on_sequence.and_then(|item| self.project.sequence(item).map(|found| (item, found)));
            let at = |offset: f64| offset * TICKS_PER_SECOND as f64;
            let place = match (located, anchor.as_ref()) {
                (Some((item, found)), Some(anchor)) if !anchor.ids.is_empty() => {
                    // The clips still on the sequence, in the anchor's order; the thread shows at
                    // the earliest of their starts (plus the offset, at most a clip's length).
                    let offset = anchor.point.map_or(0.0, |point| point.x.max(0.0));
                    let mut present: Vec<ClipId> = Vec::new();
                    let mut earliest: Option<f64> = None;
                    for id in &anchor.ids {
                        let Some(local) = ids.clips.local(&ObjectId::from_string(id)) else { continue };
                        let Some((_, track_item)) = found.find_item(local) else { continue };
                        if present.contains(&track_item.id) {
                            continue;
                        }
                        present.push(track_item.id);
                        let shown = track_item.start.0 as f64 + at(offset).min(track_item.duration.0 as f64);
                        earliest = Some(earliest.map_or(shown, |was: f64| was.min(shown)));
                    }
                    earliest.map(|ticks| (item, present, Tick::from_seconds_f64(ticks / TICKS_PER_SECOND as f64)))
                }
                (Some((item, _)), Some(anchor)) => {
                    Some((item, Vec::new(), Tick::from_seconds_f64(anchor.point.map_or(0.0, |point| point.x.max(0.0)))))
                }
                _ => None,
            };
            if sequence.is_some_and(|wanted| place.as_ref().is_none_or(|(item, _, _)| *item != wanted)) {
                continue;
            }
            let comments: Vec<Value> = thread
                .comments
                .iter()
                .map(|comment| {
                    let mut out = json!({ "id": comment_id(&comment.id), "author": comment.author, "body": comment.body });
                    if let Some(fields) = out.as_object_mut() {
                        if let Some(created) = &comment.created {
                            fields.insert("created".into(), json!(created));
                        }
                        if let Some(name) = &comment.name {
                            fields.insert("name".into(), json!(name));
                        }
                        if !comment.mentions.is_empty() {
                            fields.insert("mentions".into(), json!(comment.mentions));
                        }
                    }
                    out
                })
                .collect();
            let mut out = json!({ "id": thread_id(&thread.id), "anchor": thread.anchor, "resolved": thread.resolved, "comments": comments });
            if let Some(fields) = out.as_object_mut() {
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
            listed.push(out);
        }
        Ok(json!({ "threads": listed }))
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
    fn anchor(&mut self, command: &str, value: Option<&Value>) -> Result<CommentAnchor> {
        let Some(Value::Object(fields)) = value else {
            return Err(invalid(command, "`anchor` must be { ids: [clip, ...], page?, point?, label? } or { page: sequence, point, label? }"));
        };
        for key in fields.keys() {
            if !matches!(key.as_str(), "ids" | "page" | "point" | "label") {
                return Err(invalid(command, format!("`anchor.{key}` is not part of a Film anchor (ids, page, point, label)")));
            }
        }
        let clips: Vec<String> = match fields.get("ids") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(items)) => items
                .iter()
                .map(|item| item.as_str().map(str::to_owned).ok_or_else(|| invalid(command, "`anchor.ids` must hold clips' ids")))
                .collect::<Result<_>>()?,
            Some(_) => return Err(invalid(command, "`anchor.ids` must name clips")),
        };
        let page = match fields.get("page") {
            None | Some(Value::Null) => None,
            Some(Value::String(page)) => Some(page.clone()),
            Some(_) => return Err(invalid(command, "`anchor.page` must be a sequence's id")),
        };
        let point = match fields.get("point") {
            None | Some(Value::Null) => None,
            Some(Value::Object(point)) => {
                let x = point.get("x").and_then(Value::as_f64).filter(|x| x.is_finite() && *x >= 0.0);
                Some(AnchorPoint { x: x.ok_or_else(|| invalid(command, "`anchor.point.x` must be seconds, 0 or more"))?, y: 0.0 })
            }
            Some(_) => return Err(invalid(command, "`anchor.point` must be { x: seconds }")),
        };
        let label = match fields.get("label") {
            None | Some(Value::Null) => None,
            Some(Value::String(label)) if label.chars().count() > MAX_LABEL => {
                return Err(invalid(command, format!("`anchor.label` is longer than {MAX_LABEL} characters")));
            }
            Some(Value::String(label)) => Some(label.clone()).filter(|label| !label.trim().is_empty()),
            Some(_) => return Err(invalid(command, "`anchor.label` must be a string")),
        };
        let place = self.place(command, &clips, page.as_deref())?;
        if place.clips.is_empty() && point.is_none() {
            return Err(invalid(command, "an anchor on a sequence needs `point` (the time, in seconds)"));
        }
        Ok(CommentAnchor {
            ids: place.clips.iter().map(|(object, _)| object.as_str().to_owned()).collect(),
            page: Some(place.sequence.0.as_str().to_owned()),
            point,
            label,
            ..CommentAnchor::default()
        })
    }

    /// The clips and the sequence an anchor names, by the KDM state's ids or the engine's
    /// (`clip:<id>`, `sequence:<id>`): the clips all of one sequence, each once.
    fn place(&mut self, command: &str, clips: &[String], page: Option<&str>) -> Result<Place> {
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
                let (_, clip) = named.first().ok_or_else(|| invalid(command, "`anchor` names no clip and no sequence"))?;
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
            return Err(invalid(command, why));
        }
        let object = ids.items.object(item).cloned().ok_or_else(|| EngineError::Other(format!("not-found: no sequence {}", item.0)))?;
        Ok(Place { clips: named, sequence: (object, item) })
    }
}

/// Writes comment command `command` in the transaction (`anchor`: the checked anchor of
/// `comment.add` and `comment.move`).
fn write(tx: &mut Tx<'_>, command: &str, params: &Value, anchor: Option<&CommentAnchor>, caller: &Caller<'_>) -> Result<Value> {
    let kdm = |error: kdm_model::kition_kit::kdm::KdmError| invalid(command, error.to_string());
    match command {
        "comment.add" => {
            let anchor = anchor.ok_or_else(|| invalid(command, "`anchor` is required"))?;
            let comment = new_comment(command, params, caller)?;
            let mentions = mentions(command, params)?;
            let (thread, first) = comment::add_thread(tx, anchor, &comment).map_err(kdm)?;
            if let Some(mentions) = mentions {
                store_mentions(tx, command, &first, &mentions)?;
            }
            Ok(json!({ "thread": thread_id(&thread), "comment": comment_id(&first) }))
        }
        "comment.reply" => {
            let thread = thread(tx, command, params)?;
            let comment = new_comment(command, params, caller)?;
            let mentions = mentions(command, params)?;
            let id = comment::reply(tx, &thread, &comment).map_err(kdm)?;
            if let Some(mentions) = mentions {
                store_mentions(tx, command, &id, &mentions)?;
            }
            Ok(json!({ "thread": thread_id(&thread), "comment": comment_id(&id) }))
        }
        "comment.edit" => {
            let thread = thread(tx, command, params)?;
            let comment = own_comment(tx, command, &thread, params)?;
            let body = body(command, params)?;
            let who = author(command, params, caller)?;
            // Whoever may edit the document changes only their own comments' text, as does a commenter.
            own(tx, command, &comment, caller, &who, "changes")?;
            let mentions = mentions(command, params)?;
            let length = tx.text_len(&comment, "body").map_err(kdm)?;
            if length > 0 {
                tx.text_delete(&comment, "body", 0, length).map_err(kdm)?;
            }
            tx.text_insert(&comment, "body", 0, &body).map_err(kdm)?;
            // The new text's mentions replace the old ones: none when left out.
            store_mentions(tx, command, &comment, &mentions.unwrap_or_default())?;
            Ok(json!({ "thread": thread_id(&thread), "comment": comment_id(&comment) }))
        }
        "comment.resolve" => {
            let thread = thread(tx, command, params)?;
            let resolved = match params.get("resolved") {
                None | Some(Value::Null) => true,
                Some(Value::Bool(flag)) => *flag,
                Some(_) => return Err(invalid(command, "`resolved` must be true or false")),
            };
            comment::set_resolved(tx, &thread, resolved).map_err(kdm)?;
            Ok(json!({ "thread": thread_id(&thread), "resolved": resolved }))
        }
        "comment.move" => {
            let thread = thread(tx, command, params)?;
            let who = author(command, params, caller)?;
            own_thread(tx, command, &thread, caller, &who, "moves")?;
            let anchor = anchor.ok_or_else(|| invalid(command, "`anchor` is required"))?;
            tx.set(&thread, "anchor", serde_json::to_value(anchor).map_err(|error| invalid(command, error.to_string()))?).map_err(kdm)?;
            Ok(json!({ "thread": thread_id(&thread) }))
        }
        "comment.delete" => {
            let thread = thread(tx, command, params)?;
            let who = author(command, params, caller)?;
            match opt_str(command, params, "comment")? {
                Some(_) => {
                    let comment = own_comment(tx, command, &thread, params)?;
                    if caller.role != Role::Edit {
                        own(tx, command, &comment, caller, &who, "deletes")?;
                    }
                    comment::delete_comment(tx, &thread, &comment).map_err(kdm)?;
                }
                None => {
                    own_thread(tx, command, &thread, caller, &who, "deletes")?;
                    comment::delete_thread(tx, &thread).map_err(kdm)?;
                }
            }
            Ok(json!({ "thread": thread_id(&thread) }))
        }
        other => Err(EngineError::UnknownCommand(other.to_owned())),
    }
}

/// The thread `id` names (`thread:<id>`, as `comment.list` gives it): a `CommentThread` of the
/// project.
fn thread(tx: &Tx<'_>, command: &str, params: &Value) -> Result<ObjectId> {
    let named = opt_str(command, params, "id")?.ok_or_else(|| invalid(command, "`id` must be a comment thread's id (thread:<id>)"))?;
    let id = ObjectId::from_string(
        named
            .strip_prefix(THREAD)
            .ok_or_else(|| invalid(command, format!("`id` {named:?} is no thread's id: a thread's id is thread:<id>, as comment.list gives it")))?,
    );
    if !tx.exists(&id) || tx.object_type(&id).ok().as_deref() != Some(comment::COMMENT_THREAD_TYPE) {
        return Err(EngineError::Other(format!("not-found: no comment thread {named}")));
    }
    Ok(id)
}

/// The comment `comment` names, one of `thread`'s.
fn own_comment(tx: &Tx<'_>, command: &str, thread: &ObjectId, params: &Value) -> Result<ObjectId> {
    let named = opt_str(command, params, "comment")?.ok_or_else(|| invalid(command, "`comment` must be a comment's id (comment:<id>)"))?;
    let id = ObjectId::from_string(named.strip_prefix(COMMENT).ok_or_else(|| {
        invalid(command, format!("`comment` {named:?} is no comment's id: a comment's id is comment:<id>, as comment.list gives it"))
    })?);
    let listed = tx.list_items(thread, "comments").map_err(|error| invalid(command, error.to_string()))?;
    if !tx.exists(&id) || !listed.contains(&id) {
        return Err(EngineError::Other(format!("not-found: no comment {named} in thread {}", thread_id(thread))));
    }
    Ok(id)
}

/// The principal written as the author of `comment` (empty when none is).
fn author_of(tx: &Tx<'_>, comment: &ObjectId) -> String {
    tx.get(comment, "author").ok().and_then(|value| value.as_str().map(str::to_owned)).unwrap_or_default()
}

/// Whether `comment` is the own comment of `caller`, who writes as `who` (CM-C12): by id, or for an
/// author that is only a name, by the person's display name (`kition_kit::comments::is_own`).
fn owns(tx: &Tx<'_>, comment: &ObjectId, caller: &Caller<'_>, who: &str) -> bool {
    let name = tx.get(comment, "name").ok().and_then(|value| value.as_str().map(str::to_owned));
    kdm_model::kition_kit::comments::is_own(&author_of(tx, comment), name.as_deref(), who, caller.name)
}

/// Refuses `comment` to a caller who is not its author: `does` is what they tried (`changes`,
/// `deletes`).
fn own(tx: &Tx<'_>, command: &str, comment: &ObjectId, caller: &Caller<'_>, who: &str, does: &str) -> Result<()> {
    let written = author_of(tx, comment);
    if !owns(tx, comment, caller, who) {
        return Err(invalid(command, format!("the comment is {written:?}'s; only its author {does} it")));
    }
    Ok(())
}

/// Refuses `thread` to a caller who may only comment, unless every comment in it is theirs: `does`
/// is what they tried (`deletes`, `moves`).
fn own_thread(tx: &Tx<'_>, command: &str, thread: &ObjectId, caller: &Caller<'_>, who: &str, does: &str) -> Result<()> {
    if caller.role == Role::Edit {
        return Ok(());
    }
    let listed = tx.list_items(thread, "comments").map_err(|error| invalid(command, error.to_string()))?;
    for comment in listed.iter().filter(|comment| tx.exists(comment)) {
        let written = author_of(tx, comment);
        if !owns(tx, comment, caller, who) {
            return Err(invalid(
                command,
                format!(
                    "the thread holds a comment of {written:?}'s: one who may only comment {does} a thread only when its every comment is their own"
                ),
            ));
        }
    }
    Ok(())
}

/// `params.mentions` (`kdm.CommentMentions`), or `None` when left out.
fn mentions(command: &str, params: &Value) -> Result<Option<Vec<CommentMention>>> {
    match params.get("mentions") {
        None | Some(Value::Null) => Ok(None),
        Some(value @ Value::Array(_)) => serde_json::from_value(value.clone()).map(Some).map_err(|error| {
            invalid(command, format!("`mentions` is a list of {{person, name, start, length}} (start and length in UTF-16 units of `body`): {error}"))
        }),
        Some(other) => Err(invalid(command, format!("`mentions` is {other}: a list of {{person, name, start, length}}"))),
    }
}

/// Stores the people `comment`'s text mentions, checked against its body as the SDK checks them;
/// an empty list takes them out.
fn store_mentions(tx: &mut Tx<'_>, command: &str, comment: &ObjectId, mentions: &[CommentMention]) -> Result<()> {
    let body = tx.text(comment, "body").map_err(|error| invalid(command, error.to_string()))?;
    if let Some(problem) = mentions_problem(&body, mentions) {
        return Err(invalid(command, format!("`mentions`: {problem}")));
    }
    comment::set_mentions(tx, comment, mentions).map_err(|error| invalid(command, format!("`mentions`: {error}")))
}

/// A comment's text: not blank, at most [`MAX_BODY`] characters.
fn body(command: &str, params: &Value) -> Result<String> {
    let body = opt_str(command, params, "body")?.ok_or_else(|| invalid(command, "`body` must be the comment's text"))?;
    if body.trim().is_empty() {
        return Err(invalid(command, "`body` is empty"));
    }
    if body.chars().count() > MAX_BODY {
        return Err(invalid(command, format!("`body` is longer than {MAX_BODY} characters")));
    }
    Ok(body.to_owned())
}

/// Whom a comment is written as: the caller. The page's own person names themselves (`author`,
/// the principal the host knows them by); any other caller cannot write as someone else.
fn author(command: &str, params: &Value, caller: &Caller<'_>) -> Result<String> {
    match opt_str(command, params, "author")? {
        Some(author) if caller.local || author == caller.principal => Ok(author.to_owned()),
        Some(author) => {
            Err(invalid(command, format!("author {author:?} is not the caller ({}); a comment is written as its caller", caller.principal)))
        }
        None => Ok(caller.principal.to_owned()),
    }
}

fn new_comment(command: &str, params: &Value, caller: &Caller<'_>) -> Result<NewComment> {
    let body = body(command, params)?;
    let author = author(command, params, caller)?;
    let name = match opt_str(command, params, "name")? {
        Some(name) if name.chars().count() > MAX_LABEL => return Err(invalid(command, format!("`name` is longer than {MAX_LABEL} characters"))),
        Some(name) if !name.trim().is_empty() => Some(name.to_owned()),
        _ => caller.name.map(str::to_owned),
    };
    let created = Some(opt_str(command, params, "created")?.unwrap_or(caller.now).to_owned());
    Ok(NewComment { author, name, body, created })
}

/// The civil date of a day count from 1970-01-01 (Howard Hinnant's algorithm).
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

/// The time `millis` after 1970-01-01T00:00Z as `YYYY-MM-DDTHH:MM:SSZ`.
pub fn iso(millis: i64) -> String {
    let seconds = millis.div_euclid(1000);
    let (year, month, day) = civil(seconds.div_euclid(86_400));
    let of_day = seconds.rem_euclid(86_400);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", of_day / 3600, of_day % 3600 / 60, of_day % 60)
}

/// Now, for a comment written without `created` (the page's clock in the page).
pub fn now() -> String {
    let millis =
        web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map_or(0, |elapsed| i64::try_from(elapsed.as_millis()).unwrap_or(0));
    iso(millis)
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
    let caller = Caller { principal: &me.principal, local: true, now: "2026-12-26T10:00:00Z", role: Role::Edit, name: None };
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

#[cfg(test)]
mod clock_tests {
    #[test]
    fn writes_utc_to_the_second() {
        assert_eq!(super::iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(super::iso(1_764_720_000_000), "2025-12-03T00:00:00Z");
        assert_eq!(super::iso(951_782_400_000 + 3_723_000), "2000-02-29T01:02:03Z");
    }
}
