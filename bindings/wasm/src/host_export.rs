//! The host's export tool returns one file. Both a headless request and an editor
//! request encode into the document's in-memory writer. Only the host knows the
//! destination. Ordinary editing steps and KDM state batches keep their file gate.
use kition_film_engine::project::graphic_preset::base64_encode;
use kition_kit::{KitCommand, KitDocument};
use serde_json::{Value, json};

use crate::{FilmDocument, MEDIA_FORMATS, agent, command_failure, params_failure, render};

/// The most bytes answered in `data`: base64 makes them a third longer, and a message of the Kit
/// Protocol holds 64 MiB.
const AT_ONCE: usize = 32 * 1024 * 1024;

/// Keep the editor's codec controls, but no path, sidecars, presets or nested
/// settings. A host export takes the complete sequence, independent of marks.
const OPTIONS: &[&str] = &[
    "format",
    "sequence",
    "codec",
    "width",
    "height",
    "fps",
    "scale",
    "burnCaptions",
    "quality",
    "bitrate",
    "bitrateMode",
    "maxBitrate",
    "keyframeDistance",
    "audio",
    "sdr",
    "proresProfile",
    "dnxProfile",
    "apvProfile",
    "alphaChannel",
];

pub(super) fn describe(commands: &mut [KitCommand]) {
    if let Some(command) = commands.iter_mut().find(|c| c.id == "file.export")
        && let Some(schema) = command.schema.as_mut().and_then(Value::as_object_mut)
    {
        schema.retain(|key, _| OPTIONS.contains(&key.as_str()));
        schema.insert("sequence".into(), json!({"type":"string","pattern":"^sequence:[0-9]+$","description":"The sequence id from film_inspect. Defaults to the project's sole top-level sequence."}));
    }
}

impl FilmDocument {
    /// The one file `film_export` writes: in the answer's `data`, or, past what one message holds,
    /// under `outputs`, which the host of the `kition-film` process takes a chunk at a time
    /// (`file.takeOutput`, engine contract E16). A movie of more than 48 MB in `data` was a message
    /// the host dropped unread, and the export never answered. The page's bridge takes `data` only.
    pub(super) fn host_export(&mut self, params: Value) -> Result<Value, String> {
        self.host_export_within(params, if cfg!(target_arch = "wasm32") { usize::MAX } else { AT_ONCE })
    }

    /// [`Self::host_export`], answering at most `at_once` bytes in `data`.
    pub(super) fn host_export_within(&mut self, mut params: Value, at_once: usize) -> Result<Value, String> {
        self.context_named.clear();
        self.refuse_unknown("file.export", &params)?;
        let object = params.as_object().ok_or_else(|| params_failure("expected export options"))?;
        if let Some(key) = object.keys().find(|key| !OPTIONS.contains(&key.as_str())) {
            return Err(params_failure(format!("film_export does not take `{key}`")));
        }
        let format = params["format"].as_str().ok_or_else(|| params_failure("expected an export format"))?.to_ascii_lowercase();
        if format != "ale" {
            let id = match params.get("sequence") {
                Some(value) => agent::sequence(&self.session, "file.export", value, "sequence").map_err(command_failure)?,
                None => render::main_sequence(&self.session.project).map_err(|e| e.replace("target.id", "sequence"))?,
            };
            params["sequence"] = json!(id.0);
            if MEDIA_FORMATS.contains(&format.as_str()) {
                params["wait"] = json!(true);
                if matches!(format.as_str(), "png" | "bmp" | "tif") {
                    // The editor writes numbered sequences. A single host destination
                    // represents one still, so encode just the opening frame: the one the
                    // first tick is in, at whatever rate the pictures are written.
                    params["start"] = json!(0);
                    params["end"] = json!(1);
                    params["timeSpan"] = json!("custom");
                } else {
                    params["timeSpan"] = json!("entire");
                }
            }
        }
        let answer = self.write_files("file.export", params)?;
        let outputs = answer["outputs"].as_array().ok_or_else(|| params_failure("export produced no files"))?;
        let [file] = outputs.as_slice() else {
            for id in outputs.iter().filter_map(|o| o["id"].as_str()) {
                self.take_output(id, None)?;
            }
            return Err(params_failure("this export needs multiple files, choose a single-file format"));
        };
        let id = file["id"].as_str().ok_or_else(|| params_failure("missing export output"))?;
        if let Some(size) = file["size"].as_u64().filter(|size| *size > at_once as u64) {
            return Ok(json!({"outputs":outputs, "bytes":size, "extension":format}));
        }
        let bytes = self.take_output(id, None)?;
        Ok(json!({"data":base64_encode(&bytes), "bytes":bytes.len(), "extension":format}))
    }
}
