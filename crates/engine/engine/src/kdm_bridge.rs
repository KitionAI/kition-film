//! The command bridge to the project's KDM state.
//!
//! The session's KDM state ([`kdm_model::FilmSession`]) is the project's shared source of truth;
//! [`Session::project`] is the engine's own view of it. Commands run exactly as before on the
//! in-memory [`kition_film_project::Project`] (through [`Session::edit`]/`edit_merged`/
//! `edit_sequence`, which never change); [`Session::execute`] then writes what the *whole command*
//! changed as one transaction, diffed against [`Session::synced`] (the project as the KDM state last
//! saw it), so a command that runs other commands or folds several edits into one history entry
//! ([`crate::clip_ops::collapse_history`]) still
//! replicates as one. A live, uncommitted gesture that mutates the project without pushing a
//! history entry yet (a dynamic trim's `trim.tick`) is left unsynced until it commits: `execute`
//! always settles one first ([`Session::settle_trim_playback`]), so nothing is lost, and nothing
//! half-finished ever reaches a collaborator.
//!
//! Undo is per person: each history entry remembers how many KDM state undo steps its own edit
//! took ([`crate::History`]'s third field), and [`Session::undo`]/[`Session::redo`] step the
//! KDM state that many times, then take the *KDM state's* resulting project (not the engine's own
//! snapshot) as current — folding in any collaborator's edits that arrived since, the same way
//! `undo` on a shared document must. [`crate::EditorState`] is this person's own state: never
//! written, and [`Session::fix_state`] repairs it (a selection or active sequence an undo, redo
//! or import made dangling) exactly as it already did before KDM.
//!
//! What a host writes (origin `system`) or an import brings is no one's step (`Session::run_as`): the
//! steps done and undone are the ones they were, and stepping through them on the KDM state keeps it.
//!
//! [`Session::edit_merged`]'s coalescing key becomes a KDM undo group ([`kdm_model::FilmSession`]
//! counts a group's first transaction as the one undo step, the rest as none): a few separate
//! `execute` calls of one continuous gesture (a fader drag) still undo on the KDM state as the one
//! step the engine's own history already made them.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::Arc;

use kdm_model::FilmSession;
use kdm_model::kition_kit::kdm::{Origin, UndoScope, Version};
use kdm_model::kition_kit::session::Damage;
use kition_film_project::{Bin, BinEntry, BinId, ItemId, Project};

use crate::{EngineError, Event, Result, Session};

/// The KDM state steps of a history entry the KDM state holds none of, no longer (it keeps fewer
/// steps than the history) or never (it was made later): the entry undoes and redoes from its own
/// snapshot, written to the KDM state as a `system` change ([`Session::step_to_snapshot`]).
pub(crate) const BY_SNAPSHOT: u32 = u32::MAX;

/// The origin of the local person's commands (used when nothing else was set with
/// [`Session::execute_as`]/[`Session::set_origin`]).
pub fn local_person() -> Origin {
    Origin::person("person:local")
}

pub(crate) fn kdm_error(error: impl std::fmt::Display) -> EngineError {
    EngineError::Other(format!("project KDM state: {error}"))
}

fn no_kdm_state() -> EngineError {
    EngineError::Other("no project KDM state yet and none could be made".into())
}

/// Why a call of Undo or Redo takes no step ([`Session::step_in`]).
enum NoStep {
    /// There is none.
    Nothing,
    /// The next one is a comment that cannot be taken back or made again, and why.
    Lost(&'static str),
}

impl Session {
    /// A clean outside reread changes the existing KDM state, without replacing session inputs. The
    /// file wins with all it holds, as when it is opened: its comment threads replace the KDM
    /// state's, and what the next save writes back beside the content is what `fresh` was opened
    /// with. Answers `false`, changing nothing, when the file is not this document any more.
    pub fn reconcile_file(&mut self, fresh: &Session) -> Result<bool> {
        let (Some(file), Some(base)) = (fresh.kdm.as_ref(), fresh.file_base.as_ref()) else { return Ok(false) };
        // Validate the transaction on an isolated KDM state before touching the live histories.
        let snapshot = self.snapshot()?;
        if self.kdm.as_ref().ok_or_else(no_kdm_state)?.kdm_state().doc_id().to_string() != base.doc_id() {
            return Ok(false);
        }
        // A save during playback includes the moving cut. Take that pass off the file
        // as well, so it reaches the history only once, when the person stops.
        let mut project = fresh.project.clone();
        if self.trim_play.dynamic.as_ref().is_some_and(|d| d.offset.0 != 0) {
            let mut saved = fresh.scratch();
            saved.trim_play = self.trim_play.clone();
            if crate::trim::lift(&mut saved).is_some() {
                project = saved.project;
            } else if let Some(id) = self.state.active_sequence {
                // The file may hold part of this pass and another edit on the
                // same track. Replay only from a known starting point.
                for point in &self.state.edit_points {
                    let span = |p: &Project| p.sequence(id)?.find_item(point.clip).map(|(_, clip)| (clip.range(), clip.source_in));
                    if span(&project).is_some() && span(&project) != span(&self.synced) {
                        return Err(EngineError::Other("The file changed at the moving cut. Stop trimming before reading it again.".into()));
                    }
                }
            }
        }
        self.without_trim(|s| {
            let kdm = s.kdm.as_mut().ok_or_else(no_kdm_state)?;
            let mut check = FilmSession::open_snapshot(&snapshot, kdm.blobs()).map_err(kdm_error)?;
            check.reread(&project, file).map_err(kdm_error)?;
            kdm.reread(&project, file).map_err(kdm_error)?;
            s.file_base = Some(base.clone());
            let graphic = s.graphic_layer_owner();
            s.follow_kdm();
            if graphic != s.graphic_layer_owner() {
                s.state.graphic_layers.clear();
            }
            s.saved_revision = s.revision;
            Ok(())
        })?;
        if self.is_dirty() && file.holds(&self.project).unwrap_or(false) {
            self.saved_revision = self.revision;
        }
        Ok(true)
    }

    /// The project's KDM state, if it has made one yet (see [`Session::kdm_resets`]: `None` can
    /// also mean the last one was dropped and the next edit will make a fresh one).
    pub fn kdm(&self) -> Option<&FilmSession> {
        self.kdm.as_ref()
    }

    /// The KDM state that holds the document's id, comment threads and object ids: the project's
    /// ([`Session::kdm`]), else the one it left and the next one goes on from.
    pub fn held_kdm(&self) -> Option<&FilmSession> {
        self.kdm.as_ref().or(self.left_kdm.as_ref())
    }

    /// The comments a copy of `part` of the project has: those on the sequences it holds
    /// ([`kdm_model::Comments::of_part`]).
    pub(crate) fn comments_of_part(&self, part: &Project) -> Result<Option<kdm_model::Comments>> {
        let comments = self.held_kdm().map_or(Ok(None), FilmSession::comments).map_err(kdm_error)?;
        Ok(comments.map(|comments| comments.of_part(&self.project, part)))
    }

    /// A KDM state of `project`: the one the project left, gone on from on a new line of changes
    /// ([`FilmSession::continued`]), else a new document's.
    fn new_kdm(&self, project: &Project) -> kdm_model::kition_kit::session::Result<FilmSession> {
        match &self.left_kdm {
            Some(kdm) => kdm.continued(project),
            None => FilmSession::create(project),
        }
    }

    /// How many times the project left its KDM state because the KDM state refused a write or an
    /// undo (a project it cannot hold, or a bug). The project keeps working, undoing from its own
    /// history snapshots; the next edit makes a fresh KDM state of the same document, with its
    /// comment threads, on a new line of changes: collaborators need its full
    /// [`Session::snapshot`] to join again. Hosts watch this.
    pub fn kdm_resets(&self) -> u64 {
        self.kdm_resets
    }

