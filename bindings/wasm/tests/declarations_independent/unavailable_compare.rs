//! commands.rs (has_recovery to has_seq) and project_tools.rs (NO_CAPTIONS to no_embedded_captions) reject these paths before
//! dispatch in a host-backed kit. Session::for_host never starts persistence;
//! embedded captions have no reader. No handler dependency claim is inferred.
use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::json;

pub const PATHS: &[(&str, &str)] = &[
    ("file.recover", "load"),
    ("file.discardRecovery", "discard"),
    ("clip.restoreCaptionsFromSource", "disabled"),
    ("file.closeAllOtherProjects", "disabled"),
    ("transcript.generate", "explicit or default sources"),
    ("sequence.transcribe", "track/mix"),
];

pub fn compared_path(command: &str, path: &str) -> bool {
    let hash = |source: &str| source.bytes().fold(0xcbf29ce484222325u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3));
    PATHS.contains(&(command, path))
        && hash(include_str!("../../../../crates/engine/engine/src/commands.rs")) == 0xbe23ba5096b79c45
        && hash(include_str!("../../../../crates/engine/engine/src/project_tools.rs")) == 0x53944653217d39ae
        && hash(include_str!("../../../../crates/engine/engine/src/lib.rs")) == 0x7cc1a0d66f1713ad
        && hash(include_str!("../../../../crates/engine/engine/src/transcript.rs")) == 0x3bce1856f343a0ac
        && hash(include_str!("../../../../crates/engine/engine/src/sequence_extras.rs")) == 0x0699f0c723e13b61
}

#[test]
fn unavailable_handlers_refuse_before_reading_or_writing_document_content() {
    let mut doc = FilmDocument::create("Edit.kfilm", 64, 36).unwrap();
    for populated in [false, true] {
        if populated {
            doc.execute("file.importDemoFootage", json!({})).unwrap();
        }
        let specs = doc.commands();
        for &(command, path) in PATHS {
            assert!(compared_path(command, path));
            assert!(!specs.iter().find(|spec| spec.id == command).unwrap().enabled);
            // transcript.rs (can_transcribe) and sequence_extras.rs (can_transcribe_sequence to has_caption_track) check
            // build capability before resolving any source. FilmDocument's
            // private host session exposes no transcriber installation API.
            let params = match command {
                "file.recover" | "file.discardRecovery" => vec![json!({}), json!({"id":"missing"})],
                "transcript.generate" => vec![json!({}), json!({"items":[]}), json!({"items":[999]}), json!({"items":[999],"model":"missing"})],
                "sequence.transcribe" => vec![json!({}), json!({"track":"mix"}), json!({"track":"A1"}), json!({"track":999})],
                _ => vec![json!({})],
            };
            for params in params {
                let before = doc.save(None).unwrap();
                let error = doc.execute(command, params).expect_err(command);
                assert!(error.contains("disabled"), "{command}: {error}");
                assert_eq!(doc.save(None).unwrap(), before, "{command}");
            }
        }
        let bytes = doc.save(None).unwrap();
        doc = FilmDocument::open("Edit.kfilm", &bytes).unwrap();
    }
}
