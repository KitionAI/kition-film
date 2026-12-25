//! The fonts the kit brings (engine contract E9c), known before any of them is read: which face a
//! text gets is decided from this, and its file is read then.
//!
//! They are files of kition-resources that `resources.lock.json` lists and the host brings, to a page and
//! to `kition-film` alike. The tests hold the descriptions to the files.

use kition_fontbook::{PackagedFont, kition_fonts};

use crate::fonts::{FaceData, FaceInfo, KITION_FONTS_ORIGIN};

/// The files, in the order of their faces: a character the text's own face lacks is looked for in
/// them in this order, Chinese and Japanese before Korean.
pub static FONTS: &[&PackagedFont] = &[
    &kition_fonts::INTER_REGULAR,
    &kition_fonts::INTER_MEDIUM,
    &kition_fonts::INTER_SEMI_BOLD,
    &kition_fonts::INTER_BOLD,
    &kition_fonts::INTER_ITALIC,
    &kition_fonts::JET_BRAINS_MONO_REGULAR,
    &kition_fonts::NOTO_SERIF_REGULAR,
    &kition_fonts::DROID_SANS_FALLBACK_FULL,
    &kition_fonts::NANUM_GOTHIC_REGULAR,
];

/// How many of [`FONTS`] are the kit's Latin fonts ("bundled"); the others are for Chinese, Japanese and Korean.
const BUNDLED: usize = 7;

/// The face of the font at `at`, its file still to come.
pub(crate) fn info(at: usize) -> FaceInfo {
    let font = FONTS[at];
    FaceInfo {
        family: font.family.into(),
        style: font.style.into(),
        weight: font.weight,
        italic: font.italic,
        index: 0,
        data: FaceData::ToCome(at),
        origin: if at < BUNDLED { "bundled" } else { KITION_FONTS_ORIGIN },
        instance: None,
    }
}

/// Whether the font at `at` has a glyph for `c`.
pub(crate) fn covers(at: usize, c: char) -> bool {
    FONTS.get(at).is_some_and(|font| font.covers(c))
}

/// The room the ideograph, kana or syllable `c` takes in the font at `at`, in ems.
pub(crate) fn room_for(at: usize, c: char) -> f32 {
    FONTS.get(at).map_or(1.0, |font| f32::from(font.room_for(u32::from(c))) / 1000.0)
}

/// Where the repository has a font by its name in kition-resources (`<group>/<file>`): in the checkout
/// `KITION_RESOURCES_DIR` names, or the one beside the repository.
#[cfg(feature = "from-repository")]
pub fn repository_file(file: &str) -> std::path::PathBuf {
    let beside = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../kition-resources");
    let fonts = std::env::var_os("KITION_RESOURCES_DIR").filter(|dir| !dir.is_empty()).map_or_else(|| beside.into(), std::path::PathBuf::from);
    let path = fonts.join("fonts").join(file);
    assert!(path.is_file(), "no {} (KITION_RESOURCES_DIR, or a kition-resources checkout beside the repository)", path.display());
    path
}

#[cfg(test)]
mod tests {
    use kition_fontbook::packaged::describe;
    use skrifa::MetadataProvider;

    use super::*;
    use crate::sfnt::read_faces_bytes;

    fn files() -> impl Iterator<Item = (usize, Vec<u8>)> {
        FONTS.iter().enumerate().map(|(at, font)| (at, std::fs::read(repository_file(font.file)).unwrap()))
    }

    #[test]
    fn the_package_is_described_as_its_files_are() {
        for (at, data) in files() {
            let font = FONTS[at];
            assert!(describe(font.file, &data).is_some_and(|description| description == *font), "{}", font.file);
            // As the kit reads a file's faces when it is here.
            let faces = read_faces_bytes(&data);
            let [face] = faces.as_slice() else { panic!("one face in {}: {faces:?}", font.file) };
            let info = info(at);
            assert_eq!((&*info.family, &*info.style, info.weight, info.italic), (&*face.family, &*face.style, face.weight, face.italic));
            assert!(skrifa::FontRef::new(&data).unwrap().named_instances().is_empty(), "no styles of a variable font");
        }
    }

    /// Which face draws a character is decided before its file is here: the answer is the file's. (No
    /// other face is looked for a control character: `fallback_for`.)
    #[test]
    fn a_font_to_come_has_the_characters_its_file_has() {
        for (at, data) in files() {
            let file = skrifa::FontRef::new(&data).unwrap();
            let has = |c: char| file.charmap().map(c).is_some_and(|glyph| glyph.to_u32() != 0);
            let differ: Vec<char> = (0..=0x10ffff).filter_map(char::from_u32).filter(|c| !c.is_control() && covers(at, *c) != has(*c)).collect();
            assert!(differ.is_empty(), "{}: {} characters, such as {:?}", FONTS[at].file, differ.len(), &differ[..differ.len().min(40)]);
        }
    }

    /// The page is built with the files of the kit's lock: every one the engine may ask for, and no
    /// other font.
    #[test]
    fn the_page_is_built_with_the_whole_package() {
        let script = include_str!("../../../../web/scripts/build-engine.sh");
        assert!(script.contains("tools/resources.mjs\" folder --kit \"$repo\""));
        let lock = include_str!("../../../../resources.lock.json");
        let listed: Vec<&str> = lock.lines().filter_map(|line| line.trim().strip_prefix("\"path\": \"fonts/")?.strip_suffix("\",")).collect();
        let mut fonts: Vec<&str> = listed.into_iter().filter(|file| !file.ends_with(".txt")).collect();
        let mut asked: Vec<&str> = FONTS.iter().map(|font| font.file).collect();
        fonts.sort_unstable();
        asked.sort_unstable();
        assert_eq!(fonts, asked);
    }
}
