//! The project as an agent reads it (`film_inspect`'s `details`): every member in the form the
//! agent's commands take it back, objects by typed id, times in ticks on their sequence, which
//! Kition gives the agent in seconds as it does every time: `kit.json` declares the details
//! (`agent.details`), each time member `"unit": "tick"`.

use kition_film_engine::Session;
use kition_film_engine::project::{ItemId, ItemKind, Project, ProjectItem, Sequence, Track, TrackItem, TrackKind, TransitionAlign, graphic};
use serde_json::{Map, Value, json};

use super::keys::{effect_json, layer_word, param_json};
use super::time::{rate_json, tick_json};
use super::typed;

/// The project's media and sequences.
pub(crate) fn project(s: &Session) -> Value {
    let mut ids = Vec::new();
    s.project.root.all_items(&mut ids);
    let items: Vec<Value> = ids.iter().filter_map(|id| s.project.item(*id)).filter_map(|item| item_json(&s.project, item)).collect();
    let sequences: Vec<Value> =
        ids.iter().filter_map(|id| s.project.item(*id)).filter_map(|item| Some(sequence_json(item, item.as_sequence()?))).collect();
    json!({ "items": items, "sequences": sequences })
}

/// Whether an item has a picture, and how many streams of sound: a subclip has its parent's. `None`
/// when the parent cannot be found (it is missing, or its own subclip).
pub(crate) fn plays(project: &Project, item: ItemId) -> Option<(bool, usize)> {
    let mut id = item;
    for _ in 0..16 {
        let found = project.item(id)?;
        match &found.kind {
            ItemKind::Subclip { parent, .. } => id = *parent,
            ItemKind::Media(media) => return Some((media.info.has_video(), media.info.audio_streams.len())),
            _ => return Some((found.has_video(), usize::from(found.has_audio()))),
        }
    }
    None
}

/// A project item an agent places: media, a generator, a subclip (not a sequence, not the canvas
/// a title is drawn on).
fn item_json(project: &Project, item: &ProjectItem) -> Option<Value> {
    if matches!(item.kind, ItemKind::Sequence(_) | ItemKind::Graphic { .. }) {
        return None;
    }
    let mut out = json!({ "id": typed("item", item.id.0), "name": item.name, "kind": item.kind_word() });
    let duration = item.duration();
    if duration.0 > 0 {
        out["duration"] = tick_json(duration);
    }
    let (picture, sounds) = plays(project, item.id).unwrap_or_default();
    if picture {
        out["video"] = json!(true);
    }
    if sounds > 0 {
        out["audio"] = json!(true);
    }
    Some(out)
}

fn sequence_json(item: &ProjectItem, q: &Sequence) -> Value {
    let settings = &q.settings;
    // Top first: the video tracks from the highest, then the audio tracks from A1.
    let tracks: Vec<Value> = q
        .video_tracks
        .iter()
        .enumerate()
        .rev()
        .map(|(i, t)| track_json(t, format!("V{}", i + 1)))
        .chain(q.audio_tracks.iter().enumerate().map(|(i, t)| track_json(t, format!("A{}", i + 1))))
        .collect();
    let captions: Vec<Value> = q
        .caption_tracks
        .iter()
        .enumerate()
        .map(|(i, t)| {
            json!({
                "id": typed("track", t.id.0),
                "label": format!("C{}", i + 1),
                "kind": "caption",
                "name": t.name,
                "locked": t.locked,
                "enabled": t.enabled,
                "captions": t.captions.iter().map(|c| {
                    let mut caption = json!({ "id": typed("caption", c.id.0), "start": tick_json(c.start), "duration": tick_json(c.duration), "text": c.text });
                    if let Some(speaker) = &c.speaker {
                        caption["speaker"] = json!(speaker);
                    }
                    caption
                }).collect::<Vec<_>>(),
            })
        })
        .collect();
    json!({
        "id": typed("sequence", item.id.0),
        "name": item.name,
        "width": settings.width,
        "height": settings.height,
        "frameRate": rate_json(settings.frame_rate),
        "sampleRate": settings.sample_rate,
        "duration": tick_json(q.duration()),
        "tracks": tracks,
        "captionTracks": captions,
        "markers": q.markers.iter().map(|m| json!({
            "id": typed("marker", m.id.0),
            "start": tick_json(m.start),
            "duration": tick_json(m.duration),
            "name": m.name,
            "comment": m.comment,
            "color": m.color.word(),
            "kind": serde_json::to_value(m.kind).unwrap_or(Value::Null),
        })).collect::<Vec<_>>(),
    })
}

