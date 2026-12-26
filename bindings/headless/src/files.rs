//! Where a `.kfilm` file keeps the project's KDM state, for the executable (`main.rs`) and for the
//! tests that build its backend in process (`tests/templates.rs`).

use std::sync::Arc;

/// Where a `.kfilm` file keeps the project's KDM state (`file.identity` and `file.fork`, Kit Process
/// Protocol section 5.6): `content.json`, the project's content. A fork's file holds the copy's
/// content there, with `meta.json`'s copy of the docId the copy's, every other entry kept
/// (`kdm_model::file::replace_kdm_state`).
pub struct FilmFiles;

fn unsupported(error: impl std::fmt::Display) -> kition_kit_server::RpcError {
    kition_kit_server::RpcError::kit_detail(kition_kit_server::ErrorReason::UnsupportedFormat, error.to_string())
}

impl kition_headless::EmbeddedKdmState for FilmFiles {
    fn schema(&self) -> Arc<kition_kit::kdm::Schema> {
        <kdm_model::FilmModel as kition_kit::session::KitModel>::schema()
    }

    fn kdm_state(&self, file: &[u8]) -> Result<Option<Vec<u8>>, kition_kit_server::RpcError> {
        kdm_model::file::embedded_kdm_state(file).map_err(unsupported)
    }

    fn replace(&self, file: &[u8], snapshot: &[u8]) -> Result<Vec<u8>, kition_kit_server::RpcError> {
        kdm_model::file::replace_kdm_state(file, snapshot).map_err(unsupported)
    }
}
