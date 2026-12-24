//! The effects that burn text into a picture (Timecode, Clip Name, Simple Text, Metadata & Timecode
//! Burn-in): the font each writes in.

use kition_film_project::EffectInstance;

use crate::graphics::want_burn_fonts;
use crate::vfx::{chv, tv};

/// What timecodes and frame counts are written with.
const FIGURES: &str = "0123456789:;";

/// Whether `effect` burns text into the picture.
pub fn burns_text(effect: &EffectInstance) -> bool {
    matches!(effect.effect.as_str(), "timecode" | "clipName" | "simpleText" | "metadataBurnin")
}

/// Whether a Metadata Burn-in shows figures (a timecode, a frame count), not a name.
fn shows_figures(effect: &EffectInstance) -> bool {
    matches!(chv(effect, "source"), 0 | 1 | 4)
}

/// The family `effect` writes in: figures keep their places in JetBrains Mono.
pub(crate) fn family(effect: &EffectInstance) -> &'static str {
    let mono = match effect.effect.as_str() {
        "timecode" => true,
        "simpleText" => chv(effect, "font") != 0,
        "metadataBurnin" => shows_figures(effect),
        _ => false,
    };
    if mono { "JetBrains Mono" } else { "Inter" }
}

/// Asks for the fonts `effect` writes with that are still to come
/// ([`kition_film_text::fonts::package_wants`]). `names` holds the names it may show.
pub fn want_fonts(effect: &EffectInstance, names: &str) {
    let words = match effect.effect.as_str() {
        "timecode" => FIGURES.to_owned(),
        "clipName" => names.to_owned(),
        "simpleText" => tv(effect, "text"),
        "metadataBurnin" => format!("{}{}", tv(effect, "prefix"), if shows_figures(effect) { FIGURES } else { names }),
        _ => return,
    };
    if !words.is_empty() {
        want_burn_fonts(&words, family(effect));
    }
}
