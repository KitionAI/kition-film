//! Graphics presets, responsive design, per-character styles, source graphics and font
//! replacement.
//!
//! - **Presets** (`graphics.preset.*`): Kition Film's own `.fcgt` format
//!   ([`kition_film_project::graphic_preset`]). Built-in presets are original designs in code; user
//!   presets live in `<data dir>/Graphics Presets/*.fcgt`. Export as Graphics Preset
//!   makes one from a graphic clip with chosen editable properties; Install copies a `.fcgt` into
//!   the user folder (Adobe `.mogrt` files are refused without being opened); Apply places a new
//!   graphic clip; `graphics.preset.set` edits a placed preset's properties.
//! - **Responsive design:** `graphics.setRoll` (roll / crawl options), `graphics.setResponsiveTime`
//!   (protected intro / outro), `graphics.pin` (pin a layer's edges to another layer or the frame).
//! - **Per-character styles:** `graphics.setCharStyle` styles a range of characters.
//! - **Upgrade Caption to Graphic**, **Upgrade to Source Graphic** (one set of layers shared by
//!   every clip of a project item; editing one instance updates the others) and **Replace Fonts
//!   in Projects**.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock};

use kition_film_geom::{Affine, Vec2};
use kition_film_project::graphic::{self, layer_display_name, layer_indices};
use kition_film_project::graphic_design::{
    CharStyle, GraphicMeta, LayerExtra, Pin, PinTarget, RollMode, SourceGraphic, apply_char_style, clear_char_style,
};
use kition_film_project::graphic_preset::{
    self, ControlKind, FontResource, GraphicControl, GraphicPreset, PRESET_EXTENSION, base64_decode, base64_encode, builtin_presets, ensure_uids,
    layer_uid,
};
use kition_film_project::{ClipId, EffectInstance, ItemId, ItemKind, Label, ParamValue, Project, TrackItem};
use kition_film_render::graphic_clip::{item_layer_specs, layer_bounds};
use kition_media_time::Tick;
use serde_json::{Value, json};

use crate::commands::{CommandSpec, always, bad, bool_p, f64_p, has_seq, str_p, u64_p};
use crate::graphics::{layer_effect_index, place_video_clip, set_props, target_clip};
use crate::{EngineError, Result, Session};

type Run = fn(&mut Session, &Value) -> Result<Value>;
type Enabled = fn(&Session) -> std::result::Result<(), String>;

fn spec(id: &'static str, label: &'static str, menu: &'static [&'static str], params: &'static str, enabled: Enabled, run: Run) -> CommandSpec {
    CommandSpec { id, label, menu, shortcut: None, params, enabled, run, journal: true }
}
fn query(id: &'static str, label: &'static str, params: &'static str, run: Run) -> CommandSpec {
    CommandSpec { id, label, menu: &[], shortcut: None, params, enabled: always, run, journal: false }
}

const G: &[&str] = &["Graphics and Titles"];

fn has_graphic(s: &Session) -> std::result::Result<(), String> {
    has_seq(s)?;
    target_clip(s, &Value::Null).map(|_| ()).ok_or_else(|| "select a graphic clip".into())
}

fn has_captions(s: &Session) -> std::result::Result<(), String> {
    has_seq(s)?;
    if s.active_sequence().is_some_and(|q| q.caption_tracks.iter().any(|t| !t.captions.is_empty())) {
        Ok(())
    } else {
        Err("there are no captions".into())
    }
}

// ------------------------------------------------------------------------------------------------
// Preset library
// ------------------------------------------------------------------------------------------------

/// Where user graphics presets live: `<data dir>/Graphics Presets` (None without a data
/// directory).
pub fn user_presets_dir(s: &Session) -> Option<std::path::PathBuf> {
    s.prefs_path.as_ref().and_then(|p| p.parent()).map(|d| d.join("Graphics Presets"))
}

/// A preset from the library: built in, or a user file.
#[derive(Clone, Debug)]
pub struct LibraryEntry {
    pub preset: GraphicPreset,
    /// None for built-in presets.
    pub path: Option<String>,
}

/// Built-in and user presets (user files that fail to read are skipped).
pub fn library(s: &Session) -> Vec<LibraryEntry> {
    let mut v: Vec<LibraryEntry> = builtin_presets().into_iter().map(|t| LibraryEntry { preset: t, path: None }).collect();
    if let Some(dir) = user_presets_dir(s)
        && let Some(Ok(mut names)) = s.services.list_dir(&dir.to_string_lossy())
    {
        names.sort();
        for n in names.into_iter().filter(|n| n.to_ascii_lowercase().ends_with(&format!(".{PRESET_EXTENSION}"))) {
            let path = dir.join(&n).to_string_lossy().to_string();
            if let Ok(b) = s.services.read_file(&path)
                && let Ok(t) = GraphicPreset::from_bytes(&b)
            {
                v.push(LibraryEntry { preset: t, path: Some(path) });
            }
        }
    }
    v
}

fn is_mogrt(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".mogrt")
}

const MOGRT: &str =
    "Kition Film does not open Adobe .mogrt files (or other applications' graphics packages); it reads only its own .fcgt graphics presets";

/// Find a preset by id, name (case-insensitive) or `.fcgt` path.
pub fn find_preset(s: &Session, key: &str) -> Result<LibraryEntry> {
    if is_mogrt(key) {
        return Err(EngineError::Other(MOGRT.into()));
    }
    if key.to_ascii_lowercase().ends_with(&format!(".{PRESET_EXTENSION}")) || key.contains('/') || key.contains('\\') {
        let b = s.services.read_file(key).map_err(|e| EngineError::Other(format!("{key}: {e}")))?;
        let t = GraphicPreset::from_bytes(&b).map_err(|e| EngineError::Other(format!("{key}: {e}")))?;
        return Ok(LibraryEntry { preset: t, path: Some(key.to_string()) });
    }
    preset_of_library(s, key).ok_or_else(|| bad("graphics.preset", format!("no graphics preset `{key}`")))
}

/// The preset of the library with this id or name (case-insensitive).
pub(crate) fn preset_of_library(s: &Session, key: &str) -> Option<LibraryEntry> {
    let lib = library(s);
    lib.iter().find(|e| e.preset.id == key).or_else(|| lib.iter().find(|e| e.preset.name.eq_ignore_ascii_case(key))).cloned()
}

/// Register the fonts a preset embeds (once per font file).
fn register_fonts(t: &GraphicPreset) -> usize {
    static SEEN: OnceLock<Mutex<HashSet<u64>>> = OnceLock::new();
    let mut n = 0;
    for f in &t.resources.fonts {
        let Some(data) = base64_decode(&f.data) else { continue };
        let h = data.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100_0000_01b3));
        let mut seen = SEEN.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
        if seen.insert(h) {
            n += kition_film_text::fonts::add_font_data(data).len();
        }
    }
    n
}

fn control_json(c: &GraphicControl) -> Value {
    json!({"id": c.id, "name": c.name, "kind": c.kind.name(), "layer": c.layer, "param": c.param, "min": c.min, "max": c.max})
}

fn entry_json(e: &LibraryEntry) -> Value {
    let t = &e.preset;
    json!({
        "id": t.id, "name": t.name, "category": t.category, "description": t.description, "author": t.author,
        "license": t.license, "tags": t.tags, "source": if e.path.is_some() { "user" } else { "builtin" }, "path": e.path,
        "canvas": t.canvas, "duration": t.duration.0, "layers": t.layers.len(),
        "roll": t.graphic.roll.mode.label(), "controls": t.controls.iter().map(control_json).collect::<Vec<_>>(),
        "fonts": t.resources.fonts.iter().map(|f| json!({"family": f.family, "style": f.style, "license": f.license})).collect::<Vec<_>>(),
    })
}

