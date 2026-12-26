//! Kition Film's projects as the SDK's neutral timeline, and back: the producer, the effect
//! catalogue the readers ask, and the two conversions.
//!
//! Every id is kept: a project's items, bins, tracks, clips, transitions and markers keep their
//! ids in the timeline (so an export is the same whatever path it takes), and a timeline read from
//! a document becomes a project fragment with the ids the reader counted (from 1, as
//! [`Project::new`] counts them).

use std::collections::{BTreeMap, HashSet};

use kition_film_geom::Vec2;
use kition_film_project::effect::{self, ParamDef, ParamKind, find_effect_by_name, option_word};
use kition_film_project::{
    AudioChannels as FilmChannels, Bin as FilmBin, BinEntry as FilmBinEntry, BinId, ClipId, EffectDef, EffectInstance, EffectKind as FilmEffectKind,
    Interpolation as FilmInterpolation, ItemId, ItemKind as FilmItemKind, Keyframe as FilmKeyframe, Label as FilmLabel, Marker as FilmMarker,
    MarkerId, MarkerKind as FilmMarkerKind, MediaClip, MediaRef, Param as FilmParam, ParamValue, Project, ProjectItem, Sequence as FilmSequence,
    SequenceSettings, Track as FilmTrack, TrackId, TrackItem, TrackKind as FilmTrackKind, Transition as FilmTransition, TransitionAlign as FilmAlign,
    TransitionId, find_effect,
};
use kition_media_time::{FrameRate, TICKS_PER_SECOND, Tick};
use kition_media_timeline::{
    AudioChannels, Bin, BinEntry, BlendMode, Catalog, Clip, Effect, EffectKind, FixedEnabled, Interpolation, Item, ItemKind, Keyframe, Label, Marker,
    MarkerKind, Media, MediaSource, Param, Point, Producer, Property, Sequence, StandardTransition, Timeline, Track, TrackKind, Transform,
    Transition, TransitionAlign, Uncarried, Value, WipeFrom,
};
use serde_json::{Value as Json, json};

/// Kition Film as the product that writes and reads interchange documents.
pub(crate) fn producer() -> Producer {
    Producer { name: "Kition Film".into(), namespace: "kition-film".into(), version: env!("CARGO_PKG_VERSION").into() }
}

// ---------------------------------------------------------------------------------------------
// The effect catalogue
// ---------------------------------------------------------------------------------------------

/// Kition Film's effects, for the readers. The fixed effects every clip carries (Motion, Opacity,
/// Time Remapping, Volume, Channel Volume, Panner) are the timeline's typed properties, not
/// effects a document names.
pub(crate) struct FilmCatalog;

impl Catalog for FilmCatalog {
    fn effect(&self, id: &str) -> Option<Effect> {
        find_effect(id).filter(|d| !d.intrinsic).map(definition)
    }

    fn effect_named(&self, name: &str) -> Option<Effect> {
        find_effect_by_name(name).filter(|d| !d.intrinsic).map(definition)
    }

    fn transition(&self, standard: StandardTransition) -> Effect {
        let id = match standard {
            StandardTransition::CrossDissolve => "crossDissolve",
            StandardTransition::FilmDissolve => "filmDissolve",
            StandardTransition::AdditiveDissolve => "additiveDissolve",
            StandardTransition::NonAdditiveDissolve => "nonAdditiveDissolve",
            StandardTransition::DipToBlack => "dipToBlack",
            StandardTransition::Wipe(_) => "wipe",
            StandardTransition::ConstantPower => "constantPower",
            StandardTransition::ConstantGain => "constantGain",
            StandardTransition::ExponentialFade => "exponentialFade",
        };
        let mut e = find_effect(id).map(definition).unwrap_or_else(|| bare(id));
        if let StandardTransition::Wipe(from) = standard
            && let Some(p) = e.param_mut("direction")
            && let Value::Choice { word, options } = &mut p.value.value
        {
            let i = match from {
                WipeFrom::North => 0,
                WipeFrom::East => 1,
                WipeFrom::South => 2,
                WipeFrom::West => 3,
            };
            if let Some(o) = options.get(i) {
                *word = o.clone();
            }
        }
        e
    }
}

/// The standard transition a film transition effect is.
fn standard_of(e: &EffectInstance) -> Option<StandardTransition> {
    Some(match e.effect.as_str() {
        "crossDissolve" => StandardTransition::CrossDissolve,
        "filmDissolve" => StandardTransition::FilmDissolve,
        "additiveDissolve" => StandardTransition::AdditiveDissolve,
        "nonAdditiveDissolve" => StandardTransition::NonAdditiveDissolve,
        "dipToBlack" => StandardTransition::DipToBlack,
        "constantPower" => StandardTransition::ConstantPower,
        "constantGain" => StandardTransition::ConstantGain,
        "exponentialFade" => StandardTransition::ExponentialFade,
        "wipe" => StandardTransition::Wipe(match e.param("direction").and_then(|p| p.value.as_f64()).unwrap_or(3.0) as u32 {
            0 => WipeFrom::North,
            1 => WipeFrom::East,
            2 => WipeFrom::South,
            _ => WipeFrom::West,
        }),
        _ => return None,
    })
}

