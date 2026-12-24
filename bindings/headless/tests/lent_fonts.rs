//! The fonts installed where the host runs reach a title (engine contract E9b): the kit asks for
//! the families its project names, and draws the title in the faces it is lent.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::path::PathBuf;
use std::sync::Arc;

use kition_film_kit::FilmDocument;
use kition_headless::{Headless, HostFolder, KitInfo};
use kition_kit::KitDocument;
use kition_kit::fonts::{FontFamilyEntry, FontUse};
use kition_kit_host::HostService;
use kition_kit_host::fonts::{FontFace, FontSource, HostFonts};
use kition_kit_server::protocol::Origin;
use kition_kit_server::{Host, HostCall, KitBackend, OpenRequest, RpcError};
use serde_json::{Map, Value, json};

const NAME: &str = "Title.kfilm";

/// A host with one installed font, Lora.
struct OneFont(PathBuf);

impl FontSource for OneFont {
    fn families(&self) -> Vec<FontFamilyEntry> {
        vec![FontFamilyEntry { font_family: "Lora".into(), local_name: None }]
    }

    fn faces(&self, wanted: &FontUse) -> Vec<FontFace> {
        let face = FontFace { path: self.0.clone(), font_family: "Lora".into(), weight: 400, italic: false, index: 0 };
        if wanted.font_family.eq_ignore_ascii_case("Lora") { vec![face] } else { Vec::new() }
    }
}

struct FontHost {
    folder: HostFolder,
    fonts: HostFonts,
}

impl HostCall for FontHost {
    fn call(&self, method: &str, params: Value) -> Result<Value, RpcError> {
        self.fonts.serve(method, params.clone()).unwrap_or_else(|| HostService::serve(self.folder.files(), method, params))
    }
}

fn object(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap()
}

/// `film.font-missing` was reported and the title drawn in Inter, installed or not: the kit never
/// asked its host for a font.
#[test]
fn a_title_is_drawn_in_the_installed_font_it_names() {
    kition_film_kit::no_system_fonts();
    let fonts = std::env::var_os("KITION_FONTS_DIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../kition-fonts")));
    let lora = fonts.join("fonts/lora/Lora-Variable.ttf");
    assert!(lora.is_file(), "needs the kition-fonts checkout");
    let workspace = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(workspace.path()).unwrap();
    std::fs::write(root.join(NAME), FilmDocument::create(NAME, 320, 180).unwrap().save(None).unwrap()).unwrap();

    let folder = HostFolder::new(&root).unwrap();
    let host = Arc::new(FontHost { folder, fonts: HostFonts::new(Arc::new(OneFont(lora))) });
    let mut kit =
        Headless::<FilmDocument>::new(KitInfo::from_manifest(include_str!("../../../kit.json"), &[], kition_film_kit::EDITOR_STATE).unwrap());
    kit.set_host(Host::new(vec!["storage".into(), "fonts".into()], Arc::clone(&host) as Arc<dyn HostCall>));
    let file = host.folder.file(NAME).unwrap();
    let id = kit.open(OpenRequest { file: &file, read_only: false, create: None }).unwrap().id;
    let mut run = |command: &str, params: Value| {
        kit.execute(&id, command, object(params), Origin::User).unwrap_or_else(|error| panic!("{command}: {error:?}")).result.unwrap_or(Value::Null)
    };
    let styles = |listed: &Value| listed.as_array().unwrap().iter().find(|row| row["fontFamily"] == "Lora").map(|row| row["styles"].clone());

    // Built with kition-fonts, the kit has a Lora of its own.
    let built_in = kition_film_text::fonts::families().iter().any(|(family, _)| family == "Lora");
    let offered = run("font.list", json!({ "system": false }));
    assert!(styles(&offered).is_some_and(|styles| built_in || styles == json!([])), "{offered}");
    let title = json!({ "text": "Thank you", "fontFamily": "Lora", "fontSize": 60, "position": [20, 100], "duration": 254_016_000_000_i64 });
    run("graphics.newText", title);
    let face = kition_film_text::fonts::face(kition_film_text::resolve("Lora", "Regular").face);
    assert_eq!((face.info.family.as_str(), face.info.origin), ("Lora", "lent"));
    let listed = run("font.list", json!({ "system": false }));
    assert!(styles(&listed).is_some_and(|styles| styles != json!([])), "{listed}");

    let found = kit.check(&id).unwrap();
    assert!(!found.to_string().contains("film.font-missing"), "{found}");
}