/// Render a preset's thumbnail (static: rolls are shown at rest) as straight sRGB RGBA8,
/// `w` pixels wide with the preset's aspect ratio. Returns (width, height, pixels).
pub fn thumbnail(t: &GraphicPreset, w: u32) -> (u32, u32, Vec<u8>) {
    let w = w.clamp(16, 1920);
    let h = ((w as f64 * t.canvas[1] as f64 / t.canvas[0].max(1) as f64).round() as u32).max(1);
    register_fonts(t);
    let mut meta = t.graphic.clone();
    meta.roll.mode = RollMode::Off;
    let mut p = Project::new("thumb");
    let rate = kition_media_time::FrameRate::FPS_30;
    let g = p.add_item("G", Label::Rose, ItemKind::Graphic { width: t.canvas[0], height: t.canvas[1], rate }, None);
    let Some(mut it) = p.make_track_item(
        g,
        kition_film_project::TrackKind::Video,
        Tick::ZERO,
        kition_media_time::TimeRange::new(Tick::ZERO, t.duration.max(rate.frame_duration())),
        rate,
    ) else {
        return (w, h, vec![0; w as usize * h as usize * 4]);
    };
    it.effects.extend(t.layers.iter().cloned());
    it.graphic = Some(Box::new(meta));
    // a moment into the clip, so intro animations have settled a little
    let at = Tick((t.duration.0 / 2).min(kition_media_time::TICKS_PER_SECOND));
    let mut img = kition_film_render::image::Image::new(w as usize, h as usize);
    let k = w as f64 / t.canvas[0].max(1) as f64;
    kition_film_render::graphic_clip::render_graphic(&it, at, (t.canvas[0], t.canvas[1]), &Affine::scale(k, k), &mut img);
    (w, h, img.to_rgba8())
}

/// Cached thumbnails by preset id + content + width + the fonts there are (the UI asks every frame).
pub fn thumbnail_cached(t: &GraphicPreset, w: u32) -> Arc<(u32, u32, Vec<u8>)> {
    static CACHE: OnceLock<Mutex<std::collections::HashMap<(String, u64, u32, usize), Arc<(u32, u32, Vec<u8>)>>>> = OnceLock::new();
    let json = t.to_json();
    let h = json.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    let key = (t.id.clone(), h, w, kition_film_text::fonts::revision());
    if let Some(v) = CACHE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return v.clone();
    }
    let v = Arc::new(thumbnail(t, w));
    let mut c = CACHE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    if c.len() > 256 {
        c.clear();
    }
    c.insert(key, v.clone());
    v
}

fn list_presets(s: &mut Session, p: &Value) -> Result<Value> {
    let q = str_p(p, "query").unwrap_or("").to_ascii_lowercase();
    let cat = str_p(p, "category").map(str::to_ascii_lowercase);
    let src = str_p(p, "source");
    let v: Vec<Value> = library(s)
        .iter()
        .filter(|e| {
            let t = &e.preset;
            (q.is_empty()
                || t.name.to_ascii_lowercase().contains(&q)
                || t.category.to_ascii_lowercase().contains(&q)
                || t.description.to_ascii_lowercase().contains(&q)
                || t.tags.iter().any(|x| x.to_ascii_lowercase().contains(&q)))
                && cat.as_ref().is_none_or(|c| t.category.to_ascii_lowercase() == *c)
                && src.is_none_or(|x| (x == "user") == e.path.is_some())
        })
        .map(entry_json)
        .collect();
    Ok(Value::Array(v))
}

/// Value of a control on a placed graphic, as JSON.
fn control_value(it: &TrackItem, c: &GraphicControl, mt: Tick) -> Value {
    let Some(e) = it.effects.iter().find(|e| graphic::is_layer(e) && layer_uid(e) == c.layer) else { return Value::Null };
    if c.param == "enabled" {
        return json!(e.enabled);
    }
    let Some(prm) = e.params.get(&c.param) else { return Value::Null };
    let def = e.def().and_then(|d| d.param(&c.param));
    match prm.value_at(mt) {
        ParamValue::Text(t) if c.kind == ControlKind::Font => {
            let style = match e.params.get("fontStyle").map(|p| p.value_at(mt)) {
                Some(ParamValue::Text(s)) => s,
                _ => String::new(),
            };
            json!({"family": t, "style": style})
        }
        ParamValue::Text(t) => json!(t),
        ParamValue::Color(c) => kition_media_color::kdm::json(c),
        ParamValue::Vec2(v) => json!([v.x, v.y]),
        ParamValue::Bool(b) => json!(b),
        ParamValue::Float(f) => json!(f),
        ParamValue::Choice(index) => def.and_then(|d| d.choice_word(index)).map_or(Value::Null, Value::from),
        _ => Value::Null,
    }
}

fn clip_item(s: &Session, clip: ClipId) -> Result<TrackItem> {
    let q = s.active_sequence().ok_or(EngineError::NoSequence)?;
    q.find_item(clip).map(|(_, it)| it.clone()).ok_or_else(|| bad("graphics", "no such clip"))
}

fn mt_at_playhead(s: &Session, it: &TrackItem) -> Tick {
    it.key_time(s.playhead(), None)
}

/// Set preset controls `values` ({control id or name: value}) on `clip`, each as its own
/// property change (callers fold the undo steps).
fn set_controls(s: &mut Session, clip: ClipId, values: &serde_json::Map<String, Value>) -> Result<usize> {
    let it = clip_item(s, clip)?;
    let link = it
        .graphic
        .as_ref()
        .and_then(|m| m.graphic_preset.clone())
        .ok_or_else(|| bad("graphics.preset.set", "the graphic was not made from a preset"))?;
    let tl = s.playhead().clamp(it.start, it.end() - Tick(1));
    let mut n = 0;
    for (k, v) in values {
        let c = link
            .controls
            .iter()
            .find(|c| c.id == *k)
            .or_else(|| link.controls.iter().find(|c| c.name.eq_ignore_ascii_case(k)))
            .ok_or_else(|| bad("graphics.preset.set", format!("the preset has no property `{k}`")))?;
        let ei = it
            .effects
            .iter()
            .position(|e| graphic::is_layer(e) && layer_uid(e) == c.layer)
            .ok_or_else(|| bad("graphics.preset.set", "the property's layer is gone"))?;
        let mut props = serde_json::Map::new();
        match (c.kind, v) {
            (ControlKind::Font, Value::Object(o)) => {
                if let Some(f) = o.get("family") {
                    props.insert("fontFamily".into(), f.clone());
                }
                if let Some(st) = o.get("style") {
                    props.insert("fontStyle".into(), st.clone());
                }
            }
            (ControlKind::Slider, Value::Number(x)) => {
                let x = x.as_f64().unwrap_or(0.0).clamp(c.min.unwrap_or(f64::MIN), c.max.unwrap_or(f64::MAX));
                props.insert(c.param.clone(), json!(x));
            }
            _ => {
                props.insert(c.param.clone(), v.clone());
            }
        }
        set_props(s, clip, ei, &props, tl, "Change Preset Property")?;
        n += 1;
    }
    Ok(n)
}

/// Commit a complete compound edit, or restore its starting point before the command syncs to KDM.
pub(crate) fn grouped_edit<T>(s: &mut Session, label: &str, edit: impl FnOnce(&mut Session) -> Result<T>) -> Result<T> {
    let before = crate::clip_ops::begin_history_group(s);
    match edit(s) {
        Ok(value) => {
            crate::clip_ops::collapse_history(s, before, label);
            Ok(value)
        }
        Err(error) => {
            crate::clip_ops::rollback_history(s, before);
            Err(error)
        }
    }
}

