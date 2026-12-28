//! The comment commands (KitCommon CM-C) as the kit lists and runs them, beside the engine's command
//! table: the SDK's shared ones (`kition_kit::comments`) over the project's threads
//! (`kition_film_engine::comments`), and the editor's navigation between them. Film adds where a
//! thread shows now to `comment.list`, and its filter by sequence.

use kition_film_engine::Origin;
use kition_film_engine::comments::{COMMANDS, Caller, FilmAnchors};
use kition_kit::KitCommand;
use kition_kit::kdm::ObjectId;
use serde_json::{Value, json};

use crate::FilmDocument;

/// Whether `command` is a comment command.
pub fn is_comment(command: &str) -> bool {
    COMMANDS.contains(&command) || kition_kit::comments::NAVIGATION.contains(&command)
}

/// The comment commands as the editor lists them.
pub fn commands() -> Vec<KitCommand> {
    let mut commands = kition_kit::comments::commands(&FilmAnchors::default());
    for command in commands.iter_mut().filter(|command| command.id == "comment.list") {
        let number = |description: &str| json!({ "type": "integer", "description": description });
        list_places(command, number("Only threads on this sequence (its item id)"), number("The sequence it shows on (its item id)"), "integer");
        command.params = Some("{ resolved?: boolean, author?: string, sequence?: item id }".to_owned());
        command.description.push_str(SHOWS);
        // `sequence` names a sequence by its project item.
        command.objects = &["sequence"];
        command.object_types = &[("sequence", &["Item"])];
    }
    commands
}

/// What `comment.list` tells beside the threads themselves.
const SHOWS: &str = " Each says where it shows now (`sequence`, and `time` on it: for a thread on clips the earliest start of those still there, `clips`, the first of them `clip`), or is `orphaned` when all its clips or its sequence are gone.";

/// Declares Film's part of `comment.list`: its filter by sequence (`filter`) and where each thread
/// shows, `sequence` read as `shown` and a clip as `clip`: its number to the editor, its typed id
/// (`string`) to an agent.
fn list_places(command: &mut KitCommand, filter: Value, shown: Value, clip: &str) {
    if let Some(schema) = command.schema.as_mut().and_then(Value::as_object_mut) {
        schema.insert("sequence".into(), filter);
    }
    let threads = command.output_schema.as_mut().and_then(|schema| schema.pointer_mut("/properties/threads/items/properties"));
    if let Some(members) = threads.and_then(Value::as_object_mut) {
        members.insert("sequence".into(), shown);
        members.insert("time".into(), json!({ "type": "integer", "unit": "tick", "description": "Where it shows on the sequence" }));
        members.insert(
            "clips".into(),
            json!({ "type": "array", "items": { "type": clip }, "description": "Its clips still on the sequence, in the anchor's order" }),
        );
        members.insert("clip".into(), json!({ "type": clip, "description": "The first of `clips`" }));
    }
}

/// Lists the comment commands as an agent runs them ([`FilmDocument::comment_for_agent`]): a
/// sequence is named by the id `film_inspect` reads.
pub(crate) fn offer(commands: &mut [KitCommand]) {
    for command in commands.iter_mut().filter(|command| command.id == "comment.list") {
        let named = |description: &str| crate::agent::run::id_of("sequence", false, description);
        list_places(command, named("Only threads on this sequence."), named("The sequence it shows on."), "string");
        command.params = Some("{ resolved?: boolean, author?: string, sequence?: \"sequence:<n>\" }".to_owned());
        command.objects = &[];
        command.object_types = &[];
    }
}

impl FilmDocument {
    /// Runs an agent's comment command: a sequence is named by its id (`sequence:<n>`), and the
    /// answer names clips and sequences the same way ([`Self::name_places`]).
    fn comment_for_agent(&mut self, command: &str, mut params: Value, origin: &Origin) -> Result<Value, String> {
        if command == "comment.list"
            && let Some(sequence) = params.get_mut("sequence").filter(|named| !named.is_null())
        {
            let item = crate::agent::sequence(&self.session, command, sequence, "sequence").map_err(crate::command_failure)?;
            *sequence = json!(item.0);
        }
        let mut answer = self.run_comment(command, &params, origin)?;
        if command == "comment.list" {
            self.name_places(&mut answer);
        }
        Ok(answer)
    }