    /// Drops the KDM state (a future edit makes a fresh one) and forgets any pending diff: for a
    /// command that replaces the whole project outright and wipes the history alongside it
    /// (`file.newProject`, `file.openDemoProject`, opening a file…), so the next edit's KDM state
    /// is baselined on the *new* project, not diffed against whatever the old one last synced.
    /// Such a command is otherwise invisible to [`Session::sync_kdm_after_command`] (it does not
    /// push a history entry to attribute a transaction to), so it must call this itself right
    /// after replacing [`Session::project`].
    pub(crate) fn reset_kdm(&mut self) {
        self.kdm = if self.scratch { None } else { FilmSession::create(&self.project).ok() };
        self.left_kdm = None;
        self.file_base = None;
        self.synced = self.project.clone();
    }

    /// Makes `opened` (a `.kfilm` file's KDM state, `kdm_model::file::open_file`) the project's
    /// KDM state, after [`Session::project`] was set to its project: the file's document, with its
    /// docId and object ids.
    /// A project the checks repaired on open (`repaired`) differs from its KDM state: the KDM state's
    /// own view is what it last saw, so the next write takes the repair in.
    pub(crate) fn adopt_file(&mut self, session: FilmSession, base: kdm_model::file::FileBase, repaired: bool) {
        self.synced = if repaired { Arc::new(session.project().clone()) } else { self.project.clone() };
        self.kdm = Some(session);
        self.left_kdm = None;
        self.file_base = Some(base);
    }

    /// The project as its `.kfilm` file holds it: the KDM state's content, its docId and object ids
    /// (`kdm_model::file::save_file`), with the entries this build does not know of the file it
    /// was opened from. A change not written to the KDM state yet (a live trim gesture) is written
    /// to a copy of it for the save. A project that left its KDM state (one that refused a write) is
    /// saved as the same document, with its comment threads.
    pub fn file_bytes(&self) -> Result<Vec<u8>> {
        let base = self.file_base.as_ref();
        match &self.kdm {
            Some(kdm) if Arc::ptr_eq(&self.synced, &self.project) => kdm_model::file::save_file(kdm, base).map_err(kdm_error),
            Some(kdm) => {
                let mut copy = FilmSession::open_snapshot(&kdm.snapshot().map_err(kdm_error)?, kdm.blobs()).map_err(kdm_error)?;
                copy.record(&Origin::system("save"), &self.project).map_err(kdm_error)?;
                kdm_model::file::save_file(&copy, base).map_err(kdm_error)
            }
            None if self.left_kdm.is_some() => kdm_model::file::save_file(&self.new_kdm(&self.project).map_err(kdm_error)?, base).map_err(kdm_error),
            None => kdm_model::file::encode_project(&self.project).map_err(kdm_error),
        }
    }

    /// Who the running (or next) command acts for: the origin of [`Session::execute_as`], or the
    /// local person.
    pub fn origin(&self) -> Origin {
        self.origin.clone().unwrap_or_else(local_person)
    }

    /// Sets who the following commands act for (`None`: the local person); answers the previous
    /// setting, to put back. For front ends (the headless Kit Protocol) that run commands through
    /// their own entry points under another person's or agent's identity.
    pub fn set_origin(&mut self, origin: Option<Origin>) -> Option<Origin> {
        let previous = std::mem::replace(&mut self.origin, origin);
        self.use_scope(scope_of(&self.origin()));
        previous
    }

    /// Makes `history` the one of `scope` (Kition platform KitModel 1.1 M12a: the person's and
    /// the agents' steps undo separately).
    /// A gesture of the person goes on as the one step it is after a call of an agent's, which
    /// comes between two of its moves: only a change of the agent's ends its open KDM state undo
    /// group, and the next move opens another for the same step
    /// ([`Session::sync_kdm_after_command`]). An agent's ends with its call.
    pub(crate) fn use_scope(&mut self, scope: UndoScope) {
        if self.history_scope != scope {
            if self.history_scope == UndoScope::Agent {
                self.history.merge_key = None;
                if self.grouped == Some(UndoScope::Agent) {
                    self.open_or_close_kdm_group(false);
                }
            }
            std::mem::swap(&mut self.history, &mut self.other_history);
            self.history_scope = scope;
        }
    }

    /// [`Session::undo`] in `scope` (`None`: the caller's, engine rule E14a).
    pub fn undo_in(&mut self, scope: Option<UndoScope>) -> Option<String> {
        self.in_scope(scope, Self::undo)
    }

    /// [`Session::redo`] in `scope` (`None`: the caller's).
    pub fn redo_in(&mut self, scope: Option<UndoScope>) -> Option<String> {
        self.in_scope(scope, Self::redo)
    }

    /// [`Session::undo_in`] (`undo`) or [`Session::redo_in`] for a caller who is told what happened: a
    /// comment that cannot be taken back, or taken again, is an error with that reason
    /// ([`Session::lost_comment`]).
    pub fn step_in(&mut self, scope: Option<UndoScope>, undo: bool) -> Result<Option<String>> {
        let own = scope_of(&self.origin());
        match self.no_step_beside_trim(scope.unwrap_or(own), undo) {
            Some(NoStep::Nothing) => return Ok(None),
            Some(NoStep::Lost(why)) => return Err(EngineError::Other(why.into())),
            None => {}
        }
        if self.exec_depth == 0 {
            // A trim being played becomes the person's step first, as by the command.
            self.settle_trim_playback("edit.undo")?;
        }
        if !self.scratch {
            // What is not written yet is of the caller's scope, whichever is stepped.
            self.flush_kdm();
        }
        self.in_scope(scope, |s| {
            let lost = s.lost_comment(undo);
            let done = if undo { s.undo() } else { s.redo() };
            lost.map_or(Ok(done), |why| Err(EngineError::Other(why.into())))
        })
    }

    /// Why there is nothing of `scope` to undo (`undo`) or to redo while a trim is played: the call then ends no
    /// trim. A trim that has moved the cut is the person's own next step to undo and takes the place of what they
    /// undid; an agent's step comes after it, so no snapshot from before the trim can stand in for that step.
    fn no_step_beside_trim(&mut self, scope: UndoScope, undo: bool) -> Option<NoStep> {
        let moved = self.trim_play.dynamic.as_ref().filter(|_| self.exec_depth == 0)?.offset.0 != 0;
        if moved && scope == UndoScope::Person {
            return (!undo).then_some(NoStep::Nothing);
        }
        self.in_scope(Some(scope), |s| {
            if let Some(why) = s.lost_comment(undo) {
                // The comment leaves the history, so that the next call goes on with the step after it.
                s.can_step(undo);
                return Some(NoStep::Lost(why));
            }
            let (steps, outdated) =
                if undo { (s.history.undo.len(), s.history.outdated_undo) } else { (s.history.redo.len(), s.history.outdated_redo) };
            (!s.holds_top(undo) && (moved || steps <= outdated)).then_some(NoStep::Nothing)
        })
    }

    /// The refusal of `edit.undo` or `edit.redo` called by `caller`, before a trim ends for it
    /// ([`Session::no_step_beside_trim`]).
    pub(crate) fn step_refused(&mut self, id: &str, params: &serde_json::Value, caller: UndoScope) -> Option<EngineError> {
        if self.trim_play.dynamic.is_none() || !matches!(id, "edit.undo" | "edit.redo") {
            return None;
        }
        let scope = match crate::commands::undo_scope(params) {
            Ok(scope) => scope.unwrap_or(caller),
            Err(refused) => return Some(refused),
        };
        let undo = id == "edit.undo";
        let refused = match self.no_step_beside_trim(scope, undo)? {
            NoStep::Nothing => EngineError::Disabled(id.to_owned(), if undo { "nothing to undo" } else { "nothing to redo" }.to_owned()),
            NoStep::Lost(why) => EngineError::Other(why.into()),
        };
        self.log.push(crate::panels::Level::Warning, id, refused.to_string());
        Some(refused)
    }