fn effect_kind(k: FilmEffectKind) -> EffectKind {
    match k {
        FilmEffectKind::Video => EffectKind::Video,
        FilmEffectKind::Audio => EffectKind::Audio,
        FilmEffectKind::VideoTransition => EffectKind::VideoTransition,
        FilmEffectKind::AudioTransition => EffectKind::AudioTransition,
    }
}

/// An effect film does not define: its id, no name.
fn bare(id: &str) -> Effect {
    Effect { id: id.into(), name: String::new(), category: Vec::new(), kind: EffectKind::Video, enabled: true, params: Vec::new(), ext: None }
}

/// A definition with every parameter at its default.
fn definition(d: &EffectDef) -> Effect {
    Effect {
        id: d.id.into(),
        name: d.name.into(),
        category: d.category.iter().map(|c| c.to_string()).collect(),
        kind: effect_kind(d.kind),
        enabled: true,
        params: d
            .params
            .iter()
            .map(|pd| Param {
                id: pd.id.into(),
                label: pd.label.into(),
                default: value_out(Some(pd), &pd.default),
                value: Property::new(value_out(Some(pd), &pd.default)),
            })
            .collect(),
        ext: None,
    }
}

/// An effect instance as the timeline describes it: a defined effect's parameters that the
/// instance has, in the definition's order; an undefined effect (no name) with all of them.
fn describe(e: &EffectInstance) -> Effect {
    match e.def() {
        Some(d) => Effect {
            id: d.id.into(),
            name: d.name.into(),
            category: d.category.iter().map(|c| c.to_string()).collect(),
            kind: effect_kind(d.kind),
            enabled: e.enabled,
            params: d
                .params
                .iter()
                .filter_map(|pd| {
                    let p = e.params.get(pd.id)?;
                    Some(Param {
                        id: pd.id.into(),
                        label: pd.label.into(),
                        default: value_out(Some(pd), &pd.default),
                        value: property_out(Some(pd), p),
                    })
                })
                .collect(),
            ext: None,
        },
        None => Effect {
            enabled: e.enabled,
            params: e
                .params
                .iter()
                .map(|(id, p)| Param { id: id.clone(), label: id.clone(), default: value_out(None, &p.value), value: property_out(None, p) })
                .collect(),
            ..bare(&e.effect)
        },
    }
}

/// A described effect as a film effect instance: the definition's defaults, with the parameters
/// the description has.
fn instance(e: &Effect) -> EffectInstance {
    let def = find_effect(&e.id);
    let mut inst = def.map(EffectDef::instance).unwrap_or_else(|| EffectInstance {
        effect: e.id.clone(),
        enabled: true,
        params: Default::default(),
        masks: vec![],
        post_fader: false,
        audio_mixing: false,
        layer: None,
    });
    inst.enabled = e.enabled;
    for p in &e.params {
        let pd = def.and_then(|d| d.param(&p.id));
        if let Some(v) = property_in(pd, &p.value) {
            inst.params.insert(p.id.clone(), v);
        }
    }
    inst
}

// ---------------------------------------------------------------------------------------------
// Values
// ---------------------------------------------------------------------------------------------

fn options_of(pd: Option<&ParamDef>) -> &'static [&'static str] {
    match pd.map(|p| &p.kind) {
        Some(ParamKind::Choice(o)) => o,
        _ => &[],
    }
}

fn value_out(pd: Option<&ParamDef>, v: &ParamValue) -> Value {
    match v {
        ParamValue::Float(f) => Value::Number(*f),
        ParamValue::Vec2(p) => Value::Point(Point::new(p.x, p.y)),
        ParamValue::Color(c) => Value::Color(*c),
        ParamValue::Bool(b) => Value::Bool(*b),
        ParamValue::Choice(i) => {
            let options: Vec<String> = options_of(pd).iter().map(|o| option_word(o)).collect();
            let word = options.get(*i as usize).cloned().unwrap_or_else(|| i.to_string());
            Value::Choice { word, options }
        }
        ParamValue::Text(t) => Value::Text(t.clone()),
        ParamValue::Curve(c) => Value::Curve(c.clone()),
        ParamValue::Path(_) => Value::Other,
    }
}

fn value_in(pd: Option<&ParamDef>, v: &Value) -> Option<ParamValue> {
    Some(match v {
        Value::Number(f) => ParamValue::Float(*f),
        Value::Point(p) => ParamValue::Vec2(Vec2::new(p.x, p.y)),
        Value::Color(c) => ParamValue::Color(*c),
        Value::Bool(b) => ParamValue::Bool(*b),
        Value::Choice { word, options } => {
            let i = options
                .iter()
                .position(|o| o == word)
                .or_else(|| options_of(pd).iter().position(|o| option_word(o) == *word))
                .or_else(|| word.parse::<usize>().ok())
                .unwrap_or(0);
            ParamValue::Choice(i as u32)
        }
        Value::Text(t) => ParamValue::Text(t.clone()),
        Value::Curve(c) => ParamValue::Curve(c.clone()),
        Value::Other => return None,
    })
}