    /// The places of the threads `comment.list` answered, by the ids an agent reads and writes: the
    /// anchor's clips still there and its sequence, which are stored by the KDM state's object ids, and
    /// the sequence and the clips the thread shows on. A clip or a sequence that is gone has no id to give.
    fn name_places(&self, answer: &mut Value) {
        let Some(kdm) = self.session.held_kdm() else { return };
        let ids = kdm.model().ids();
        for thread in answer.get_mut("threads").and_then(Value::as_array_mut).into_iter().flatten() {
            let present: Vec<Value> = (thread.get("clips").and_then(Value::as_array).into_iter().flatten())
                .filter_map(|clip| Some(crate::agent::typed("clip", clip.as_u64()?)))
                .collect();
            if let Some(sequence) = thread.get_mut("sequence")
                && let Some(item) = sequence.as_u64()
            {
                *sequence = crate::agent::typed("sequence", item);
            }
            if let Some(first) = present.first()
                && let Some(members) = thread.as_object_mut()
            {
                members.insert("clip".into(), first.clone());
                members.insert("clips".into(), json!(present));
            }
            let Some(anchor) = thread.get_mut("anchor").and_then(Value::as_object_mut) else { continue };
            if let Some(clips) = anchor.get_mut("ids") {
                *clips = Value::Array(present);
            }
            let page = anchor.get("page").and_then(Value::as_str).and_then(|page| ids.items.local(&ObjectId::from_string(page)));
            match page.filter(|item| self.session.project.sequence(*item).is_some()) {
                Some(item) => anchor.insert("page".into(), crate::agent::typed("sequence", item.0)),
                None => anchor.remove("page"),
            };
        }
    }

    /// Runs comment command `command` as `origin`: an agent's, and a host's through the tools, by the
    /// ids an agent reads ([`Self::comment_for_agent`]), any other's as the editor calls it.
    pub(crate) fn comment(&mut self, command: &str, params: &Value, origin: &Origin) -> Result<Value, String> {
        if crate::agent::listed(command, origin) {
            return self.comment_for_agent(command, params.clone(), origin);
        }
        self.run_comment(command, params, origin)
    }

    /// Runs comment command `command` written by `origin`, places by the project's own numbers.
    fn run_comment(&mut self, command: &str, params: &Value, origin: &Origin) -> Result<Value, String> {
        if kition_kit::comments::NAVIGATION.contains(&command) {
            let listed = self.run_comment("comment.list", &json!({}), origin)?;
            return kition_kit::comments::navigate(command, params, &listed).map_err(|error| error.to_string());
        }
        // Only the page's own person names themselves (`author`), and only they and an agent take the
        // name of the person served: another person's command is written as who its origin says.
        let local = *origin == kition_film_engine::kdm_bridge::local_person();
        let served = self.comment_name.as_deref().filter(|_| local || origin.kind == kition_kit::kdm::OriginKind::Agent);
        let caller = Caller { person: local, ..Caller::serving(origin, self.comment_role, served) };
        let value = self.session.comment(command, params, origin, &caller).map_err(crate::command_failure)?;
        if command != "comment.list" {
            self.settle();
        }
        Ok(value)
    }

    /// The thread whose lease a call of `command` on `id` takes: the thread itself (`thread:…`), or
    /// the one that holds the comment (`comment:…`), which has to be there. None for a call that opens
    /// a thread or reads.
    pub(crate) fn leased_thread(&self, command: &str, id: &str) -> Result<Option<String>, String> {
        if !kition_kit::comments::WRITES.contains(&command) || command == "comment.add" {
            return Ok(None);
        }
        if id.starts_with(kition_kit::comments::THREAD) {
            return Ok(Some(id.to_owned()));
        }
        let listed = self.session.listed_comments(&json!({})).map_err(crate::command_failure)?;
        let holds = |thread: &&Value| thread["comments"].as_array().is_some_and(|comments| comments.iter().any(|comment| comment["id"] == id));
        let thread = listed["threads"].as_array().and_then(|threads| threads.iter().find(holds)).and_then(|thread| thread["id"].as_str());
        thread.map(|thread| Some(thread.to_owned())).ok_or_else(|| format!("not-found: no comment {id}"))
    }
}

