//! The page has the kit's fonts as files (engine contract E9c): a text gets the face it would get with
//! every one of them in memory, and only the files it is drawn with are asked for. A test binary of
//! its own, whose tests take turns: fonts are the process's.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use kition_film_text::fonts::{
    add_lent, add_package_font, face, fallback_for, families, fonts_from_package, package_wants, resolve, revision, set_lendable,
};
use kition_film_text::shipped::FONTS;
use kition_film_text::{Caps, Layout, ParagraphStyle, TextStyle, layout, render};
use kition_fontbook::testing::TestFont;

const FAMILIES: &[&str] =
    &["Inter", "inter", "JetBrains Mono", "Noto Serif", "Droid Sans Fallback", "NanumGothic", "Inter-Bold", "Helvetica Neue", "No Such Font"];
const STYLES: &[&str] = &["Regular", "Medium", "SemiBold", "Bold", "Italic", "Bold Italic", "SemiBold Italic", "Light"];
/// Latin, Greek, Cyrillic, Hebrew, Chinese (common, rare), punctuation, Japanese, Korean, signs, a picture.
const CHARACTERS: &str = "Aé…αЖשﬁ中龘，の한안→■☑ก😀";

fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The bytes of a file of the package, which `web/scripts/build-engine.sh` copies from the
/// repository and from its kition-fonts checkout.
fn read(file: &str) -> Vec<u8> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let fonts = std::env::var_os("KITION_FONTS_DIR").map_or_else(|| root.join("../kition-fonts"), PathBuf::from).join("fonts");
    let folders = std::fs::read_dir(fonts).unwrap().flatten().map(|entry| entry.path());
    std::iter::once(root.join("assets/fonts")).chain(folders).find_map(|folder| std::fs::read(folder.join(file)).ok()).expect(file)
}

fn name(face_of: kition_film_text::FaceId) -> String {
    let face = face(face_of);
    format!("{} {} ({})", face.info.family, face.info.style, face.info.origin)
}

/// Every answer the lookups above get.
fn answers() -> Vec<String> {
    let mut all = vec![format!("{:?}", families())];
    for family in FAMILIES {
        for style in STYLES {
            let found = resolve(family, style);
            all.push(format!("{family} {style}: {found:?} {}", name(found.face)));
            for c in CHARACTERS.chars() {
                let drawn = fallback_for(c, found.face);
                all.push(format!("{family} {style} {c}: {} {}", name(drawn), face(drawn).has_char(c)));
            }
        }
    }
    all
}

/// A text and its style.
#[derive(Clone)]
struct Title(&'static str, TextStyle);

fn title(family: &str, style: &str, text: &'static str) -> Title {
    Title(text, TextStyle { family: family.into(), style: style.into(), size: 40.0, ..Default::default() })
}

impl Title {
    fn want(&self) {
        kition_film_text::want_fonts(self.0, &self.1, &[]);
    }

    fn laid_out(&self) -> std::sync::Arc<Layout> {
        layout(self.0, &self.1, &ParagraphStyle::default())
    }

    /// Its layout and its coverage.
    fn drawn(&self) -> (String, Vec<f32>) {
        let layout = self.laid_out();
        let (mask, x, y) = render::rasterize(&layout, &render::at(0.0, 0.0));
        (format!("{:?} {:?} {} {} {x} {y}", layout.bounds, layout.glyphs, mask.w, mask.h), mask.a)
    }

    fn ink(&self) -> f32 {
        self.drawn().1.iter().sum()
    }
}

/// Gives the files `texts` ask for until they need nothing new; answers their names, in order.
fn settle(texts: &[Title]) -> Vec<&'static str> {
    let mut given = Vec::new();
    loop {
        texts.iter().for_each(Title::want);
        let wants = package_wants();
        if wants.is_empty() {
            return given;
        }
        for file in wants {
            assert_eq!(add_package_font(file, read(file)), 1, "{file}");
            given.push(file);
        }
    }
}

#[test]
fn a_lookup_answers_as_with_every_file_here_and_asks_for_none() {
    let _turn = turn();
    fonts_from_package();
    let expected = answers();
    assert!(package_wants().is_empty(), "a lookup asks for nothing");
    // Whichever files are here, in whatever order they came.
    for backwards in [false, true] {
        fonts_from_package();
        for at in 0..FONTS.len() {
            let font = FONTS[if backwards { FONTS.len() - 1 - at } else { at }];
            assert_eq!(add_package_font(font.file, read(font.file)), 1, "{}", font.file);
            for (found, expected) in answers().iter().zip(&expected) {
                assert_eq!(found, expected, "after {}", font.file);
            }
        }
        assert_eq!(answers().len(), expected.len());
    }
}

