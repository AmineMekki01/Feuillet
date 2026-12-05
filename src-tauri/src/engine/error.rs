use serde::ser::SerializeStruct;
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{} needs a password", name(.0))]
    NeedsPassword(PathBuf),
    #[error("wrong password for {}", name(.0))]
    WrongPassword(PathBuf),
    #[error("{} is not a readable PDF", name(.0))]
    NotAPdf(PathBuf),
    #[error("{} is not a readable image", name(.0))]
    NotAnImage(PathBuf),
    #[error("output would overwrite input {}", name(.0))]
    OutputIsInput(PathBuf),
    #[error("page {} does not exist in {}", .page + 1, name(.path))]
    NoSuchPage { path: PathBuf, page: u32 },
    #[error("nothing to write")]
    Empty,
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Other(String),
}

impl From<qpdf::QPdfError> for Error {
    fn from(e: qpdf::QPdfError) -> Self {
        Error::Other(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

fn name(path: &std::path::Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

impl Error {
    fn kind(&self) -> &'static str {
        match self {
            Error::NeedsPassword(_) => "NeedsPassword",
            Error::WrongPassword(_) => "WrongPassword",
            Error::NotAPdf(_) => "NotAPdf",
            Error::NotAnImage(_) => "NotAnImage",
            Error::OutputIsInput(_) => "OutputIsInput",
            Error::NoSuchPage { .. } => "NoSuchPage",
            Error::Empty => "Empty",
            Error::Io(_) => "Io",
            Error::Other(_) => "Other",
        }
    }

    fn path(&self) -> Option<&PathBuf> {
        match self {
            Error::NeedsPassword(p)
            | Error::WrongPassword(p)
            | Error::NotAPdf(p)
            | Error::NotAnImage(p)
            | Error::OutputIsInput(p)
            | Error::NoSuchPage { path: p, .. } => Some(p),
            _ => None,
        }
    }
}

/// Crosses to the UI as `{ kind, message, path }`.
impl serde::Serialize for Error {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        let mut st = s.serialize_struct("Error", 3)?;
        st.serialize_field("kind", self.kind())?;
        st.serialize_field("message", &self.to_string())?;
        st.serialize_field("path", &self.path())?;
        st.end()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_kind_message_path() {
        let e = Error::NeedsPassword(PathBuf::from("/tmp/a b.pdf"));
        assert_eq!(
            serde_json::to_value(&e).unwrap(),
            serde_json::json!({ "kind": "NeedsPassword", "message": "a b.pdf needs a password", "path": "/tmp/a b.pdf" })
        );
        assert_eq!(serde_json::to_value(Error::Empty).unwrap()["path"], serde_json::Value::Null);
    }

    #[test]
    fn page_numbers_in_messages_are_one_based() {
        let e = Error::NoSuchPage { path: PathBuf::from("x.pdf"), page: 9 };
        assert_eq!(e.to_string(), "page 10 does not exist in x.pdf");
    }
}