fn interpolation_out(i: FilmInterpolation) -> Interpolation {
    match i {
        FilmInterpolation::Linear => Interpolation::Linear,
        FilmInterpolation::Hold => Interpolation::Hold,
        FilmInterpolation::Bezier => Interpolation::Bezier,
        FilmInterpolation::AutoBezier => Interpolation::AutoBezier,
        FilmInterpolation::ContinuousBezier => Interpolation::ContinuousBezier,
        FilmInterpolation::EaseIn => Interpolation::EaseIn,
        FilmInterpolation::EaseOut => Interpolation::EaseOut,
    }
}

fn interpolation_in(i: Interpolation) -> FilmInterpolation {
    match i {
        Interpolation::Linear => FilmInterpolation::Linear,
        Interpolation::Hold => FilmInterpolation::Hold,
        Interpolation::Bezier => FilmInterpolation::Bezier,
        Interpolation::AutoBezier => FilmInterpolation::AutoBezier,
        Interpolation::ContinuousBezier => FilmInterpolation::ContinuousBezier,
        Interpolation::EaseIn => FilmInterpolation::EaseIn,
        Interpolation::EaseOut => FilmInterpolation::EaseOut,
    }
}

fn property_out(pd: Option<&ParamDef>, p: &FilmParam) -> Property {
    Property {
        value: value_out(pd, &p.value),
        keyframes: p
            .keyframes
            .iter()
            .map(|k| Keyframe {
                time: k.time,
                value: value_out(pd, &k.value),
                interpolation: interpolation_out(k.interp),
                out_influence: k.out_influence,
                in_influence: k.in_influence,
            })
            .collect(),
    }
}

fn property_in(pd: Option<&ParamDef>, p: &Property) -> Option<FilmParam> {
    let mut out = FilmParam::new(value_in(pd, &p.value)?);
    for k in &p.keyframes {
        let Some(value) = value_in(pd, &k.value) else { continue };
        out.keyframes.push(FilmKeyframe {
            time: k.time,
            value,
            interp: interpolation_in(k.interpolation),
            out_influence: k.out_influence,
            in_influence: k.in_influence,
        });
    }
    Some(out)
}

/// A fixed effect's parameter as a property (its default when the clip lacks it).
fn fixed(ti: &TrackItem, effect: &str, param: &str) -> Option<Property> {
    let pd = find_effect(effect).and_then(|d| d.param(param));
    ti.effect(effect).and_then(|e| e.param(param)).map(|p| property_out(pd, p))
}

/// The parameters of each fixed effect that are the clip's typed members (read from the effect's
/// first instance on the clip).
const FIXED: [(&str, &[&str]); 6] = [
    ("motion", &["position", "scale", "scaleWidth", "uniformScale", "rotation", "origin", "antiFlicker"]),
    ("opacity", &["opacity", "blend"]),
    ("timeRemap", &["speed"]),
    ("volume", &["level"]),
    ("channelVolume", &["left", "right"]),
    ("panner", &["balance"]),
];

/// Whether a property survives `property_in(property_out(..))` exactly: it holds no value the
/// timeline cannot carry (a mask path).
fn carried(pd: Option<&ParamDef>, p: &FilmParam) -> bool {
    let out = property_out(pd, p);
    out.value != Value::Other && out.keyframes.iter().all(|k| k.value != Value::Other)
}

/// Whether a fixed effect's parameter is carried exactly by the clip's typed member.
fn fixed_carried(effect: &str, param: &str, p: &FilmParam) -> bool {
    match (effect, param) {
        ("opacity", "blend") => p.keyframes.is_empty() && matches!(p.value, ParamValue::Choice(i) if (i as usize) < BlendMode::ALL.len()),
        ("motion", "uniformScale") => p.keyframes.is_empty() && matches!(p.value, ParamValue::Bool(_)),
        _ => carried(find_effect(effect).and_then(|d| d.param(param)), p),
    }
}

/// A clip's or a transition's film effects as stored in the timeline's extension, without the
/// parameters the timeline carries typed: the first instance's fixed-effect members (the clip's
/// typed properties) and the parameters of the other effects' descriptions.
fn effects_residue(effects: &[EffectInstance]) -> Json {
    let mut seen = HashSet::new();
    let out: Vec<Json> = effects
        .iter()
        .map(|e| {
            let mut j = to_json(e);
            let fixed = FIXED.iter().find(|(id, _)| *id == e.effect).filter(|_| e.def().is_some_and(|d| d.intrinsic));
            let strip: Vec<&str> = match fixed {
                Some((id, members)) if seen.insert(*id) => {
                    members.iter().copied().filter(|m| e.params.get(*m).is_some_and(|p| fixed_carried(id, m, p))).collect()
                }
                Some(_) => Vec::new(),
                None if e.def().is_some_and(|d| d.intrinsic) => Vec::new(),
                None => {
                    let def = e.def();
                    e.params.iter().filter(|(id, p)| carried(def.and_then(|d| d.param(id)), p)).map(|(id, _)| id.as_str()).collect()
                }
            };
            if let Some(params) = j.get_mut("params").and_then(Json::as_object_mut) {
                for id in strip {
                    params.remove(id);
                }
            }
            j
        })
        .collect();
    Json::Array(out)
}

