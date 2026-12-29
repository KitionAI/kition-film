//! Multi-camera editing: switching angles, recording cuts live, healing through edits and
//! flattening multi-camera clips into the clips they show.
//!
//! A multi-camera clip is a track item whose [`TrackItem::multicam`] is set; it refers to a
//! multi-camera source sequence. Its angle is a camera index of that source.

use std::collections::HashMap;

use kition_film_project::mixer::{FADER_MIN_DB, LANE_MUTE, LANE_VOLUME};
use kition_film_project::{ClipId, EffectInstance, Interpolation, ItemId, MulticamSel, Sequence, Track, TrackId, TrackItem, TrackKind};
use kition_media_time::{Tick, TimeRange};

use crate::{EditCtx, EditError, Result, remove_orphan_transitions, split_track_at};

/// Whether `it` is a multi-camera clip (enabled or not).
pub fn is_multicam(it: &TrackItem) -> bool {
    it.multicam.is_some()
}

/// Set the angle of multi-camera clips. Returns how many changed.
pub fn set_angle(seq: &mut Sequence, clips: &[ClipId], angle: u32) -> usize {
    let mut n = 0;
    for t in seq.all_tracks_mut() {
        if t.locked {
            continue;
        }
        for it in t.items.iter_mut().filter(|i| clips.contains(&i.id)) {
            if let Some(m) = &mut it.multicam
                && m.angle != angle
            {
                m.angle = angle;
                n += 1;
            }
        }
    }
    n
}

/// Enable or disable multi-camera behaviour of clips (Multi-Camera ▸ Enable). Clips that are not
/// multi-camera clips are left alone. Returns how many changed.
pub fn set_enabled(seq: &mut Sequence, clips: &[ClipId], enabled: bool) -> usize {
    let mut n = 0;
    for t in seq.all_tracks_mut() {
        for it in t.items.iter_mut().filter(|i| clips.contains(&i.id)) {
            if let Some(m) = &mut it.multicam
                && m.enabled != enabled
            {
                m.enabled = enabled;
                n += 1;
            }
        }
    }
    n
}

/// Two adjacent pieces of one multi-camera clip that a cut between them would not change.
fn continuous(a: &TrackItem, b: &TrackItem) -> bool {
    a.end() == b.start
        && a.item == b.item
        && a.multicam.is_some()
        && a.multicam == b.multicam
        && a.speed == b.speed
        && !a.reverse
        && !b.reverse
        && a.frame_hold.is_none()
        && b.frame_hold.is_none()
        && a.source_out() == b.source_in
        && a.enabled == b.enabled
        && a.gain == b.gain
        && a.effects == b.effects
}

/// Remove through edits between pieces of the same multi-camera clip showing the same angle,
/// for edit points in `range` (inclusive of its ends). Returns the ids of the removed pieces.
pub fn heal_track(track: &mut Track, range: TimeRange) -> Vec<ClipId> {
    let mut removed = Vec::new();
    let mut i = 0;
    while i + 1 < track.items.len() {
        let (a, b) = (&track.items[i], &track.items[i + 1]);
        let at = b.start;
        if at >= range.start && at <= range.end() && continuous(a, b) {
            let (aid, bid) = (a.id, b.id);
            let dur = b.duration;
            track.items[i].duration += dur;
            track.items.remove(i + 1);
            crate::through::heal_transitions(track, aid, bid);
            removed.push(bid);
        } else {
            i += 1;
        }
    }
    remove_orphan_transitions(track);
    removed
}

/// One live switch: from `time` on, show `angle`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cut {
    pub time: Tick,
    pub angle: u32,
}