    fn in_scope<T>(&mut self, scope: Option<UndoScope>, step: impl FnOnce(&mut Self) -> T) -> T {
        let own = scope_of(&self.origin());
        self.use_scope(scope.unwrap_or(own));
        let done = step(self);
        self.use_scope(own);
        done
    }

    /// [`Session::execute`] as `origin` (a person, an agent): the KDM state records the edit as
    /// theirs, and it undoes as that KDM state's own step. A host's edit is no step
    /// (`run_as`).
    pub fn execute_as(&mut self, id: &str, params: serde_json::Value, origin: &Origin) -> Result<serde_json::Value> {
        if let Some(refused) = self.step_refused(id, &params, scope_of(origin)) {
            return Err(refused);
        }
        // Undo and Redo step through the history itself.
        let edits = !matches!(id, "edit.undo" | "edit.redo") && crate::commands::find(id).is_some_and(|spec| spec.journal);
        self.run_as(id, origin, edits, |s| s.execute(id, params))
    }

    /// Runs `run` as one command of `origin` named `label`: the commands it executes are one undo
    /// step and one transaction of the KDM state, and when it fails the project, the history and the
    /// editor's state are as they were before it (nothing of it is published). For a front end
    /// whose one call is several of the engine's commands (an agent's call, which names its objects
    /// by id and writes whole values).
    pub fn execute_grouped_as<T>(&mut self, label: &str, origin: &Origin, run: impl FnOnce(&mut Session) -> Result<T>) -> Result<T> {
        let plays = self.exec_depth == 0 && self.trim_play.dynamic.is_some();
        self.run_as(label, origin, true, |s| {
            // `run_as` made the person's trim a step already for an agent or a host.
            let settled = plays && s.trim_play.dynamic.is_none();
            s.trim_play.settled |= settled;
            let result = s.execute_grouped(label, run);
            s.trim_play.settled &= !settled;
            result
        })
    }

