//! The page has the kit's fonts as files (engine contract E9c): a project is drawn as with every one of
//! them in memory, and loads only those its text is set in, found once and before a frame is drawn.
//! A test binary of its own, whose tests take turns: fonts are the process's.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use kition_film_kit::FilmDocument;
use kition_film_text::fonts::{fonts_from_package, package_wants};
use kition_film_text::shipped::FONTS;
use kition_fontbook::testing::TestFont;
use kition_kit::KitDocument;
use kition_kit::fonts::{FontFamilyEntry, FontFile};
use serde_json::{Value, json};

const SECOND: i64 = 254_016_000_000;

/// The font files a document needs of the kit's package, by name.
trait FontsWanted {
    fn fonts_wanted(&self) -> Vec<String>;
}

impl FontsWanted for FilmDocument {
    fn fonts_wanted(&self) -> Vec<String> {
        font_files(self.package_resources())
    }
}

fn font_files(paths: Vec<String>) -> Vec<String> {
    paths.iter().map(|path| kition_kit::resources::file_of(kition_kit::resources::FONTS, path).expect("a font of the package").to_owned()).collect()
}

/// Gives the engine a font file of the kit's package: whether it has something new.
fn give_font(file: &str, bytes: Vec<u8>) -> bool {
    FilmDocument::add_package_resource(&format!("{}/{file}", kition_kit::resources::FONTS), bytes)
}

fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    fonts_from_package();
    turn
}

/// The bytes of a file of the package, which `web/scripts/build-engine.sh` copies from the
/// repository and from its kition-fonts checkout.
fn read(file: &str) -> Vec<u8> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let fonts = std::env::var_os("KITION_FONTS_DIR").map_or_else(|| root.join("../kition-fonts"), PathBuf::from).join("fonts");
    let folders = std::fs::read_dir(fonts).unwrap().flatten().map(|entry| entry.path());
    std::iter::once(root.join("assets/fonts")).chain(folders).find_map(|folder| std::fs::read(folder.join(file)).ok()).expect(file)
}

/// Gives the engine what it asks for until it needs nothing new, as the editor does before it
/// shows a document. Answers the files it read, in the order of their names.
fn settle(doc: &FilmDocument) -> Vec<String> {
    let mut given = Vec::new();
    loop {
        let files = doc.fonts_wanted();
        if files.is_empty() {
            given.sort();
            return given;
        }
        for file in files {
            assert!(give_font(&file, read(&file)), "{file}");
            given.push(file);
        }
    }
}

/// What the editor does before a command runs: the fonts it needs, then its files. Answers the files.
fn run(doc: &mut FilmDocument, command: &str, params: Value) -> (Vec<String>, Value) {
    doc.command_fonts(command, &params);
    let files = settle(doc);
    let answer = doc.execute(command, params).unwrap_or_else(|error| panic!("{command}: {error}"));
    assert_eq!(package_wants(), Vec::<&str>::new(), "{command} needed a font it had not asked for");
    (files, answer)
}

fn project() -> FilmDocument {
    FilmDocument::create("Fonts.kfilm", 320, 180).unwrap()
}

fn title(doc: &mut FilmDocument, text: &str, family: &str, style: &str, position: [i64; 2]) -> Value {
    let params =
        json!({"text": text, "fontFamily": family, "fontStyle": style, "fontSize": 40, "position": position, "duration": 4 * SECOND, "time": 0});
    let title = doc.execute("graphics.newText", params).unwrap()["clip"].clone();
    doc.execute("playhead.set", json!({"time": SECOND})).unwrap();
    title
}

fn frame(doc: &FilmDocument) -> Vec<u8> {
    doc.render(0.0, 0.0, 1.0, 320, 180).unwrap()
}

fn all_here() {
    for font in FONTS {
        give_font(font.file, read(font.file));
    }
}

#[test]
fn a_project_loads_the_fonts_its_text_is_set_in_and_looks_as_with_all_of_them() {
    let _turn = turn();
    let size = |files: &[String]| FONTS.iter().filter(|font| files.iter().any(|file| file == font.file)).map(|font| font.size).sum::<u32>();
    let mut doc = project();
    assert!(settle(&doc).is_empty(), "a project without text needs no font");
    title(&mut doc, "Northern Lights", "Inter", "Bold", [20, 60]);
    let files = settle(&doc);
    assert_eq!(files, ["Inter-Bold.ttf"]);
    assert!(size(&files) < 1 << 20, "{}", size(&files));
    let english = frame(&doc);
    assert!(doc.fonts_wanted().is_empty(), "drawing it needs nothing more");

    // A title elsewhere on the timeline is looked through as well, and captions with their styles.
    doc.execute("graphics.newText", json!({"text": "三件事", "fontFamily": "Noto Serif", "time": 20 * SECOND, "duration": SECOND})).unwrap();
    doc.execute("caption.newTrack", json!({"format": "subtitle"})).unwrap();
    doc.execute("caption.add", json!({"text": "a <i>slanted</i> <b>word</b>", "time": 0, "duration": 4 * SECOND})).unwrap();
    assert_eq!(settle(&doc), ["DroidSansFallbackFull.ttf", "Inter-Italic.ttf", "Inter-SemiBold.ttf", "NotoSerif-Regular.ttf"]);
    let captioned = frame(&doc);
    assert!(captioned != english);
    doc.execute("playhead.set", json!({"time": 20 * SECOND + SECOND / 2})).unwrap();
    let chinese = frame(&doc);
    assert!(doc.fonts_wanted().is_empty(), "drawing either needs nothing more");

    // The same project with every font in memory.
    let file = doc.save(None).unwrap();
    fonts_from_package();
    all_here();
    let mut whole = FilmDocument::open("Fonts.kfilm", &file).unwrap();
    assert!(whole.fonts_wanted().is_empty());
    for (time, shown) in [(SECOND, captioned), (20 * SECOND + SECOND / 2, chinese)] {
        whole.execute("playhead.set", json!({"time": time})).unwrap();
        assert!(frame(&whole) == shown, "the same frame at {time}");
    }
}