/// The value of a fixed effect's member that the clip carries typed.
fn fixed_member(c: &Clip, effect: &str, param: &str) -> Option<FilmParam> {
    let t = &c.transform;
    let prop = match (effect, param) {
        ("opacity", "blend") => {
            return Some(FilmParam::new(ParamValue::Choice(BlendMode::ALL.iter().position(|b| *b == c.blend).unwrap_or(0) as u32)));
        }
        ("motion", "uniformScale") => return Some(FilmParam::new(ParamValue::Bool(t.uniform_scale))),
        ("motion", "position") => &t.position,
        ("motion", "scale") => &t.scale,
        ("motion", "scaleWidth") => &t.scale_width,
        ("motion", "rotation") => &t.rotation,
        ("motion", "origin") => &t.origin,
        ("motion", "antiFlicker") => &t.anti_flicker,
        ("opacity", "opacity") => &c.opacity,
        ("timeRemap", "speed") => &c.time_remap,
        ("volume", "level") => &c.volume,
        ("channelVolume", "left") => &c.channel_volume[0],
        ("channelVolume", "right") => &c.channel_volume[1],
        ("panner", "balance") => &c.pan,
        _ => return None,
    };
    property_in(find_effect(effect).and_then(|d| d.param(param)), prop)
}

/// Fill the parameters `effects_residue` left out back in: from the clip's typed members (`clip`)
/// and from the effects' descriptions, in order.
fn restore_effects(effects: &mut [EffectInstance], clip: Option<&Clip>, described: &[Effect]) {
    let mut seen = HashSet::new();
    let mut described = described.iter();
    for e in effects {
        let intrinsic = e.def().is_some_and(|d| d.intrinsic);
        match FIXED.iter().find(|(id, _)| *id == e.effect).filter(|_| intrinsic) {
            Some((id, members)) => {
                let Some(c) = clip.filter(|_| seen.insert(*id)) else { continue };
                for m in *members {
                    if !e.params.contains_key(*m)
                        && let Some(v) = fixed_member(c, id, m)
                    {
                        e.params.insert(m.to_string(), v);
                    }
                }
            }
            None if intrinsic => {}
            None => {
                let Some(d) = described.next() else { continue };
                let def = e.def();
                for p in &d.params {
                    if !e.params.contains_key(&p.id)
                        && let Some(v) = property_in(def.and_then(|x| x.param(&p.id)), &p.value)
                    {
                        e.params.insert(p.id.clone(), v);
                    }
                }
            }
        }
    }
}

/// The members of film's sequence settings that the timeline's sequence carries typed.
const TYPED_SETTINGS: [&str; 6] = ["width", "height", "frameRate", "par", "sampleRate", "dropFrame"];

fn label_out(l: FilmLabel) -> Label {
    Label::from_name(l.name()).unwrap_or(Label::Iris)
}

fn label_in(l: Label) -> FilmLabel {
    FilmLabel::from_name(l.name()).unwrap_or(FilmLabel::Iris)
}

fn marker_kind_out(k: FilmMarkerKind) -> MarkerKind {
    match k {
        FilmMarkerKind::Comment => MarkerKind::Comment,
        FilmMarkerKind::Chapter => MarkerKind::Chapter,
        FilmMarkerKind::Segmentation => MarkerKind::Segmentation,
        FilmMarkerKind::WebLink => MarkerKind::WebLink,
        FilmMarkerKind::FlashCue => MarkerKind::FlashCue,
    }
}

fn marker_kind_in(k: MarkerKind) -> FilmMarkerKind {
    match k {
        MarkerKind::Comment => FilmMarkerKind::Comment,
        MarkerKind::Chapter => FilmMarkerKind::Chapter,
        MarkerKind::Segmentation => FilmMarkerKind::Segmentation,
        MarkerKind::WebLink => FilmMarkerKind::WebLink,
        MarkerKind::FlashCue => FilmMarkerKind::FlashCue,
    }
}

fn marker_out(m: &FilmMarker) -> Marker {
    Marker {
        id: m.id.0,
        start: m.start,
        duration: m.duration,
        name: m.name.clone(),
        comment: m.comment.clone(),
        kind: marker_kind_out(m.kind),
        color: label_out(m.color),
    }
}

fn marker_in(m: &Marker) -> FilmMarker {
    FilmMarker {
        id: MarkerId(m.id),
        start: m.start,
        duration: m.duration,
        name: m.name.clone(),
        comment: m.comment.clone(),
        kind: marker_kind_in(m.kind),
        color: label_in(m.color),
    }
}

fn channels_out(c: FilmChannels) -> AudioChannels {
    match c {
        FilmChannels::Mono => AudioChannels::Mono,
        FilmChannels::Stereo => AudioChannels::Stereo,
        FilmChannels::Surround51 => AudioChannels::Surround51,
        FilmChannels::Adaptive => AudioChannels::Adaptive,
    }
}

