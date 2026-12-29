//! Every command says what it does and every reading command an agent is offered declares what it
//! answers (kition-sdk `check_commands`); run on conformance/basic.kfilm, the reading
//! commands' answers match their output schemas (`bindings/wasm/src/outputs.json`).
#![allow(clippy::unwrap_used, clippy::panic)]

use kition_film_engine::project::MediaRef;
use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

fn project() -> FilmDocument {
    FilmDocument::open("basic.kfilm", &std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../conformance/basic.kfilm")).unwrap()).unwrap()
}

fn matches(schema: &Value, value: &Value) -> Result<(), String> {
    match schema["type"].as_str() {
        Some("json") | None => Ok(()),
        Some("object") => match value.as_object() {
            Some(object) => kition_kit::schema::check_params(&schema["properties"], object),
            None => Err(format!("expected an object, got {value}")),
        },
        Some("array") => value.is_array().then_some(()).ok_or_else(|| format!("expected an array, got {value}")),
        Some("boolean") => value.is_boolean().then_some(()).ok_or_else(|| format!("expected a boolean, got {value}")),
        Some("integer") => value.is_i64().then_some(()).or(value.is_u64().then_some(())).ok_or_else(|| format!("expected an integer, got {value}")),
        Some("number") => value.is_number().then_some(()).ok_or_else(|| format!("expected a number, got {value}")),
        Some("string") => value.is_string().then_some(()).ok_or_else(|| format!("expected a string, got {value}")),
        Some(other) => Err(format!("unknown output type {other}")),
    }
}

#[test]
fn every_command_is_described_and_reading_commands_answer_their_output_schema() {
    let commands = project().commands();
    kition_kit::testing::check_commands(&commands, kition_film_kit::descriptions::NO_OUTPUT).unwrap();
    let mut checked = 0;
    for command in commands.iter().filter(|command| !command.mutates && command.schema.is_some()) {
        let Some(schema) = &command.output_schema else { continue };
        kition_kit::schema::validate_output(schema).unwrap_or_else(|error| panic!("{}: {error}", command.id));
        if let Ok(answer) = project().execute(&command.id, json!({}))
            && !answer.is_null()
        {
            matches(schema, &answer).unwrap_or_else(|error| panic!("{}: {error}", command.id));
            checked += 1;
        }
    }
    assert!(checked > 40, "only {checked} reading commands answered with no parameters");
}

/// Edit Original only answers the media paths for the host to open, so it is a read command (no undo
/// step, read-only to agents) with an output schema.
#[test]
fn edit_original_is_a_read_command_with_an_output() {
    let commands = project().commands();
    let Some(command) = commands.iter().find(|command| command.id == "edit.editOriginal") else {
        panic!("edit.editOriginal is listed");
    };
    assert!(!command.mutates, "edit.editOriginal changes nothing");
    assert!(command.output_schema.is_some(), "edit.editOriginal declares {{paths}}");
}

/// Kition reads the keys of the commands here, and takes its own shortcuts only where the editor has
/// no use for them. With another preset, or a key the person set, it still had the default ones.
#[test]
fn commands_are_listed_with_the_keys_the_person_chose() {
    let mut document = project();
    let keys = |document: &FilmDocument, id: &str| {
        let command = document.commands().into_iter().find(|command| command.id == id).unwrap();
        command.shortcut.into_iter().chain(command.more_shortcuts).collect::<Vec<_>>()
    };
    // No key of its own, but one by the default preset, which others keep.
    assert_eq!(keys(&document, "trim.applyDefaultTransition"), ["Shift+D"]);
    let default: Vec<_> = document.commands().into_iter().map(|command| (command.id, command.shortcut)).collect();
    document.execute("shortcut.loadPreset", json!({"name": kition_film_engine::shortcuts::FCP_PRESET})).unwrap();
    assert_eq!(keys(&document, "sequence.addEdit"), ["Cmd+B"]);
    assert_eq!(keys(&document, "trim.applyDefaultTransition"), ["Shift+D"]);
    document.execute("shortcut.set", json!({"command": "sequence.addEdit", "keys": "Cmd+Shift+Y"})).unwrap();
    assert!(keys(&document, "sequence.addEdit").contains(&"Cmd+Shift+Y".to_owned()));
    document.execute("shortcut.clear", json!({"command": "sequence.addEdit"})).unwrap();
    assert!(keys(&document, "sequence.addEdit").is_empty());
    document.execute("shortcut.loadPreset", json!({"name": kition_film_engine::shortcuts::DEFAULT_PRESET})).unwrap();
    assert_eq!(document.commands().into_iter().map(|command| (command.id, command.shortcut)).collect::<Vec<_>>(), default);
}

/// A folder this test makes, deleted with everything in it at the end.
struct Folder(std::path::PathBuf);

impl Folder {
    /// One that is there already, left by another process, is neither used nor deleted.
    fn new() -> Self {
        let named = |n: u32| std::env::temp_dir().join(format!("kition-film-commands-{}-{n}", std::process::id()));
        let made = (0..).map(named).find_map(|dir| match std::fs::create_dir(&dir) {
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => None,
            made => Some(made.map(|()| Folder(dir))),
        });
        made.unwrap().unwrap()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The files of the media are the host's: Make Offline deletes none of them, asked to or not, and its
/// description says so.
#[test]
fn make_offline_leaves_the_files_and_says_so() {
    let folder = Folder::new();
    let file = folder.0.join("shot.mov");
    std::fs::write(&file, b"footage").unwrap();
    let mut document = project();
    document.execute("item.newOfflineFile", json!({"name": "Shot"})).unwrap();
    let mut film = kdm_model::file::decode(&document.save(None).unwrap()).unwrap().project;
    let shot = film.items.values().find(|item| item.name == "Shot").unwrap().id;
    let media = film.item_mut(shot).unwrap().as_media_mut().unwrap();
    (media.media, media.offline) = (MediaRef::File { path: file.to_string_lossy().into_owned() }, false);
    let bytes = kdm_model::file::encode(&film);
    let shot = kdm_model::file::decode(&bytes).unwrap().project.items.values().find(|item| item.name == "Shot").unwrap().id;
    let mut document = FilmDocument::open("offline.kfilm", &bytes).unwrap();
    let answer = document.execute("media.makeOffline", json!({"items": [shot.0], "deleteFiles": true}));
    let answer = answer.unwrap();
    assert_eq!((&answer["offline"], &answer["deleted"]), (&json!([shot.0]), &json!([])));
    assert_eq!(std::fs::read(&file).unwrap(), b"footage");
    let command = document.commands().into_iter().find(|command| command.id == "media.makeOffline").unwrap();
    assert!(command.description.contains("`deleteFiles` deletes none here"), "{}", command.description);
}