/// What an effect writes over a picture, and the slate of a file that is missing.
#[test]
fn text_burned_into_a_picture_asks_for_its_font() {
    let _turn = turn();
    let mut doc = project();
    let matte = doc.execute("item.newColorMatte", json!({"color": {"rgb": "#204060"}, "duration": 4 * SECOND})).unwrap();
    doc.execute("timeline.place", json!({"item": matte["item"], "track": "V1", "time": 0})).unwrap();
    let inspected = doc.inspect().unwrap();
    let clip = inspected["sequence"]["video"][0]["items"][0]["clip"].as_u64().unwrap_or_else(|| panic!("no clip in {inspected}"));
    doc.execute("playhead.set", json!({"time": SECOND})).unwrap();
    for (effect, files) in [("timecode", ["JetBrainsMono-Regular.ttf"]), ("clipName", ["Inter-Regular.ttf"])] {
        doc.execute("effect.apply", json!({"clips": [clip], "effect": effect})).unwrap();
        assert_eq!(settle(&doc), files, "{effect}");
        frame(&doc);
        assert!(package_wants().is_empty(), "{effect}");
    }

    fonts_from_package();
    let lost = FilmDocument::open("check-missing-media.kfilm", include_bytes!("../../../conformance/check-missing-media.kfilm")).unwrap();
    let before = frame(&lost);
    // Inter has no \u{25b8}, which the slate's last line shows: JetBrains Mono does.
    assert_eq!(settle(&lost), ["Inter-Bold.ttf", "Inter-Regular.ttf", "JetBrainsMono-Regular.ttf"]);
    assert!(frame(&lost) != before, "the slate is drawn again with its words");
}

#[test]
fn a_frame_drawn_before_its_font_came_is_drawn_again() {
    let _turn = turn();
    let mut doc = project();
    title(&mut doc, "한국어", "Inter", "Regular", [40, 100]);
    let before = frame(&doc);
    assert_eq!(settle(&doc), ["Inter-Regular.ttf", "NanumGothic-Regular.ttf"]);
    let after = frame(&doc);
    let lit = |frame: &[u8]| frame.as_chunks::<4>().0.iter().filter(|px| px[0] > 128).count();
    assert_eq!(lit(&before), 0, "no boxes while the font is on its way");
    assert!(lit(&after) > 400, "{}", lit(&after));
}

/// A step that measures a title has the fonts of the step that made it.
#[test]
fn a_command_that_makes_a_title_asks_for_its_fonts_first() {
    let _turn = turn();
    let made = |with_all: bool| {
        fonts_from_package();
        if with_all {
            all_here();
        }
        let mut doc = project();
        let mut files = Vec::new();
        let mut steps = |command: &str, params: Value| files.extend(run(&mut doc, command, params).0);
        steps("graphics.newText", json!({"text": "Hello 三件事", "fontFamily": "Noto Serif", "newClip": true}));
        steps("graphics.alignFrame.right", json!({}));
        steps("graphics.setText", json!({"text": "Goodbye 한국어"}));
        steps("graphics.alignFrame.hcenter", json!({}));
        steps("graphics.set", json!({"props": {"fontFamily": "Inter", "fontStyle": "SemiBold"}}));
        steps("graphics.setCharStyle", json!({"start": 0, "end": 3, "style": {"fontFamily": "JetBrains Mono"}}));
        steps("graphics.setTextType", json!({"textKind": "paragraph"}));
        (files, doc.save(None).unwrap())
    };
    let (files, project_file) = made(false);
    let expected =
        ["DroidSansFallbackFull.ttf", "NotoSerif-Regular.ttf", "NanumGothic-Regular.ttf", "Inter-SemiBold.ttf", "JetBrainsMono-Regular.ttf"];
    assert_eq!(files, expected);
    let (none, with_every_font) = made(true);
    assert!(none.is_empty());
    let placed = |file: &[u8]| {
        let mut doc = FilmDocument::open("Fonts.kfilm", file).unwrap();
        doc.execute("playhead.set", json!({"time": SECOND})).unwrap();
        (frame(&doc), doc.graphic_layers().unwrap()["layers"].clone())
    };
    assert!(placed(&project_file) == placed(&with_every_font), "the title sits where it does with every font");

    // A preset's thumbnail, the names burned over an export, and a contact sheet's labels.
    fonts_from_package();
    let mut doc = project();
    let presets = doc.execute("graphics.preset.list", json!({})).unwrap();
    let preset = presets[0]["id"].clone();
    assert!(!run(&mut doc, "graphics.preset.thumbnail", json!({"preset": preset, "width": 160})).0.is_empty());
    fonts_from_package();
    let doc = project();
    doc.command_fonts("file.export", &json!({"settings": {"effects": {"nameOverlay": {"enabled": true, "text": "三"}}}}));
    assert_eq!(settle(&doc), ["DroidSansFallbackFull.ttf", "Inter-Regular.ttf"]);
    doc.command_fonts("file.export", &json!({"settings": {"effects": {"nameOverlay": {"enabled": false, "text": "한"}}}}));
    assert!(settle(&doc).is_empty(), "an overlay that is off");
    let mut doc = FilmDocument::open("Fonts.kfilm", &project_file).unwrap();
    settle(&doc);
    assert_eq!(run(&mut doc, "file.render", json!({})).0, ["Inter-Bold.ttf"]);
    assert!(run(&mut doc, "file.render", json!({"target": {"time": 0}})).0.is_empty(), "a single frame has none");
}

