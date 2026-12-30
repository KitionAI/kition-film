//! Kition's collaboration members (engine contract 2): the project as a
//! KDM state.
//!
//! The engine keeps its own `Session` (the command bridge to the KDM state,
//! `kition_film_engine::kdm_bridge`), not a `kition_kit::session::KitSession` directly, so
//! `kition_kit::export_kit_session!` does not apply here; these members are added by hand with
//! the exact JS names and shapes `kition-sdk`'s `session::web` gives
//! (`crates/kition-kit/src/session/web.rs`), so Kition's host code is the same for every kit. The
//! wasm bindings live in [`crate::web`].
//!
//! A project's changes carry no bytes: media are workspace files referenced by path, and the text
//! of a LUT is a reference to an asset the host keeps (`kition-asset:<sha256>`, the kit asset
//! standard), so the blob bundles of the SDK's contract ([`FilmDocument::blobs`],
//! [`FilmDocument::add_blobs`]) are always empty. The editor keeps the project's assets in the
//! host's store ([`FilmDocument::assets`], [`FilmDocument::asset_bytes`]) and hands the engine the
//! bytes it lacks ([`FilmDocument::wanted_assets`], [`FilmDocument::add_asset`]).

use std::sync::Arc;

use kition_film_engine::{Damage, Origin, Session, Version};
use kition_kit::KitDocument;
use serde_json::Value;

use crate::{FilmDocument, KitServices};