    fn execute_grouped<T>(&mut self, label: &str, run: impl FnOnce(&mut Session) -> Result<T>) -> Result<T> {
        let outermost = self.exec_depth == 0;
        let history_before = (outermost && !self.scratch).then(|| self.history.mark());
        // The commands inside a group skip the usual playback check. Settle the
        // person's trim before the group can switch tabs or start a separate edit.
        let looping = outermost && self.trim_play.around.is_some();
        let (project, sequence, edits) = (self.project.clone(), self.state.active_sequence, self.state.edit_points.clone());
        let playing = if outermost && self.trim_play.dynamic.is_some() {
            let playing = (self.history.clone(), self.trim_play.clone(), self.state.trim_shift);
            self.settle_trim_playback(label)?;
            self.trim_play.settled = true;
            Some(playing)
        } else {
            None
        };
        self.exec_depth += 1;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| crate::graphic_presets::grouped_edit(self, label, run)))
            .unwrap_or_else(|_| Err(EngineError::Other(format!("internal error in `{label}`; the command did not complete"))));
        self.exec_depth -= 1;
        let same = Arc::ptr_eq(&project, &self.project) && sequence == self.state.active_sequence;
        if outermost {
            self.trim_play.settled = false;
        }
        if let Some(playing) = playing
            && same
            && edits == self.state.edit_points
        {
            (self.history, self.trim_play, self.state.trim_shift) = playing;
        } else if looping && !same {
            self.trim_play.around = None;
        }
        if outermost && let Some(history_before) = history_before {
            self.sync_kdm_after_command(history_before);
        }
        self.sync_persistence();
        self.previews.live.publish_project(self.project.clone());
        result
    }

    /// Runs the command `id` as `origin`. What it changes when it is one that `edits` is a step of
    /// the origin's undo scope; an origin without one, a host (`system`) or an import, makes no step
    /// (Kition platform KitModel 1.1 M12a): the person's steps, done and undone, are afterwards the
    /// ones they were, and taking them back on the KDM state keeps the change. A project the KDM
    /// state cannot hold is undone from its own snapshots, which would drop the change, so there it
    /// is a step like any other; and a command that opened another project leaves that one's history.
    fn run_as<T>(&mut self, id: &str, origin: &Origin, edits: bool, run: impl FnOnce(&mut Session) -> Result<T>) -> Result<T> {
        let (scope, outermost) = (UndoScope::of(origin.kind), self.exec_depth == 0 && !self.scratch);
        if scope == Some(UndoScope::Agent) && outermost && self.trim_play.dynamic.is_some() {
            if edits {
                let playing = (self.history.clone(), self.trim_play.clone(), self.state.trim_shift);
                self.settle_trim_playback(id)?;
                return self.run_over_trim(origin, playing, run);
            }
            if matches!(id, "edit.undo" | "edit.redo") {
                // It comes after the trim, which is no step of the agent's.
                self.settle_trim_playback(id)?;
                self.flush_kdm();
            }
        }
        if !(edits && scope.is_none() && outermost) {
            let previous = self.set_origin(Some(origin.clone()));
            let result = run(self);
            self.set_origin(previous);
            return result;
        }
        if self.trim_play.dynamic.is_some() && matches!(id, "trim.shuttleStop" | "trim.playAround") {
            // They end the trim, which is the step of the person who plays it.
            return run(self);
        }
        if self.trim_play.active() {
            let playing = (self.history.clone(), self.trim_play.clone(), self.state.trim_shift);
            let plays = |trim: &crate::trim::TrimPlayback| (trim.dynamic.is_some(), trim.around.is_some());
            // The controls of the playback itself go on with it: nothing is settled for them.
            if self.settle_trim_playback(id).is_ok() && plays(&self.trim_play) != plays(&playing.1) {
                return self.run_over_trim(origin, playing, run);
            }
        }
        self.run_stepless(origin, run)
    }

    /// A host's or an agent's call while the person plays a trim, committed for it (`playing`: the
    /// person's history, the trim and its counters from before). A call that leaves the project and
    /// the edit points as they are, a read or one that is refused, leaves the trim playing and the
    /// steps, done and undone, as they were; one that changes them comes after the trim, which is
    /// then the person's step.
    fn run_over_trim<T>(
        &mut self,
        origin: &Origin,
        playing: (crate::History, crate::trim::TrimPlayback, crate::trim::TrimShift),
        run: impl FnOnce(&mut Session) -> Result<T>,
    ) -> Result<T> {
        let (project, settled) = (self.project.clone(), self.history.clone());
        let (epoch, sequence, edits) = (self.epoch, self.state.active_sequence, self.state.edit_points.clone());
        let previous = self.set_origin(Some(origin.clone()));
        let mark = self.history.mark();
        self.history.merge_key = None;
        // As inside another command: nothing is written before it is known what the call does.
        self.exec_depth += 1;
        let result = run(self);
        self.exec_depth -= 1;
        if self.epoch != epoch {
            self.sync_kdm_after_command(mark);
            self.set_origin(previous);
            return result;
        }
        self.set_origin(previous);
        if Arc::ptr_eq(&project, &self.project) && self.state.active_sequence == sequence && self.state.edit_points == edits {
            (self.history, self.trim_play, self.state.trim_shift) = playing;
            return result;
        }
        let after = std::mem::replace(&mut self.project, project);
        let ran = std::mem::replace(&mut self.history, settled);
        if UndoScope::of(origin.kind).is_some() {
            // The trim is written as the person's, then what the call did as its own scope's step.
            self.flush_kdm();
            let previous = self.set_origin(Some(origin.clone()));
            self.project = after;
            self.sync_kdm_after_command(mark);
            self.set_origin(previous);
            return result;
        }
        self.run_stepless(origin, |s| {
            let before = s.history.mark();
            (s.project, s.history) = (after, ran);
            s.sync_kdm_after_command(before);
            result
        })
    }

    /// [`Session::run_as`] for an origin without an undo scope.
    fn run_stepless<T>(&mut self, origin: &Origin, run: impl FnOnce(&mut Session) -> Result<T>) -> Result<T> {
        if self.trim_play.dynamic.is_none() {
            // What the person did and is not written yet is theirs, and written first.
            self.flush_kdm();
            self.ensure_kdm_baseline();
        }
        let previous = self.set_origin(Some(origin.clone()));
        let kept = self.kdm.is_some().then(|| (self.history.clone(), self.project.clone(), self.kdm_resets, self.epoch));
        if kept.is_some() {
            // Nor does it join the gesture the person is in.
            self.history.merge_key = None;
        }
        let result = run(self);
        if let Some((history, project, resets, epoch)) = kept
            && (resets, epoch) == (self.kdm_resets, self.epoch)
        {
            self.history = history;
            if !Arc::ptr_eq(&project, &self.project) {
                // The steps' snapshots lack this change ([`Session::can_step`]).
                self.history.outdate();
                self.history.merge_key = None;
                self.open_or_close_kdm_group(false);
            }
        }
        self.set_origin(previous);
        result
    }

    /// The KDM state, made now from the current project if there is none yet (for a host that asks
    /// for [`Session::version`]/[`Session::snapshot`]/etc. before any edit), with everything written
    /// to it but the trim a person plays: that is written once, as their step, when it ends. A half
    /// of it written before would be no part of that step's undo.
    pub fn ensure_kdm(&mut self) -> Option<&mut FilmSession> {
        self.flush_but_trim();
        self.ensure_kdm_baseline();
        self.kdm.as_mut()
    }

    /// [`Session::flush_kdm`] unless a trim is being played ([`Session::ensure_kdm`]).
    pub(crate) fn flush_but_trim(&mut self) {
        if self.trim_play.dynamic.is_none() {
            self.flush_kdm();
        }
    }

    /// The text of every LUT the KDM state references, encoded for a peer's [`Session::add_blobs`].
    pub fn blobs(&mut self) -> Result<Vec<u8>> {
        Ok(kdm_model::encode_blobs(&self.ensure_kdm().ok_or_else(no_kdm_state)?.blobs()))
    }

    /// Keeps a peer's blobs ([`Session::blobs`]) for the changes and snapshots that reference
    /// them: hand them over before [`Session::import_changes`] or [`Session::open_snapshot`].
    pub fn add_blobs(&mut self, bytes: &[u8]) -> Result<()> {
        let blobs = kdm_model::decode_blobs(bytes).map_err(kdm_error)?;
        if let Some(kdm) = self.kdm.as_mut() {
            kdm.add_blobs(&blobs);
        }
        self.peer_blobs.0.extend(blobs.0);
        Ok(())
    }

    /// The hashes of the assets the project names (the text of its LUTs, `kition-asset:<sha256>`
    /// in the KDM state), sorted.
    pub fn assets(&self) -> Vec<String> {
        self.kdm.as_ref().map(FilmSession::assets).unwrap_or_default()
    }

    /// The bytes of the asset `hash`, when the session holds them.
    pub fn asset_bytes(&self, hash: &str) -> Option<Vec<u8>> {
        let kdm = self.kdm.as_ref()?;
        kdm.blob_source().get(hash).map(|bytes| bytes.to_vec())
    }

    /// The hashes of the assets the project names whose bytes this session was not given (a LUT a
    /// collaborator imported, a project opened from a KDM state): the editor reads them from the
    /// host's store and hands them over ([`Session::add_asset`]).
    pub fn wanted_assets(&self) -> Vec<String> {
        self.kdm.as_ref().map(FilmSession::wanted_assets).unwrap_or_default()
    }

    /// Gives the project an asset's bytes, read from the host's store; not an edit (no history
    /// step, no change). Answers whether the project changed (it was waiting for them). Bytes that
    /// do not hash to `hash` are refused.
    pub fn add_asset(&mut self, hash: &str, bytes: &[u8]) -> Result<bool> {
        self.without_trim(|s| s.keep_asset(hash, bytes))
    }

    fn keep_asset(&mut self, hash: &str, bytes: &[u8]) -> Result<bool> {
        self.flush_kdm();
        let kdm = self.kdm.as_mut().ok_or_else(no_kdm_state)?;
        if !kdm.add_asset(hash, bytes).map_err(kdm_error)? {
            return Ok(false);
        }
        let project = arranged_view(kdm, self.project.next_id, &self.project, None);
        self.project = project.clone();
        self.synced = project;
        // The steps' snapshots lack the text.
        self.history.outdate();
        self.other_history.outdate();
        self.fix_state();
        self.bump();
        Ok(true)
    }

    /// Runs `run`, which writes to the KDM state itself or takes the project from it, without the
    /// trim a person plays ([`Session::ensure_kdm`]): it is taken off for that and goes on upon what
    /// `run` leaves, also when that failed, still the one step it will be.
    fn without_trim<T>(&mut self, run: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        let playing = crate::trim::lift(self);
        if playing.is_none() && self.trim_play.dynamic.is_some() {
            return Err(EngineError::Other("The trimmed clips changed during playback. Check them before continuing.".into()));
        }
        let result = run(self);
        if let Some(playing) = playing {
            crate::trim::put_back(self, playing)?;
        }
        result
    }

    /// The KDM state's version (its own actor's and every peer's it has merged).
    pub fn version(&mut self) -> Result<Version> {
        Ok(self.ensure_kdm().ok_or_else(no_kdm_state)?.version())
    }

    /// The KDM state as a snapshot, for a peer to [`Session::open_snapshot`].
    pub fn snapshot(&mut self) -> Result<Vec<u8>> {
        self.ensure_kdm().ok_or_else(no_kdm_state)?.snapshot().map_err(kdm_error)
    }

    /// SHA-256 of the replicated state: equal on KDM states that converged.
    pub fn state_hash(&mut self) -> Result<String> {
        self.ensure_kdm().ok_or_else(no_kdm_state)?.state_hash().map_err(kdm_error)
    }

    /// The KDM state's changes since `since` (`Version::empty()` for all of them).
    pub fn export_changes(&mut self, since: &Version) -> Result<Vec<u8>> {
        self.ensure_kdm().ok_or_else(no_kdm_state)?.export_changes(since).map_err(kdm_error)
    }

    /// Imports a collaborator's (or stored) changes into the KDM state. The project follows;
    /// anything local not written yet is flushed first, so nothing of it is lost. An import that
    /// fails after its changes landed (the repair step after the merge refused) still follows the
    /// KDM state when the view loaded from it, so the next local edit does not write the
    /// collaborator's changes back out; when even the view could not be loaded, the project
    /// leaves the KDM state ([`Session::kdm_resets`]) rather than diff against one it no longer
    /// matches.
    ///
    /// The changes follow the state without the trim a person plays, which goes on upon them.
    pub fn import_changes(&mut self, bytes: &[u8]) -> Result<Damage> {
        self.without_trim(|s| s.import_written(bytes))
    }

    fn import_written(&mut self, bytes: &[u8]) -> Result<Damage> {
        self.flush_kdm();
        let kdm = self.ensure_kdm().ok_or_else(no_kdm_state)?;
        let before = kdm.version();
        match kdm.import_changes(bytes) {
            Ok(damage) => {
                if damage != Damage::None {
                    // A gesture of the person goes on after it, still the one step it is.
                    let gesture = self.history.merge_key.take();
                    self.follow_kdm();
                    self.history.merge_key = gesture;
                }
                Ok(damage)
            }
            Err(error) => {
                if kdm.version() != before {
                    if kdm.view_loaded() {
                        self.follow_kdm();
                    } else {
                        self.detach_kdm();
                    }
                }
                Err(kdm_error(error))
            }
        }
    }

    /// Opens another KDM state's snapshot (or a full change export) as this session's project: a
    /// fresh KDM identity, with the project the KDM state holds and a clean history (undo starts
    /// empty; the KDM state's own undo/redo is rebuilt fresh from a snapshot too, so there is
    /// nothing stale to undo into). [`Session::state`] resets to its usual defaults: the person's
    /// view (open sequences, timeline zoom…) is their view state, which the editor restores
    /// separately with [`Session::restore_project_view`].
    pub fn open_snapshot(&mut self, bytes: &[u8]) -> Result<()> {
        let kdm = FilmSession::open_snapshot(bytes, self.peer_blobs.clone()).map_err(kdm_error)?;
        let project = view_of(&kdm, self.project.next_id);
        self.project = project.clone();
        self.synced = project;
        self.kdm = Some(kdm);
        self.left_kdm = None;
        self.file_base = None;
        self.kdm_resets = 0;
        self.origin = None;
        self.history = crate::History { limit: self.history.limit, ..Default::default() };
        self.other_history = self.history.clone();
        self.history_scope = UndoScope::Person;
        self.trim_play = Default::default();
        self.state = crate::EditorState { snapping: true, linked_selection: true, ..Default::default() };
        self.fix_state();
        self.revision += 1;
        // A freshly opened KDM state is clean, the same as a freshly opened file
        // (`install_project`'s own `clean` case): nothing needs saving until an edit changes it.
        self.saved_revision = self.revision;
        self.events.push(Event::ProjectChanged { revision: self.revision });
        Ok(())
    }

    /// [`Session::open_snapshot`] for the `.kfilm` `kition_film_bytes`, opened on its first
    /// sequence (a file keeps no view; the editor restores the person's view state after). For a
    /// host that keeps a document's KDM state (with its history) apart from its saved project
    /// file. The stored KDM state must be the file's document (the docId the file names); the host
    /// vouches that the two were saved together, but the file is what the person saved: when the
    /// KDM state does not hold the file's content (compared id-blind, [`FilmSession::holds`]) the
    /// file wins — its content is recorded onto the KDM state as one `import` transaction (not an
    /// undo step), keeping the document's identity, so collaborators get it as ordinary changes.
    /// A file that does not open, or a KDM state of another document, is an error (the host opens
    /// the file plainly).
    ///
    /// A `.kfilm` holds its comments, and the file wins: its comment threads replace the
    /// KDM state's ([`Session::open_with_kdm_state_keeping`] with `file_unchanged` false).
    pub fn open_with_kdm_state(&mut self, kition_film_bytes: &[u8], snapshot: &[u8]) -> Result<()> {
        self.open_with_kdm_state_keeping(kition_film_bytes, snapshot, false)
    }

    /// [`Session::open_with_kdm_state`] told whether the file is unchanged since the KDM state was
    /// stored (the frame's `fileUnchanged`: the file's stamp is the stored KDM state's). When it is,
    /// the KDM state's comments stay, a commenter's among them (they live in the KDM state alone: a
    /// read-only document's file is never written). When it is not, the file's comment threads
    /// replace the KDM state's (the file, changed elsewhere, wins).
    pub fn open_with_kdm_state_keeping(&mut self, kition_film_bytes: &[u8], snapshot: &[u8], file_unchanged: bool) -> Result<()> {
        let opened = kdm_model::file::open_file(kition_film_bytes).map_err(|error| EngineError::Other(error.to_string()))?;
        let doc_id = opened.base.doc_id().to_owned();
        self.open_snapshot(snapshot)?;
        let kdm = self.kdm.as_mut().ok_or_else(no_kdm_state)?;
        if kdm.kdm_state().doc_id().to_string() != doc_id {
            return Err(EngineError::Other(format!("the stored KDM state is not of the document {doc_id} the file names")));
        }
        self.file_base = Some(opened.base);
        let held = kdm.holds(&opened.project).map_err(kdm_error)?;
        if !held {
            kdm.replace(&Origin::system("import"), &opened.project).map_err(kdm_error)?;
        }
        if !file_unchanged {
            kdm.take_comments(&opened.session).map_err(kdm_error)?;
        }
        if held {
            self.open_first_sequence();
            return Ok(());
        }
        let project = Arc::new(opened.project);
        self.project = project.clone();
        self.synced = project;
        self.fix_state();
        self.open_first_sequence();
        self.revision += 1;
        self.saved_revision = self.revision;
        self.events.push(Event::ProjectChanged { revision: self.revision });
        Ok(())
    }

    /// Writes whatever the project changed since [`Session::synced`] as one transaction (lazily
    /// making the KDM state if there is none yet), for callers (the KDM state passthroughs above, and
    /// `file.saveAs`'s rename, which bypasses the undo history: "not an edit") that need the
    /// KDM state current before reading or writing it directly, outside of [`Session::execute`]'s
    /// own per-command flush. Without this, such a change would vanish the moment
    /// [`Session::step_kdm`] next replaces the project wholesale with the KDM state's own
    /// reconstruction (an undo/redo with nothing in between), instead of surviving folded
    /// (best-effort, uncounted as its own step) into whichever edit is on top of the undo stack.
    pub(crate) fn flush_kdm(&mut self) {
        if Arc::ptr_eq(&self.synced, &self.project) {
            return;
        }
        self.open_or_close_kdm_group(false);
        let origin = self.origin();
        let after = self.project.clone();
        self.record_in_top_step(&origin, &after);
    }

    /// After [`Session::execute`] runs one top-level command (or [`Session::poll_persistence`]
    /// applies a background job's result outside any command): replicates what it changed as one
    /// transaction per new history entry it pushed (normally exactly one), found by
    /// [`crate::History`]'s push counters rather than the stack's length (at the limit a push
    /// drops the oldest entry, leaving the length unchanged). A change that pushed no entry of its
    /// own is added to the top entry, unless it is a live trim-mode gesture not committed to an
    /// entry yet (deferred to its commit). `before` is where the history stood before.
    pub(crate) fn sync_kdm_after_command(&mut self, before: crate::HistoryMark) {
        if Arc::ptr_eq(&self.synced, &self.project) {
            return;
        }
        let origin = self.origin();
        let merging = self.history.merge_key.is_some();
        let pushed = self.history.pushed_since(before);
        if pushed.is_empty() {
            if self.trim_play.dynamic.is_some() {
                // The trim a person plays is written when it ends, as one step of its own.
                return;
            }
            // Whether this is a continuation of the open coalescing group (left open by the
            // group's first call, below) is asked of the KDM state's own group, not of
            // `self.history.merge_key`: a command that ends the group itself (clearing the key
            // before returning, so the *next*, unrelated edit does not join it — multicam's
            // `record_stop`, among others) is still that same group's own last transaction, due
            // now, not a live gesture deferred to a commit that will never come.
            //
            // Anything else is added to the top entry: a command that pushes and pops
            // again to fold its edit into the entry below (Edit Text's typing, a graphics
            // preset export's bookkeeping) — deferring it would hand it to the next, unrelated command,
            // whose undo would then take it back too.
            if !(self.kdm.as_ref().is_some_and(FilmSession::group_open) && self.grouped == Some(self.history_scope)) {
                if self.trim_play.active() {
                    return;
                }
                // A gesture whose group ended under it (an agent's call, a collaborator's change).
                self.open_or_close_kdm_group(merging);
            }
            let after = self.project.clone();
            self.record_in_top_step(&origin, &after);
            return;
        }
        let end = pushed.end;
        for i in pushed {
            let after = self.history.undo.get(i + 1).map(|e| e.1.clone()).unwrap_or_else(|| self.project.clone());
            if Arc::ptr_eq(&self.synced, &after) {
                continue;
            }
            let is_last = i + 1 == end;
            // The KDM state must exist before deciding the group: `begin_undo_group`'s first call
            // on a lazily-made KDM state would otherwise be silently skipped (no KDM state yet to
            // hold it), and `record_kdm`'s own lazy creation runs too late for that decision.
            self.ensure_kdm_baseline();
            self.open_or_close_kdm_group(is_last && merging);
            let bins = changed_bins(&self.synced, &after);
            let steps = self.record_kdm(&origin, &after);
            if let Some(e) = self.history.undo.get_mut(i) {
                (e.2, e.3) = (steps, bins);
            }
        }
    }

    /// [`Session::record_kdm`] of a change that belongs to the history's top step.
    fn record_in_top_step(&mut self, origin: &Origin, after: &Arc<Project>) {
        let bins = changed_bins(&self.synced, after);
        let steps = self.record_kdm(origin, after);
        if let Some(top) = self.history.undo.last_mut() {
            top.2 = top.2.saturating_add(steps);
            top.3.extend(bins);
        }
    }

    /// Makes the KDM state now, baselined on [`Session::synced`], if there is none yet. A no-op
    /// once one exists; a creation failure just leaves it `None` (the caller's own write attempt
    /// will report/handle that).
    fn ensure_kdm_baseline(&mut self) {
        if self.kdm.is_none()
            && let Ok(kdm) = self.new_kdm(&self.synced)
        {
            self.kdm = Some(kdm);
            self.left_kdm = None;
        }
    }

    /// Ends the gesture under way: what follows is no part of its step.
    pub(crate) fn end_gesture(&mut self) {
        self.history.merge_key = None;
        self.open_or_close_kdm_group(false);
    }

    /// Begins a fresh coalescing undo group (ending any open one) when `open_new`, else just ends
    /// whatever is open. A no-op before the KDM state exists: its first transaction needs no group
    /// either way.
    fn open_or_close_kdm_group(&mut self, open_new: bool) {
        self.grouped = open_new.then_some(self.history_scope);
        let Some(kdm) = self.kdm.as_mut() else { return };
        if open_new {
            let _ = kdm.begin_undo_group();
        } else {
            kdm.end_undo_group();
        }
    }

    /// Writes `after` as one transaction on top of the KDM state (made now, baselined on
    /// [`Session::synced`], if there is none), and answers the undo steps that took. A refused
    /// write or creation leaves the project exactly as it is and drops the KDM state
    /// ([`Session::detach_kdm`]); the diff is not lost, it is simply not replicated this time
    /// (the next edit's fresh KDM state is baselined on the project as it is by then, which already
    /// holds it).
    ///
    /// The change is this scope's own: the other scope's steps were made before it
    /// ([`crate::History::outdate`]).
    fn record_kdm(&mut self, origin: &Origin, after: &Arc<Project>) -> u32 {
        self.other_history.outdate();
        self.ensure_kdm_baseline();
        let Some(kdm) = self.kdm.as_mut() else {
            self.synced = after.clone();
            return BY_SNAPSHOT;
        };
        match kdm.record(origin, after) {
            Ok(steps) => {
                self.synced = after.clone();
                steps
            }
            Err(_) => {
                self.detach_kdm();
                BY_SNAPSHOT
            }
        }
    }

    /// The KDM state refused the project: leave it (see [`Session::kdm_resets`]). The document stays
    /// the same: the next KDM state goes on from this one ([`Session::new_kdm`]).
    ///
    /// Every history step goes by its own snapshot from here on: the KDM state undo steps it counted
    /// were the dropped KDM state's, and a fresh one never holds them (undoing them on it would undo
    /// its own unrelated steps instead).
    fn detach_kdm(&mut self) {
        self.left_kdm = self.kdm.take().or(self.left_kdm.take());
        self.kdm_resets += 1;
        self.synced = self.project.clone();
        for history in [&mut self.history, &mut self.other_history] {
            for entry in history.undo.iter_mut().chain(history.redo.iter_mut()) {
                entry.2 = BY_SNAPSHOT;
            }
        }
    }

    /// Whether the KDM state holds the history's step on top, to take back (`undo`) or to take again.
    fn holds_top(&self, undo: bool) -> bool {
        let Some(entry) = (if undo { self.history.undo.last() } else { self.history.redo.last() }) else { return false };
        let steps = usize::try_from(entry.2).unwrap_or(usize::MAX);
        self.kdm.as_ref().is_some_and(|kdm| steps <= kdm.steps_held(self.history_scope, undo))
    }

    /// Why the history's step on top cannot be taken back (`undo`) or taken again when it is a
    /// comment's and the KDM state does not hold it. Comments are in the KDM state alone: the step's
    /// own snapshot is the project with nothing of the comment in it.
    fn lost_comment(&self, undo: bool) -> Option<&'static str> {
        let entry = if undo { self.history.undo.last() } else { self.history.redo.last() }?;
        if entry.0 != crate::comments::STEP || self.holds_top(undo) {
            return None;
        }
        Some(if undo && self.undo_goes_on() {
            "the next step to undo was a comment, and too many steps were made since to take it back: delete or edit the comment itself. Undo goes on with the step before it"
        } else if undo {
            "the next step to undo is a comment, and too many steps were made since to take it back: delete or edit the comment itself"
        } else {
            "the next step to redo was a comment, and it can no longer be made again: write the comment itself. Redo goes on with the step after it"
        })
    }

    /// Whether the steps under the one on top can still be taken back, by their own snapshots.
    fn undo_goes_on(&self) -> bool {
        self.history.undo.len() > self.history.outdated_undo.saturating_add(1)
    }

    /// Whether the history's step on top can be taken back (`undo`) or taken again. One the KDM
    /// state does not hold goes by its own snapshot, and going back to a snapshot from before the
    /// other scope's, a host's or a collaborator's change would take that change too: then this step
    /// and the ones beyond it leave the history. A comment has no snapshot to go by
    /// ([`Session::lost_comment`]): it leaves the history, so that the edits before it can still be
    /// taken back, or those after it made again. The undo of one with nothing under it to go on with
    /// stays where it is.
    pub(crate) fn can_step(&mut self, undo: bool) -> bool {
        if self.holds_top(undo) {
            return true;
        }
        if self.lost_comment(undo).is_some() {
            if !undo {
                self.history.redo.pop();
            } else if self.undo_goes_on() {
                self.history.undo.pop();
            }
            self.history.count_outdated();
            return false;
        }
        let (stack, outdated) =
            if undo { (&mut self.history.undo, &mut self.history.outdated_undo) } else { (&mut self.history.redo, &mut self.history.outdated_redo) };
        if stack.len() > *outdated {
            return true;
        }
        stack.clear();
        *outdated = 0;
        false
    }

    /// The project is a history entry's own snapshot, for a step the KDM state does not hold: it is
    /// written to the KDM state as a `system` change, no undo step of anyone's, and the document
    /// stays in it. The scope's other steps go by their snapshots from here on: this change is none
    /// of theirs, so the KDM state's steps under and over it no longer lead to their snapshots.
    fn step_to_snapshot(&mut self) {
        for entry in self.history.undo.iter_mut().chain(self.history.redo.iter_mut()) {
            entry.2 = BY_SNAPSHOT;
        }
        self.open_or_close_kdm_group(false);
        let after = self.project.clone();
        self.record_kdm(&Origin::system("undo"), &after);
    }

    /// Undoes (or redoes) `steps` KDM state transactions and makes the result (merged with any
    /// collaborator's edits that arrived since) the project, in place of the engine's own
    /// snapshot [`Session::undo`]/[`Session::redo`] already set it to. No KDM state at all leaves
    /// that snapshot as the project, exactly as before KDM. With a KDM state, `steps == 0` is a
    /// step the KDM state holds nothing of to undo (one that changed nothing the KDM state keeps):
    /// the project is the KDM state's current view, not the snapshot — which predates any
    /// collaborator's edits imported since, and would silently drop them from this project while the
    /// KDM state keeps them. A KDM state that refuses mid-way resets it.
    ///
    /// The engine's history stays in step with the KDM state's by what each KDM state call took off
    /// its stack ([`kdm_model::kition_kit::kdm::UndoOutcome`]): a KDM state step with nothing left
    /// to change (its objects deleted since, by an agent or an import) is passed over, and the
    /// call goes on to the step below it, which belongs to the history entry below this one. Such
    /// entries leave the history with this one ([`take_steps_below`]): the KDM state brings them
    /// back together, as the one step this entry now counts on the other stack. An entry whose steps
    /// the KDM state does not hold (it keeps fewer steps than the engine) goes by its own snapshot
    /// ([`Session::step_to_snapshot`]).
    ///
    /// `floor` is the project's `next_id` before the step: the KDM state's own reconstruction never
    /// lowers it (see [`view_of`]). `now` is the project before the step when somebody else changed
    /// it after the step was made: a bin that is not one of `bins`, the ones the step changed, stays
    /// as it is there.
    pub(crate) fn step_kdm(&mut self, steps: u32, undo: bool, floor: u64, now: Option<Arc<Project>>, bins: &BTreeSet<BinId>) {
        self.other_history.outdate();
        let now = now.as_deref().map(|now| (now, bins));
        if steps == 0 {
            if let Some(kdm) = self.kdm.as_ref() {
                self.project = arranged_view(kdm, floor, &self.project, now);
            }
            self.synced = self.project.clone();
            return;
        }
        let Some(kdm) = self.kdm.as_mut() else {
            self.synced = self.project.clone();
            return;
        };
        let scope = self.history_scope;
        let mut owed = usize::try_from(steps).unwrap_or(usize::MAX);
        if owed > kdm.steps_held(scope, undo) {
            if self.project.next_id < floor {
                Arc::make_mut(&mut self.project).next_id = floor;
            }
            self.step_to_snapshot();
            return;
        }
        let mut made = 0u32;
        let mut beyond = 0usize;
        while owed > 0 {
            let outcome = match if undo { kdm.undo_in(scope) } else { kdm.redo_in(scope) } {
                Ok((outcome, _)) => outcome,
                Err(_) => {
                    self.detach_kdm();
                    return;
                }
            };
            let took = outcome.steps();
            if took == 0 {
                // It holds fewer steps than it said: as a refused step.
                self.detach_kdm();
                return;
            }
            made = made.saturating_add(u32::from(outcome.is_done()));
            beyond = took.saturating_sub(owed);
            owed = owed.saturating_sub(took);
        }
        let (moved, below) = if undo { (&mut self.history.redo, &mut self.history.undo) } else { (&mut self.history.undo, &mut self.history.redo) };
        if let Some(entry) = moved.last_mut() {
            entry.2 = made;
        }
        take_steps_below(below, beyond);
        self.history.count_outdated();
        // The project is the history entry's snapshot here: its bins keep their order.
        self.project = arranged_view(kdm, floor, &self.project, now);
        self.synced = self.project.clone();
    }

    /// Takes a draft's changes (made on a KDM state forked from this one, `mergeChanges`) into the
    /// project as one undo step in the scope the KDM state recorded it in (the person's, also for
    /// an agent's draft; none for a `system` or `import` origin, KitModel M12a), as a command's
    /// edit is: changes not written yet are written first, the project and the person's state
    /// follow the KDM state, and one undo takes the whole draft back. Answers that scope and the
    /// damage. Add the draft's blobs first ([`Session::add_blobs`]). A refused merge changes
    /// nothing, and so does a merge the model's repair takes back entirely (a draft that only
    /// moves an item into a bin while the person deleted the item): the KDM state records no step,
    /// answers no scope, and the history gets no entry, so the person's next Undo is their own
    /// last step.
    ///
    /// Nothing the engine writes follows a merge: the model's repair (lengths, numbering, dangling
    /// entries) runs inside the merge's step, the id counter is the session's and never replicated,
    /// and the person's state ([`Session::fix_state`]) is not replicated either.
    pub fn merge_draft(&mut self, bytes: &[u8], origin: &Origin) -> Result<(Option<UndoScope>, Damage)> {
        self.without_trim(|s| s.take_in("Merge Draft", |kdm| kdm.merge_changes(bytes, origin)))
    }

    /// Writes the state a snapshot holds (a checkpoint of this project, `kdm_state/restore`) over
    /// the project by object id, as one undo step of `origin`'s scope, taken in as a merged draft
    /// is ([`Session::merge_draft`]). Nothing changes when the states are equal, nor when the
    /// model's repair takes back all the restore wrote: the KDM state then answers no damage and
    /// records no step, and the history gets no entry. Another document's snapshot is refused.
    /// Add the blobs it references first.
    pub fn restore_version(&mut self, snapshot: &[u8], origin: &Origin) -> Result<Damage> {
        self.without_trim(|s| {
            s.take_in("Restore Version", |kdm| {
                // The restore answers only its damage: `Damage::None` is a restore that wrote nothing
                // (no change, no step); any other is one step of `origin`'s scope (none for a `system`
                // or `import` origin).
                kdm.restore_state(snapshot, origin).map(|damage| (if damage == Damage::None { None } else { UndoScope::of(origin.kind) }, damage))
            })
        })
        .map(|(_, damage)| damage)
    }

    /// One transaction `write` makes on the KDM state, taken into the project as a command's step:
    /// the project follows the KDM state, and the history of the scope `write` answers (none for a
    /// `system` or `import` origin, none for a write that changed nothing) gets an entry worth the
    /// one KDM state undo step. A refused write changes nothing; one that failed after its
    /// transaction landed leaves the KDM state.
    fn take_in(
        &mut self,
        label: &str,
        write: impl FnOnce(&mut FilmSession) -> kdm_model::kition_kit::session::Result<(Option<UndoScope>, Damage)>,
    ) -> Result<(Option<UndoScope>, Damage)> {
        self.flush_kdm();
        let kdm = self.ensure_kdm().ok_or_else(no_kdm_state)?;
        kdm.end_undo_group();
        let before = kdm.version();
        let result = write(&mut *kdm);
        let changed = kdm.version() != before;
        match &result {
            // A step the KDM state recorded (the scope it answers) is one entry of that scope's
            // history; a write it recorded no step for (a `system` origin) still moves the
            // project, and one that changed nothing does neither.
            Ok((scope, _)) if changed || scope.is_some() => {
                let previous = self.project.clone();
                let outdated = self.history_of(*scope).map(|history| history.outdated_undo);
                self.follow_kdm();
                let bins = changed_bins(&previous, &self.project);
                if let Some(history) = self.history_of(*scope) {
                    // The step is this history's own: the ones under it still lead up to it.
                    history.outdated_undo = outdated.unwrap_or_default();
                    history.push((label.to_owned(), previous, 1));
                    if let Some(step) = history.undo.last_mut() {
                        step.3 = bins;
                    }
                }
            }
            Err(_) if changed => {
                if kdm.view_loaded() {
                    self.follow_kdm();
                } else {
                    self.detach_kdm();
                }
            }
            _ => {}
        }
        result.map_err(kdm_error)
    }

    /// The history of `scope`'s steps.
    fn history_of(&mut self, scope: Option<UndoScope>) -> Option<&mut crate::History> {
        Some(if scope? == self.history_scope { &mut self.history } else { &mut self.other_history })
    }

    /// After an import: the project follows the KDM state, and per-person state that named
    /// something an import removed (a selected clip, the active sequence) moves on, as
    /// [`Session::fix_state`] already does for undo/redo.
    fn follow_kdm(&mut self) {
        let Some(kdm) = self.kdm.as_ref() else { return };
        let project = arranged_view(kdm, self.project.next_id, &self.project, None);
        self.project = project.clone();
        self.synced = project;
        self.history.outdate();
        self.other_history.outdate();
        self.history.merge_key = None;
        let sequence = self.state.active_sequence;
        self.fix_state();
        if self.state.active_sequence != sequence {
            self.trim_play.around = None;
        }
        self.bump();
    }
}

