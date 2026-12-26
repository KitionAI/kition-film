//! The fonts text is drawn with that may still have to come (engine contracts E9b and E9c): those
//! of a project, looked for once when it changed, and those of the titles a command makes, which a
//! step after it can measure: where a title is aligned to is written into the project.

use std::collections::BTreeSet;

use kition_film_geom::Vec2;
use kition_film_project::graphic::{self, TextProps, eval_layer};
use kition_film_project::{EffectInstance, ItemKind, MediaClip, MediaRef, Project};
use kition_film_render::graphic_clip::{text_runs, text_styles};
use kition_film_render::{burn_ins, offline};
use kition_film_text::fonts;
use kition_media_time::Tick;
use serde_json::Value;

use crate::media_pool::file_name;
use crate::{Session, graphic_presets};

/// Calls `f` with every graphic text layer of the project: of the titles on every track, and of the
/// graphics several clips share.
pub(crate) fn each_text_layer<'a>(project: &'a Project, f: &mut dyn FnMut(&'a EffectInstance)) {
    let clips = project.sequences().filter_map(|item| project.sequence(item.id)).flat_map(|sequence| &sequence.video_tracks);
    let on_clips = clips.flat_map(|track| &track.items).flat_map(|clip| &clip.effects);
    let shared = project.source_graphics.values().flat_map(|graphic| &graphic.layers);
    on_clips.chain(shared).filter(|layer| layer.effect == graphic::TEXT_LAYER).for_each(f);
}

/// A text layer's text and styles: at its start and at each keyframe of what decides its font.
fn texts(layer: &EffectInstance) -> impl Iterator<Item = TextProps> {
    let keys = ["text", "fontFamily", "fontStyle", "caps"].iter().filter_map(|name| layer.params.get(*name)).flat_map(|param| &param.keyframes);
    let times: BTreeSet<Tick> = std::iter::once(Tick::ZERO).chain(keys.map(|key| key.time)).collect();
    times.into_iter().filter_map(|time| match eval_layer(layer, time, (0, 0))?.content {
        graphic::LayerContent::Text(text) => Some(text),
        graphic::LayerContent::Shape(_) => None,
    })
}

fn want_title(text: &TextProps) {
    let (style, _) = text_styles(text);
    kition_film_text::want_fonts(&text.text, &style, &text_runs(text, &style));
}

/// The families a text names: its own and its runs'.
fn add_families(text: &TextProps, families: &mut Vec<String>) {
    let runs = text.runs.iter().filter_map(|(_, style)| style.font_family.as_ref());
    for family in std::iter::once(&text.font).chain(runs) {
        add_family(family, families);
    }
}

fn add_family(family: &str, families: &mut Vec<String>) {
    let family = family.trim();
    if !family.is_empty() && !families.iter().any(|known| known.eq_ignore_ascii_case(family)) {
        families.push(family.to_owned());
    }
}

/// Every font family the project's titles and caption tracks name, each once, in project order,
/// whether they are shown or not.
pub fn font_families(project: &Project) -> Vec<String> {
    let mut families = Vec::new();
    each_text_layer(project, &mut |layer| texts(layer).for_each(|text| add_families(&text, &mut families)));
    for sequence in project.sequences().filter_map(|item| project.sequence(item.id)) {
        sequence.caption_tracks.iter().for_each(|track| add_family(&track.style.font, &mut families));
    }
    families
}

/// Asks for the files of the package the project's text is drawn with that are still to come
/// ([`fonts::package_wants`]), without laying any of it out: titles, captions, what effects burn
/// in, and the slates of the media known to be offline.
pub fn want_fonts(s: &Session) {
    if !fonts::is_package_to_come() {
        return;
    }
    let project = &*s.project;
    each_text_layer(project, &mut |layer| texts(layer).for_each(|text| want_title(&text)));
    let mut names = None;
    for sequence in project.sequences().filter_map(|item| project.sequence(item.id)) {
        for track in &sequence.caption_tracks {
            track.captions.iter().for_each(|caption| kition_film_captions::burn::want_fonts(caption, &track.style));
        }
        for clip in sequence.video_tracks.iter().flat_map(|track| &track.items) {
            for effect in clip.effects.iter().filter(|effect| burn_ins::burns_text(effect)) {
                // It can show the name of its clip, of the clip's file and of a sequence the clip is in.
                let names = names.get_or_insert_with(|| item_names(project));
                burn_ins::want_fonts(effect, &format!("{names}{}", clip.name));
            }
        }
    }
    for item in project.items.keys() {
        if let Some(offline) = s.media.offline_status(*item) {
            offline::want_fonts(&file_name(&offline.path), offline.reason);
        }
    }
}

/// The names of the project's items and of their files.
fn item_names(project: &Project) -> String {
    let mut names = String::new();
    for item in project.items.values() {
        names.push_str(&item.name);
        if let ItemKind::Media(MediaClip { media: MediaRef::File { path }, .. }) = &item.kind {
            names.push_str(&file_name(path));
        }
    }
    names
}