impl FilmDocument {
    /// Opens a file with the KDM state a host stored for it (the Kit UI protocol's `kdm_state`
    /// capability: `.kfilm` cannot carry its own KDM state, the same as a PSD cannot): the project
    /// is the KDM state's, so it keeps its KDM identity across saves. The host vouches that the
    /// KDM state was saved with these bytes (their stamps match). A KDM state that does not open
    /// (damaged, a newer schema) is ignored and the file opens as [`FilmDocument::open`] opens
    /// it.
    ///
    /// Empty `bytes` mean there is no file yet, only the KDM state (a host opening a shared
    /// project for the first time from its sync room's snapshot, to save it as a new file): the
    /// project is the KDM state's alone, as `PhotoDocument::open_with_kdm_state` already does.
    pub fn open_with_kdm_state(name: &str, bytes: &[u8], snapshot: &[u8], blobs: &[u8]) -> Result<Self, String> {
        let services = Arc::new(KitServices::default());
        let restored = (|| -> Result<Session, String> {
            check_no_blobs(blobs)?;
            let mut session = Session::for_host(services.clone());
            if bytes.is_empty() {
                session.open_snapshot(snapshot).map_err(|error| error.to_string())?;
                // No file, so no saved view either: the first sequence is open, as for a file without one.
                let first = session.project.sequences().next().map(|item| item.id);
                session.state.active_sequence = first;
                session.state.open_sequences = first.into_iter().collect();
            } else {
                session.open_with_kdm_state(bytes, snapshot).map_err(|error| error.to_string())?;
            }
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

    /// Whether the project has made its KDM state yet: it makes one lazily, on the first shared
    /// edit or when asked for it ([`FilmDocument::version`] and the rest).
    pub fn has_kdm_state(&self) -> bool {
        self.session.kdm().is_some()
    }

    /// The KDM state's own document id (a `kition-sdk` `DocId`, stable across saves and across
    /// opening another KDM state of the same document — never Film's own `.kfilm` path/`name`):
    /// Kit UI's generic runtime reads this for the Kit UI protocol's `kdm_state/info` message.
    /// `None` (`undefined` in JS, through [`crate::web`]) before the project has made a KDM state
    /// yet ([`FilmDocument::has_kdm_state`]).
    pub fn doc_id(&self) -> Option<String> {
        self.session.held_kdm().map(|kdm| kdm.kdm_state().doc_id().to_string())
    }

    /// The project's KDM state version (empty before it has made one).
    pub fn version(&mut self) -> Result<Vec<u8>, String> {
        Ok(self.session.version().map_err(|error| error.to_string())?.encode())
    }

    /// The project's changes since `since` (empty bytes: every change).
    pub fn export_changes(&mut self, since: &[u8]) -> Result<Vec<u8>, String> {
        let since = if since.is_empty() { Version::empty() } else { Version::decode(since).map_err(|error| error.to_string())? };
        self.session.export_changes(&since).map_err(|error| error.to_string())
    }

    /// Imports a peer's (or stored) changes. Answers what went stale on screen: always a full
    /// repaint, the engine tracks no finer damage on its KDM state.
    pub fn import_changes(&mut self, bytes: &[u8]) -> Result<Damage, String> {
        let damage = self.session.import_changes(bytes).map_err(|error| error.to_string())?;
        self.settle();
        Ok(damage)
    }

    /// The project's KDM state as a snapshot, for a peer to open as a new KDM state of the same
    /// project ([`FilmDocument::open`]'ing the saved bytes does not: `.kfilm` carries no
    /// KDM state).
    pub fn snapshot(&mut self) -> Result<Vec<u8>, String> {
        self.session.snapshot().map_err(|error| error.to_string())
    }

    // History steps can move layers and masks. Even an unrelated effect inserted
    // before Opacity changes the effect index used by the next on-monitor edit.
    pub(crate) fn with_editor_selection<T>(&mut self, command: &str, run: impl FnOnce(&mut Session) -> T) -> T {
        let revision = self.session.revision;
        let state = &self.session.state;
        let history = matches!(command, "edit.undo" | "edit.redo");
        let effects = matches!(command, "effect.apply" | "effect.move" | "effect.remove");
        let saved = ((history && !state.graphic_layers.is_empty()) || ((history || effects) && state.selected_mask.is_some()))
            .then(|| self.session.call_state());
        let result = run(&mut self.session);
        if let Some(saved) = saved
            && self.session.revision != revision
        {
            if history {
                self.session.restore_layer_and_mask_selection(&saved);
            } else {
                self.session.restore_mask_selection(&saved);
            }
        }
        result
    }

    /// Undoes the project's last local step on its KDM state. `done` is `false`, not an error, when
    /// there is nothing to undo; a comment that can no longer be taken back is an error.
    pub fn undo(&mut self) -> Result<(bool, Damage), String> {
        let done = self.with_editor_selection("edit.undo", |s| s.step_in(None, true)).map_err(|error| error.to_string())?.is_some();
        if done {
            self.settle_after("edit.undo");
        }
        Ok((done, if done { Damage::Full } else { Damage::None }))
    }

    pub fn redo(&mut self) -> Result<(bool, Damage), String> {
        let done = self.with_editor_selection("edit.redo", |s| s.step_in(None, false)).map_err(|error| error.to_string())?.is_some();
        if done {
            self.settle_after("edit.redo");
        }
        Ok((done, if done { Damage::Full } else { Damage::None }))
    }

    pub fn can_undo(&self) -> bool {
        self.session.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.session.history.can_redo()
    }

    /// Runs a command as `origin` (a person, an agent): the KDM state records it as theirs, and it
    /// undoes as that KDM state's own step. Contract 1's [`FilmDocument::execute`](kition_kit::KitDocument::execute)
    /// is this with the local person.
    ///
    /// An agent's origin goes only to [`FilmDocument::execute_for_agent`]: the agent's set and the
    /// shared commands, nothing else; a host's step through the tools goes there for the commands
    /// they list in a form of their own ([`crate::agent::listed`]). Any other call of an origin but a
    /// person (a host's own write, a script's `model.batch`) runs the editor's commands without the
    /// file commands an agent may not run ([`crate::files::refuse_for_agent`]): the check is here,
    /// where every call arrives.
    /// (A batch may claim a person's origin: the engine's [`Session::host_files_only`] keeps those
    /// calls off the file system.)
    pub fn execute_as(&mut self, command: &str, params: Value, origin: &Origin) -> Result<Value, String> {
        let named = std::mem::take(&mut self.context_named);
        if crate::agent::is_agent(origin) || crate::agent::listed(command, origin) {
            return self.execute_for_agent(command, params, origin, &named);
        }
        if origin.kind != kition_kit::kdm::OriginKind::Person || crate::files::AGENT_EXCLUDED.contains(&command) {
            crate::files::refuse_for_agent(command)?;
        }
        self.refuse_unknown(command, &params)?;
        if command == crate::render::RENDER {
            return crate::render::render(&self.session, &params);
        }
        if crate::comments::is_comment(command) {
            return self.comment(command, &params, origin);
        }
        // A host's or a script's command given what it acts on or when leaves the open sequence, the
        // playheads, the Source monitor, the track targets and the selections as they were,
        // whatever it moved on the way, also when it fails; only a command whose work is moving
        // them keeps its effect. A person's commands keep the editor's own behaviour (placing a
        // clip selects it).
        let kept = (origin.kind != kition_kit::kdm::OriginKind::Person
            && crate::acts::names_what_or_when(&params)
            && !crate::acts::moves_the_editor(command))
        .then(|| self.session.call_state());
        let result = self.with_editor_selection(command, |s| s.execute_as(command, params, origin)).map_err(crate::command_failure);
        if let Some(kept) = kept {
            self.session.restore_call_state(&kept);
        }
        let result = result?;
        self.settle_after(command);
        Ok(result)
    }

    /// An agent's call: one of the agent's set ([`crate::agent`]), or one of the few editor
    /// commands an agent shares ([`crate::agent::AGENT_SHARED`]: the comments, undo and redo in the
    /// agent's own history, the file's properties, the effect and font catalogues, the picture of
    /// a time). The file check runs first; any other command is refused before its parameters are
    /// read, with what to use instead when it is the editor's (`agent.editorOnly`). A step that named objects or a time in its context (`on`, `at`, the
    /// run's `target`) is refused: the command names them.
    fn execute_for_agent(&mut self, command: &str, params: Value, origin: &Origin, named: &[&str]) -> Result<Value, String> {
        if !named.is_empty() {
            let mut members: Vec<&str> = named.iter().map(|name| if *name == "part" || *name == "time" { "at" } else { *name }).collect();
            members.dedup();
            return Err(crate::params_failure(format!(
                "a film step takes no `{}`: name the clips, tracks and sequence by id and the times in seconds in the command's own parameters",
                members.join("`, `")
            )));
        }
        if let Some(spec) = crate::agent::find(command) {
            let result = crate::agent::execute(&mut self.session, spec, &params, origin);
            self.settle();
            return result;
        }
        crate::files::refuse_for_agent(command)?;
        crate::agent::refuse_outside(command, &params)?;
        self.refuse_unknown(command, &params)?;
        if command == crate::render::RENDER {
            return crate::render::render(&self.session, &params);
        }
        if crate::comments::is_comment(command) {
            return self.comment(command, &params, origin);
        }
        let kept = self.session.call_state();
        let result = self.session.execute_as(command, params, origin).map_err(crate::command_failure);
        self.session.restore_call_state(&kept);
        let result = result?;
        self.settle_after(command);
        Ok(result)
    }

    /// The project's outgoing links (KitLinks 1.0 LK1, the engine extra `linksOf`): every media
    /// file and proxy file its items reference, by the document-relative path the project stores,
    /// in the project's item order, `[{id, kind: "media", target: {path}, text}]`. Generators and
    /// LUTs (assets) are no links. Reads no file.
    pub fn links_of(&self) -> Value {
        let mut links = Vec::new();
        for (id, item) in &self.session.project.items {
            let kition_film_engine::project::ItemKind::Media(media) = &item.kind else { continue };
            if let kition_film_engine::project::MediaRef::File { path } = &media.media {
                links.push(serde_json::json!({ "id": format!("item:{}", id.0), "kind": "media", "target": { "path": path }, "text": item.name }));
            }
            if let Some(kition_film_engine::project::MediaRef::File { path }) = &media.proxy {
                links.push(
                    serde_json::json!({ "id": format!("item:{}/proxy", id.0), "kind": "media", "target": { "path": path }, "text": item.name }),
                );
            }
        }
        Value::Array(links)
    }

    /// The blobs a change needs: none, an empty bundle. The text of a LUT is a reference to an
    /// asset the host keeps, and every KDM state reads the bytes from the host
    /// ([`FilmDocument::add_asset`]).
    pub fn blobs(&mut self) -> Result<Vec<u8>, String> {
        Ok(Vec::new())
    }

    /// Takes a peer's blobs: changes carry none, so only an empty bundle is accepted.
    pub fn add_blobs(&mut self, bytes: &[u8]) -> Result<(), String> {
        check_no_blobs(bytes)
    }

    /// Every asset the project names, `[{"asset", "mime"}]` sorted by reference: the text of its
    /// LUTs (`kition-asset:<sha256>`). The editor keeps each in the host's store (`asset.put`, with
    /// [`FilmDocument::asset_bytes`]) so other KDM states and later sessions read them from there.
    pub fn assets(&self) -> Value {
        Value::Array(
            self.session
                .assets()
                .into_iter()
                .map(|hash| serde_json::json!({ "asset": kdm_model::asset::asset_ref(&hash), "mime": "text/plain" }))
                .collect(),
        )
    }

    /// The bytes of the asset `reference` names, when the project holds them (empty otherwise).
    pub fn asset_bytes(&self, reference: &str) -> Vec<u8> {
        kdm_model::asset::asset_hash_of(reference).and_then(|hash| self.session.asset_bytes(hash)).unwrap_or_default()
    }

    /// The references of the assets the project names whose bytes the engine was not given (a LUT
    /// a collaborator imported, a project opened from its KDM state): the editor reads them from the
    /// host's store and hands them over ([`FilmDocument::add_asset`]).
    pub fn wanted_assets(&self) -> Vec<String> {
        self.session.wanted_assets().iter().map(|hash| kdm_model::asset::asset_ref(hash)).collect()
    }

    /// Gives the engine the bytes of the asset `reference` names, read from the host's store; not
    /// an edit. Answers whether the project changed (it was waiting for them). Bytes that do not
    /// hash to the reference are refused.
    pub fn add_asset(&mut self, reference: &str, bytes: &[u8]) -> Result<bool, String> {
        let hash = kdm_model::asset::asset_hash_of(reference)
            .ok_or_else(|| format!("invalid-params: {reference:?} is not a kition-asset:<sha256> reference"))?
            .to_owned();
        let took = self.session.add_asset(&hash, bytes).map_err(|error| error.to_string())?;
        if took {
            self.settle();
        }
        Ok(took)
    }

    /// How many times the project left its KDM state because it refused a write or an undo (a
    /// project it cannot hold, or a bug). The project keeps working, undoing from its own
    /// history; the next shared edit makes a fresh KDM state, which collaborators must resync (its
    /// full [`FilmDocument::snapshot`]). Hosts watch this.
    pub fn kdm_resets(&self) -> u32 {
        u32::try_from(self.session.kdm_resets()).unwrap_or(u32::MAX)
    }
}

/// The object model (`KitObjectModel 1.0`) over the document's change exchange, for `kition-film`
/// served headless: `model.describe` and `model.batch` through
/// `kition_kit::session::model::Exchange`, the KDM state methods (`model.open`, `model.import`,
/// `model.export`), and an agent's call run as the agent (KHP A11).
impl kition_kit::session::model::KdmStatePort for FilmDocument {
    fn model_schema(&self) -> Arc<kition_kit::kdm::Schema> {
        <kdm_model::FilmModel as kition_kit::session::KitModel>::schema()
    }

    fn model_export(&mut self, since: &[u8]) -> Result<Vec<u8>, String> {
        self.export_changes(since)
    }

    fn model_import(&mut self, bytes: &[u8]) -> Result<(), String> {
        // A live request (`model.liveStart`, `liveReceive`, `liveAccept`) arrives as the SDK's
        // one-use ticket and must reach the project's own KDM state: importing it into the scratch
        // KDM state below would spend the ticket there, and the real import would then read the
        // ticket's bytes as changes.
        if let Some(request) = kition_kit::kdm::live_port::LiveRequest::from_import(bytes) {
            return request.through(|ticket| self.import_changes(ticket), str::to_owned).map(drop);
        }
        // Raw changes are imported into scratch first: a refusal must not leave rejected fields
        // in the KDM state.
        use kition_kit::kdm::{ActorId, KdmState};
        let snapshot = self.snapshot()?;
        let before = KdmState::load(self.model_schema(), &snapshot, ActorId::random()).map_err(|e| e.to_string())?;
        let mut after = KdmState::load(self.model_schema(), &snapshot, ActorId::random()).map_err(|e| e.to_string())?;
        after.import_changes(bytes).map_err(|e| e.to_string())?;
        let blobs = kdm_model::decode_blobs(&self.session.blobs().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        kdm_model::check_model_edits(&before, &after, &blobs).map_err(|e| e.to_string())?;
        self.import_changes(bytes).map(|_| ())
    }

    fn model_command(&mut self, command: &str, params: Value, origin: &Origin) -> Result<Value, String> {
        self.execute_as(command, params, origin)
    }

    fn model_commands(&self) -> Vec<kition_kit::KitCommand> {
        self.commands()
    }

    /// A shared project with no file yet (a server's headless kit opening a sync room): the
    /// KDM state alone, failing rather than falling back to an empty project as
    /// [`FilmDocument::open_with_kdm_state`] does. `blobs` is an empty bundle: the text of the
    /// KDM state's LUTs comes from the host's asset store ([`FilmDocument::add_asset`]).
    fn model_open_kdm_state(name: &str, snapshot: &[u8], blobs: &[u8]) -> Result<Self, String> {
        if snapshot.is_empty() {
            return Err("no KDM state to open".into());
        }
        check_no_blobs(blobs)?;
        let services = Arc::new(KitServices::default());
        let mut session = Session::for_host(services.clone());
        session.open_snapshot(snapshot).map_err(|error| error.to_string())?;
        let first = session.project.sequences().next().map(|item| item.id);
        session.state.active_sequence = first;
        session.state.open_sequences = first.into_iter().collect();
        session.path = Some(name.to_owned());
        let mut doc = Self::on(session, name.to_owned(), services);
        doc.settle();
        Ok(doc)
    }
}

/// A project's changes carry no blobs: an empty bundle is fine, anything else is refused.
fn check_no_blobs(blobs: &[u8]) -> Result<(), String> {
    if blobs.is_empty() {
        Ok(())
    } else {
        Err("a project's changes carry no blobs (a LUT's text is the host's asset); the bundle must be empty".into())
    }
}

#[cfg(test)]
mod tests {
    use kition_kit::KitDocument;
    use serde_json::json;

    use super::*;

    /// A 64 x 36 project with a four-second red colour matte on V1 at 0s: no media files needed.
    fn fixture() -> Vec<u8> {
        let mut doc = FilmDocument::create("Edit.kfilm", 64, 36).unwrap();
        let matte = doc.execute("item.newColorMatte", json!({"color": {"rgb": "#FF0000"}, "duration": 1016064000000_i64})).unwrap();
        doc.execute("timeline.place", json!({"item": matte["item"], "track": "V1", "time": 0})).unwrap();
        doc.save(None).unwrap()
    }

    fn extra_edit(doc: &mut FilmDocument) {
        let matte = doc.execute("item.newColorMatte", json!({"color": {"rgb": "#0000FF"}, "duration": 508032000000_i64})).unwrap();
        doc.execute("timeline.place", json!({"item": matte["item"], "track": "V1", "time": 1016064000000_i64})).unwrap();
    }

    /// A `.kfilm` holds its KDM state: the project opens with it.
    #[test]
    fn version_and_snapshot_come_from_the_files_kdm_state() {
        let mut doc = FilmDocument::open("Edit.kfilm", &fixture()).unwrap();
        assert!(doc.has_kdm_state(), "opening an .kfilm opens the KDM state it holds");
        let version = doc.version().unwrap();
        assert!(doc.has_kdm_state());
        assert_eq!(doc.version().unwrap(), version, "asking twice makes no further KDM state");
        let snap = doc.snapshot().unwrap();
        assert!(!snap.is_empty());
    }

    /// A shared project with a matte larger than a frame may be, as an older version could make it: it
    /// opens from the snapshot, and what it is saved to opens again with the matte as it was. The file was
    /// refused as damaged, after a save that said nothing.
    #[test]
    fn a_shared_project_with_a_matte_larger_than_a_frame_is_saved_to_a_file_that_opens() {
        use kition_film_engine::project::{ItemId, ItemKind};
        let mut doc = FilmDocument::open("Edit.kfilm", &fixture()).unwrap();
        let matte = ItemId(doc.execute("item.newColorMatte", json!({"color": {"rgb": "#0000FF"}})).unwrap()["item"].as_u64().unwrap());
        let mut project = (*doc.session.project).clone();
        let Some(ItemKind::Media(media)) = project.item_mut(matte).map(|item| &mut item.kind) else { panic!("a matte is media") };
        let video = media.info.video.as_mut().unwrap();
        (video.width, video.height) = (32_769, 2);
        let mut old = FilmDocument::open("Old.kfilm", &kdm_model::file::encode(&project)).unwrap();
        let mut shared = FilmDocument::open_with_kdm_state("Edit.kfilm", &[], &old.snapshot().unwrap(), &[]).unwrap();
        shared.execute("bin.add", json!({"name": "Unrelated"})).unwrap();
        let saved = shared.save(None).unwrap();
        let again = FilmDocument::open("Edit.kfilm", &saved).unwrap();
        assert_eq!(again.session.project.source_size(matte), Some((32_769, 2)));
    }

    #[test]
    fn undo_redo_report_done_and_damage() {
        let mut doc = FilmDocument::open("Edit.kfilm", &fixture()).unwrap();
        assert!(!doc.can_undo());
        // One history entry (unlike `extra_edit`'s two), so one `undo()` clears it.
        doc.execute("sequence.addTracks", json!({})).unwrap();
        assert!(doc.can_undo());
        let (done, damage) = doc.undo().unwrap();
        assert!(done);
        assert_ne!(damage, Damage::None);
        assert!(!doc.can_undo());
        assert!(doc.can_redo());
        let (done, _) = doc.redo().unwrap();
        assert!(done);
        // Undoing with nothing to undo is a normal `false`, not an error.
        doc.undo().unwrap();
        let (done, damage) = doc.undo().unwrap();
        assert!(!done);
        assert_eq!(damage, Damage::None);
    }

    /// Every item id under the project's root, in tree order (a duplicate means a corrupt tree).
    fn root_ids(doc: &FilmDocument) -> Vec<u64> {
        fn walk(node: &Value, out: &mut Vec<u64>) {
            if let Some(id) = node.get("item").and_then(Value::as_u64) {
                out.push(id);
            }
            for child in node.get("children").and_then(Value::as_array).into_iter().flatten() {
                walk(child, out);
            }
        }
        let mut out = Vec::new();
        walk(&crate::inspect_session(&doc.session)["project"]["root"], &mut out);
        out
    }

    /// The person and the agent each undo their own steps (KitModel 1.1 M12a): the agent taking
    /// back its item after the person took back theirs leaves the rest of the project as it was,
    /// each item listed once.
    #[test]
    fn undo_in_two_histories_keeps_each_item_once() {
        let mut doc = FilmDocument::open("Edit.kfilm", &fixture()).unwrap();
        let person = Origin::person("user:person");
        let agent = Origin::agent("agent:flow");
        let before = root_ids(&doc);
        // The agent's item, in the agent's own form (an offline file is the editor's; the kit takes
        // the time in ticks, which Kition reads from the agent's seconds).
        let tone = doc.execute_as("item.newColorMatte", json!({ "color": {"rgb": "#0000FF"}, "duration": 3 * 254_016_000_000_i64 }), &agent).unwrap();
        let tone_item: u64 = tone["id"].as_str().and_then(|id| id.strip_prefix("item:")).and_then(|n| n.parse().ok()).unwrap();
        doc.execute_as("item.newColorMatte", json!({ "color": {"rgb": "#00FF00"}, "duration": 508032000000_i64 }), &person).unwrap();
        doc.execute_as("edit.undo", json!({}), &person).unwrap();
        doc.execute_as("edit.undo", json!({}), &agent).unwrap();
        let after = root_ids(&doc);
        let mut unique = after.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), after.len(), "an item listed twice: {after:?}");
        assert!(!after.contains(&tone_item), "the agent's item is gone: {after:?}");
        assert_eq!(after, before, "the project is as it was");
    }

    #[test]
    fn execute_as_records_the_given_origin() {
        let mut doc = FilmDocument::open("Edit.kfilm", &fixture()).unwrap();
        let origin = Origin::person("user:agent-1");
        doc.execute_as("sequence.addTracks", json!({}), &origin).unwrap();
        assert!(doc.can_undo());
    }

    /// `docId` is the id the file names (`meta.json`, and its content's), not the file's `name`,
    /// and stable across a save/reopen with that same KDM state.
    #[test]
    fn doc_id_is_the_files_and_stays_across_a_reopen() {
        let bytes = fixture();
        let mut doc = FilmDocument::open("Edit.kfilm", &bytes).unwrap();
        assert_eq!(doc.doc_id(), kdm_model::file::doc_id_of(&bytes), "the file's document");
        doc.version().unwrap();
        let id = doc.doc_id().unwrap_or_else(|| panic!("doc_id should be set: the file holds a KDM state"));
        assert!(!id.is_empty());
        assert_eq!(doc.doc_id().as_deref(), Some(id.as_str()), "stable across further asks");

        let bytes = doc.save(None).unwrap();
        let snapshot = doc.snapshot().unwrap();
        let reopened = FilmDocument::open_with_kdm_state("Edit.kfilm", &bytes, &snapshot, &[]).unwrap();
        assert_eq!(reopened.doc_id(), Some(id), "the reopened KDM state keeps the same document id");
    }

    /// With no file yet (empty bytes), the KDM state alone opens: a peer's full change export
    /// becomes the same project, same identity and version, and it saves as a new `.kfilm`.
    #[test]
    fn a_kdm_state_opens_without_a_file() {
        let mut a = FilmDocument::open("Edit.kfilm", &fixture()).unwrap();
        extra_edit(&mut a);
        let changes = a.export_changes(&[]).unwrap();
        let mut b = FilmDocument::open_with_kdm_state("Shared.kfilm", &[], &changes, &[]).unwrap();
        assert_eq!(b.doc_id(), a.doc_id());
        assert_eq!(b.version().unwrap(), a.version().unwrap());
        assert_eq!(b.session.state_hash().unwrap(), a.session.state_hash().unwrap());
        assert!(!b.dirty());
        assert!(b.session.state.active_sequence.is_some(), "the project's sequence is open");
        assert!(kdm_model::file::decode(&b.save(None).unwrap()).is_ok());
        assert!(FilmDocument::open_with_kdm_state("Shared.kfilm", &[], b"not a KDM state", &[]).is_err());
    }

    /// A project without LUTs has no blobs; blobs that are not what `blobs` encodes are refused.
    #[test]
    fn blobs_are_the_luts_text() {
        let mut doc = FilmDocument::open("Edit.kfilm", &fixture()).unwrap();
        assert_eq!(doc.blobs().unwrap(), Vec::<u8>::new());
        doc.add_blobs(&[]).unwrap();
        assert!(doc.add_blobs(&[1, 2, 3]).is_err(), "a truncated blob");
    }

    /// An `.kfilm` saved with its KDM state reopens as that KDM state: same version, same state, the
    /// same frame, not dirty, and it takes new edits (which undo) at once.
    #[test]
    fn a_project_reopens_with_its_stored_kdm_state() {
        let mut a = FilmDocument::open("Edit.kfilm", &fixture()).unwrap();
        extra_edit(&mut a);
        let bytes = a.save(None).unwrap();
        let (snapshot, blobs) = (a.snapshot().unwrap(), a.blobs().unwrap());
        let version = a.version().unwrap();

        let mut b = FilmDocument::open_with_kdm_state("Edit.kfilm", &bytes, &snapshot, &blobs).unwrap();
        assert!(b.has_kdm_state());
        assert_eq!(b.version().unwrap(), version);
        assert_eq!(b.session.state_hash().unwrap(), a.session.state_hash().unwrap());
        assert_eq!(b.render(0.0, 0.0, 1.0, 64, 36).unwrap(), a.render(0.0, 0.0, 1.0, 64, 36).unwrap());
        assert!(!b.dirty());
        assert!(!b.can_undo());
        extra_edit(&mut b);
        assert!(b.dirty());
        assert_ne!(b.version().unwrap(), version);
        assert!(b.undo().unwrap().0);
        let saved = b.save(None).unwrap();
        assert!(kdm_model::file::decode(&saved).is_ok(), "it still saves as an .kfilm");
    }

    /// A damaged (or missing) stored KDM state never stops the file from opening: it opens with
    /// the KDM state the file holds, never as a blank project.
    #[test]
    fn a_damaged_stored_kdm_state_opens_the_file_plainly() {
        let bytes = fixture();
        let a = FilmDocument::open("Edit.kfilm", &bytes).unwrap();
        for snapshot in [&b"not a snapshot"[..], &[][..]] {
            let doc = FilmDocument::open_with_kdm_state("Edit.kfilm", &bytes, snapshot, &[]).unwrap();
            assert_eq!((doc.width(), doc.height()), (a.width(), a.height()));
            assert_eq!(doc.doc_id(), kdm_model::file::doc_id_of(&bytes), "the file opened with its own KDM state");
        }
        assert!(FilmDocument::open_with_kdm_state("Edit.kfilm", b"not a project", b"not a snapshot", &[]).is_err());
    }

    /// Whether `kit.json` keeps `id` for the editor (`agent.editorOnly`: its own key, else a family
    /// key `<namespace>.*`; an exact `false` keeps it open).
    fn editor_only(id: &str) -> bool {
        crate::agent::closed(id).is_some()
    }

    /// Every command the editor has is in exactly one of: the agent's set, the shared commands, the
    /// editor's own (`agent.editorOnly`); and nothing shared is the editor's. A command the editor
    /// gains later fails here until it is classified (the agent's check is an allow-list).
    #[test]
    fn every_editor_command_is_the_agents_shared_or_the_editors() {
        let doc = FilmDocument::open("Edit.kfilm", &fixture()).unwrap();
        let agents: Vec<&str> = crate::agent::run::SPECS.iter().map(|spec| spec.id).collect();
        for shared in crate::agent::AGENT_SHARED {
            assert!(!editor_only(shared), "{shared} is shared with agents and also the editor's");
        }
        let mut unclassified = Vec::new();
        for command in doc.engine_commands() {
            let id = command.id.as_str();
            let places = [agents.contains(&id), crate::agent::AGENT_SHARED.contains(&id), editor_only(id)];
            if places.iter().filter(|is| **is).count() != 1 {
                unclassified.push(format!("{id} {places:?}"));
            }
        }
        assert!(unclassified.is_empty(), "each command is in exactly one of [agent's set, shared, editorOnly]: {unclassified:#?}");
    }

    /// An agent's call of a command that is neither of its set nor shared is refused, whether the
    /// editor keeps it (naming what to use) or no command has the id, and nothing changes.
    #[test]
    fn an_agent_runs_only_its_set_and_the_shared_commands() {
        let mut doc = FilmDocument::open("Edit.kfilm", &fixture()).unwrap();
        let agent = Origin::agent("agent:gate");
        let before = doc.session.state_hash().unwrap();
        let error = doc.execute_as("item.newOfflineFile", json!({}), &agent).unwrap_err();
        assert!(error.contains("agent.editorOnly"), "{error}");
        let error = doc.execute_as("timeline.noSuchCommand", json!({}), &agent).unwrap_err();
        assert!(error.contains("unknown command"), "{error}");
        assert_eq!(doc.session.state_hash().unwrap(), before, "a refused call changes nothing");
        // A person runs the same editor command.
        doc.execute("item.newOfflineFile", json!({ "name": "Tone", "video": false, "audio": true, "duration": 762048000000_i64 })).unwrap();
        // A shared command runs for the agent in the editor's form.
        doc.execute_as("effect.list", json!({}), &agent).unwrap();
    }

    /// An agent's undo and redo take back the agent's own steps only: a `scope` other than absent,
    /// `null` or `"agent"` is refused, and the person's step stays.
    #[test]
    fn an_agents_undo_reaches_no_further_than_its_own_steps() {
        let mut doc = FilmDocument::open("Edit.kfilm", &fixture()).unwrap();
        let agent = Origin::agent("agent:undo");
        doc.execute("sequence.addTracks", json!({})).unwrap();
        let after_person = doc.session.state_hash().unwrap();
        for command in ["edit.undo", "edit.redo"] {
            for scope in [json!("person"), json!(1), json!("")] {
                let error = doc.execute_as(command, json!({"scope": scope}), &agent).unwrap_err();
                assert!(error.contains("`scope` is \"agent\" or absent"), "{command} {scope}: {error}");
            }
        }
        assert_eq!(doc.session.state_hash().unwrap(), after_person, "the person's step stays");
        for scope in [Value::Null, json!("agent")] {
            doc.execute_as("edit.undo", json!({"scope": scope}), &agent).unwrap();
        }
        doc.execute_as("edit.undo", json!({}), &agent).unwrap();
        assert_eq!(doc.session.state_hash().unwrap(), after_person, "the agent had no step to take back");
    }

    /// `a` saves with its KDM state; `b` opens with it, so both start from the same KDM state
    /// identity. `a` edits further;
    /// `b.importChanges(a.exportChanges(b.version()))` converges `b` to the same replicated
    /// state as `a`, through the public SDK surface alone.
    #[test]
    fn two_documents_converge_through_export_and_import_changes() {
        let mut a = FilmDocument::open("Edit.kfilm", &fixture()).unwrap();
        extra_edit(&mut a);
        let bytes = a.save(None).unwrap();
        let snapshot = a.snapshot().unwrap();

        let mut b = FilmDocument::open_with_kdm_state("Edit.kfilm", &bytes, &snapshot, &[]).unwrap();
        assert_eq!(b.version().unwrap(), a.version().unwrap(), "b starts from a's own KDM state");

        a.execute("sequence.addTracks", json!({})).unwrap();

        let since = b.version().unwrap();
        let changes = a.export_changes(&since).unwrap();
        b.import_changes(&changes).unwrap();

        assert_eq!(a.session.state_hash().unwrap(), b.session.state_hash().unwrap());
        assert_eq!(a.version().unwrap(), b.version().unwrap());
    }
}