fn track_json(t: &Track, label: String) -> Value {
    let mut out = json!({
        "id": typed("track", t.id.0),
        "label": label,
        "kind": if t.kind == TrackKind::Video { "video" } else { "audio" },
        "name": t.name,
        "locked": t.locked,
        "enabled": t.enabled,
        "clips": t.items.iter().map(clip_json).collect::<Vec<_>>(),
        "transitions": t.transitions.iter().map(|x| {
            let mut transition = Map::new();
            transition.insert("id".into(), typed("transition", x.id.0));
            transition.insert("kind".into(), json!(x.effect.effect));
            if let Some(from) = x.from {
                transition.insert("from".into(), typed("clip", from.0));
            }
            if let Some(to) = x.to {
                transition.insert("to".into(), typed("clip", to.0));
            }
            transition.insert("start".into(), tick_json(x.start));
            transition.insert("duration".into(), tick_json(x.duration));
            transition.insert("align".into(), json!(align_word(x.align)));
            transition.insert("reverse".into(), json!(x.reverse));
            for (id, param) in &x.effect.params {
                transition.insert(id.clone(), kition_film_engine::commands::param_json(x.effect.def().and_then(|d| d.param(id)), &param.value));
            }
            Value::Object(transition)
        }).collect::<Vec<_>>(),
    });
    if t.kind == TrackKind::Audio {
        out["muted"] = json!(t.muted);
        out["solo"] = json!(t.solo);
        out["volume"] = json!(t.volume);
        out["pan"] = json!(t.pan);
    }
    out
}

/// A transition's alignment as the agent writes it.
pub(crate) fn align_word(align: TransitionAlign) -> &'static str {
    match align {
        TransitionAlign::CenterAtCut => "center",
        TransitionAlign::StartAtCut => "start",
        TransitionAlign::EndAtCut => "end",
    }
}

fn clip_json(it: &TrackItem) -> Value {
    let title = it.effects.iter().any(graphic::is_layer);
    let mut out = json!({
        "id": typed("clip", it.id.0),
        "name": it.name,
        "start": tick_json(it.start),
        "duration": tick_json(it.duration),
        "sourceIn": tick_json(it.source_in),
        "speed": it.speed,
        "reverse": it.reverse,
        "enabled": it.enabled,
        "label": it.label.word(),
    });
    if title {
        out["layers"] = json!(layers_json(it));
    } else {
        out["item"] = typed("item", it.item.0);
    }
    out["effects"] = json!(it.effects.iter().filter(|e| !graphic::is_layer(e)).map(|e| effect_json(it, e)).collect::<Vec<_>>());
    out
}

/// A title's layers, back to front, as `graphics.add` and `graphics.set` take them. A shape's fill is
/// read whatever it is: a new shape written without one is not its definition's white.
pub(crate) fn layers_json(it: &TrackItem) -> Vec<Value> {
    it.effects
        .iter()
        .filter(|e| graphic::is_layer(e))
        .map(|e| {
            let mut layer = effect_json(it, e);
            layer["kind"] = json!(layer_word(&e.effect));
            if e.effect == graphic::SHAPE_LAYER
                && let Some(fill) = e.params.get("fillColor")
            {
                layer["fillColor"] = param_json(it, e, "fillColor", fill);
            }
            layer
        })
        .collect()
}
