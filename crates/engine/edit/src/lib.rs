//! Timeline edit algebra.
//!
//! Every function takes a `&mut Sequence` (the engine passes a copy-on-write clone) and either
//! applies the whole edit or returns an error leaving the sequence untouched (functions validate
//! first, or work on a clone). Track items never overlap afterwards (checked in tests).
//!
//! Semantics:
//! - **Overwrite** replaces whatever is under the new item on its track.
//! - **Insert** pushes material right on the target tracks *and every sync-locked, unlocked track*.
//! - **Lift** leaves a gap; **Extract** closes it (ripple) on targeted + sync-locked tracks.
//! - **Ripple delete** removes items and closes the gap; fails if a sync-locked track has material in
//!   the gap (it would lose sync).
//! - Trims: regular, ripple, roll, slip, slide and rate stretch, all limited by media handles and
//!   neighbouring items.
//!
//! Keyframes are stored in media time, so trims and splits never need to move them.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable))]

pub mod captions;
pub mod frame_size;
pub mod multicam;
pub mod through;
pub mod transcript;
pub mod transitions;

use std::collections::{HashMap, HashSet};

use kition_film_project::{ClipId, ItemId, Sequence, Track, TrackId, TrackItem, Transition, TransitionId};
use kition_media_time::{FrameRate, Tick, TimeRange};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EditError {
    #[error("no such track item {0:?}")]
    NoItem(ClipId),
    #[error("no such track {0:?}")]
    NoTrack(TrackId),
    #[error("track is locked")]
    Locked,
    /// Names the sync-locked track (`A2`) whose clip is in the way.
    #[error(
        "this edit would break sync: {0} is sync-locked and has a clip in the way (turn off its sync lock, or lock the track, to make this edit)"
    )]
    SyncLockConflict(String),
    #[error("not enough media (handles) for this trim")]
    NoHandles,
    #[error("edit would make a clip shorter than one frame")]
    TooShort,
    #[error("nothing to do")]
    Nothing,
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, EditError>;

/// Supplies fresh ids and media durations to edits.
pub struct EditCtx<'a> {
    pub next_id: &'a mut u64,
    /// Media duration of a project item (None = unlimited, e.g. stills / adjustment layers): the
    /// latest media time its clips may show.
    pub media_duration: &'a dyn Fn(ItemId) -> Option<Tick>,
    /// The earliest media time clips of a project item may show (a subclip that restricts trims
    /// starts at its In point; everything else at 0).
    pub media_start: &'a dyn Fn(ItemId) -> Tick,
    /// Minimum item duration (one sequence frame).
    pub min_duration: Tick,
}