fn apply_preset(s: &mut Session, p: &Value) -> Result<Value> {
    let key = str_p(p, "preset").ok_or_else(|| bad("graphics.preset.apply", "need `preset`: a preset's id, name or path"))?;
    let entry = find_preset(s, key)?;
    let t = entry.preset;
    register_fonts(&t);
    let (w, h) = s.active_sequence().map(|q| (q.settings.width, q.settings.height)).ok_or(EngineError::NoSequence)?;
    let (layers, meta) = t.instantiate((w, h));
    let dur = t.duration;
    let clip = place_video_clip(s, &t.name, p, "Apply Graphics Preset", layers, move |pr, (w, h, rate)| {
        let src = crate::graphics::graphic_source(pr, w, h, rate);
        (src, rate.snap_nearest(dur))
    })?;
    let meta2 = meta.clone();
    s.edit_sequence("Apply Graphics Preset", move |q, _, _| {
        let (_, it) = q.find_item_mut(clip).ok_or(kition_film_edit::EditError::NoItem(clip))?;
        it.graphic = Some(Box::new(meta2));
        Ok(())
    })?;
    if let Some(vals) = p.get("values").and_then(Value::as_object) {
        let vals = vals.clone();
        set_controls(s, clip, &vals)?;
    }
    s.state.graphic_layers.clear();
    Ok(json!({"clip": clip.0, "preset": t.id, "name": t.name, "controls": t.controls.iter().map(control_json).collect::<Vec<_>>()}))
}

fn preset_controls(s: &mut Session, p: &Value) -> Result<Value> {
    let clip = target_clip(s, p).ok_or_else(|| bad("graphics.preset.controls", "no graphic clip"))?;
    let it = clip_item(s, clip)?;
    let mt = mt_at_playhead(s, &it);
    let Some(link) = it.graphic.as_ref().and_then(|m| m.graphic_preset.as_ref()) else {
        return Ok(json!({"clip": clip.0, "preset": Value::Null, "controls": []}));
    };
    let controls: Vec<Value> = link
        .controls
        .iter()
        .map(|c| {
            let mut j = control_json(c);
            j["value"] = control_value(&it, c, mt);
            j
        })
        .collect();
    Ok(json!({"clip": clip.0, "preset": link.id, "name": link.name, "controls": controls}))
}

/// Parse export `controls`: `[{layer: n|name, param, name?, kind?, min?, max?, id?}]`.
fn export_controls(it: &TrackItem, layers: &[EffectInstance], p: &Value) -> Result<Vec<GraphicControl>> {
    let idx = layer_indices(&it.effects);
    let mut out: Vec<GraphicControl> = Vec::new();
    let Some(arr) = p.get("controls").and_then(Value::as_array) else {
        // default: every text layer's text
        for (i, &ei) in idx.iter().enumerate() {
            let e = &it.effects[ei];
            if e.effect == graphic::TEXT_LAYER {
                let name = layer_display_name(e, i);
                out.push(GraphicControl {
                    id: format!("text{}", out.len() + 1),
                    name,
                    kind: ControlKind::Text,
                    layer: layer_uid(&layers[i]),
                    param: "text".into(),
                    min: None,
                    max: None,
                });
            }
        }
        return Ok(out);
    };
    for (n, c) in arr.iter().enumerate() {
        let li = match c.get("layer") {
            Some(Value::Number(x)) => x.as_u64().unwrap_or(0) as usize,
            Some(Value::String(name)) => (0..idx.len())
                .find(|&i| layer_display_name(&it.effects[idx[i]], i).eq_ignore_ascii_case(name))
                .ok_or_else(|| bad("graphics.preset.export", format!("no layer named `{name}`")))?,
            _ => return Err(bad("graphics.preset.export", "each control needs `layer`")),
        };
        let layer = layers.get(li).ok_or_else(|| bad("graphics.preset.export", format!("no layer {li}")))?;
        let param = str_p(c, "param").unwrap_or("text").to_string();
        if param != "enabled" && !layer.params.contains_key(&param) {
            return Err(bad("graphics.preset.export", format!("layer {li} has no property `{param}`")));
        }
        let kind = str_p(c, "kind").and_then(ControlKind::from_name).unwrap_or_else(|| ControlKind::for_param(&param));
        let name =
            str_p(c, "name").map(str::to_string).unwrap_or_else(|| format!("{} {}", layer_display_name(&it.effects[idx[li]], li), words(&param)));
        let id = str_p(c, "id").map(str::to_string).unwrap_or_else(|| {
            let base = graphic_preset::slug(&name).replace('-', "_");
            if out.iter().any(|o| o.id == base) { format!("{base}_{n}") } else { base }
        });
        let (mut min, mut max) = (f64_p(c, "min"), f64_p(c, "max"));
        if kind == ControlKind::Slider && (min.is_none() || max.is_none()) {
            let d = kition_film_project::find_effect(&layer.effect).and_then(|d| d.param(&param)).map(|d| d.kind.clone());
            if let Some(kition_film_project::ParamKind::Float { soft_min, soft_max, .. }) = d {
                min = min.or(Some(soft_min));
                max = max.or(Some(soft_max));
            }
        }
        out.push(GraphicControl { id, name, kind, layer: layer_uid(layer), param, min, max });
    }
    Ok(out)
}

fn export_preset(s: &mut Session, p: &Value) -> Result<Value> {
    let clip = target_clip(s, p).ok_or_else(|| bad("graphics.preset.export", "select a graphic clip"))?;
    let it = clip_item(s, clip)?;
    let size = match s.project.item(it.item).map(|x| &x.kind) {
        Some(ItemKind::Graphic { width, height, .. }) => [*width, *height],
        _ => [1920, 1080],
    };
    let name = str_p(p, "name").map(str::to_string).unwrap_or_else(|| it.name.clone());
    if name.trim().is_empty() {
        return Err(bad("graphics.preset.export", "need a `name`"));
    }
    let idx = layer_indices(&it.effects);
    if idx.is_empty() {
        return Err(bad("graphics.preset.export", "the graphic has no layers"));
    }
    // layers with uids, keyframes made relative to the clip start
    let mut layers: Vec<EffectInstance> = idx.iter().map(|&i| it.effects[i].clone()).collect();
    // Control IDs belong to the exported snapshot. Assigning them back into the live clip
    // would make an export a project edit and discard the user's redo branch.
    ensure_uids(&mut layers);
    if it.source_in != Tick::ZERO {
        for l in &mut layers {
            for prm in l.params.values_mut() {
                prm.keyframes.iter_mut().for_each(|k| k.time -= it.source_in);
            }
        }
    }
    let controls = export_controls(&it, &layers, p)?;
    let mut meta = it.graphic.as_deref().cloned().unwrap_or_default();
    meta.graphic_preset = None;
    if meta.has_responsive_time() {
        meta.design_in -= it.source_in;
    }
    let mut fonts = Vec::new();
    if bool_p(p, "embedFonts").unwrap_or(false) {
        let license = str_p(p, "fontLicense").unwrap_or("UNKNOWN").to_string();
        let mut seen = HashSet::new();
        for l in &layers {
            let fam = match l.params.get("fontFamily").map(|x| &x.value) {
                Some(ParamValue::Text(f)) => f.clone(),
                _ => continue,
            };
            let st = match l.params.get("fontStyle").map(|x| &x.value) {
                Some(ParamValue::Text(f)) => f.clone(),
                _ => "Regular".into(),
            };
            let r = kition_film_text::resolve(&fam, &st);
            let face = kition_film_text::fonts::face(r.face);
            if r.missing || face.info.origin == "bundled" || !face.embeddable() || !seen.insert(r.face) {
                continue;
            }
            if let Some(data) = face.data() {
                fonts.push(FontResource {
                    family: face.info.family.clone(),
                    style: face.info.style.clone(),
                    license: license.clone(),
                    file: String::new(),
                    data: base64_encode(&data),
                });
            }
        }
    }
    let t = GraphicPreset {
        id: format!("user:{}", graphic_preset::slug(&name)),
        name: name.clone(),
        category: str_p(p, "category").unwrap_or("My Presets").to_string(),
        description: str_p(p, "description").unwrap_or("").to_string(),
        author: str_p(p, "author").unwrap_or("").to_string(),
        license: str_p(p, "license").unwrap_or("").to_string(),
        tags: p.get("tags").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default(),
        canvas: size,
        duration: it.duration,
        layers,
        graphic: meta,
        controls,
        resources: graphic_preset::Resources { fonts },
        ..Default::default()
    };
    t.validate().map_err(|e| EngineError::Other(e.to_string()))?;
    let path = match str_p(p, "path") {
        Some(x) => {
            if is_mogrt(x) {
                return Err(bad("graphics.preset.export", "graphics presets are saved as .fcgt"));
            }
            x.to_string()
        }
        None => {
            let dir = user_presets_dir(s).ok_or_else(|| bad("graphics.preset.export", "need `path` (no data directory for presets)"))?;
            let _ = std::fs::create_dir_all(&dir);
            dir.join(format!("{}.{PRESET_EXTENSION}", graphic_preset::slug(&name))).to_string_lossy().to_string()
        }
    };
    s.services.write_file(&path, t.to_json().as_bytes()).map_err(|e| EngineError::Other(format!("{path}: {e}")))?;
    Ok(
        json!({"path": path, "id": t.id, "name": t.name, "controls": t.controls.iter().map(control_json).collect::<Vec<_>>(), "fonts": t.resources.fonts.len()}),
    )
}

