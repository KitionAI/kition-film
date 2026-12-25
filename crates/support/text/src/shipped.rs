//! The fonts the kit ships as files beside the page's engine (engine contract E9c), known before any of
//! them is read: which face a text gets is decided from this, and its file is read then.
//!
//! `web/scripts/build-engine.sh` copies the files into the editor package's `resources/fonts/`: the kit's own
//! from `assets/fonts`, the others from kition-fonts. The tests hold the descriptions to the files.

use kition_fontbook::{PackagedFont, kition_fonts};

use crate::fonts::{FaceData, FaceInfo, KITION_FONTS_ORIGIN};

/// The kit's own fonts, described (`cargo run -p kition-fontbook --example catalogue` of kition-sdk
/// writes this over `assets/fonts`).
#[allow(dead_code)]
mod own {
    use kition_fontbook::PackagedFont;

    include!("own_fonts.rs");
}

/// The files, in the order of their faces: a character the text's own face lacks is looked for in
/// them in this order, Chinese and Japanese before Korean.
pub static FONTS: &[&PackagedFont] = &[
    &own::INTER_REGULAR,
    &own::INTER_MEDIUM,
    &own::INTER_SEMI_BOLD,
    &own::INTER_BOLD,
    &own::INTER_ITALIC,
    &own::JET_BRAINS_MONO_REGULAR,
    &own::NOTO_SERIF_REGULAR,
    &kition_fonts::DROID_SANS_FALLBACK_FULL,
    &kition_fonts::NANUM_GOTHIC_REGULAR,
];

/// How many of [`FONTS`] are the kit's own ("bundled"); the others are of kition-fonts.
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

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use kition_fontbook::packaged::describe;
    use skrifa::MetadataProvider;

    use super::*;
    use crate::sfnt::read_faces_bytes;

    /// The files of the package: in the repository, and in the kition-fonts checkout next to it (or
    /// `KITION_FONTS_DIR`), which is left out with a note when there is none.
    fn files() -> Vec<(usize, Vec<u8>)> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let fonts = std::env::var_os("KITION_FONTS_DIR").map_or_else(|| root.join("../kition-fonts"), PathBuf::from).join("fonts");
        let folders: Vec<PathBuf> = std::fs::read_dir(fonts).into_iter().flatten().flatten().map(|entry| entry.path()).collect();
        let read = |file: &str| {
            let own = root.join("assets/fonts");
            std::iter::once(&own).chain(&folders).find_map(|folder| std::fs::read(folder.join(file)).ok())
        };
        let found: Vec<_> = FONTS.iter().enumerate().filter_map(|(at, font)| Some((at, read(font.file)?))).collect();
        assert!(found.len() >= BUNDLED);
        if found.len() < FONTS.len() {
            eprintln!("skipped: no kition-fonts checkout next to the repository");
        }
        found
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

    /// The page is built with every file the engine may ask for.
    #[test]
    fn the_page_is_built_with_the_whole_package() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let script = std::fs::read_to_string(root.join("web/scripts/build-engine.sh")).unwrap();
        assert!(script.contains("cp \"$repo\"/assets/fonts/*.ttf"));
        for font in FONTS {
            assert!(root.join("assets/fonts").join(font.file).exists() || script.contains(&format!("/{}:", font.file)), "{}", font.file);
        }
    }
}