fn channels_in(c: AudioChannels) -> FilmChannels {
    match c {
        AudioChannels::Mono => FilmChannels::Mono,
        AudioChannels::Stereo => FilmChannels::Stereo,
        AudioChannels::Surround51 => FilmChannels::Surround51,
        AudioChannels::Adaptive => FilmChannels::Adaptive,
    }
}

fn kind_out(k: FilmTrackKind) -> TrackKind {
    match k {
        FilmTrackKind::Video => TrackKind::Video,
        FilmTrackKind::Audio => TrackKind::Audio,
    }
}

fn kind_in(k: TrackKind) -> FilmTrackKind {
    match k {
        TrackKind::Video => FilmTrackKind::Video,
        TrackKind::Audio => FilmTrackKind::Audio,
    }
}

fn align_out(a: FilmAlign) -> TransitionAlign {
    match a {
        FilmAlign::CenterAtCut => TransitionAlign::CenterAtCut,
        FilmAlign::StartAtCut => TransitionAlign::StartAtCut,
        FilmAlign::EndAtCut => TransitionAlign::EndAtCut,
    }
}

fn align_in(a: TransitionAlign) -> FilmAlign {
    match a {
        TransitionAlign::CenterAtCut => FilmAlign::CenterAtCut,
        TransitionAlign::StartAtCut => FilmAlign::StartAtCut,
        TransitionAlign::EndAtCut => FilmAlign::EndAtCut,
    }
}

fn to_json<T: serde::Serialize>(v: &T) -> Json {
    serde_json::to_value(v).unwrap_or(Json::Null)
}

// ---------------------------------------------------------------------------------------------
// Project → timeline
// ---------------------------------------------------------------------------------------------

/// The item a clip plays, following subclips to their media.
fn base_item(p: &Project, id: ItemId) -> ItemId {
    match p.item(id).map(|i| &i.kind) {
        Some(FilmItemKind::Subclip { parent, .. }) => base_item(p, *parent),
        _ => id,
    }
}

/// The project as a timeline, every id kept. Subclips are not items of the timeline: a clip of a
/// subclip plays the subclip's media.
pub(crate) fn to_timeline(p: &Project) -> Timeline {
    let mut t = Timeline::new(&p.name);
    t.root = bin_out(&p.root, p);
    t.next_id = p.next_id;
    for it in p.items.values() {
        let kind = match &it.kind {
            FilmItemKind::Media(m) => ItemKind::Media(Media {
                source: match &m.media {
                    MediaRef::File { path } => MediaSource::File { path: path.clone() },
                    MediaRef::Generator(g) => MediaSource::Generator(g.clone()),
                },
                info: m.info.clone(),
                interpreted_rate: m.interpret.frame_rate,
                markers: m.markers.iter().map(marker_out).collect(),
                offline: m.offline,
                tape: it.metadata.get("tapeName").cloned(),
            }),
            FilmItemKind::Sequence(s) => ItemKind::Sequence(Box::new(sequence_out(p, s))),
            FilmItemKind::Subclip { .. } => continue,
            FilmItemKind::AdjustmentLayer { rate, duration, .. } => {
                ItemKind::Uncarried { kind: Uncarried::AdjustmentLayer, duration: *duration, frame_rate: *rate }
            }
            FilmItemKind::Graphic { rate, .. } => {
                ItemKind::Uncarried { kind: Uncarried::Graphic, duration: Tick(3600 * TICKS_PER_SECOND), frame_rate: *rate }
            }
        };
        t.items.insert(it.id.0, Item { id: it.id.0, name: it.name.clone(), label: label_out(it.label), kind });
    }
    t
}

fn bin_out(b: &FilmBin, p: &Project) -> Bin {
    Bin {
        id: b.id.0,
        name: b.name.clone(),
        children: b
            .children
            .iter()
            .filter_map(|c| match c {
                FilmBinEntry::Item(i) => (!matches!(p.item(*i).map(|x| &x.kind), Some(FilmItemKind::Subclip { .. }))).then_some(BinEntry::Item(i.0)),
                FilmBinEntry::Bin(sub) => Some(BinEntry::Bin(bin_out(sub, p))),
            })
            .collect(),
    }
}

fn sequence_out(p: &Project, s: &FilmSequence) -> Sequence {
    let st = &s.settings;
    let mut own = to_json(st);
    if let Some(o) = own.as_object_mut() {
        for k in TYPED_SETTINGS {
            o.remove(k);
        }
    }
    Sequence {
        width: st.width,
        height: st.height,
        frame_rate: st.frame_rate,
        par: st.par,
        sample_rate: st.sample_rate,
        drop_frame: st.drop_frame,
        start_timecode: s.start_timecode,
        video_tracks: s.video_tracks.iter().map(|t| track_out(p, t)).collect(),
        audio_tracks: s.audio_tracks.iter().map(|t| track_out(p, t)).collect(),
        markers: s.markers.iter().map(marker_out).collect(),
        extent: Some(s.duration()),
        ext: Some(json!({
            "settings": own,
            "master_volume_db": s.master_volume,
            "master_effects": to_json(&s.master_effects),
        })),
    }
}