fn install_preset(s: &mut Session, p: &Value) -> Result<Value> {
    let path = str_p(p, "path").ok_or_else(|| bad("graphics.preset.install", "need `path`"))?.to_string();
    if is_mogrt(&path) {
        return Err(EngineError::Other(MOGRT.into()));
    }
    let b = s.services.read_file(&path).map_err(|e| EngineError::Other(format!("{path}: {e}")))?;
    let mut t = GraphicPreset::from_bytes(&b).map_err(|e| EngineError::Other(format!("{path}: {e}")))?;
    if !t.id.starts_with("user:") {
        t.id = format!("user:{}", graphic_preset::slug(&t.name));
    }
    let dir = user_presets_dir(s).ok_or_else(|| bad("graphics.preset.install", "no data directory for presets"))?;
    let _ = std::fs::create_dir_all(&dir);
    let dest = dir.join(format!("{}.{PRESET_EXTENSION}", graphic_preset::slug(&t.name))).to_string_lossy().to_string();
    s.services.write_file(&dest, t.to_json().as_bytes()).map_err(|e| EngineError::Other(format!("{dest}: {e}")))?;
    let fonts = register_fonts(&t);
    s.toast(format!("Installed graphics preset \"{}\"", t.name));
    Ok(json!({"id": t.id, "name": t.name, "path": dest, "fontsRegistered": fonts}))
}

fn delete_preset(s: &mut Session, p: &Value) -> Result<Value> {
    let key = str_p(p, "preset").ok_or_else(|| bad("graphics.preset.delete", "need `preset`"))?;
    let e = find_preset(s, key)?;
    let path = e.path.ok_or_else(|| bad("graphics.preset.delete", "built-in presets cannot be deleted"))?;
    s.need_file_system("graphics.preset.delete (it deletes the preset's file)")?;
    std::fs::remove_file(&path).map_err(|x| EngineError::Other(format!("{path}: {x}")))?;
    Ok(json!({"removed": e.preset.id}))
}

fn preset_thumbnail(s: &mut Session, p: &Value) -> Result<Value> {
    let key = str_p(p, "preset").ok_or_else(|| bad("graphics.preset.thumbnail", "need `preset`"))?;
    let e = find_preset(s, key)?;
    let (w, h, rgba) = thumbnail(&e.preset, u64_p(p, "width").unwrap_or(320) as u32);
    let png = kition_film_export::encode_png(rgba, w, h).map_err(|x| EngineError::Other(x.to_string()))?;
    if let Some(path) = str_p(p, "path") {
        s.services.write_file(path, &png).map_err(|x| EngineError::Other(format!("{path}: {x}")))?;
        return Ok(json!({"width": w, "height": h, "path": path}));
    }
    Ok(json!({"width": w, "height": h, "pngBase64": base64_encode(&png)}))
}

// ------------------------------------------------------------------------------------------------
// Responsive design
// ------------------------------------------------------------------------------------------------

/// Duration parameter `key`: ticks, at least 0.
fn dur_p(_: &Session, p: &Value, key: &str) -> Option<Tick> {
    crate::commands::tick_p(p, key).map(|t| t.max(Tick::ZERO))
}

fn edit_meta(s: &mut Session, clip: ClipId, label: &str, f: impl FnOnce(&mut GraphicMeta, &TrackItem) -> Result<()>) -> Result<GraphicMeta> {
    s.edit_sequence(label, |q, _, _| {
        let (_, it) = q.find_item_mut(clip).ok_or(kition_film_edit::EditError::NoItem(clip))?;
        let mut m = it.graphic.as_deref().cloned().unwrap_or_default();
        f(&mut m, it)?;
        it.graphic = (!m.is_empty()).then(|| Box::new(m.clone()));
        Ok(m)
    })
}

fn set_roll(s: &mut Session, p: &Value) -> Result<Value> {
    let clip = target_clip(s, p).ok_or_else(|| bad("graphics.setRoll", "no graphic clip"))?;
    let mode = match str_p(p, "mode") {
        Some(m) => {
            Some(RollMode::from_name(m).ok_or_else(|| bad("graphics.setRoll", format!("unknown mode `{m}` (off, roll, crawlLeft, crawlRight)")))?)
        }
        None => None,
    };
    let (pre, ei, eo, post) = (dur_p(s, p, "preroll"), dur_p(s, p, "easeIn"), dur_p(s, p, "easeOut"), dur_p(s, p, "postroll"));
    let (so, eoff) = (bool_p(p, "startOffScreen"), bool_p(p, "endOffScreen"));
    let m = edit_meta(s, clip, "Roll/Crawl Options", |m, _| {
        if let Some(x) = mode {
            m.roll.mode = x;
        }
        if let Some(x) = so {
            m.roll.start_off_screen = x;
        }
        if let Some(x) = eoff {
            m.roll.end_off_screen = x;
        }
        for (dst, v) in [(&mut m.roll.preroll, pre), (&mut m.roll.ease_in, ei), (&mut m.roll.ease_out, eo), (&mut m.roll.postroll, post)] {
            if let Some(v) = v {
                *dst = v.max(Tick::ZERO);
            }
        }
        Ok(())
    })?;
    Ok(json!({"clip": clip.0, "roll": serde_json::to_value(&m.roll).unwrap_or_default()}))
}

fn set_responsive_time(s: &mut Session, p: &Value) -> Result<Value> {
    let clip = target_clip(s, p).ok_or_else(|| bad("graphics.setResponsiveTime", "no graphic clip"))?;
    let (intro, outro) = (dur_p(s, p, "intro"), dur_p(s, p, "outro"));
    if intro.is_none() && outro.is_none() {
        return Err(bad("graphics.setResponsiveTime", "need `intro` or `outro`, ticks"));
    }
    let m = edit_meta(s, clip, "Responsive Design - Time", |m, it| {
        if !m.has_responsive_time() {
            m.design_in = it.source_in;
            m.design_duration = Tick((it.duration.0 as f64 * it.speed.abs()).round() as i64);
        }
        if let Some(x) = intro {
            m.intro = x.max(Tick::ZERO);
        }
        if let Some(x) = outro {
            m.outro = x.max(Tick::ZERO);
        }
        if m.intro + m.outro > m.design_duration {
            return Err(bad("graphics.setResponsiveTime", "the intro and outro are longer than the graphic"));
        }
        if m.intro == Tick::ZERO && m.outro == Tick::ZERO {
            m.design_in = Tick::ZERO;
            m.design_duration = Tick::ZERO;
        }
        Ok(())
    })?;
    Ok(json!({"clip": clip.0, "intro": m.intro.0, "outro": m.outro.0, "designDuration": m.design_duration.0}))
}