impl EditCtx<'_> {
    pub fn alloc(&mut self) -> u64 {
        let v = *self.next_id;
        *self.next_id += 1;
        v
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    In,
    Out,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrimMode {
    Regular,
    Ripple,
}

// ---------------------------------------------------------------------------------------------
// Track-level primitives
// ---------------------------------------------------------------------------------------------

/// Split the item strictly containing `t` into two. Returns the new (right) item's id.
/// `links` maps old link groups to the new group for right-hand pieces (so linked partners split
/// in the same operation stay linked to each other).
pub fn split_track_at(track: &mut Track, t: Tick, ctx: &mut EditCtx, links: &mut HashMap<u64, u64>) -> Option<ClipId> {
    let idx = track.items.iter().position(|i| i.start < t && t < i.end())?;
    let left = &mut track.items[idx];
    let mut right = left.clone();
    let cut = t - left.start;
    left.duration = cut;
    let new_id = ClipId(ctx.alloc());
    right.id = new_id;
    right.start = t;
    right.duration -= cut;
    // A frame hold pins the picture separately. Keep the moving media clock for effects.
    if !right.reverse {
        right.source_in = clock(right.source_in + src_of(cut, right.speed));
    } else {
        // reversed: the left piece now shows the later media; keep content continuous
        let left_ref = &mut track.items[idx];
        let consumed = Tick((cut.0 as f64 * left_ref.speed.abs()).round() as i64);
        let total_src = Tick(((cut + right.duration).0 as f64 * left_ref.speed.abs()).round() as i64);
        right.source_in = left_ref.source_in;
        left_ref.source_in = clock(left_ref.source_in + total_src - consumed);
    }
    if let Some(l) = right.link {
        let nl = *links.entry(l).or_insert_with(|| ctx.alloc());
        right.link = Some(nl);
    }
    // transitions: those after the cut that referenced the left piece now reference the right one;
    // a transition spanning the cut on this clip's interior is removed.
    let old_id = track.items[idx].id;
    track.transitions.retain(|tr| {
        !(tr.start < t && t < tr.end() && (tr.from == Some(old_id) || tr.to == Some(old_id)) && !(tr.from.is_some() && tr.to.is_some()))
    });
    for tr in &mut track.transitions {
        if tr.start >= t && tr.from == Some(old_id) {
            tr.from = Some(new_id);
        }
    }
    track.items.insert(idx + 1, right);
    Some(new_id)
}

/// Remove all material in `range` on a track (splitting items at the boundaries).
pub fn clear_track_range(track: &mut Track, range: TimeRange, ctx: &mut EditCtx, links: &mut HashMap<u64, u64>) -> Vec<ClipId> {
    if range.is_empty() {
        return Vec::new();
    }
    split_track_at(track, range.start, ctx, links);
    split_track_at(track, range.end(), ctx, links);
    let mut removed = Vec::new();
    track.items.retain(|i| {
        let inside = i.start >= range.start && i.end() <= range.end();
        if inside {
            removed.push(i.id);
        }
        !inside
    });
    remove_orphan_transitions(track);
    removed
}

/// Shift every item starting at or after `at` by `delta`.
pub fn shift_track_from(track: &mut Track, at: Tick, delta: Tick) {
    for i in &mut track.items {
        if i.start >= at {
            i.start += delta;
        }
    }
    for tr in &mut track.transitions {
        if tr.start >= at || (tr.end() > at && tr.from.is_none()) {
            tr.start += delta;
        }
    }
    track.sort();
}

/// Open a gap of `dur` at `at` (splitting an item that spans `at`).
pub fn insert_track_gap(track: &mut Track, at: Tick, dur: Tick, ctx: &mut EditCtx, links: &mut HashMap<u64, u64>) {
    if dur > Tick::ZERO && !track.transitions.is_empty() {
        // A transition would play the old clips over the insert. Even a transition
        // starting or ending exactly at the cut loses its partner across the gap.
        let incoming = track.item_at(at).filter(|i| i.start == at).map(|i| i.id);
        track.transitions.retain(|tr| {
            let separates = tr.from.is_some() && tr.to.is_some() && tr.to == incoming;
            !(separates || tr.start < at && at < tr.end())
        });
    }
    split_track_at(track, at, ctx, links);
    shift_track_from(track, at, dur);
}

/// Whether `range` holds no items on a track.
pub fn track_range_empty(track: &Track, range: TimeRange) -> bool {
    !track.items.iter().any(|i| i.range().overlaps(&range))
}

/// Drop transitions whose clips no longer exist or are no longer adjacent to them.
pub fn remove_orphan_transitions(track: &mut Track) {
    let ids: HashMap<ClipId, (Tick, Tick)> = track.items.iter().map(|i| (i.id, (i.start, i.end()))).collect();
    track.transitions.retain(|tr| {
        let from_ok = tr.from.is_none_or(|f| ids.contains_key(&f));
        let to_ok = tr.to.is_none_or(|t| ids.contains_key(&t));
        from_ok && to_ok && (tr.from.is_some() || tr.to.is_some())
    });
}

/// Keep transitions on their edit points after an edit that moved or resized clips: each moves with
/// its cut and stays on the clips it joins. One between clips that no longer meet goes, or it would
/// play over the gap. A clip that is now too short for the transitions at its two ends shares its
/// time between them, in whole frames on a video track (`frame` is one). When one frame is left the
/// longer keeps it, and a transition with nothing left goes.
fn transitions_follow_cuts(before: &Sequence, after: &mut Sequence, frame: Tick) {
    let rate = after.settings.frame_rate;
    let of = |items: &[TrackItem]| -> HashMap<ClipId, TimeRange> { items.iter().map(|i| (i.id, i.range())).collect() };
    for track in after.all_tracks_mut().filter(|t| !t.transitions.is_empty()) {
        let Some(old) = before.track(track.id) else { continue };
        let (was, now) = (of(&old.items), of(&track.items));
        // the edit point a transition sits on: the start of the clip it leads to, or the end of its only clip
        let cut = |clips: &HashMap<ClipId, TimeRange>, tr: &Transition| match (tr.from, tr.to) {
            (_, Some(to)) => clips.get(&to).map(|r| r.start),
            (Some(from), None) => clips.get(&from).map(|r| r.end()),
            (None, None) => None,
        };
        let ends = |clips: &HashMap<ClipId, TimeRange>| -> HashSet<Tick> { clips.values().map(|r| r.end()).collect() };
        let (ended, end) = (ends(&was), ends(&now));
        track.transitions.retain_mut(|tr| {
            let (Some(prior), Some(cut)) = (cut(&was, tr), cut(&now, tr)) else { return true };
            tr.start += cut - prior;
            tr.from.is_none() || tr.to.is_none() || !ended.contains(&prior) || end.contains(&cut)
        });

        // what the transitions at each end of a shortened clip take of it: (head, tail)
        let mut taken: HashMap<ClipId, (Tick, Tick)> = HashMap::new();
        let short = |id: Option<ClipId>| id.filter(|id| now.get(id).is_some_and(|r| was.get(id).is_some_and(|w| r.duration < w.duration)));
        for tr in &track.transitions {
            let Some(cut) = cut(&now, tr) else { continue };
            if let Some(clip) = short(tr.to) {
                let head = &mut taken.entry(clip).or_default().0;
                *head = (*head).max(tr.end() - cut);
            }
            if let Some(clip) = short(tr.from) {
                let tail = &mut taken.entry(clip).or_default().1;
                *tail = (*tail).max(cut - tr.start);
            }
        }
        let video = track.kind == kition_film_project::TrackKind::Video;
        for (clip, (head, tail)) in &mut taken {
            let Some(room) = now.get(clip) else { continue };
            (*head, *tail) = share(*room, *head, *tail, video.then_some((rate, frame)));
        }
        track.transitions.retain_mut(|tr| {
            let Some(cut) = cut(&now, tr) else { return true };
            let head = tr.to.and_then(|clip| taken.get(&clip)).map(|t| cut + t.0);
            let tail = tr.from.and_then(|clip| taken.get(&clip)).map(|t| cut - t.1);
            let (from, to) = (tail.map_or(tr.start, |t| tr.start.max(t)), head.map_or(tr.end(), |t| tr.end().min(t)));
            if (from, to) == (tr.start, tr.end()) {
                return true;
            }
            (tr.start, tr.duration) = (from, to - from);
            tr.duration > Tick::ZERO
        });
    }
}

/// How much of a clip at `room` the transitions at its head and at its tail get, of the `head` and
/// `tail` they would take. `video`: the frame rate and one frame, for shares of whole frames.
fn share(room: TimeRange, head: Tick, tail: Tick, video: Option<(FrameRate, Tick)>) -> (Tick, Tick) {
    let all = room.duration;
    let (head, tail) = (head.max(Tick::ZERO), tail.max(Tick::ZERO));
    if head + tail <= all {
        return (head, tail);
    }
    if head == Tick::ZERO || tail == Tick::ZERO {
        return (head.min(all), tail.min(all));
    }
    let mut at = all.mul_ratio(head.0, (head + tail).0);
    if let Some((rate, frame)) = video {
        if all < frame + frame {
            return if head >= tail { (all, Tick::ZERO) } else { (Tick::ZERO, all) };
        }
        at = (rate.snap_nearest(room.start + at) - room.start).clamp(frame, all - frame);
    }
    (at, all - at)
}

fn place(track: &mut Track, item: TrackItem) {
    let idx = track.items.partition_point(|i| i.start <= item.start);
    track.items.insert(idx, item);
}

// ---------------------------------------------------------------------------------------------
// Sequence edits
// ---------------------------------------------------------------------------------------------

fn track_mut(seq: &mut Sequence, id: TrackId) -> Result<&mut Track> {
    seq.track_mut(id).ok_or(EditError::NoTrack(id))
}

/// Overwrite edits: each item replaces material on its track.
pub fn overwrite(seq: &mut Sequence, placements: Vec<(TrackId, TrackItem)>, ctx: &mut EditCtx) -> Result<Vec<ClipId>> {
    let mut links = HashMap::new();
    let mut ids = Vec::new();
    for (tid, _) in &placements {
        if track_mut(seq, *tid)?.locked {
            return Err(EditError::Locked);
        }
    }
    for (tid, item) in placements {
        let t = track_mut(seq, tid)?;
        clear_track_range(t, item.range(), ctx, &mut links);
        ids.push(item.id);
        place(t, item);
    }
    Ok(ids)
}

/// Put clips of the sequence at a new place on their own tracks: `placements` are the clips as they
/// are then. They replace the material there, as an overwrite does, and keep their fades.
pub fn relocate(seq: &mut Sequence, placements: Vec<(TrackId, TrackItem)>, ctx: &mut EditCtx) -> Result<Vec<ClipId>> {
    let before = seq.clone();
    let moved: HashSet<ClipId> = placements.iter().map(|p| p.1.id).collect();
    let mut taken = Vec::new();
    for t in seq.all_tracks_mut().filter(|t| !t.locked) {
        t.items.retain(|i| !moved.contains(&i.id));
        let of_moved = |tr: &Transition| [tr.from, tr.to].into_iter().flatten().any(|clip| moved.contains(&clip));
        taken.extend(t.transitions.iter().filter(|tr| of_moved(tr)).cloned().map(|tr| (t.id, tr)));
        t.transitions.retain(|tr| !of_moved(tr));
    }
    let ids = overwrite(seq, placements, ctx)?;
    for (track, tr) in taken {
        track_mut(seq, track)?.transitions.push(tr);
    }
    for t in seq.all_tracks_mut() {
        remove_orphan_transitions(t);
        t.sort();
    }
    transitions_follow_cuts(&before, seq, ctx.min_duration);
    Ok(ids)
}

/// Whether an insert that puts clips on `targets` opens its gap on `track`: on every unlocked track that
/// follows sync, and on the targets.
pub fn insert_opens(track: &Track, targets: &[TrackId]) -> bool {
    !track.locked && (track.sync_lock || targets.contains(&track.id))
}

/// Insert edits: open a gap on target tracks and all sync-locked unlocked tracks, then place.
pub fn insert(seq: &mut Sequence, placements: Vec<(TrackId, TrackItem)>, ctx: &mut EditCtx) -> Result<Vec<ClipId>> {
    if placements.is_empty() {
        return Err(EditError::Nothing);
    }
    for (tid, _) in &placements {
        if track_mut(seq, *tid)?.locked {
            return Err(EditError::Locked);
        }
    }
    let at = placements.iter().map(|p| p.1.start).min().unwrap_or_default();
    let dur = placements.iter().map(|p| p.1.end()).max().unwrap_or_default() - at;
    let targets: Vec<TrackId> = placements.iter().map(|p| p.0).collect();
    let mut links = HashMap::new();
    for t in seq.all_tracks_mut() {
        if insert_opens(t, &targets) {
            insert_track_gap(t, at, dur, ctx, &mut links);
        }
    }
    for ct in seq.caption_tracks.iter_mut().filter(|c| !c.locked && c.sync_lock) {
        captions::insert_gap(ct, at, dur, ctx);
    }
    let mut ids = Vec::new();
    for (tid, item) in placements {
        let t = track_mut(seq, tid)?;
        ids.push(item.id);
        place(t, item);
    }
    Ok(ids)
}

/// Add Edit (razor) at `t` on the given tracks (all unlocked tracks when empty). Returns new ids.
pub fn razor(seq: &mut Sequence, tracks: &[TrackId], t: Tick, ctx: &mut EditCtx) -> Vec<ClipId> {
    let mut links = HashMap::new();
    let mut out = Vec::new();
    for tr in seq.all_tracks_mut() {
        if tr.locked || (!tracks.is_empty() && !tracks.contains(&tr.id)) {
            continue;
        }
        if let Some(id) = split_track_at(tr, t, ctx, &mut links) {
            out.push(id);
        }
    }
    out
}

/// Razor only the given items (and their linked partners if listed) at `t`.
pub fn razor_items(seq: &mut Sequence, items: &[ClipId], t: Tick, ctx: &mut EditCtx) -> Vec<ClipId> {
    let tracks: Vec<TrackId> = items.iter().filter_map(|c| seq.find_item(*c).map(|(tid, _)| tid)).collect();
    let mut links = HashMap::new();
    let mut out = Vec::new();
    for tr in seq.all_tracks_mut() {
        if tr.locked || !tracks.contains(&tr.id) {
            continue;
        }
        // only split if the item at t is one of ours
        if tr.item_at(t).is_some_and(|i| items.contains(&i.id))
            && let Some(id) = split_track_at(tr, t, ctx, &mut links)
        {
            out.push(id);
        }
    }
    out
}

/// Lift: remove `range` on tracks, leaving a gap.
pub fn lift(seq: &mut Sequence, tracks: &[TrackId], range: TimeRange, ctx: &mut EditCtx) -> Vec<ClipId> {
    let mut links = HashMap::new();
    let mut removed = Vec::new();
    for tr in seq.all_tracks_mut() {
        if !tr.locked && tracks.contains(&tr.id) {
            removed.extend(clear_track_range(tr, range, ctx, &mut links));
        }
    }
    removed
}

/// Extract: remove `range` on targeted and sync-locked tracks and close the gap.
pub fn extract(seq: &mut Sequence, tracks: &[TrackId], range: TimeRange, ctx: &mut EditCtx) -> Vec<ClipId> {
    let removed = extract_media(seq, tracks, range, ctx);
    extract_captions(seq, &[range]);
    removed
}

/// [`extract`] on the media tracks alone.
fn extract_media(seq: &mut Sequence, tracks: &[TrackId], range: TimeRange, ctx: &mut EditCtx) -> Vec<ClipId> {
    let mut links = HashMap::new();
    let mut removed = Vec::new();
    for tr in seq.all_tracks_mut() {
        if tr.locked || !(tracks.contains(&tr.id) || tr.sync_lock) {
            continue;
        }
        removed.extend(clear_track_range(tr, range, ctx, &mut links));
        shift_track_from(tr, range.end(), -range.duration);
    }
    removed
}

/// [`extract`] of `cuts` (in time order, apart from each other) on the caption tracks that follow.
fn extract_captions(seq: &mut Sequence, cuts: &[TimeRange]) {
    for ct in seq.caption_tracks.iter_mut().filter(|c| !c.locked && c.sync_lock) {
        captions::extract_ranges(ct, cuts);
    }
}

/// Delete track items (leaving gaps).
pub fn delete_items(seq: &mut Sequence, items: &[ClipId]) -> usize {
    let mut n = 0;
    for tr in seq.all_tracks_mut() {
        if tr.locked {
            continue;
        }
        let before = tr.items.len();
        tr.items.retain(|i| !items.contains(&i.id));
        n += before - tr.items.len();
        remove_orphan_transitions(tr);
    }
    n
}

/// The stretches a ripple delete of `items` closes, in time order: the time the deleted items
/// covered, less whatever stays on the tracks that lose an item. Every such track then moves up
/// by the same amount, into time that is free on all of them, so later clips stay in sync and
/// nothing is overwritten. A clip and its linked sound with a split edit have different edges;
/// closing each one's own range would move the tracks twice. Locked tracks lose nothing and do
/// not count.
pub fn ripple_delete_spans(seq: &Sequence, items: &[ClipId]) -> Vec<TimeRange> {
    let (mut deleted, mut kept) = (Vec::new(), Vec::new());
    for tr in seq.all_tracks().filter(|t| !t.locked && t.items.iter().any(|i| items.contains(&i.id))) {
        for i in &tr.items {
            if items.contains(&i.id) { deleted.push(i.range()) } else { kept.push(i.range()) }
        }
    }
    let kept = merged(kept);
    let mut spans = Vec::new();
    for r in merged(deleted) {
        let mut at = r.start;
        for k in kept.iter().filter(|k| k.overlaps(&r)) {
            if k.start > at {
                spans.push(TimeRange::from_bounds(at, k.start));
            }
            at = at.max(k.end());
        }
        if at < r.end() {
            spans.push(TimeRange::from_bounds(at, r.end()));
        }
    }
    spans
}

/// What a ripple delete of `items` leaves open, by track: the time of a deleted item that a clip
/// staying on another of the tracks they are on keeps from closing, where it lies once the rest
/// has closed. Nothing is open where no clip of the track follows.
pub fn ripple_delete_gaps(seq: &Sequence, items: &[ClipId]) -> Vec<(TrackId, TimeRange)> {
    let closed = ripple_delete_spans(seq, items);
    let mut out = Vec::new();
    for tr in seq.all_tracks().filter(|t| !t.locked) {
        let mut open = Vec::new();
        for r in merged(tr.items.iter().filter(|i| items.contains(&i.id)).map(TrackItem::range).collect()) {
            let mut at = r.start;
            for c in closed.iter().filter(|c| c.overlaps(&r)) {
                open.push((at, c.start));
                at = c.end();
            }
            open.push((at, r.end()));
        }
        let up = |t: Tick| closed.iter().filter(|c| c.end() <= t).fold(t, |t, c| t - c.duration);
        let left = open.into_iter().filter(|(from, to)| to > from).map(|(from, to)| TimeRange::new(up(from), to - from));
        let last = tr.items.iter().filter(|i| !items.contains(&i.id)).map(|i| up(i.start)).max();
        out.extend(merged(left.collect()).into_iter().filter(|r| last.is_some_and(|start| start >= r.end())).map(|r| (tr.id, r)));
    }
    out
}

/// How the UI names a track: `V1`, `A2` (by position), else its name.
pub fn track_label(seq: &Sequence, id: TrackId) -> String {
    if let Some(i) = seq.video_tracks.iter().position(|t| t.id == id) {
        return format!("V{}", i + 1);
    }
    if let Some(i) = seq.audio_tracks.iter().position(|t| t.id == id) {
        return format!("A{}", i + 1);
    }
    if let Some(i) = seq.caption_tracks.iter().position(|t| t.id == id) {
        return format!("C{}", i + 1);
    }
    seq.track(id).map(|t| t.name.clone()).unwrap_or_else(|| format!("track {}", id.0))
}

/// `ranges` in time order, with the ones that touch or overlap joined.
fn merged(mut ranges: Vec<TimeRange>) -> Vec<TimeRange> {
    ranges.sort_by_key(|r| r.start);
    let mut out: Vec<TimeRange> = Vec::new();
    for r in ranges {
        match out.last_mut() {
            Some(last) if r.start <= last.end() => *last = TimeRange::from_bounds(last.start, last.end().max(r.end())),
            _ => out.push(r),
        }
    }
    out
}

/// Shift the captions on the working copy once per cut, regardless of how many media tracks
/// move. As on a sync-locked audio track, closing time occupied by a cue would lose material.
fn ripple_captions(seq: &mut Sequence, from: Tick, shift: Tick) -> Result<()> {
    for (i, track) in seq.caption_tracks.iter_mut().enumerate() {
        if track.locked || !track.sync_lock {
            continue;
        }
        if shift < Tick::ZERO && track.captions.iter().any(|c| c.start < from && c.end() > from + shift) {
            return Err(EditError::SyncLockConflict(format!("C{}", i + 1)));
        }
        captions::shift_from(track, from, shift);
    }
    Ok(())
}

/// A shorter head closes the time just after the old In. Extending it opens time at the In.
/// The media shift skips the first tick to exclude the clip itself. Captions start at the cut.
fn ripple_trim_captions(seq: &mut Sequence, edge: Edge, media_from: Tick, shift: Tick) -> Result<()> {
    let from = match edge {
        Edge::In => media_from - Tick(1) - shift.min(Tick::ZERO),
        Edge::Out => media_from,
    };
    ripple_captions(seq, from, shift)
}

/// Ripple delete track items: remove them and close the resulting gaps. Returns the stretches
/// that were closed, in time order. Refused when no gap can close (what stays on the items'
/// tracks covers all of their time): that would be a plain delete.
pub fn ripple_delete_items(seq: &mut Sequence, items: &[ClipId]) -> Result<Vec<TimeRange>> {
    // Collect the tracks that lose an item; the gaps close right-to-left.
    let mut affected: Vec<TrackId> = Vec::new();
    for c in items {
        let (tid, _) = seq.find_item(*c).ok_or(EditError::NoItem(*c))?;
        affected.push(tid);
    }
    let spans = ripple_delete_spans(seq, items);
    if spans.is_empty() && !items.is_empty() {
        let locked = affected.iter().all(|t| seq.track(*t).is_some_and(|tr| tr.locked));
        return Err(if locked {
            EditError::Locked
        } else {
            EditError::Other("no gap can close: other clips on these tracks cover the deleted time".into())
        });
    }
    let mut work = seq.clone();
    delete_items(&mut work, items);
    for span in spans.iter().rev() {
        // the gap actually closable: from span.start to the next material on affected tracks
        for tr in work.all_tracks_mut() {
            if tr.locked {
                continue;
            }
            let on_affected = affected.contains(&tr.id);
            if !on_affected && !tr.sync_lock {
                continue;
            }
            if !on_affected && !track_range_empty(tr, *span) {
                return Err(EditError::SyncLockConflict(track_label(seq, tr.id)));
            }
            shift_track_from(tr, span.end(), -span.duration);
        }
    }
    for (i, track) in work.caption_tracks.iter_mut().enumerate() {
        if !track.locked && track.sync_lock && !captions::close_cuts(track, &spans) {
            return Err(EditError::SyncLockConflict(format!("C{}", i + 1)));
        }
    }
    *seq = work;
    Ok(spans)
}

/// Close the gap containing `t` on a track (Ripple Delete on a gap).
pub fn close_gap(seq: &mut Sequence, track: TrackId, t: Tick) -> Result<()> {
    let tr = seq.track(track).ok_or(EditError::NoTrack(track))?;
    if tr.locked {
        return Err(EditError::Locked);
    }
    if tr.item_at(t).is_some() {
        return Err(EditError::Nothing);
    }
    let prev_end = tr.items.iter().filter(|i| i.end() <= t).map(|i| i.end()).max().unwrap_or(Tick::ZERO);
    let next_start = tr.items.iter().filter(|i| i.start > t).map(|i| i.start).min().ok_or(EditError::Nothing)?;
    let gap = TimeRange::from_bounds(prev_end, next_start);
    let mut work = seq.clone();
    for tr in work.all_tracks_mut() {
        if tr.locked {
            continue;
        }
        if tr.id != track {
            if !tr.sync_lock {
                continue;
            }
            if !track_range_empty(tr, gap) {
                return Err(EditError::SyncLockConflict(track_label(seq, tr.id)));
            }
        }
        shift_track_from(tr, gap.end(), -gap.duration);
    }
    ripple_captions(&mut work, gap.end(), -gap.duration)?;
    *seq = work;
    Ok(())
}

/// Move items by (track, time) offsets with overwrite (default drag) or insert (Cmd-drag) semantics.
/// `moves`: (item, destination track, new start), each item once. A locked track neither gives up
/// an item nor takes one: such a move is refused whole.
pub fn move_items(seq: &mut Sequence, moves: &[(ClipId, TrackId, Tick)], insert_mode: bool, ctx: &mut EditCtx) -> Result<()> {
    let mut work = seq.clone();
    let mut placed = Vec::new();
    for (n, (c, dest, start)) in moves.iter().enumerate() {
        let (from, it) = work.find_item(*c).ok_or(EditError::NoItem(*c))?;
        let mut it = it.clone();
        if moves[..n].iter().any(|m| m.0 == *c) {
            return Err(EditError::Other(format!("track item {} is moved twice", c.0)));
        }
        if work.track(from).is_some_and(|t| t.locked) || work.track(*dest).ok_or(EditError::NoTrack(*dest))?.locked {
            return Err(EditError::Locked);
        }
        it.start = (*start).max(Tick::ZERO);
        placed.push((*dest, it));
    }
    // transitions whose partner is not moved are dropped
    delete_items(&mut work, &moves.iter().map(|m| m.0).collect::<Vec<_>>());
    if insert_mode {
        insert(&mut work, placed, ctx)?;
    } else {
        overwrite(&mut work, placed, ctx)?;
    }
    *seq = work;
    Ok(())
}

/// Copy items to (track, time) with overwrite or insert semantics, leaving the originals where
/// they are (Option-drag). `moves`: (item, destination track, start of the copy); a source may be
/// listed more than once, each entry making its own copy. The copies get new ids; copies of linked
/// clips are linked to each other, never to the originals (a copy whose partner is not copied is
/// not linked), and copies of grouped clips form groups of their own. Transitions stay with the
/// originals, as a move leaves them behind. Returns the copies' ids in the order of `moves`.
pub fn copy_items(seq: &mut Sequence, moves: &[(ClipId, TrackId, Tick)], insert_mode: bool, ctx: &mut EditCtx) -> Result<Vec<ClipId>> {
    let mut work = seq.clone();
    let mut placed = Vec::new();
    for (c, dest, start) in moves {
        let (_, it) = work.find_item(*c).ok_or(EditError::NoItem(*c))?;
        let mut it = it.clone();
        if work.track(*dest).ok_or(EditError::NoTrack(*dest))?.locked {
            return Err(EditError::Locked);
        }
        it.start = (*start).max(Tick::ZERO);
        placed.push((*dest, it));
    }
    let mut links: HashMap<u64, u64> = HashMap::new();
    let mut groups: HashMap<u64, u64> = HashMap::new();
    let mut ids = Vec::with_capacity(placed.len());
    for (_, it) in &mut placed {
        it.id = ClipId(ctx.alloc());
        ids.push(it.id);
        if let Some(l) = it.link {
            it.link = Some(*links.entry(l).or_insert_with(|| ctx.alloc()));
        }
        if let Some(g) = it.group {
            it.group = Some(*groups.entry(g).or_insert_with(|| ctx.alloc()));
        }
    }
    let mut counts: HashMap<u64, usize> = HashMap::new();
    for l in placed.iter().filter_map(|(_, it)| it.link) {
        *counts.entry(l).or_default() += 1;
    }
    for (_, it) in &mut placed {
        if it.link.is_some_and(|l| counts.get(&l).copied().unwrap_or(0) < 2) {
            it.link = None;
        }
    }
    if insert_mode {
        insert(&mut work, placed, ctx)?;
    } else {
        overwrite(&mut work, placed, ctx)?;
    }
    *seq = work;
    Ok(ids)
}

fn media_len(ctx: &EditCtx, item: &TrackItem) -> Option<Tick> {
    if item.frame_hold.is_some() {
        return None;
    }
    (ctx.media_duration)(item.item)
}

/// Media available before a clip's source In (its head handle, media ticks). A held picture is one
/// sample, so its In is only the clock its effects go by: it can go before the media, as far as a
/// time can be stored. `clip.frameHold` puts it back inside the media when the hold is released.
fn head(ctx: &EditCtx, item: &TrackItem) -> Tick {
    let first = if item.frame_hold.is_some() { Tick::MIN } else { (ctx.media_start)(item.item) };
    (item.source_in - first).max(Tick::ZERO)
}

/// Whether moving this edge moves a clip's source In: the In of a clip that plays forwards, the Out
/// of a reversed one (it shows the earliest media last).
fn moves_source_in(item: &TrackItem, edge: Edge) -> bool {
    (edge == Edge::In) != item.reverse
}

/// The timeline time that `media` ticks of a clip's media last.
fn lasts(media: Tick, item: &TrackItem) -> Tick {
    Tick((media.0 as f64 / item.speed.abs().max(1e-9)).floor() as i64)
}

/// Available extension in timeline ticks. Extending the In of a reversed clip consumes
/// media after its source Out, and extending its Out consumes media before its source In.
fn extension(ctx: &EditCtx, item: &TrackItem, edge: Edge) -> Tick {
    if moves_source_in(item, edge) {
        return lasts(head(ctx, item), item);
    }
    // A clip rounded past its media end cannot grow, but need not shrink.
    media_len(ctx, item).map_or(Tick::MAX, |end| lasts(end - item.source_out(), item).max(Tick::ZERO))
}

/// How much an edge can take off a clip: it keeps a frame, and its source In stays a time that can
/// be stored.
fn shortening(ctx: &EditCtx, item: &TrackItem, edge: Edge) -> Tick {
    let most = item.duration - ctx.min_duration;
    if moves_source_in(item, edge) { most.min(lasts(Tick::MAX - item.source_in, item)) } else { most }
}

fn src_of(dur: Tick, speed: f64) -> Tick {
    Tick((dur.0 as f64 * speed.abs()).round() as i64)
}

/// A media time as it can be stored.
fn clock(t: Tick) -> Tick {
    t.clamp(Tick::MIN, Tick::MAX)
}

/// Trim one edge of a clip by `d` (later is positive), keeping the media at its other edge. The start
/// is the caller's to move.
fn trim_edge(item: &mut TrackItem, edge: Edge, d: Tick) {
    match edge {
        Edge::In => {
            if !item.reverse {
                item.source_in += src_of(d, item.speed);
            }
            item.duration -= d;
        }
        Edge::Out => {
            // A reversed clip counts back from its source Out: keep that one exactly.
            let out = item.source_out();
            item.duration += d;
            if item.reverse {
                item.source_in = out - src_of(item.duration, item.speed);
            }
        }
    }
}

/// Neighbours on the same track: (previous end, next start).
fn neighbours(track: &Track, id: ClipId) -> (Tick, Tick) {
    let idx = track.items.iter().position(|i| i.id == id).unwrap_or(0);
    let prev_end = if idx > 0 { track.items[idx - 1].end() } else { Tick::ZERO };
    let next_start = track.items.get(idx + 1).map(|i| i.start).unwrap_or(Tick::MAX);
    (prev_end, next_start)
}

/// Compute the clamped delta a trim may apply (for UI feedback while dragging).
pub fn clamp_trim(seq: &Sequence, clip: ClipId, edge: Edge, mode: TrimMode, delta: Tick, ctx: &EditCtx) -> Result<Tick> {
    let (tid, it) = seq.find_item(clip).ok_or(EditError::NoItem(clip))?;
    let tr = seq.track(tid).ok_or(EditError::NoTrack(tid))?;
    let (prev_end, next_start) = neighbours(tr, clip);
    let (longer, shorter) = (extension(ctx, it, edge), shortening(ctx, it, edge));
    Ok(match edge {
        Edge::In => {
            let lo = if mode == TrimMode::Regular { (-(it.start - prev_end)).max(-longer) } else { -longer };
            delta.clamp(lo, shorter)
        }
        Edge::Out => {
            let hi = if mode == TrimMode::Regular { (next_start - it.end()).min(longer) } else { longer };
            delta.clamp(-shorter, hi.max(-shorter))
        }
    })
}

/// Trim one edge of an item (Selection-tool edge drag = Regular; Ripple tool = Ripple).
/// Linked partners should be trimmed by the caller with the same delta.
pub fn trim(seq: &mut Sequence, clip: ClipId, edge: Edge, mode: TrimMode, delta: Tick, ctx: &mut EditCtx) -> Result<Tick> {
    let d = clamp_trim(seq, clip, edge, mode, delta, ctx)?;
    if d == Tick::ZERO {
        return Ok(d);
    }
    let (tid, it) = seq.find_item(clip).ok_or(EditError::NoItem(clip))?;
    let old_end = it.end();
    let old_start = it.start;
    let own_link = it.link;
    let mut work = seq.clone();
    {
        let (_, it) = work.find_item_mut(clip).ok_or(EditError::NoItem(clip))?;
        trim_edge(it, edge, d);
        if edge == Edge::In && mode == TrimMode::Regular {
            it.start += d;
        }
    }
    if mode == TrimMode::Ripple {
        let (at, shift) = match edge {
            Edge::In => (old_start + Tick(1), -d),
            Edge::Out => (old_end, d),
        };
        for tr in work.all_tracks_mut() {
            if tr.locked {
                continue;
            }
            if tr.id == tid || tr.sync_lock {
                // the stretch that closes: a shorter head takes it from just after the cut, a
                // shorter tail from just before it
                let closing = if edge == Edge::In { TimeRange::new(old_start, -shift) } else { TimeRange::new(at + shift, -shift) };
                // (the clip's own linked partners are the caller's to trim or leave)
                let in_the_way = tr.items.iter().any(|i| i.range().overlaps(&closing) && (own_link.is_none() || i.link != own_link));
                if tr.id != tid && shift < Tick::ZERO && in_the_way {
                    return Err(EditError::SyncLockConflict(track_label(seq, tr.id)));
                }
                let from = if edge == Edge::In { old_start + Tick(1) } else { old_end };
                for i in &mut tr.items {
                    if i.id != clip && i.start >= from {
                        i.start += shift;
                    }
                }
                tr.sort();
            }
        }
        ripple_trim_captions(&mut work, edge, at, shift)?;
    }
    transitions_follow_cuts(seq, &mut work, ctx.min_duration);
    work.check().map_err(EditError::Other)?;
    *seq = work;
    Ok(d)
}

/// Ripple-trim one edge of a group of linked items (e.g. a clip and its audio partners) as a single
/// edit: every member's edge moves by the same delta, later material on the members' tracks and on
/// sync-locked tracks shifts by the change, and so does a clip that starts before the cut, reaches
/// past it and is linked to a clip that shifts (a split edit). The edit is refused when it would
/// overwrite material on a sync-locked track, or when such a linked clip has no room to follow.
pub fn ripple_trim_group(seq: &mut Sequence, clips: &[ClipId], edge: Edge, delta: Tick, ctx: &mut EditCtx) -> Result<Tick> {
    let Some(&first) = clips.first() else { return Ok(Tick::ZERO) };
    let mut d = delta;
    for c in clips {
        let x = clamp_trim(seq, *c, edge, TrimMode::Ripple, d, ctx)?;
        if x.abs() < d.abs() {
            d = x;
        }
    }
    if d == Tick::ZERO {
        return Ok(d);
    }
    let mut work = seq.clone();
    // track → shift origin for the members on it
    let mut origins: Vec<(TrackId, Tick)> = Vec::new();
    for c in clips {
        let (tid, it) = work.find_item_mut(*c).ok_or(EditError::NoItem(*c))?;
        let from = match edge {
            Edge::In => it.start + Tick(1),
            Edge::Out => it.end(),
        };
        trim_edge(it, edge, d);
        if !origins.iter().any(|(t, _)| *t == tid) {
            origins.push((tid, from));
        }
    }
    // a shorter or longer head: the cut is the latest member's start (a sound that leads its picture
    // starts earlier), whichever member was grabbed
    let main_from = if edge == Edge::In {
        origins.iter().map(|o| o.1).max().unwrap_or_default()
    } else {
        let (tid, _) = seq.find_item(first).ok_or(EditError::NoItem(first))?;
        origins.iter().find(|(t, _)| *t == tid).map(|o| o.1).unwrap_or_default()
    };
    let shift = if edge == Edge::In { -d } else { d };
    // where the shift starts on each track that ripples: the members' tracks and the sync-locked ones
    let rippling: Vec<(TrackId, Tick, bool)> = work
        .all_tracks()
        .filter(|tr| !tr.locked)
        .filter_map(|tr| match origins.iter().find(|(t, _)| *t == tr.id) {
            Some(o) => Some((tr.id, o.1, true)),
            None => tr.sync_lock.then_some((tr.id, main_from, false)),
        })
        .collect();
    // A split edit: the linked partner of a later clip can start before the shift does and reach
    // past it (its sound leads the cut). It follows the clip it is linked to, or the two would
    // drift apart.
    // (the trimmed clips' own partners are trimmed, or left alone, by the caller: they never follow)
    let own_links: Vec<u64> = clips.iter().filter_map(|c| work.find_item(*c).and_then(|(_, i)| i.link)).collect();
    let mut shifting_links: Vec<u64> = Vec::new();
    for (tid, from, _) in &rippling {
        let Some(tr) = work.track(*tid) else { continue };
        let later = tr.items.iter().filter(|i| !clips.contains(&i.id) && i.start >= *from);
        shifting_links.extend(later.filter_map(|i| i.link).filter(|l| !own_links.contains(l)));
    }
    // every linked clip: its link, and where it is and ends
    let linked: Vec<(u64, ClipId, Tick)> =
        work.all_tracks().flat_map(|tr| tr.items.iter().filter_map(|i| i.link.map(|l| (l, i.id, i.end())))).collect();
    for (tid, from, member) in rippling {
        let Some(tr) = work.track_mut(tid) else { continue };
        let follows = |i: &TrackItem| i.start < from && i.end() > from && i.link.is_some_and(|l| shifting_links.contains(&l));
        // An L cut: the sound of a clip that ends at the cut runs on into the shortened head. That clip
        // stays put, so its sound stays with it and the L cut still ends where it did. (Unlinked material
        // across the cut, a music bed, still refuses, and so does a linked clip whose partner reaches past
        // the cut.)
        let stays = |i: &TrackItem| {
            let cut = from - Tick(1);
            let mut partners = linked.iter().filter(|p| Some(p.0) == i.link && p.1 != i.id).peekable();
            edge == Edge::In
                && i.start < cut
                && i.link.is_some_and(|l| !own_links.contains(&l))
                && partners.peek().is_some()
                && partners.all(|p| p.2 <= cut)
        };
        if !member && shift < Tick::ZERO {
            // a shorter head closes the stretch just after the cut, a shorter tail the one before it
            let closing = if edge == Edge::In { TimeRange::new(from - Tick(1), -shift) } else { TimeRange::new(from + shift, -shift) };
            let own = |i: &TrackItem| i.link.is_some_and(|l| own_links.contains(&l));
            if tr.items.iter().any(|i| i.range().overlaps(&closing) && !follows(i) && !own(i) && !stays(i)) {
                return Err(EditError::SyncLockConflict(track_label(seq, tid)));
            }
        }
        let followers: Vec<ClipId> = tr.items.iter().filter(|i| !clips.contains(&i.id) && follows(i)).map(|i| i.id).collect();
        for i in &mut tr.items {
            if !clips.contains(&i.id) && (i.start >= from || followers.contains(&i.id)) {
                i.start += shift;
            }
        }
        tr.sort();
        // a transition into a follower from a clip that stayed behind no longer sits on a cut
        let ends: Vec<(ClipId, Tick)> = tr.items.iter().map(|i| (i.id, i.end())).collect();
        let starts: Vec<(ClipId, Tick)> = tr.items.iter().map(|i| (i.id, i.start)).collect();
        tr.transitions.retain(|t| match (t.from, t.to) {
            (Some(a), Some(b)) if followers.contains(&b) => {
                ends.iter().find(|e| e.0 == a).map(|e| e.1) == starts.iter().find(|x| x.0 == b).map(|x| x.1)
            }
            _ => true,
        });
        // a follower with no room (a clip in its way, or the sequence start) blocks the edit
        if tr.items.first().is_some_and(|i| i.start < Tick::ZERO) || tr.items.windows(2).any(|w| w[0].end() > w[1].start) {
            return Err(EditError::SyncLockConflict(track_label(seq, tr.id)));
        }
    }
    ripple_trim_captions(&mut work, edge, main_from, shift)?;
    transitions_follow_cuts(seq, &mut work, ctx.min_duration);
    work.check().map_err(EditError::Other)?;
    *seq = work;
    Ok(d)
}

/// The delta a [`roll`] of `delta` applies: the cut stops at the media of both clips and leaves
/// each at least one frame.
pub fn clamp_roll(seq: &Sequence, left: ClipId, right: ClipId, delta: Tick, ctx: &EditCtx) -> Result<Tick> {
    let (lt, l) = seq.find_item(left).ok_or(EditError::NoItem(left))?;
    let (rt, r) = seq.find_item(right).ok_or(EditError::NoItem(right))?;
    if lt != rt || left == right || l.end() != r.start {
        return Err(EditError::Other("items are not adjacent".into()));
    }
    let d = delta.max(-shortening(ctx, l, Edge::Out)).min(shortening(ctx, r, Edge::In));
    Ok(d.min(extension(ctx, l, Edge::Out)).max(-extension(ctx, r, Edge::In)))
}

/// Rolling edit between two adjacent items on one track: moves the cut by `delta`.
pub fn roll(seq: &mut Sequence, left: ClipId, right: ClipId, delta: Tick, ctx: &mut EditCtx) -> Result<Tick> {
    let d = clamp_roll(seq, left, right, delta, ctx)?;
    if d == Tick::ZERO {
        return Ok(d);
    }
    let before = seq.clone();
    let (_, l) = seq.find_item_mut(left).ok_or(EditError::NoItem(left))?;
    trim_edge(l, Edge::Out, d);
    let (_, r) = seq.find_item_mut(right).ok_or(EditError::NoItem(right))?;
    trim_edge(r, Edge::In, d);
    r.start += d;
    transitions_follow_cuts(&before, seq, ctx.min_duration);
    Ok(d)
}

/// The media delta a [`slip`] of `delta_media` applies: the clip stays inside its media.
pub fn clamp_slip(seq: &Sequence, clip: ClipId, delta_media: Tick, ctx: &EditCtx) -> Result<Tick> {
    let (_, it) = seq.find_item(clip).ok_or(EditError::NoItem(clip))?;
    let used = src_of(it.duration, it.speed);
    // A clip that already runs past its media's end stays where it is rather than being pulled back.
    let max_in = media_len(ctx, it).map(|m| (m - used).max(it.source_in)).unwrap_or(Tick::MAX);
    let lo = if it.frame_hold.is_some() { it.source_in.min(Tick::ZERO) } else { (ctx.media_start)(it.item) };
    Ok((it.source_in + delta_media).clamp(lo, max_in.max(lo)) - it.source_in)
}

/// Slip: change which part of the media an item shows without moving it.
pub fn slip(seq: &mut Sequence, clip: ClipId, delta_media: Tick, ctx: &mut EditCtx) -> Result<Tick> {
    let d = clamp_slip(seq, clip, delta_media, ctx)?;
    let (_, it) = seq.find_item_mut(clip).ok_or(EditError::NoItem(clip))?;
    it.source_in += d;
    Ok(d)
}

/// The clips a slide of `clip` trims: the ones that touch it on its track, before and after.
fn slide_neighbours(track: &Track, clip: ClipId) -> Result<(Option<&TrackItem>, Option<&TrackItem>)> {
    let idx = track.items.iter().position(|i| i.id == clip).ok_or(EditError::NoItem(clip))?;
    let it = &track.items[idx];
    let prev = idx.checked_sub(1).and_then(|i| track.items.get(i)).filter(|p| p.end() == it.start);
    let next = track.items.get(idx + 1).filter(|n| n.start == it.end());
    Ok((prev, next))
}

/// The delta a [`slide`] of `delta` applies: the clip stays between its neighbours, which keep a
/// frame each and stay inside their media.
pub fn clamp_slide(seq: &Sequence, clip: ClipId, delta: Tick, ctx: &EditCtx) -> Result<Tick> {
    let (tid, it) = seq.find_item(clip).ok_or(EditError::NoItem(clip))?;
    let tr = seq.track(tid).ok_or(EditError::NoTrack(tid))?;
    let (prev, next) = slide_neighbours(tr, clip)?;
    let mut d = delta;
    if let Some(p) = prev {
        d = d.max(-shortening(ctx, p, Edge::Out));
        d = d.min(extension(ctx, p, Edge::Out));
    } else {
        d = d.max(-(it.start - neighbours(tr, clip).0));
    }
    if let Some(n) = next {
        d = d.min(shortening(ctx, n, Edge::In));
        d = d.max(-extension(ctx, n, Edge::In));
    } else {
        d = d.min(neighbours(tr, clip).1 - it.end());
    }
    Ok(d)
}

/// Slide: move an item between its neighbours, trimming them to keep the gapless span.
pub fn slide(seq: &mut Sequence, clip: ClipId, delta: Tick, ctx: &mut EditCtx) -> Result<Tick> {
    let d = clamp_slide(seq, clip, delta, ctx)?;
    if d == Tick::ZERO {
        return Ok(d);
    }
    let (tid, _) = seq.find_item(clip).ok_or(EditError::NoItem(clip))?;
    let (prev, next) = slide_neighbours(seq.track(tid).ok_or(EditError::NoTrack(tid))?, clip)?;
    let (prev, next) = (prev.cloned(), next.cloned());
    let before = seq.clone();
    let t = seq.track_mut(tid).ok_or(EditError::NoTrack(tid))?;
    if let Some(p) = prev {
        let pi = t.item_mut(p.id).ok_or(EditError::NoItem(p.id))?;
        trim_edge(pi, Edge::Out, d);
    }
    if let Some(n) = next {
        let ni = t.item_mut(n.id).ok_or(EditError::NoItem(n.id))?;
        trim_edge(ni, Edge::In, d);
        ni.start += d;
    }
    let me = t.item_mut(clip).ok_or(EditError::NoItem(clip))?;
    me.start += d;
    transitions_follow_cuts(&before, seq, ctx.min_duration);
    Ok(d)
}

/// The delta a [`rate_stretch`] of `delta` applies: the edge stops at the neighbour and leaves a frame.
pub fn clamp_stretch(seq: &Sequence, clip: ClipId, edge: Edge, delta: Tick, ctx: &EditCtx) -> Result<Tick> {
    let (tid, it) = seq.find_item(clip).ok_or(EditError::NoItem(clip))?;
    let tr = seq.track(tid).ok_or(EditError::NoTrack(tid))?;
    let (prev_end, next_start) = neighbours(tr, clip);
    Ok(match edge {
        Edge::Out => delta.clamp(-(it.duration - ctx.min_duration), next_start - it.end()),
        Edge::In => delta.clamp(-(it.start - prev_end), it.duration - ctx.min_duration),
    })
}

/// Rate stretch: change an item's duration by dragging an edge, adjusting speed to keep the same media.
pub fn rate_stretch(seq: &mut Sequence, clip: ClipId, edge: Edge, delta: Tick, ctx: &mut EditCtx) -> Result<f64> {
    let d = clamp_stretch(seq, clip, edge, delta, ctx)?;
    let (_, it) = seq.find_item(clip).ok_or(EditError::NoItem(clip))?;
    let src_len = it.source_out() - it.source_in;
    let new_dur = match edge {
        Edge::Out => it.duration + d,
        Edge::In => it.duration - d,
    };
    let speed = src_len.0 as f64 / new_dur.0 as f64;
    let before = seq.clone();
    let (_, it) = seq.find_item_mut(clip).ok_or(EditError::NoItem(clip))?;
    if edge == Edge::In {
        it.start += d;
    }
    it.duration = new_dur;
    it.speed = speed;
    transitions_follow_cuts(&before, seq, ctx.min_duration);
    Ok(speed)
}

/// Set speed/duration (Clip ▸ Speed/Duration…). `ripple` shifts following material.
pub fn set_speed(seq: &mut Sequence, clip: ClipId, speed: f64, reverse: bool, ripple: bool, ctx: &mut EditCtx) -> Result<()> {
    set_speed_group(seq, &[clip], speed, reverse, ripple, ctx)
}

/// The length `item` has at `speed`.
fn length_at(item: &TrackItem, speed: f64, ctx: &EditCtx) -> Tick {
    let src_len = item.source_out() - item.source_in;
    // a tiny speed saturates the cast: keep the clip's end representable
    let room = Tick(Tick::MAX.0.saturating_sub(item.start.0.max(0)));
    Tick((src_len.0 as f64 / speed).round() as i64).min(room).max(ctx.min_duration)
}

/// Speed/Duration on several groups of clips, one after the other, each as in [`set_speed_group`]. When, with `ripple`,
/// all the clips are on tracks of their own, end at the same time and change by the same length, they are one group:
/// the later material moves once.
pub fn set_speed_groups(seq: &mut Sequence, groups: &[Vec<ClipId>], speed: f64, reverse: bool, ripple: bool, ctx: &mut EditCtx) -> Result<()> {
    let clips = groups.concat();
    let mut tracks = HashSet::new();
    let mut places = clips.iter().map(|clip| {
        let (track, item) = seq.find_item(*clip)?;
        tracks.insert(track).then(|| (item.end(), length_at(item, speed, ctx) - item.duration))
    });
    let first = places.next().flatten();
    if groups.len() == 1 || ripple && first.is_some() && places.all(|place| place == first) {
        return set_speed_group(seq, &clips, speed, reverse, ripple, ctx);
    }
    let mut work = seq.clone();
    for group in groups {
        set_speed_group(&mut work, group, speed, reverse, ripple, ctx)?;
    }
    *seq = work;
    Ok(())
}

/// Speed/Duration on a clip and its linked partners on other tracks (its sound) as a single edit.
/// `clips` holds at most one clip per track. Every member takes the speed, and with `ripple` the
/// later material moves once, on the members' tracks and on sync-locked tracks. Rippling each
/// member on its own would move the later clips once per member. When the members' lengths change
/// by different amounts (a split edit), the later material moves by the largest change, so no
/// member is overlapped and the tracks stay in sync. Nothing changes when the edit fails.
pub fn set_speed_group(seq: &mut Sequence, clips: &[ClipId], speed: f64, reverse: bool, ripple: bool, ctx: &mut EditCtx) -> Result<()> {
    if !(speed.is_finite() && speed > 0.0) {
        return Err(EditError::Other("speed must be positive".into()));
    }
    let mut work = seq.clone();
    // per member track: where its later material starts, and by how much the member's length changed
    let mut origins: Vec<(TrackId, Tick, Tick)> = Vec::new();
    for clip in clips {
        let (tid, it) = work.find_item(*clip).ok_or(EditError::NoItem(*clip))?;
        if origins.iter().any(|o| o.0 == tid) {
            return Err(EditError::Other("clips on one track change speed one at a time".into()));
        }
        let mut new_dur = length_at(it, speed, ctx);
        let old_end = it.end();
        let tr = work.track(tid).ok_or(EditError::NoTrack(tid))?;
        let (_, next_start) = neighbours(tr, *clip);
        if !ripple {
            new_dur = new_dur.min(next_start - it.start);
        }
        let delta = new_dur - it.duration;
        let (_, it) = work.find_item_mut(*clip).ok_or(EditError::NoItem(*clip))?;
        it.speed = speed;
        it.reverse = reverse;
        it.duration = new_dur;
        origins.push((tid, old_end, delta));
    }
    let main_from = origins.first().map(|o| o.1).unwrap_or_default();
    let shift = origins.iter().map(|o| o.2).max().unwrap_or_default();
    if ripple && shift != Tick::ZERO {
        for tr in work.all_tracks_mut() {
            if tr.locked {
                continue;
            }
            let member = origins.iter().find(|o| o.0 == tr.id).map(|o| o.1);
            if member.is_none() && !tr.sync_lock {
                continue;
            }
            let from = member.unwrap_or(main_from);
            for i in &mut tr.items {
                if !clips.contains(&i.id) && i.start >= from {
                    // later clips must still end on the representable timeline
                    let start = i.start.0.checked_add(shift.0).filter(|s| s.checked_add(i.duration.0).is_some());
                    i.start =
                        Tick(start.ok_or_else(|| EditError::Other("the speed change would move later clips past the end of the timeline".into()))?);
                }
            }
            tr.sort();
        }
    }
    transitions_follow_cuts(seq, &mut work, ctx.min_duration);
    work.check().map_err(EditError::Other)?;
    *seq = work;
    Ok(())
}

/// Add a transition at the cut between `from` and `to` (or at a single clip edge).
pub fn add_transition(seq: &mut Sequence, track: TrackId, mut tr: Transition, ctx: &mut EditCtx) -> Result<TransitionId> {
    let t = seq.track_mut(track).ok_or(EditError::NoTrack(track))?;
    if t.locked {
        return Err(EditError::Locked);
    }
    tr.id = TransitionId(ctx.alloc());
    // Replace an existing transition at the same place.
    t.transitions.retain(|x| !(x.range().overlaps(&tr.range()) && (x.from == tr.from || x.to == tr.to)));
    let id = tr.id;
    t.transitions.push(tr);
    t.sort();
    Ok(id)
}

#[cfg(test)]
mod tests;