/// The KDM state's view as the session's project, with a `next_id` never below `floor` (the
/// session's own counter before it took the view). The KDM state's reconstruction counts only the
/// ids the KDM state still holds (`kdm_model`'s `next_id_hint`), but an id this session handed out
/// may live on where the KDM state cannot see it — in an undo or redo step the reload replaced —
/// and must never be handed out again.
fn view_of(kdm: &FilmSession, floor: u64) -> Arc<Project> {
    let mut project = kdm.project().clone();
    project.next_id = project.next_id.max(floor);
    Arc::new(project)
}

/// [`view_of`] with each bin's sub-bins among its items as `like` (the project this session shows,
/// or the history entry an undo or redo goes to) has them. The KDM state keeps a bin's items and
/// its sub-bins in two lists, not how a person interleaved them (`kdm_model` reads the items, then
/// the sub-bins), so a view alone would move every sub-bin after the items on each undo, redo or
/// received change. The order within each list is the KDM state's: another's move of an item since
/// `like` stays, and with `now`, the project as it is and the bins to be taken from `like`, every
/// other bin is left as it is there.
fn arranged_view(kdm: &FilmSession, floor: u64, like: &Project, now: Option<(&Project, &BTreeSet<BinId>)>) -> Arc<Project> {
    let mut project = view_of(kdm, floor);
    arrange_bin(&mut Arc::make_mut(&mut project).root, Some(&like.root), now.map(|(now, bins)| (&now.root, bins)));
    project
}