/// Apply a recording pass: on `tracks`, the multi-camera clips of `source` get angle `cuts[i].angle` from
/// `cuts[i].time` until the next cut, the last one until `end`. Clips are split at each cut and at
/// `end`; afterwards through edits inside the recorded range are healed, so pressing the angle that
/// is already showing adds no edit. Locked tracks are skipped. Returns the number of edit points
/// in the recorded range after the pass.
pub fn record(seq: &mut Sequence, tracks: &[TrackId], source: ItemId, cuts: &[Cut], end: Tick, ctx: &mut EditCtx) -> usize {
    let mut cuts: Vec<Cut> = cuts.iter().copied().filter(|c| c.time < end).collect();
    cuts.sort_by_key(|c| c.time);
    // two presses at one time: the later wins
    let mut dedup: Vec<Cut> = Vec::new();
    for c in cuts {
        match dedup.last_mut() {
            Some(l) if l.time == c.time => *l = c,
            _ => dedup.push(c),
        }
    }
    let Some(first) = dedup.first().map(|c| c.time) else { return 0 };
    let mut links = HashMap::new();
    // edit points: the times from the first cut to the stop point where a piece of the clip meets
    // the piece before it, counted once however many tracks were recorded
    let mut points: Vec<Tick> = Vec::new();
    for tr in seq.all_tracks_mut() {
        if tr.locked || !tracks.contains(&tr.id) {
            continue;
        }
        let mc_at = |tr: &Track, t: Tick| tr.items.iter().any(|i| i.start < t && t < i.end() && is_multicam(i) && i.item == source);
        for t in dedup.iter().map(|c| c.time).chain([end]) {
            if mc_at(tr, t) {
                split_track_at(tr, t, ctx, &mut links);
            }
        }
        for (k, c) in dedup.iter().enumerate() {
            let r_end = dedup.get(k + 1).map_or(end, |n| n.time);
            for it in tr.items.iter_mut().filter(|i| i.start >= c.time && i.end() <= r_end && i.item == source) {
                if let Some(m) = &mut it.multicam {
                    m.angle = c.angle;
                }
            }
        }
        heal_track(tr, TimeRange::from_bounds(first, end));
        for w in tr.items.windows(2) {
            let (a, b) = (&w[0], &w[1]);
            if a.end() == b.start && b.start >= first && b.start <= end && a.item == source && b.item == source && !points.contains(&b.start) {
                points.push(b.start);
            }
        }
    }
    points.len()
}

/// Carry the source fader on each piece, leaving the destination track and its other clips alone.
fn flatten_sound(piece: &mut TrackItem, track: &Track, outer: &TrackItem) -> Result<()> {
    if track.mixer.mode.reads() && [LANE_MUTE, LANE_VOLUME].iter().any(|key| track.lane(key).is_some_and(|p| p.is_animated())) {
        return Err(EditError::Other(format!("can't flatten automated mute or volume on {}", track.name)));
    }
    piece.enabled &= outer.enabled && track.enabled && !track.muted && !outer.audio_mixing.as_ref().is_some_and(|mix| mix.mute);
    // A fader at the bottom stays silent even when a later stage adds gain.
    if track.volume <= FADER_MIN_DB || outer.gain <= FADER_MIN_DB {
        piece.enabled = false;
    } else if piece.gain > FADER_MIN_DB {
        let gain = piece.gain + track.volume + outer.gain;
        if gain <= FADER_MIN_DB || gain > 96.0 {
            return Err(EditError::Other(format!("combined gain on {} is outside the clip gain range", track.name)));
        }
        piece.gain = gain;
    }
    Ok(())
}

/// Outer keys use sequence time. Map them to the camera's media time while the
/// piece still starts at its position in the source sequence.
fn camera_keys(effect: &mut EffectInstance, piece: &TrackItem) -> Result<()> {
    let cannot = || EditError::Other(format!("can't keep the animation of {} when flattening this camera", effect.effect));
    let masks = effect.masks.iter_mut().flat_map(|m| m.params_mut());
    for param in effect.params.values_mut().chain(masks) {
        let keys = &mut param.keyframes;
        if keys.is_empty() {
            continue;
        }
        if piece.frame_hold.is_some() && piece.hold_filters && keys.len() > 1 {
            return Err(cannot());
        }
        if piece.reverse && keys.len() > 1 {
            // A hold switches on the far end of the segment. Reversing the
            // keys alone would hold the other value.
            if keys.windows(2).any(|pair| {
                pair[0].interp == Interpolation::Hold
                    || !pair[0].value.interpolates()
                    || pair[0].value.as_path().map(|p| p.len()) != pair[1].value.as_path().map(|p| p.len())
            }) {
                return Err(cannot());
            }
            // Mirror the two handles. A Bezier key also eases into the next key.
            let mut from_bezier = false;
            for key in &mut *keys {
                use Interpolation::*;
                let both = matches!(key.interp, Bezier | ContinuousBezier | AutoBezier);
                let incoming = both || from_bezier || key.interp == EaseIn;
                let outgoing = both || key.interp == EaseOut;
                from_bezier = matches!(key.interp, Bezier | ContinuousBezier);
                key.interp = match (incoming, outgoing) {
                    (true, true) => AutoBezier,
                    (true, false) => EaseOut,
                    (false, true) => EaseIn,
                    (false, false) => Linear,
                };
                std::mem::swap(&mut key.in_influence, &mut key.out_influence);
            }
            keys.reverse();
        }
        for key in &mut *keys {
            key.time = piece.moving_source_time_at(key.time);
            if !(Tick::MIN..=Tick::MAX).contains(&key.time) {
                return Err(cannot());
            }
        }
        if keys.windows(2).any(|pair| pair[0].time >= pair[1].time) {
            return Err(cannot());
        }
    }
    Ok(())
}