/// Asks for the files of the package `command` draws text with, and answers the families the titles
/// it makes name, for the host to lend. A command that measures only what the project has already
/// needs none.
pub fn command_fonts(s: &Session, command: &str, params: &Value) -> Vec<String> {
    let mut named = Vec::new();
    // What a title takes when the command does not name it: a new one its defaults, one that is
    // changed what it has.
    let there = match command {
        "graphics.newText" | "graphics.newVerticalText" => {
            read(params, &mut named);
            vec![TextProps { font: s.prefs.graphics.default_font.trim().to_owned(), ..graphic_text("") }]
        }
        "graphics.add" => {
            read(params, &mut named);
            vec![graphic_text("")]
        }
        "graphics.set" | "graphics.setText" | "graphics.setCharStyle" => {
            read(params, &mut named);
            // A whole list of layers takes the place of the ones there.
            if params.get("layers").is_some_and(Value::is_array) { vec![graphic_text("")] } else { titles(&s.project) }
        }
        "graphics.preset.apply" | "graphics.preset.thumbnail" | "graphics.preset.set" => {
            [params.get("value"), params.get("values")].into_iter().flatten().for_each(|value| read_controls(value, &mut named));
            if command == "graphics.preset.set" {
                titles(&s.project)
            } else {
                named.push(Named::default());
                let preset = params.get("preset").and_then(Value::as_str).and_then(|key| graphic_presets::preset_of_library(s, key));
                let layers = preset.iter().flat_map(|entry| &entry.preset.layers).filter(|layer| layer.effect == graphic::TEXT_LAYER);
                layers.flat_map(texts).collect()
            }
        }
        "file.replaceFonts" => {
            match params.get("to") {
                Some(Value::String(family)) => named.push(Named { family: Some(family.clone()), ..Named::default() }),
                Some(to) => read_controls(to, &mut named),
                None => {}
            }
            titles(&s.project)
        }
        "file.export" => {
            if let Some(words) = overlay_words(params) {
                kition_film_export::want_overlay_fonts(&words);
            }
            return Vec::new();
        }
        _ => return Vec::new(),
    };
    let mut families = Vec::new();
    for title in &named {
        title.want(&there);
        match &title.family {
            Some(family) => add_family(family, &mut families),
            None => there.iter().for_each(|text| add_families(text, &mut families)),
        }
    }
    families
}

/// The project's titles.
fn titles(project: &Project) -> Vec<TextProps> {
    let mut titles = Vec::new();
    each_text_layer(project, &mut |layer| titles.extend(texts(layer)));
    titles
}

/// A new title as it is made.
fn graphic_text(text: &str) -> TextProps {
    let layer = graphic::new_text_layer(text, Vec2::ZERO, 100.0);
    texts(&layer).next().unwrap_or_default()
}

/// The text, family and style a command names for one title, or for some of its characters.
#[derive(Default)]
struct Named {
    words: Option<String>,
    family: Option<String>,
    style: Option<String>,
}

/// Reads what `value` names, at any depth: a title's layers, a layer's properties, a run's style.
fn read(value: &Value, named: &mut Vec<Named>) {
    match value {
        Value::Object(members) => {
            let member = |name: &str| members.get(name).and_then(Value::as_str).map(str::to_owned);
            let title = Named { words: member("text"), family: member("fontFamily"), style: member("fontStyle") };
            if title.words.is_some() || title.family.is_some() || title.style.is_some() {
                named.push(title);
            }
            members.values().for_each(|value| read(value, named));
        }
        Value::Array(values) => values.iter().for_each(|value| read(value, named)),
        _ => {}
    }
}

/// Reads the values of a preset's controls: a title's words, or a font as {family, style}.
fn read_controls(value: &Value, named: &mut Vec<Named>) {
    match value {
        Value::String(words) => named.push(Named { words: Some(words.clone()), ..Named::default() }),
        Value::Object(members) => {
            let member = |name: &str| members.get(name).and_then(Value::as_str).map(str::to_owned);
            match member("family") {
                Some(family) => named.push(Named { family: Some(family), style: member("style"), words: None }),
                None => members.values().for_each(|value| read_controls(value, named)),
            }
        }
        _ => {}
    }
}

impl Named {
    /// Asks for the fonts of the title, which takes what it does not name from the ones `there`.
    fn want(&self, there: &[TextProps]) {
        if !fonts::is_package_to_come() {
            return;
        }
        let all = |member: fn(&TextProps) -> &str| -> BTreeSet<&str> { there.iter().map(member).collect() };
        let words = self.words.clone().unwrap_or_else(|| there.iter().map(|text| text.text.as_str()).collect());
        let families = self.family.as_deref().map_or_else(|| all(|text| &text.font), |family| BTreeSet::from([family]));
        let styles = self.style.as_deref().map_or_else(|| all(|text| &text.style), |style| BTreeSet::from([style]));
        for (family, style) in families.iter().flat_map(|family| styles.iter().map(move |style| (family, style))) {
            want_title(&TextProps { font: (*family).into(), style: (*style).into(), ..graphic_text(&words) });
        }
    }
}

/// The words of the overlays an export burns over its picture, when it burns any.
fn overlay_words(params: &Value) -> Option<String> {
    let mut words = None;
    if let Value::Object(members) = params {
        for (name, value) in members {
            if matches!(name.as_str(), "nameOverlay" | "timecodeOverlay") && value.get("enabled") == Some(&Value::Bool(true)) {
                words.get_or_insert_with(String::new).push_str(value.get("text").and_then(Value::as_str).unwrap_or_default());
            } else if let Some(deeper) = overlay_words(value) {
                words.get_or_insert_with(String::new).push_str(&deeper);
            }
        }
    }
    words
}

#[cfg(test)]
#[path = "font_needs_tests.rs"]
mod tests;