/// What a bin lists: an item or a sub-bin.
#[derive(PartialEq, Eq, Hash)]
enum Key {
    Item(ItemId),
    Bin(BinId),
}

fn key(entry: &BinEntry) -> Key {
    match entry {
        BinEntry::Item(id) => Key::Item(*id),
        BinEntry::Bin(child) => Key::Bin(child.id),
    }
}

/// The bins that list something else, or in another order, in `after` than in `before`.
fn changed_bins(before: &Project, after: &Project) -> BTreeSet<BinId> {
    fn lists<'a>(bin: &'a Bin, out: &mut HashMap<BinId, &'a [BinEntry]>) {
        out.insert(bin.id, &bin.children);
        for entry in &bin.children {
            if let BinEntry::Bin(child) = entry {
                lists(child, out);
            }
        }
    }
    let (mut was, mut is) = (HashMap::new(), HashMap::new());
    lists(&before.root, &mut was);
    lists(&after.root, &mut is);
    is.into_iter().filter(|(id, now)| was.get(id).is_none_or(|was| !was.iter().map(key).eq(now.iter().map(key)))).map(|(id, _)| id).collect()
}

fn arrange_bin(bin: &mut Bin, like: Option<&Bin>, now: Option<(&Bin, &BTreeSet<BinId>)>) {
    let kept = now.filter(|(_, changed)| !changed.contains(&bin.id)).map(|(now, _)| now);
    if let Some(order) = kept.or(like) {
        let known: HashSet<Key> = order.children.iter().map(key).collect();
        let here: HashSet<Key> = bin.children.iter().map(key).collect();
        let (mut bins, mut items): (VecDeque<_>, VecDeque<_>) =
            std::mem::take(&mut bin.children).into_iter().partition(|entry| matches!(entry, BinEntry::Bin(_)));
        for place in order.children.iter().filter(|entry| here.contains(&key(entry))) {
            // The next entry of the place's kind that `order` has, after the ones it lacks.
            let list = if matches!(place, BinEntry::Bin(_)) { &mut bins } else { &mut items };
            while let Some(entry) = list.pop_front() {
                let placed = known.contains(&key(&entry));
                bin.children.push(entry);
                if placed {
                    break;
                }
            }
        }
        bin.children.extend(items.into_iter().chain(bins));
    }
    for entry in &mut bin.children {
        let BinEntry::Bin(child) = entry else { continue };
        let like = sub_bin(like, child.id);
        let now = now.and_then(|(now, changed)| Some((sub_bin(Some(now), child.id)?, changed)));
        arrange_bin(child, like, now);
    }
}

