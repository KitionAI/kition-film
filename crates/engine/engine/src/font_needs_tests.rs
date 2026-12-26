use serde_json::json;

use super::*;

const SECOND: i64 = 254_016_000_000;

fn session() -> Session {
    let mut s = Session::default();
    s.execute("sequence.new", json!({"name": "Cut", "width": 640, "height": 360})).unwrap();
    s
}

fn families(s: &Session, command: &str, params: Value) -> Vec<String> {
    command_fonts(s, command, &params)
}

#[test]
fn a_project_names_the_families_of_its_titles_and_captions() {
    let mut s = session();
    assert!(font_families(&s.project).is_empty());
    s.execute("graphics.newText", json!({"text": "One", "fontFamily": "Didot", "time": 0, "duration": SECOND})).unwrap();
    s.execute("graphics.setCharStyle", json!({"start": 0, "end": 1, "style": {"fontFamily": "Optima"}})).unwrap();
    s.execute("graphics.newText", json!({"text": "Two", "fontFamily": "didot", "time": 5 * SECOND, "duration": SECOND})).unwrap();
    assert_eq!(font_families(&s.project), ["Didot", "Optima"], "each once, of a title and of its characters");
    s.execute("caption.newTrack", json!({"format": "subtitle"})).unwrap();
    s.execute("caption.setStyle", json!({"track": "C1", "fontFamily": "Songti SC"})).unwrap();
    assert_eq!(font_families(&s.project), ["Didot", "Optima", "Songti SC"]);
}

#[test]
fn a_command_names_the_families_of_the_titles_it_makes() {
    let mut s = session();
    assert_eq!(families(&s, "graphics.newText", json!({"text": "A"})), ["Inter"]);
    assert_eq!(families(&s, "graphics.newVerticalText", json!({"text": "A", "fontFamily": "Impact"})), ["Impact"]);
    s.prefs.graphics.default_font = "Didot".into();
    assert_eq!(families(&s, "graphics.newText", json!({"text": "A"})), ["Didot"], "the font new titles are given");
    s.execute("graphics.newText", json!({"text": "One", "time": 0, "duration": SECOND})).unwrap();
    assert_eq!(families(&s, "graphics.setText", json!({"text": "B"})), ["Didot"], "words alone keep the title's font");
    assert_eq!(families(&s, "graphics.set", json!({"props": {"fontFamily": "Georgia"}})), ["Georgia"]);
    assert_eq!(families(&s, "graphics.setCharStyle", json!({"start": 0, "end": 1, "style": {"fontFamily": "Optima"}})), ["Optima"]);
    let layers = json!([{"kind": "text", "text": "A", "fontFamily": "Futura"}, {"kind": "text", "text": "B"}]);
    assert_eq!(families(&s, "graphics.add", json!({"layers": layers})), ["Futura", "Inter"]);
    assert_eq!(families(&s, "file.replaceFonts", json!({"from": "Didot", "to": {"family": "Baskerville", "style": "Bold"}})), ["Baskerville"]);
    assert_eq!(families(&s, "file.replaceFonts", json!({"from": "Didot", "to": "Palatino"})), ["Palatino"]);
    // What gives a title no text and no font needs none.
    assert!(families(&s, "graphics.set", json!({"props": {"opacity": 0.5}})).is_empty());
    assert!(families(&s, "graphics.alignFrame.right", json!({})).is_empty());
}

#[test]
fn a_preset_names_the_families_of_its_titles_and_of_the_font_it_is_given() {
    let s = session();
    let preset = graphic_presets::library(&s).into_iter().find(|entry| entry.preset.layers.iter().any(|l| l.effect == graphic::TEXT_LAYER)).unwrap();
    let mut own = Vec::new();
    preset.preset.layers.iter().filter(|l| l.effect == graphic::TEXT_LAYER).flat_map(texts).for_each(|text| add_families(&text, &mut own));
    assert!(!own.is_empty());
    assert_eq!(families(&s, "graphics.preset.thumbnail", json!({"preset": preset.preset.id})), own);
    let given = families(
        &s,
        "graphics.preset.apply",
        json!({"preset": preset.preset.name, "values": {"a": "Words", "b": {"family": "Georgia", "style": "Bold"}}}),
    );
    assert_eq!(given.iter().filter(|family| *family != "Georgia").collect::<Vec<_>>(), own.iter().collect::<Vec<_>>());
    assert!(given.contains(&"Georgia".to_owned()));
    assert!(families(&s, "graphics.preset.apply", json!({"preset": "no such preset"})).is_empty());
}

#[test]
fn an_overlay_that_is_off_has_no_words() {
    let overlay = |name: &str, enabled: bool| json!({"settings": {"effects": {name: {"enabled": enabled, "text": "Reel 三"}}}});
    assert_eq!(overlay_words(&overlay("nameOverlay", true)).as_deref(), Some("Reel 三"));
    assert_eq!(overlay_words(&overlay("timecodeOverlay", true)).as_deref(), Some("Reel 三"));
    assert_eq!(overlay_words(&overlay("nameOverlay", false)), None);
    assert_eq!(overlay_words(&json!({"path": "out.mp4", "text": "Overlay"})), None);
}
