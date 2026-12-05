use super::error::{Error, Result};
use qpdf::{QPdf, QPdfDictionary, QPdfErrorCode, QPdfObject};
use serde::Deserialize;
use std::path::PathBuf;

#[derive(Clone, Debug, Deserialize)]
pub struct Source {
    pub path: PathBuf,
    pub password: Option<String>,
}

impl Source {
    #[cfg(test)]
    pub fn plain(path: impl Into<PathBuf>) -> Self {
        Source { path: path.into(), password: None }
    }
}

/// Opens a PDF. Encrypted with no password given -> NeedsPassword; encrypted with a bad
/// password -> WrongPassword; anything else unreadable -> NotAPdf.
pub fn open(src: &Source) -> Result<QPdf> {
    // Tell "file is missing/unreadable" apart from "file is not a PDF".
    std::fs::File::open(&src.path)?;
    let opened = match &src.password {
        Some(password) => QPdf::read_encrypted(&src.path, password),
        None => QPdf::read(&src.path),
    };
    opened.map_err(|e| match (e.error_code(), &src.password) {
        (QPdfErrorCode::InvalidPassword, None) => Error::NeedsPassword(src.path.clone()),
        (QPdfErrorCode::InvalidPassword, Some(_)) => Error::WrongPassword(src.path.clone()),
        _ => Error::NotAPdf(src.path.clone()),
    })
}

/// A page attribute (key with its leading slash, e.g. "/MediaBox"), looked up on the page and then up its /Parent chain
/// (MediaBox, CropBox, Resources and Rotate may live on a parent node).
pub fn inherited(page: &QPdfDictionary, key: &str) -> Option<QPdfObject> {
    let mut found = page.get(key);
    let mut parent = page.get("/Parent");
    // Bounded so a malformed file with a /Parent loop cannot hang us.
    for _ in 0..64 {
        if found.is_some() {
            break;
        }
        let node = QPdfDictionary::from(parent?);
        found = node.get(key);
        parent = node.get("/Parent");
    }
    found
}