/// The bin `id` right in `parent`.
fn sub_bin(parent: Option<&Bin>, id: BinId) -> Option<&Bin> {
    parent?.children.iter().find_map(|entry| match entry {
        BinEntry::Bin(bin) if bin.id == id => Some(bin),
        _ => None,
    })
}

/// Takes `beyond` KDM state steps off the history entries on top of `stack` (the ones below the
/// entry just undone or redone): the KDM state took them with that entry, passed over or taken back
/// together with it. An entry left with none leaves the history; one the KDM state took only some
/// steps of keeps the rest. An entry that holds no KDM state step stays where it is.
fn take_steps_below(stack: &mut Vec<crate::HistoryStep>, mut beyond: usize) {
    let mut at = stack.len();
    while beyond > 0 && at > 0 {
        at -= 1;
        let Some(entry) = stack.get_mut(at) else { break };
        let held = usize::try_from(entry.2).unwrap_or(usize::MAX);
        if held == 0 {
            continue;
        }
        if held <= beyond {
            beyond -= held;
            stack.remove(at);
        } else {
            entry.2 = u32::try_from(held - beyond).unwrap_or(u32::MAX);
            beyond = 0;
        }
    }
}

/// The undo scope `origin`'s steps join (KitModel 1.1 M12a): the agents' for an agent, else the
/// person's (imports and repairs are no undo steps and record nothing in a history).
pub(crate) fn scope_of(origin: &Origin) -> UndoScope {
    UndoScope::of(origin.kind).unwrap_or(UndoScope::Person)
}