fn track_out(p: &Project, t: &FilmTrack) -> Track {
    Track {
        id: t.id.0,
        kind: kind_out(t.kind),
        name: t.name.clone(),
        clips: t.items.iter().map(|c| clip_out(p, c)).collect(),
        transitions: t.transitions.iter().map(transition_out).collect(),
        enabled: t.enabled,
        locked: t.locked,
        muted: t.muted,
        channels: channels_out(t.channels),
        volume: t.volume,
        ext: Some(json!({
            "sync_lock": t.sync_lock, "solo": t.solo,
            "pan": t.pan, "effects": to_json(&t.effects),
        })),
    }
}

fn transition_out(x: &FilmTransition) -> Transition {
    Transition {
        id: x.id.0,
        effect: describe(&x.effect),
        standard: standard_of(&x.effect),
        start: x.start,
        duration: x.duration,
        from: x.from.map(|c| c.0),
        to: x.to.map(|c| c.0),
        align: align_out(x.align),
        reverse: x.reverse,
        ext: Some(json!({"effect": effects_residue(std::slice::from_ref(&x.effect)).as_array().and_then(|a| a.first()).cloned()})),
    }
}

fn clip_out(p: &Project, c: &TrackItem) -> Clip {
    let mut out = Clip::new(c.id.0, base_item(p, c.item).0, &c.name, label_out(c.label), c.start, c.duration, c.source_in);
    out.speed = c.speed;
    out.reverse = c.reverse;
    out.enabled = c.enabled;
    out.link = c.link;
    out.group = c.group;
    out.frame_hold = c.frame_hold;
    let d = Transform::default();
    out.transform = Transform {
        enabled: c.effect("motion").is_none_or(|e| e.enabled),
        position: fixed(c, "motion", "position").unwrap_or(d.position),
        scale: fixed(c, "motion", "scale").unwrap_or(d.scale),
        scale_width: fixed(c, "motion", "scaleWidth").unwrap_or(d.scale_width),
        uniform_scale: c.effect("motion").and_then(|e| e.param("uniformScale")).and_then(|p| p.value.as_bool()).unwrap_or(true),
        rotation: fixed(c, "motion", "rotation").unwrap_or(d.rotation),
        origin: fixed(c, "motion", "origin").unwrap_or(d.origin),
        anti_flicker: fixed(c, "motion", "antiFlicker").unwrap_or(d.anti_flicker),
    };
    if let Some(o) = fixed(c, "opacity", "opacity") {
        out.opacity = o;
    }
    if let Some(i) = c.effect("opacity").and_then(|e| e.param("blend")).and_then(|p| p.value.as_f64()) {
        out.blend = BlendMode::ALL.get(i as usize).copied().unwrap_or_default();
    }
    if let Some(s) = fixed(c, "timeRemap", "speed") {
        out.time_remap = s;
    }
    if let Some(v) = fixed(c, "volume", "level") {
        out.volume = v;
    }
    if let Some(v) = fixed(c, "channelVolume", "left") {
        out.channel_volume[0] = v;
    }
    if let Some(v) = fixed(c, "channelVolume", "right") {
        out.channel_volume[1] = v;
    }
    if let Some(v) = fixed(c, "panner", "balance") {
        out.pan = v;
    }
    let on = |effect: &str| c.effect(effect).is_none_or(|e| e.enabled);
    out.fixed_enabled = FixedEnabled {
        opacity: on("opacity"),
        time_remap: on("timeRemap"),
        volume: on("volume"),
        channel_volume: on("channelVolume"),
        pan: on("panner"),
    };
    out.gain = c.gain;
    out.effects = c.effects.iter().filter(|e| !e.def().is_some_and(|d| d.intrinsic)).map(describe).collect();
    out.markers = c.markers.iter().map(marker_out).collect();
    out.source_channels = c.source_channels.clone();
    out.scale_to_frame = c.scale_to_frame;
    out.ext = Some(json!({"effects": effects_residue(&c.effects)}));
    out
}

// ---------------------------------------------------------------------------------------------
// Timeline → project
// ---------------------------------------------------------------------------------------------

/// A timeline read from a document as a project fragment: the same ids, the same counter.
pub(crate) fn to_project(t: Timeline) -> (Project, Vec<ItemId>) {
    let mut p = Project::new(&t.name);
    p.root = bin_in(&t.root);
    p.next_id = t.next_id;
    for (id, it) in t.items {
        let mut metadata = BTreeMap::new();
        if let Some(tape) = it.as_media().and_then(|m| m.tape.clone()) {
            metadata.insert("tapeName".to_string(), tape);
        }
        let kind = match it.kind {
            ItemKind::Media(m) => FilmItemKind::Media(MediaClip {
                media: match m.source {
                    MediaSource::File { path } => MediaRef::File { path },
                    MediaSource::Generator(g) => MediaRef::Generator(g),
                },
                info: m.info,
                interpret: kition_film_project::Interpretation { frame_rate: m.interpreted_rate, ..Default::default() },
                mark_in: None,
                mark_out: None,
                markers: m.markers.iter().map(marker_in).collect(),
                offline: m.offline,
                proxy: None,
                identity: None,
            }),
            ItemKind::Sequence(s) => FilmItemKind::Sequence(Box::new(sequence_in(*s))),
            ItemKind::Uncarried { .. } => continue,
        };
        p.items.insert(
            ItemId(id),
            ProjectItem { id: ItemId(id), name: it.name, label: label_in(it.label), kind, metadata, import_order: id, split: Default::default() },
        );
    }
    (p, t.sequences.into_iter().map(ItemId).collect())
}