/// The families a project names, for the host to lend, and what a lent font is chosen before.
#[test]
fn a_lent_font_comes_before_the_kits_own_and_is_offered() {
    let _turn = turn();
    let mut doc = project();
    title(&mut doc, "every day", "Host Sans", "Bold", [20, 60]);
    doc.execute("caption.newTrack", json!({"format": "subtitle"})).unwrap();
    doc.execute("caption.setStyle", json!({"track": "C1", "fontFamily": "Host Serif"})).unwrap();
    let named = |uses: Vec<kition_kit::fonts::FontUse>| uses.into_iter().map(|used| used.font_family).collect::<Vec<_>>();
    assert_eq!(named(doc.font_families()), ["Host Sans", "Host Serif"]);
    assert_eq!(named(doc.command_fonts("graphics.newText", &json!({"text": "A"}))), ["Inter"]);
    assert_eq!(named(doc.command_fonts("graphics.set", &json!({"props": {"fontFamily": "Didot"}}))), ["Didot"]);
    let layers = json!([{"kind": "text", "text": "A", "fontFamily": "Optima"}, {"kind": "shape", "shape": "ellipse"}]);
    assert_eq!(named(doc.command_fonts("graphics.add", &json!({"layers": layers}))), ["Optima"]);
    assert!(named(doc.command_fonts("clip.trim", &json!({"text": "A"}))).is_empty());

    // The font menu offers what the host has, before any of it is lent.
    FilmDocument::set_font_families(&[FontFamilyEntry { font_family: "Host Sans".into(), local_name: None }]);
    let offered = |doc: &mut FilmDocument| {
        let rows = doc.execute("font.list", json!({"system": false})).unwrap();
        rows.as_array().unwrap().iter().filter(|row| row["fontFamily"] == "Host Sans").cloned().collect::<Vec<_>>()
    };
    assert_eq!(offered(&mut doc), [json!({"fontFamily": "Host Sans", "styles": []})]);
    assert!(doc.check().iter().any(|found| found.code == "film.font-missing"));

    fonts_from_package();
    let font = TestFont::new("Host Sans").style("Bold", 700, false).chars("every day").build();
    assert_eq!(FilmDocument::add_fonts(vec![FontFile { bytes: font, indices: Vec::new() }]), 1);
    assert_eq!(offered(&mut doc), [json!({"fontFamily": "Host Sans", "styles": ["Bold"]})]);
    assert!(settle(&doc).is_empty(), "the lent font has all of it");
    let family = "Host Sans";
    assert!(!doc.check().iter().any(|found| found.message.contains(family)), "it is no longer missing");

    // The host has an Inter of its own: the kit's is not read.
    fonts_from_package();
    let mut doc = project();
    title(&mut doc, "day", "Inter", "Regular", [20, 60]);
    let inter = TestFont::new("Inter").chars("day").build();
    assert_eq!(FilmDocument::add_fonts(vec![FontFile { bytes: inter, indices: Vec::new() }]), 1);
    assert!(settle(&doc).is_empty());
}

/// A file of the package whose family a title can name; the one the host lends is in `src/lib.rs`.
#[test]
fn takes_a_file_of_the_package_and_lists_its_family() {
    let _turn = turn();
    let droid = "DroidSansFallbackFull.ttf";
    let listed = || {
        let families = project().execute("font.list", json!({ "system": false })).unwrap();
        families.as_array().unwrap().iter().any(|f| f["fontFamily"] == "Droid Sans Fallback")
    };
    assert!(listed(), "known before its file is read");
    assert!(!give_font(droid, b"not a font".to_vec()));
    assert!(!listed(), "done without");
    fonts_from_package();
    assert!(give_font(droid, read(droid)));
    assert!(listed());
}