/// `edges`: the layer edges a pin holds, `"all"` (the default), a list of edge names, or the names
/// in one string (`"left,top"`). Any other form (true or false per edge, an object, an unknown
/// name) is refused, naming what came: read some other way it would pin the edges not meant.
fn edges_p(p: &Value) -> Result<[bool; 4]> {
    const EDGES: [&str; 4] = ["left", "top", "right", "bottom"];
    let refuse = |got: &Value, why: &str| {
        bad(
            "graphics.pin",
            format!("`edges` got {got}{why}: send \"all\" or a list of edge names, such as [\"left\", \"top\"] (left, top, right, bottom)"),
        )
    };
    let names: Vec<&str> = match p.get("edges") {
        None | Some(Value::Null) => return Ok([true; 4]),
        Some(Value::String(x)) if x == "all" => return Ok([true; 4]),
        Some(Value::String(x)) => x.split([',', ' ']).filter(|v| !v.is_empty()).collect(),
        Some(Value::Array(a)) => {
            let mut names = Vec::with_capacity(a.len());
            for v in a {
                names.push(v.as_str().ok_or_else(|| refuse(&p["edges"], &format!(" (an edge is a name, not {v})")))?);
            }
            names
        }
        Some(other) => return Err(refuse(other, "")),
    };
    if let Some(unknown) = names.iter().find(|n| !EDGES.iter().any(|e| e.eq_ignore_ascii_case(n))) {
        return Err(refuse(&p["edges"], &format!(" (no edge is named {unknown:?})")));
    }
    let has = |e: &str| names.iter().any(|n| n.eq_ignore_ascii_case(e));
    Ok(EDGES.map(has))
}

fn pin_layer(s: &mut Session, p: &Value) -> Result<Value> {
    let clip = target_clip(s, p).ok_or_else(|| bad("graphics.pin", "no graphic clip"))?;
    let (l, ei) = layer_effect_index(s, clip, p)?;
    let it = clip_item(s, clip)?;
    let size = match s.project.item(it.item).map(|x| &x.kind) {
        Some(ItemKind::Graphic { width, height, .. }) => (*width, *height),
        _ => (1920, 1080),
    };
    let idx = layer_indices(&it.effects);
    let to = p.get("to").cloned().unwrap_or(json!("frame"));
    let target: Option<Option<usize>> = match &to {
        Value::String(x) if x == "none" || x.is_empty() => None,
        Value::String(x) if x == "frame" || x.eq_ignore_ascii_case("video frame") => Some(None),
        Value::Number(n) => Some(Some(
            n.as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .ok_or_else(|| bad("graphics.pin", format!("`to` got {n}: a layer's index is a whole number from 0")))?,
        )),
        Value::String(name) => Some(Some(
            (0..idx.len())
                .find(|&i| layer_display_name(&it.effects[idx[i]], i).eq_ignore_ascii_case(name))
                .ok_or_else(|| bad("graphics.pin", format!("no layer named `{name}`")))?,
        )),
        _ => return Err(bad("graphics.pin", "`to`: \"frame\", \"none\", a layer index or name")),
    };
    if let Some(Some(t)) = target
        && (t >= idx.len() || t == l)
    {
        return Err(bad("graphics.pin", "pin to another layer of the same graphic"));
    }
    let edges = edges_p(p)?;
    let mt = mt_at_playhead(s, &it);
    // pins are measured at rest (without the roll / crawl offset)
    let mut rest = it.clone();
    if let Some(m) = rest.graphic.as_mut() {
        m.roll.mode = RollMode::Off;
    }
    let shown = item_layer_specs(&rest, mt, size);
    let bounds_of = |e: usize| shown.iter().find(|(x, _)| *x == e).map(|(_, sp)| layer_bounds(sp));
    let own = bounds_of(ei).ok_or_else(|| bad("graphics.pin", "bad layer"))?;
    let pin = match target {
        None => None,
        Some(None) => Some((PinTarget::Frame, [0.0, 0.0, size.0 as f64, size.1 as f64], None)),
        Some(Some(t)) => Some((PinTarget::Layer(0), bounds_of(idx[t]).ok_or_else(|| bad("graphics.pin", "bad target"))?, Some(idx[t]))),
    };
    let r = s.edit_sequence("Responsive Design - Position", move |q, _, _| {
        let (_, it) = q.find_item_mut(clip).ok_or(kition_film_edit::EditError::NoItem(clip))?;
        let li = layer_indices(&it.effects);
        let mut layers: Vec<EffectInstance> = li.iter().map(|&i| it.effects[i].clone()).collect();
        ensure_uids(&mut layers);
        for (k, &i) in li.iter().enumerate() {
            it.effects[i].layer = layers[k].layer.clone();
        }
        let new_pin = pin.map(|(to, tb, teff)| {
            let to = match (to, teff) {
                (PinTarget::Layer(_), Some(te)) => PinTarget::Layer(layer_uid(&it.effects[te])),
                _ => PinTarget::Frame,
            };
            Pin::new(to, edges, own, tb)
        });
        it.effects[ei].layer.get_or_insert_with(Default::default).pin = new_pin;
        let uid = it.effects[ei].layer.as_ref().map_or(0, |x| x.uid);
        Ok(json!({"clip": clip.0, "layer": l, "uid": uid, "pin": it.effects[ei].layer.as_ref().and_then(|x| x.pin.as_ref()).map(|p| serde_json::to_value(p).unwrap_or_default())}))
    })?;
    Ok(r)
}

/// Character style from command JSON: the stored members of a style run (`CharStyle`).
fn char_style_p(v: &Value) -> Result<CharStyle> {
    let o = v.as_object().ok_or_else(|| bad("graphics.setCharStyle", "`style` must be an object"))?;
    let mut c = CharStyle::default();
    for (k, x) in o {
        match k.as_str() {
            "fontFamily" => c.font_family = x.as_str().map(str::to_string),
            "fontStyle" => c.font_style = x.as_str().map(str::to_string),
            "fontSize" => c.font_size = x.as_f64().map(|v| v as f32),
            "fill" => {
                c.fill = Some(match crate::commands::json_to_param(&ParamValue::Color([0.0; 4]), x) {
                    Some(ParamValue::Color(col)) => col,
                    _ => return Err(bad("graphics.setCharStyle", format!("`style.{k}` is a kdm.Color such as {{\"rgb\": \"#336699\"}}, got {x}"))),
                })
            }
            "fauxBold" => c.faux_bold = x.as_bool(),
            "fauxItalic" => c.faux_italic = x.as_bool(),
            "underline" => c.underline = x.as_bool(),
            "tracking" => c.tracking = x.as_f64().map(|v| v as f32),
            "baselineShift" => c.baseline_shift = x.as_f64().map(|v| v as f32),
            "caps" => {
                let caps = kition_film_project::graphic_design::Caps::ALL;
                c.caps = Some(
                    x.as_str()
                        .and_then(|s| caps.into_iter().find(|c| c.word() == s))
                        .ok_or_else(|| bad("graphics.setCharStyle", format!("`style.caps` got {x}: one of {}", caps.map(|c| c.word()).join(", "))))?,
                )
            }
            other => {
                return Err(bad(
                    "graphics.setCharStyle",
                    format!(
                        "unknown style property `{other}`: fontFamily, fontStyle, fontSize, fill, fauxBold, fauxItalic, underline, tracking, baselineShift, caps"
                    ),
                ));
            }
        }
    }
    Ok(c)
}

fn set_char_style(s: &mut Session, p: &Value) -> Result<Value> {
    let clip = target_clip(s, p).ok_or_else(|| bad("graphics.setCharStyle", "no graphic clip"))?;
    let (l, ei) = layer_effect_index(s, clip, p)?;
    let clear = bool_p(p, "clear").unwrap_or(false);
    let style = match p.get("style") {
        Some(v) => char_style_p(v)?,
        None if clear => CharStyle::default(),
        None => return Err(bad("graphics.setCharStyle", "need `style` (or `clear`)")),
    };
    let tl = s.playhead();
    let (start, end) = (u64_p(p, "start").map(|v| v as usize), u64_p(p, "end").map(|v| v as usize));
    let runs = s.edit_sequence("Character Style", move |q, _, _| {
        let (_, it) = q.find_item_mut(clip).ok_or(kition_film_edit::EditError::NoItem(clip))?;
        let mt = it.key_time(tl, None);
        let e = &mut it.effects[ei];
        if e.effect != graphic::TEXT_LAYER {
            return Err(bad("graphics.setCharStyle", "the layer is not a text layer"));
        }
        let n = graphic::text_chars(e, mt);
        let (a, b) = (start.unwrap_or(0).min(n), end.unwrap_or(n).min(n));
        if a >= b {
            return Err(bad("graphics.setCharStyle", "empty character range"));
        }
        let x = e.layer.get_or_insert_with(Default::default);
        x.runs = if clear { clear_char_style(&x.runs, n, a, b) } else { apply_char_style(&x.runs, n, a, b, &style) };
        let runs = serde_json::to_value(&x.runs).unwrap_or_default();
        if x.is_empty() {
            e.layer = None;
        }
        Ok(runs)
    })?;
    Ok(json!({"clip": clip.0, "layer": l, "styles": runs}))
}