fn bin_in(b: &Bin) -> FilmBin {
    FilmBin {
        id: BinId(b.id),
        name: b.name.clone(),
        children: b
            .children
            .iter()
            .map(|c| match c {
                BinEntry::Item(i) => FilmBinEntry::Item(ItemId(*i)),
                BinEntry::Bin(sub) => FilmBinEntry::Bin(bin_in(sub)),
            })
            .collect(),
    }
}

fn ext_get<'a>(ext: &'a Option<Json>, key: &str) -> Option<&'a Json> {
    ext.as_ref().and_then(|e| e.get(key))
}

/// JSON turns NaN (an automatic point coordinate) into `null`; a film effect's stored form leaves
/// such a coordinate out, and reads it back as NaN.
const NAN_SENTINEL: f64 = 1.0e308;

fn null_to_sentinel(v: &mut Json) {
    match v {
        Json::Object(o) => {
            for (k, x) in o.iter_mut() {
                if x.is_null() && (k == "x" || k == "y") {
                    *x = json!(NAN_SENTINEL);
                } else {
                    null_to_sentinel(x);
                }
            }
        }
        Json::Array(a) => a.iter_mut().for_each(null_to_sentinel),
        _ => {}
    }
}

/// Film effects kept in a timeline's extension (OpenTimelineIO metadata).
fn effects_from(v: Option<&Json>) -> Option<Vec<EffectInstance>> {
    let mut v = v?.clone();
    null_to_sentinel(&mut v);
    let mut effects: Vec<EffectInstance> = serde_json::from_value(v).ok()?;
    let fix = |p: &mut ParamValue| {
        if let ParamValue::Vec2(v) = p {
            if v.x == NAN_SENTINEL {
                v.x = f64::NAN;
            }
            if v.y == NAN_SENTINEL {
                v.y = f64::NAN;
            }
        }
    };
    for e in &mut effects {
        for p in e.params.values_mut() {
            fix(&mut p.value);
            p.keyframes.iter_mut().for_each(|k| fix(&mut k.value));
        }
    }
    Some(effects)
}

/// Settings of the given picture and rate, as film names them.
pub(crate) fn settings_for(rate: FrameRate, width: u32, height: u32, drop_frame: bool) -> SequenceSettings {
    SequenceSettings {
        width,
        height,
        frame_rate: rate,
        drop_frame: drop_frame && rate.supports_drop_frame(),
        preset: format!("Custom {width}x{height} {}", rate.label()),
        ..SequenceSettings::default()
    }
}

fn sequence_in(s: Sequence) -> FilmSequence {
    let mut typed = settings_for(s.frame_rate, s.width, s.height, s.drop_frame);
    typed.sample_rate = s.sample_rate;
    typed.par = s.par;
    // Film's own settings (preset, preview codec, colour pipeline…) over the typed ones.
    let settings = match ext_get(&s.ext, "settings").and_then(Json::as_object) {
        Some(own) => {
            let mut all = to_json(&typed);
            if let Some(o) = all.as_object_mut() {
                o.extend(own.iter().map(|(k, v)| (k.clone(), v.clone())));
            }
            serde_json::from_value::<SequenceSettings>(all).unwrap_or(typed)
        }
        None => typed,
    };
    FilmSequence {
        video_tracks: s.video_tracks.into_iter().map(track_in).collect(),
        audio_tracks: s.audio_tracks.into_iter().map(track_in).collect(),
        markers: s.markers.iter().map(marker_in).collect(),
        mark_in: None,
        mark_out: None,
        work_area: None,
        start_timecode: s.start_timecode,
        master_volume: ext_get(&s.ext, "master_volume_db").and_then(Json::as_f64).unwrap_or(0.0),
        master_effects: effects_from(ext_get(&s.ext, "master_effects")).unwrap_or_default(),
        master_mixer: Default::default(),
        submix_tracks: Vec::new(),
        caption_tracks: Vec::new(),
        multicam: None,
        merged: None,
        split: Default::default(),
        settings,
    }
}

fn track_in(t: Track) -> FilmTrack {
    let kind = kind_in(t.kind);
    let mut out = FilmTrack::new(TrackId(t.id), kind, t.name.clone());
    out.enabled = t.enabled;
    out.locked = t.locked;
    out.muted = t.muted;
    out.channels = channels_in(t.channels);
    out.volume = t.volume;
    if t.ext.is_some() {
        let b = |k: &str| ext_get(&t.ext, k).and_then(Json::as_bool);
        out.sync_lock = b("sync_lock").unwrap_or(true);
        out.solo = b("solo").unwrap_or(false);
        out.pan = ext_get(&t.ext, "pan").and_then(Json::as_f64).unwrap_or(0.0);
        out.effects = effects_from(ext_get(&t.ext, "effects")).unwrap_or_default();
    }
    out.items = t.clips.iter().map(|c| clip_in(c, t.kind)).collect();
    out.transitions = t.transitions.iter().map(transition_in).collect();
    out
}

