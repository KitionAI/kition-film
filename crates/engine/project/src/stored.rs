//! The JSON forms of the values whose stored shape differs from their Rust shape (kition-sdk
//! `KitModel` M28, M29; `KitLinks` LR-S1). Every other type's JSON follows from its serde
//! attributes: lower camelCase member names and words, a `kind` member naming the shape of a value
//! that has several, no `null` (an unset member is left out). The same JSON is what the `.kfilm`
//! content holds, what commands take and answer and what the editor reads: one value has one
//! JSON form. The interchange formats (EDL, XML, AAF, OTIO) are written from the Rust values, not
//! from this JSON.

use kition_film_media::Generator;
use serde::{Deserialize, Serialize};

use crate::MediaRef;

/// [`MediaRef`] as stored: a file of the workspace is a stored link of kind `media`
/// (`{"kind":"media","target":{"path":"clips/a.mov"}}`, kition-sdk's `kdm.Link`); a generator is
/// `{"kind":"generator","generator":{…}}`.
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum MediaRefForm {
    /// A link to a file of the workspace, by its path relative to the project.
    Media { target: LinkTarget },
    /// A synthetic source.
    Generator { generator: Generator },
}

/// The target of a stored link: the file's path.
#[derive(Serialize, Deserialize)]
pub struct LinkTarget {
    pub path: String,
}

impl From<MediaRef> for MediaRefForm {
    fn from(media: MediaRef) -> Self {
        match media {
            MediaRef::File { path } => MediaRefForm::Media { target: LinkTarget { path } },
            MediaRef::Generator(generator) => MediaRefForm::Generator { generator },
        }
    }
}

impl From<MediaRefForm> for MediaRef {
    fn from(form: MediaRefForm) -> Self {
        match form {
            MediaRefForm::Media { target } => MediaRef::File { path: target.path },
            MediaRefForm::Generator { generator } => MediaRef::Generator(generator),
        }
    }
}