// ------------------------------------------------------------------------------------------------
// Upgrade Caption to Graphic / Upgrade to Source Graphic
// ------------------------------------------------------------------------------------------------

/// Caption text with `<i>`/`<b>`/`<u>` → plain text and character style runs.
fn caption_runs(text: &str) -> (String, Vec<kition_film_project::StyleRun>) {
    let mut out = String::new();
    let mut runs: Vec<kition_film_project::StyleRun> = Vec::new();
    let (mut it, mut bo, mut ul) = (false, false, false);
    let mut rest = text;
    let mut n = 0usize;
    while let Some(ch) = rest.chars().next() {
        if ch == '<'
            && let Some(end) = rest.find('>')
        {
            match rest[1..end].trim().to_ascii_lowercase().as_str() {
                "i" => it = true,
                "/i" => it = false,
                "b" => bo = true,
                "/b" => bo = false,
                "u" => ul = true,
                "/u" => ul = false,
                _ => {}
            }
            rest = &rest[end + 1..];
            continue;
        }
        let decoded = match ch {
            '&' if rest.starts_with("&amp;") => ('&', 5),
            '&' if rest.starts_with("&lt;") => ('<', 4),
            '&' if rest.starts_with("&gt;") => ('>', 4),
            c => (c, c.len_utf8()),
        };
        out.push(decoded.0);
        if it || bo || ul {
            let st =
                CharStyle { faux_italic: it.then_some(true), faux_bold: bo.then_some(true), underline: ul.then_some(true), ..Default::default() };
            runs = apply_char_style(&runs, n + 1, n, n + 1, &st);
        }
        n += 1;
        rest = &rest[decoded.1..];
    }
    (out, runs)
}

fn upgrade_caption(s: &mut Session, p: &Value) -> Result<Value> {
    let seq = s.active_sequence().ok_or(EngineError::NoSequence)?;
    let (w, h) = (seq.settings.width, seq.settings.height);
    let ids: Vec<ClipId> = match p.get("captions").and_then(Value::as_array) {
        Some(a) => a.iter().filter_map(Value::as_u64).map(ClipId).collect(),
        None if !s.state.caption_selection.is_empty() => s.state.caption_selection.clone(),
        None => {
            let t = s.playhead();
            seq.caption_tracks.iter().find_map(|tr| tr.caption_at(t).map(|c| c.id)).into_iter().collect()
        }
    };
    if ids.is_empty() {
        return Err(bad("graphics.upgradeCaption", "select captions to upgrade"));
    }
    let mut jobs = Vec::new();
    for tr in &seq.caption_tracks {
        for c in tr.captions.iter().filter(|c| ids.contains(&c.id)) {
            jobs.push((c.clone(), tr.style.clone()));
        }
    }
    if jobs.is_empty() {
        return Err(bad("graphics.upgradeCaption", "no such captions"));
    }
    let mut clips = Vec::new();
    for (c, st) in &jobs {
        let k = h as f64 / 1080.0;
        let size = st.size as f64 * k;
        let (text, runs) = caption_runs(&c.text);
        let lines = text.lines().count().max(1) as f64;
        let line_h = size * st.line_spacing as f64;
        let x = match st.align {
            kition_film_project::CaptionAlign::Left => w as f64 * 0.1,
            kition_film_project::CaptionAlign::Center => w as f64 / 2.0,
            kition_film_project::CaptionAlign::Right => w as f64 * 0.9,
        };
        let margin = st.margin as f64 * h as f64;
        let first_baseline = match st.anchor {
            kition_film_project::CaptionAnchor::Bottom => h as f64 - margin - (lines - 1.0) * line_h - size * 0.25,
            kition_film_project::CaptionAnchor::Top => margin + size,
            kition_film_project::CaptionAnchor::Center => h as f64 / 2.0 - (lines - 1.0) * line_h / 2.0 + size * 0.35,
        };
        let mut layer = graphic::new_text_layer(&text, Vec2::new(x, first_baseline), size);
        let set = |e: &mut EffectInstance, k: &str, v: ParamValue| {
            e.params.insert(k.into(), kition_film_project::Param::new(v));
        };
        let col = |c: [u8; 4]| [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, 1.0];
        set(&mut layer, "fontFamily", ParamValue::Text(st.font.clone()));
        set(&mut layer, "fontStyle", ParamValue::Text("SemiBold".into()));
        set(&mut layer, "align", ParamValue::Choice(st.align as u32));
        set(&mut layer, "fillColor", ParamValue::Color(col(st.color)));
        set(&mut layer, "leading", ParamValue::Float(line_h - size * 1.21));
        if st.background {
            set(&mut layer, "background", ParamValue::Bool(true));
            set(&mut layer, "backgroundColor", ParamValue::Color(col(st.background_color)));
            set(&mut layer, "backgroundOpacity", ParamValue::Float(st.background_color[3] as f64 / 255.0));
            set(&mut layer, "backgroundSize", ParamValue::Float(size * 0.2));
        }
        if st.outline > 0.0 {
            set(&mut layer, "stroke", ParamValue::Bool(true));
            set(&mut layer, "strokeColor", ParamValue::Color(col(st.outline_color)));
            set(&mut layer, "strokeWidth", ParamValue::Float(st.outline as f64 * k));
        }
        if !runs.is_empty() {
            layer.layer = Some(Box::new(LayerExtra { runs, ..Default::default() }));
        }
        let name = text.lines().next().unwrap_or("Caption").chars().take(40).collect::<String>();
        let dur = c.duration;
        let q = json!({"time": c.start.0});
        let clip = place_video_clip(s, &name, &q, "Upgrade Caption to Graphic", vec![layer], move |pr, (w, h, rate)| {
            (crate::graphics::graphic_source(pr, w, h, rate), dur)
        })?;
        clips.push(clip.0);
    }
    let del: Vec<ClipId> = jobs.iter().map(|j| j.0.id).collect();
    s.edit_sequence("Upgrade Caption to Graphic", move |q, _, st| {
        kition_film_edit::captions::delete_captions(q, &del, false)?;
        st.caption_selection.clear();
        Ok(())
    })?;
    Ok(json!({"clips": clips, "upgraded": jobs.len()}))
}

fn upgrade_to_source(s: &mut Session, p: &Value) -> Result<Value> {
    let clip = target_clip(s, p).ok_or_else(|| bad("graphics.upgradeToSourceGraphic", "select a graphic clip"))?;
    let it = clip_item(s, clip)?;
    if s.project.source_graphics.contains_key(&it.item) {
        return Err(bad("graphics.upgradeToSourceGraphic", "the graphic already is a source graphic"));
    }
    let kind = s.project.item(it.item).map(|x| x.kind.clone()).ok_or_else(|| bad("graphics.upgradeToSourceGraphic", "no item"))?;
    let seq = s.state.active_sequence.ok_or(EngineError::NoSequence)?;
    let name = it.name.clone();
    let item = s.edit("Upgrade to Source Graphic", move |pr, st| {
        let item = pr.add_item(&name, Label::Rose, kind, None);
        let q = pr.sequence_mut(seq).ok_or(EngineError::NoSequence)?;
        let (_, ti) = q.find_item_mut(clip).ok_or_else(|| bad("graphics.upgradeToSourceGraphic", "no such clip"))?;
        ti.item = item;
        let layers: Vec<EffectInstance> = ti.effects.iter().filter(|e| graphic::is_layer(e)).cloned().collect();
        let meta = ti.graphic.as_deref().cloned();
        pr.source_graphics.insert(item, SourceGraphic { layers, meta });
        st.project_selection = vec![item];
        Ok(item)
    })?;
    Ok(json!({"clip": clip.0, "item": item.0}))
}