fn transition_in(x: &Transition) -> FilmTransition {
    FilmTransition {
        id: TransitionId(x.id),
        effect: ext_get(&x.ext, "effect")
            .and_then(|e| effects_from(Some(&json!([e]))))
            .and_then(|mut v| {
                restore_effects(&mut v, None, std::slice::from_ref(&x.effect));
                v.pop()
            })
            .unwrap_or_else(|| instance(&x.effect)),
        start: x.start,
        duration: x.duration,
        from: x.from.map(ClipId),
        to: x.to.map(ClipId),
        align: align_in(x.align),
        reverse: x.reverse,
    }
}

/// Set a fixed effect's parameter, adding the effect (at its defaults) when the clip lacks it.
fn set_fixed(effects: &mut Vec<EffectInstance>, effect: &str, param: &str, value: &Property) {
    let pd = find_effect(effect).and_then(|d| d.param(param));
    let Some(v) = property_in(pd, value) else { return };
    if !effects.iter().any(|e| e.effect == effect)
        && let Some(d) = find_effect(effect)
    {
        effects.push(d.instance());
    }
    if let Some(e) = effects.iter_mut().find(|e| e.effect == effect) {
        e.params.insert(param.to_string(), v);
    }
}

fn clip_in(c: &Clip, kind: TrackKind) -> TrackItem {
    let mut effects = match kind {
        TrackKind::Video => effect::intrinsic_video(),
        TrackKind::Audio => effect::intrinsic_audio(),
    };
    // A clip has the fixed effects of its track's kind; a fixed effect of the other kind only
    // when the document set one of its members away from the default.
    let d = Clip::new(0, 0, "", Label::Iris, Tick::ZERO, Tick::ZERO, Tick::ZERO);
    let own = |k: TrackKind| kind == k;
    if own(TrackKind::Video) || c.transform.is_modified() {
        let t = &c.transform;
        for (param, value) in [
            ("position", &t.position),
            ("scale", &t.scale),
            ("scaleWidth", &t.scale_width),
            ("rotation", &t.rotation),
            ("origin", &t.origin),
            ("antiFlicker", &t.anti_flicker),
        ] {
            set_fixed(&mut effects, "motion", param, value);
        }
        set_fixed(&mut effects, "motion", "uniformScale", &Property::new(Value::Bool(t.uniform_scale)));
        if let Some(m) = effects.iter_mut().find(|e| e.effect == "motion") {
            m.enabled = t.enabled;
        }
    }
    if own(TrackKind::Video) || c.opacity != d.opacity || c.blend != d.blend {
        set_fixed(&mut effects, "opacity", "opacity", &c.opacity);
        let blend = BlendMode::ALL.iter().position(|b| *b == c.blend).unwrap_or(0);
        if let Some(o) = effects.iter_mut().find(|e| e.effect == "opacity") {
            o.params.insert("blend".into(), FilmParam::new(ParamValue::Choice(blend as u32)));
        }
    }
    if own(TrackKind::Video) || c.time_remap != d.time_remap {
        set_fixed(&mut effects, "timeRemap", "speed", &c.time_remap);
    }
    if own(TrackKind::Audio) || c.volume != d.volume {
        set_fixed(&mut effects, "volume", "level", &c.volume);
    }
    if own(TrackKind::Audio) || c.channel_volume != d.channel_volume {
        set_fixed(&mut effects, "channelVolume", "left", &c.channel_volume[0]);
        set_fixed(&mut effects, "channelVolume", "right", &c.channel_volume[1]);
    }
    if own(TrackKind::Audio) || c.pan != d.pan {
        set_fixed(&mut effects, "panner", "balance", &c.pan);
    }
    let on = c.fixed_enabled;
    for (effect, on) in
        [("opacity", on.opacity), ("timeRemap", on.time_remap), ("volume", on.volume), ("channelVolume", on.channel_volume), ("panner", on.pan)]
    {
        if let Some(e) = effects.iter_mut().find(|e| e.effect == effect) {
            e.enabled = on;
        }
    }
    effects.extend(c.effects.iter().map(instance));
    if let Some(mut e) = effects_from(ext_get(&c.ext, "effects")) {
        restore_effects(&mut e, Some(c), &c.effects);
        effects = e;
    }
    TrackItem {
        id: ClipId(c.id),
        item: ItemId(c.item),
        name: c.name.clone(),
        label: label_in(c.label),
        start: c.start,
        duration: c.duration,
        source_in: c.source_in,
        speed: c.speed,
        reverse: c.reverse,
        enabled: c.enabled,
        link: c.link,
        group: c.group,
        effects,
        markers: c.markers.iter().map(marker_in).collect(),
        gain: c.gain,
        frame_hold: c.frame_hold,
        scale_to_frame: c.scale_to_frame,
        audio_mixing: None,
        multicam: None,
        time_interpolation: Default::default(),
        hold_filters: false,
        field_options: None,
        source_channels: c.source_channels.clone(),
        audio_stream: 0,
        graphic: None,
    }
}