impl FilmDocument {
    /// [`FilmDocument::open_with_kdm_state`] told whether the file is unchanged since the KDM state
    /// was stored (the frame's `fileUnchanged`, the fifth argument of `openWithKdmState`). A
    /// `.kfilm` holds its comments: when the file is not unchanged its comment threads replace
    /// the KDM state's (the file, changed elsewhere, wins), as `open_with_kdm_state` does; when it is,
    /// the KDM state's comments stay, a commenter's among them (they live in the KDM state alone: a
    /// read-only document's file is never written).
    pub fn open_with_kdm_state_keeping(name: &str, bytes: &[u8], snapshot: &[u8], blobs: &[u8], file_unchanged: bool) -> Result<Self, String> {
        use kition_kit::KitDocument;
        if !file_unchanged || bytes.is_empty() {
            return Self::open_with_kdm_state(name, bytes, snapshot, blobs);
        }
        let services = std::sync::Arc::new(crate::KitServices::default());
        let restored = (|| -> Result<kition_film_engine::Session, String> {
            if !blobs.is_empty() {
                return Err("a project's changes carry no blobs (a LUT's text is the host's asset); the bundle must be empty".into());
            }
            let mut session = kition_film_engine::Session::for_host(services.clone());
            session.open_with_kdm_state_keeping(bytes, snapshot, true).map_err(|error| error.to_string())?;
            // The new project is the active one, as after `open`, and is saved to `name`.
            session.path = Some(name.to_owned());
            Ok(session)
        })();
        match restored {
            Ok(session) => {
                let mut doc = Self::on(session, name.to_owned(), services);
                doc.settle();
                Ok(doc)
            }
            Err(_) => Self::open(name, bytes),
        }
    }
}

/// The comments as `comment.list {}` gives them, and what a `mirror` comments part gives back to
/// them (`kition_kit::comments::reconcile_own`): a Film comment's id is the KDM state's object id,
/// a token the part keeps as it is.
impl kition_kit::comments::OwnComments for FilmDocument {
    fn comment_list(&self) -> kition_kit::session::Result<Value> {
        self.session.listed_comments(&json!({})).map_err(|error| error.to_string().into())
    }

    fn restore_comments(&mut self, restorations: &[kition_kit::comments::Restoration]) -> kition_kit::session::Result<()> {
        self.session.restore_comments(restorations).map_err(|error| kition_kit::session::KitError::new(error.to_string()))?;
        self.settle();
        Ok(())
    }
}

/// The comment members (`reconcileComments`, `setCommentRole`, `setCommentName`), exported by
/// `kition_kit::export_comment_members!` beside `export_kit_document!`.
impl kition_kit::comments::CommentMembers for FilmDocument {
    /// Gives the comments the user ids the comments part the host stored holds (Kit UI protocol
    /// UI-R8): a `.kfilm` holds its comments, so its part is a mirror. Answers the damage.
    fn reconcile_comments(&mut self, part: &kition_kit::kdm::comments_part::KitionComments) -> Result<Value, String> {
        let changed = kition_kit::comments::reconcile_own(self, part)?;
        let damage = if changed { kition_film_engine::Damage::Full } else { kition_film_engine::Damage::None };
        Ok(serde_json::to_value(damage).unwrap_or(Value::Null))
    }

    /// What the person the editor serves may do with comments (KitCommon CM-C12).
    fn set_comment_role(&mut self, role: kition_kit::comments::Role) {
        self.comment_role = role;
    }

    /// The display name of the person the editor serves: a comment whose author is only that name
    /// is theirs (KitCommon CM-C12, `kition_kit::comments::is_own`).
    fn set_comment_name(&mut self, name: &str) {
        self.comment_name = (!name.trim().is_empty()).then(|| name.to_owned());
    }
}