/// After a `graphics.*` command: copy an edited instance of a source graphic to the shared
/// layers and every other instance (in the same undo step).
pub fn sync_source_graphics(s: &mut Session, before: &Project) {
    if s.project.source_graphics.is_empty() {
        return;
    }
    let p = Arc::make_mut(&mut s.project);
    let items: Vec<ItemId> = p.source_graphics.keys().copied().collect();
    for item in items {
        let master = p.source_graphics[&item].clone();
        let layers_of = |t: &TrackItem| t.effects.iter().filter(|e| graphic::is_layer(e)).cloned().collect::<Vec<_>>();
        // Only an instance edited by this dispatch can nominate the new master.
        // A file may already contain divergent instances (for example after an
        // independent model writer). An unrelated command must preserve them.
        let mut changed: Option<SourceGraphic> = None;
        for q in p.sequences() {
            if let ItemKind::Sequence(sq) = &q.kind {
                for tr in &sq.video_tracks {
                    for t in tr.items.iter().filter(|t| t.item == item) {
                        let l = layers_of(t);
                        let m = t.graphic.as_deref().cloned();
                        let previous =
                            before.sequences().find_map(|old| before.sequence(old.id).and_then(|sq| sq.find_item(t.id)).map(|(_, old)| old));
                        if previous.is_some_and(|old| old.item == item && layers_of(old) == l && old.graphic.as_deref() == m.as_ref()) {
                            continue;
                        }
                        if l != master.layers || m != master.meta {
                            changed = Some(SourceGraphic { layers: l, meta: m });
                        }
                    }
                }
            }
            if changed.is_some() {
                break;
            }
        }
        let Some(new) = changed else { continue };
        let ids: Vec<ItemId> = p.sequences().map(|q| q.id).collect();
        for id in ids {
            if let Some(sq) = p.sequence_mut(id) {
                for tr in &mut sq.video_tracks {
                    for t in tr.items.iter_mut().filter(|t| t.item == item) {
                        let mut fx: Vec<EffectInstance> = t.effects.iter().filter(|e| !graphic::is_layer(e)).cloned().collect();
                        let at = fx.iter().position(|e| !e.def().is_some_and(|d| d.intrinsic)).unwrap_or(fx.len());
                        for (k, l) in new.layers.iter().enumerate() {
                            fx.insert(at + k, l.clone());
                        }
                        t.effects = fx;
                        t.graphic = new.meta.clone().map(Box::new);
                    }
                }
            }
        }
        p.source_graphics.insert(item, new);
    }
}

// ------------------------------------------------------------------------------------------------
// Fonts
// ------------------------------------------------------------------------------------------------

/// Every graphic layer (all sequences and source graphics), mutably.
fn for_each_layer(p: &mut Project, mut f: impl FnMut(&mut EffectInstance)) {
    let ids: Vec<ItemId> = p.sequences().map(|q| q.id).collect();
    for id in ids {
        if let Some(sq) = p.sequence_mut(id) {
            for tr in &mut sq.video_tracks {
                for t in &mut tr.items {
                    t.effects.iter_mut().filter(|e| e.effect == graphic::TEXT_LAYER).for_each(&mut f);
                }
            }
        }
    }
    for sg in p.source_graphics.values_mut() {
        sg.layers.iter_mut().filter(|e| e.effect == graphic::TEXT_LAYER).for_each(&mut f);
    }
}

fn text_of(e: &EffectInstance, k: &str) -> String {
    match e.params.get(k).map(|x| &x.value) {
        Some(ParamValue::Text(t)) => t.clone(),
        _ => String::new(),
    }
}

/// Fonts used by graphics (layers and character styles) and caption tracks.
pub fn fonts_used(s: &Session) -> Vec<(String, String, usize)> {
    let mut v: Vec<(String, String, usize)> = Vec::new();
    let mut add = |fam: String, st: String| match v.iter_mut().find(|x| x.0.eq_ignore_ascii_case(&fam) && x.1.eq_ignore_ascii_case(&st)) {
        Some(x) => x.2 += 1,
        None => v.push((fam, st, 1)),
    };
    crate::font_needs::each_text_layer(&s.project, &mut |e| {
        let (fam, st) = (text_of(e, "fontFamily"), text_of(e, "fontStyle"));
        add(if fam.is_empty() { "Inter".into() } else { fam.clone() }, if st.is_empty() { "Regular".into() } else { st.clone() });
        for r in e.layer.as_ref().map(|x| x.runs.clone()).unwrap_or_default() {
            if r.style.font_family.is_some() || r.style.font_style.is_some() {
                add(r.style.font_family.clone().unwrap_or_else(|| fam.clone()), r.style.font_style.clone().unwrap_or_else(|| st.clone()));
            }
        }
    });
    for q in s.project.sequences() {
        if let ItemKind::Sequence(sq) = &q.kind {
            for t in &sq.caption_tracks {
                add(t.style.font.clone(), "SemiBold".into());
            }
        }
    }
    v.sort();
    v
}

/// What `file.replaceFonts` looks for, and what it puts there.
struct FontSwap {
    from: String,
    from_style: Option<String>,
    to: String,
    to_style: Option<String>,
}

fn font_swap(p: &Value) -> Result<FontSwap> {
    let (from, from_style) = match p.get("from") {
        Some(Value::String(f)) => (f.clone(), None),
        Some(Value::Object(o)) => {
            (o.get("family").and_then(Value::as_str).unwrap_or("").to_string(), o.get("style").and_then(Value::as_str).map(str::to_string))
        }
        _ => return Err(bad("file.replaceFonts", "need `from` (a family, or {family, style})")),
    };
    let (to, to_style) = match p.get("to") {
        Some(Value::String(f)) => (f.clone(), str_p(p, "toStyle").map(str::to_string)),
        Some(Value::Object(o)) => {
            (o.get("family").and_then(Value::as_str).unwrap_or("").to_string(), o.get("style").and_then(Value::as_str).map(str::to_string))
        }
        _ => return Err(bad("file.replaceFonts", "need `to` (a family, or {family, style})")),
    };
    if from.is_empty() || to.is_empty() {
        return Err(bad("file.replaceFonts", "font families cannot be empty"));
    }
    Ok(FontSwap { from, from_style, to, to_style })
}

impl FontSwap {
    fn matches(&self, family: &str, style: &str) -> bool {
        family.eq_ignore_ascii_case(&self.from) && self.from_style.as_ref().is_none_or(|from| from.eq_ignore_ascii_case(style))
    }

    /// Replaces the font of a text layer and of its character styles; answers how many it replaced.
    fn layer(&self, e: &mut EffectInstance) -> usize {
        let mut n = 0;
        let (fam, st) = (text_of(e, "fontFamily"), text_of(e, "fontStyle"));
        if self.matches(&fam, &st) {
            e.params.insert("fontFamily".into(), kition_film_project::Param::new(ParamValue::Text(self.to.clone())));
            if let Some(ts) = &self.to_style {
                e.params.insert("fontStyle".into(), kition_film_project::Param::new(ParamValue::Text(ts.clone())));
            }
            n += 1;
        }
        if let Some(x) = e.layer.as_mut() {
            for r in &mut x.runs {
                let rf = r.style.font_family.clone().unwrap_or_else(|| fam.clone());
                let rs = r.style.font_style.clone().unwrap_or_else(|| st.clone());
                if r.style.font_family.is_some() && self.matches(&rf, &rs) {
                    r.style.font_family = Some(self.to.clone());
                    if let Some(ts) = &self.to_style {
                        r.style.font_style = Some(ts.clone());
                    }
                    n += 1;
                }
            }
        }
        n
    }