/// The engine's own value readers and the title canvas, for a front end that writes a whole value
/// into the project itself inside [`Session::execute_grouped_as`] (the kit's agent commands): the
/// same code the editor's commands run, so a value an agent writes is read as the editor reads it.
pub mod front {
    use kition_film_project::{ParamDef, ParamValue, Project};
    use kition_media_time::FrameRate;
    use serde_json::Value;

    use kition_film_project::ItemId;

    use crate::Result;

    /// A parameter value as the editor's `effect.setParam` reads it: a choice by its option's
    /// word, anything else as `like`'s kind; an error names the words.
    pub fn param_of(like: &ParamValue, def: Option<&ParamDef>, value: &Value, command: &str) -> Result<ParamValue> {
        crate::commands::json_to_param_of(like, def, value, command)
    }

    /// A title layer's property as the editor's `graphics.set` reads it.
    pub fn layer_param_of(like: &ParamValue, id: &str, value: &Value) -> Option<ParamValue> {
        crate::graphics::to_param(like, id, value)
    }

    /// The canvas item a new title of a `width` × `height` sequence at `rate` draws on, found or
    /// made as the editor's new-title commands do.
    pub fn title_canvas(project: &mut Project, width: u32, height: u32, rate: FrameRate) -> ItemId {
        crate::graphics::graphic_source(project, width, height, rate)
    }
}