/// The clips a multi-camera (or any nested) clip shows, as track items of the outer sequence:
/// the parts of `source_track`'s items inside the clip's source range, moved to timeline time.
/// Inner links are remapped through `links` (so a flattened video/audio pair stays linked).
/// Fails when the outer clip has a speed change, reverse or frame hold (no exact flattening).
pub fn flatten_items(outer: &TrackItem, source_track: &Track, ctx: &mut EditCtx, links: &mut HashMap<u64, u64>) -> Result<Vec<TrackItem>> {
    if (outer.speed - 1.0).abs() > 1e-9 || outer.reverse || outer.frame_hold.is_some() {
        return Err(EditError::Other("can't flatten a clip with a speed change, reverse or frame hold".into()));
    }
    let range = TimeRange::from_bounds(outer.source_in, outer.source_out());
    let mut out = Vec::new();
    for camera in &source_track.items {
        let Some(mut it) = crate::through::clip_item_to(camera, range) else { continue };
        if let Some(own) = camera.effects.iter().find(|own| own.runs_with_its_clip())
            && it.range() != camera.range()
        {
            let name = own.def().map_or(own.effect.as_str(), |def| def.name);
            return Err(EditError::Other(format!(
                "can't flatten {name} on a camera: it runs through the camera's whole clip, and a part of it shows"
            )));
        }
        if source_track.kind == TrackKind::Audio {
            flatten_sound(&mut it, source_track, outer)?;
        }
        let moved = it.effects.iter().any(|own| own.effect == "motion" && !own.is_default_intrinsic());
        // Each fixed effect has its own slot. A camera's Motion leaves room for
        // the outer clip's Opacity, including its masks.
        for e in &outer.effects {
            if e.is_default_intrinsic() {
                continue;
            }
            let name = e.def().map_or(e.effect.as_str(), |def| def.name);
            // A mask lies on the clip's picture: under the camera's own Motion it would move with it.
            if !e.masks.is_empty() && moved {
                return Err(EditError::Other(format!("can't flatten the masks of {name} over a camera with its own Motion")));
            }
            if e.runs_with_its_clip() && (it.start, it.duration) != (range.start, range.duration) {
                return Err(EditError::Other(format!("can't flatten {name}: it runs through the whole clip, and this camera shows a part of it")));
            }
            let mut copied = e.clone();
            camera_keys(&mut copied, &it)?;
            if let Some(def) = e.def().filter(|d| d.intrinsic)
                && let Some(slot) = it.effect_mut(&e.effect)
            {
                if !slot.is_default_intrinsic() {
                    return Err(EditError::Other(format!("can't flatten changes to {} on both the clip and its camera", def.name)));
                }
                *slot = copied;
            } else {
                it.effects.push(copied);
            }
        }
        it.start = outer.start + (it.start - range.start);
        it.id = ClipId(ctx.alloc());
        it.link = it.link.map(|l| *links.entry(l).or_insert_with(|| ctx.alloc()));
        it.group = None;
        out.push(it);
    }
    Ok(out)
}

/// Replace a multi-camera clip on `track` by `pieces` (from [`flatten_items`]); pieces whose
/// track is not `track` go to the tracks given with them. Returns the new ids.
pub fn replace_with(seq: &mut Sequence, clip: ClipId, pieces: Vec<(TrackId, TrackItem)>, ctx: &mut EditCtx) -> Result<Vec<ClipId>> {
    let (tid, _) = seq.find_item(clip).ok_or(EditError::NoItem(clip))?;
    let t = seq.track_mut(tid).ok_or(EditError::NoTrack(tid))?;
    if t.locked {
        return Err(EditError::Locked);
    }
    t.items.retain(|i| i.id != clip);
    remove_orphan_transitions(t);
    crate::overwrite(seq, pieces, ctx)
}

/// The multi-camera selection a freshly edited multi-camera clip gets.
pub fn default_sel(angle: u32) -> MulticamSel {
    MulticamSel { enabled: true, angle }
}