    /// Replaces the font of a caption track; answers whether it was the one looked for.
    fn captions(&self, track: &mut kition_film_project::CaptionTrack) -> bool {
        let found = self.from_style.is_none() && track.style.font.eq_ignore_ascii_case(&self.from);
        if found {
            track.style.font = self.to.clone();
        }
        found
    }
}

/// The locked tracks, of any sequence, with titles or captions whose font `file.replaceFonts` would change.
pub(crate) fn locked_font_uses(s: &Session, p: &Value) -> Vec<kition_film_project::TrackId> {
    let Ok(swap) = font_swap(p) else { return Vec::new() };
    let sequences = s.project.sequences().filter_map(|item| s.project.sequence(item.id));
    let mut locked = Vec::new();
    for q in sequences {
        let titles = |track: &&kition_film_project::Track| {
            let mut layers = track.items.iter().flat_map(|item| &item.effects).filter(|e| e.effect == graphic::TEXT_LAYER);
            track.locked && layers.any(|e| swap.layer(&mut e.clone()) > 0)
        };
        locked.extend(q.video_tracks.iter().filter(titles).map(|track| track.id));
        locked.extend(q.caption_tracks.iter().filter(|track| track.locked && swap.captions(&mut (*track).clone())).map(|track| track.id));
    }
    locked
}

fn replace_fonts(s: &mut Session, p: &Value) -> Result<Value> {
    let swap = font_swap(p)?;
    let n = s.edit("Replace Fonts", move |pr, _| {
        let mut n = 0usize;
        for_each_layer(pr, |e| n += swap.layer(e));
        let ids: Vec<ItemId> = pr.sequences().map(|q| q.id).collect();
        for id in ids {
            if let Some(sq) = pr.sequence_mut(id) {
                n += sq.caption_tracks.iter_mut().filter_map(|track| swap.captions(track).then_some(())).count();
            }
        }
        Ok(n)
    })?;
    Ok(json!({"replaced": n}))
}

fn list_fonts_used(s: &mut Session, _: &Value) -> Result<Value> {
    Ok(Value::Array(
        fonts_used(s)
            .into_iter()
            .map(|(f, st, n)| {
                let missing = kition_film_text::resolve(&f, &st).missing;
                json!({"family": f, "style": st, "uses": n, "missing": missing})
            })
            .collect(),
    ))
}

/// `graphics.preset.export`.
const EXPORT_PRESET: &str = r#"{"clip":id?,"name":str,"category":str="My Presets","description":str?,"controls":[{"layer":n|name,"param":"text|fillColor|fontSize|fontFamily|position|enabled|…","name":str?,"kind":"text|color|slider|checkbox|font|position"?,"min":f64?,"max":f64?,"id":str?}]? (default: each text layer's text),"path":str? (default: the user presets folder),"embedFonts":bool=false,"fontLicense":str?,"author":str?,"license":str?,"tags":[str]?}"#;

pub fn commands() -> Vec<CommandSpec> {
    vec![
        query(
            "graphics.preset.list",
            "List Graphics Presets",
            r#"{"query":str? (search names, categories, descriptions, tags),"category":str?,"source":"builtin|user"?}"#,
            list_presets,
        ),
        spec(
            "graphics.preset.apply",
            "Apply Graphics Preset",
            &[],
            r#"{"preset":id|name|path,"values":{control id or name: value}?,"time":ticks?,"frame":i64?,"timecode":str?,"track":index?}"#,
            has_seq,
            |s, p| grouped_edit(s, "Apply Graphics Preset", |s| apply_preset(s, p)),
        ),
        spec("graphics.preset.export", "Export as Graphics Preset…", G, EXPORT_PRESET, has_graphic, export_preset),
        spec(
            "graphics.preset.install",
            "Install Graphics Preset…",
            G,
            r#"{"path":str (a .fcgt file; Adobe .mogrt files are refused)}"#,
            always,
            install_preset,
        ),
        spec("graphics.preset.delete", "Delete Graphics Preset", &[], r#"{"preset":id|name (a user preset)}"#, always, delete_preset),
        spec(
            "graphics.preset.set",
            "Set Preset Property",
            &[],
            r#"{"clip":id?,"control":id|name,"value":any}|{"clip":id?,"values":{control: value}}"#,
            has_graphic,
            |s, p| {
                let clip = target_clip(s, p).ok_or_else(|| bad("graphics.preset.set", "no graphic clip"))?;
                let mut vals = p.get("values").and_then(Value::as_object).cloned().unwrap_or_default();
                if let Some(c) = str_p(p, "control") {
                    vals.insert(c.to_string(), p.get("value").cloned().unwrap_or(Value::Null));
                }
                if vals.is_empty() {
                    return Err(bad("graphics.preset.set", "need `control` and `value`, or `values`"));
                }
                let n = grouped_edit(s, "Change Preset Property", |s| set_controls(s, clip, &vals))?;
                Ok(json!({"clip": clip.0, "set": n}))
            },
        ),
        query("graphics.preset.controls", "List Preset Properties", r#"{"clip":id?}"#, preset_controls),
        query(
            "graphics.preset.thumbnail",
            "Graphics Preset Thumbnail",
            r#"{"preset":id|name|path,"width":px=320,"path":str? (write a PNG there; else returned as pngBase64)}"#,
            preset_thumbnail,
        ),
        spec(
            "graphics.setRoll",
            "Roll/Crawl Options",
            &[],
            r#"{"clip":id?,"mode":"off|roll|crawlLeft|crawlRight"?,"startOffScreen":bool?,"endOffScreen":bool?,"preroll":ticks?,"easeIn":ticks?,"easeOut":ticks?,"postroll":ticks?}"#,
            has_graphic,
            set_roll,
        ),
        spec(
            "graphics.setResponsiveTime",
            "Responsive Design - Time",
            &[],
            r#"{"clip":id?,"intro":ticks?,"outro":ticks?}"#,
            has_graphic,
            set_responsive_time,
        ),
        spec(
            "graphics.pin",
            "Responsive Design - Position",
            &[],
            r#"{"clip":id?,"layer":n|name?,"to":"frame"|"none"|layer index|layer name,"edges":["left","top","right","bottom"]|"all"="all"}"#,
            has_graphic,
            pin_layer,
        ),
        spec(
            "graphics.setCharStyle",
            "Character Style",
            &[],
            r##"{"clip":id?,"layer":n|name?,"start":char=0,"end":char=len,"style":{"fontFamily":str,"fontStyle":str,"fontSize":px,"fill":kdm.Color,"fauxBold":bool,"fauxItalic":bool,"underline":bool,"tracking":n,"baselineShift":px,"caps":"normal|allCaps|smallCaps"},"clear":bool? (remove styles from the range)}"##,
            has_graphic,
            set_char_style,
        ),
        spec(
            "graphics.upgradeCaption",
            "Upgrade Caption to Graphic",
            G,
            r#"{"captions":[id]? (default: the selected captions, else the one under the playhead)}"#,
            has_captions,
            |s, p| grouped_edit(s, "Upgrade Caption to Graphic", |s| upgrade_caption(s, p)),
        ),
        spec("graphics.upgradeToSourceGraphic", "Upgrade to Source Graphic", G, r#"{"clip":id?}"#, has_graphic, upgrade_to_source),
        spec(
            "file.replaceFonts",
            "Replace Fonts in Projects…",
            G,
            r#"{"from":family|{"family","style"?},"to":family|{"family","style"?},"toStyle":str?}"#,
            always,
            replace_fonts,
        ),
        query("graphics.fonts.used", "List Fonts Used", "{}", list_fonts_used),
    ]
}

#[cfg(test)]
#[path = "graphic_presets_tests.rs"]
mod tests;

/// A parameter id as words for a control's default name (`fillColor` -> `fill color`).
fn words(id: &str) -> String {
    let mut out = String::new();
    for c in id.chars() {
        if c.is_ascii_uppercase() {
            out.push(' ');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}