#[test]
fn a_text_asks_for_what_it_is_drawn_with() {
    let _turn = turn();
    fonts_from_package();
    let english = title("Inter", "Bold", "Northern Lights");
    assert_eq!(settle(std::slice::from_ref(&english)), ["Inter-Bold.ttf"]);
    let shown = english.drawn();
    assert!(package_wants().is_empty(), "drawing it needs nothing more");
    assert_eq!(settle(&[title("Inter", "Bold", "Another 123")]), Vec::<&str>::new());

    // Capitals of small letters.
    let mut capitals = title("JetBrains Mono", "Regular", "caps");
    capitals.1.caps = Caps::Small;
    assert_eq!(settle(std::slice::from_ref(&capitals)), ["JetBrainsMono-Regular.ttf"]);
    capitals.drawn();
    assert!(package_wants().is_empty());

    // Chinese after a Latin face reads both, and Korean its own.
    let chinese = title("Inter", "Regular", "三件事");
    assert_eq!(settle(std::slice::from_ref(&chinese)), ["Inter-Regular.ttf", "DroidSansFallbackFull.ttf"]);
    let korean = title("Inter", "Regular", "한국어");
    assert_eq!(settle(std::slice::from_ref(&korean)), ["NanumGothic-Regular.ttf"]);
    let asian = (chinese.drawn(), korean.drawn());
    assert!(package_wants().is_empty());

    // They are drawn as with every font in memory.
    fonts_from_package();
    for font in FONTS {
        add_package_font(font.file, read(font.file));
    }
    assert!(english.drawn() == shown);
    assert!((chinese.drawn(), korean.drawn()) == asian);
}

#[test]
fn text_takes_its_room_and_draws_nothing_until_its_font_came() {
    let _turn = turn();
    fonts_from_package();
    let trip = title("Noto Serif", "Regular", "旅行 trip");
    let before = trip.laid_out();
    assert!(before.bounds[2] - before.bounds[0] > 100.0, "{:?}", before.bounds);
    assert_eq!(trip.ink(), 0.0, "no box flashes up");
    let kept = revision();
    assert_eq!(package_wants(), ["NotoSerif-Regular.ttf", "DroidSansFallbackFull.ttf"]);
    assert_eq!(settle(std::slice::from_ref(&trip)), ["NotoSerif-Regular.ttf", "DroidSansFallbackFull.ttf"]);
    assert!(revision() > kept, "what was laid out before is laid out again");
    assert!(trip.ink() > 100.0, "{}", trip.ink());
}

#[test]
fn a_file_that_cannot_be_read_is_done_without() {
    let _turn = turn();
    fonts_from_package();
    let drawn_by = |family: &str, c: char| name(fallback_for(c, resolve(family, "Regular").face));
    assert_eq!(drawn_by("Inter", '한'), "NanumGothic Regular (kition-fonts)");
    assert_eq!(add_package_font("NanumGothic-Regular.ttf", Vec::new()), 0);
    assert_eq!(drawn_by("Inter", '한'), "Inter Regular (bundled)", "nothing else has it");
    assert_eq!(add_package_font("Inter-Bold.ttf", b"not a font".to_vec()), 0);
    assert_eq!(face(resolve("Inter", "Bold").face).info.style, "SemiBold", "the family's nearest face");
    assert!(package_wants().is_empty());
    assert_eq!(add_package_font("Arial.ttf", read("Inter-Regular.ttf")), 0, "only a file of the package");
    title("Inter", "Regular", "A").laid_out();
    assert_eq!(add_package_font("Inter-Regular.ttf", read("Inter-Regular.ttf")), 1);
    assert_eq!(add_package_font("Inter-Regular.ttf", read("Inter-Regular.ttf")), 0, "a file comes once");
}

#[test]
fn a_font_the_host_lends_comes_first_and_fills_in_for_no_other() {
    let _turn = turn();
    fonts_from_package();
    title("Inter", "Regular", "ก A").want();
    assert_eq!(package_wants(), ["Inter-Regular.ttf"]);
    // Lent, it stands in no line for the kit's own: that is asked for no more.
    let lend = |font: TestFont| add_lent(vec![(font.build(), Vec::new())]);
    assert_eq!(lend(TestFont::new("Inter").chars("A")), 1);
    assert!(package_wants().is_empty());
    assert_eq!(face(resolve("Inter", "Regular").face).info.origin, "lent");
    title("Inter", "Regular", "A").want();
    assert!(package_wants().is_empty());

    // A character another text's font lacks goes to the kit's fonts, whatever was opened before.
    let serif = resolve("Noto Serif", "Regular").face;
    let thai = fallback_for('ก', serif);
    assert_eq!(lend(TestFont::new("Opened Before").chars("ก")), 1);
    assert_eq!(fallback_for('ก', serif), thai);
    assert!(face(resolve("Opened Before", "Regular").face).has_char('ก'));

    // Told by the name its own language gives it, as the host's list has it.
    set_lendable(vec![("Host Kai".into(), Some("楷体".into()))]);
    assert_eq!(lend(TestFont::new("Host Kai").chars("楷")), 1);
    assert_eq!(face(resolve("楷体", "Regular").face).info.family, "Host Kai");
    // One whose licence keeps it from being embedded is not written into a file.
    assert_eq!(lend(TestFont::new("Kept Home").chars("k").fs_type(0x0002)), 1);
    let embeddable = |family: &str| face(resolve(family, "Regular").face).embeddable();
    assert_eq!((embeddable("Kept Home"), embeddable("Host Kai")), (false, true));
}
