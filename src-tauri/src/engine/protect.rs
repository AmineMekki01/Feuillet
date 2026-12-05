//! Adding and removing a PDF's password.
use super::error::{Error, Result};
use super::output::write_atomic;
use super::source::{open, Source};
use qpdf::writer::{EncryptionParams, EncryptionParamsR6, PrintPermission};
use std::path::Path;

/// Encrypts with AES-256. `password` opens the file and is also its owner password.
pub fn protect(src: &Source, password: &str, out: &Path) -> Result<()> {
    if password.is_empty() {
        return Err(Error::Other("Password is empty".into()));
    }
    let pdf = open(src)?;
    write_atomic(out, &[&src.path], |tmp| {
        let mut writer = pdf.writer();
        // The password is the only restriction: whoever opens the file may do anything with it.
        writer.encryption_params(EncryptionParams::R6(EncryptionParamsR6 {
            user_password: password.into(),
            owner_password: password.into(),
            allow_accessibility: true,
            allow_extract: true,
            allow_assemble: true,
            allow_annotate_and_form: true,
            allow_form_filling: true,
            allow_modify_other: true,
            allow_print: PrintPermission::Full,
            encrypt_metadata: true,
        }));
        Ok(writer.write(tmp)?)
    })
}

/// Writes a copy with no password. `src.password` must be the current one.
pub fn unlock(src: &Source, out: &Path) -> Result<()> {
    let pdf = open(src)?;
    write_atomic(out, &[&src.path], |tmp| {
        let mut writer = pdf.writer();
        writer.preserve_encryption(false);
        Ok(writer.write(tmp)?)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::source::open;
    use crate::engine::testutil::*;

    fn with(path: &Path, password: &str) -> Source {
        Source { path: path.into(), password: Some(password.into()) }
    }

    #[test]
    fn protect_then_open_needs_password() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.pdf");
        protect(&Source::plain(fixture(dir.path(), "a.pdf", 2)), "s3cret", &out).unwrap();
        assert!(matches!(open(&Source::plain(&out)), Err(Error::NeedsPassword(_))));
        assert!(matches!(open(&with(&out, "nope")), Err(Error::WrongPassword(_))));
        assert_eq!(open(&with(&out, "s3cret")).unwrap().get_num_pages().unwrap(), 2);
    }

    #[test]
    fn protect_rejects_empty_password() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.pdf");
        let r = protect(&Source::plain(fixture(dir.path(), "a.pdf", 1)), "", &out);
        assert!(matches!(r, Err(Error::Other(m)) if m == "Password is empty"));
        assert!(!out.exists());
    }

    #[test]
    fn protect_already_encrypted_file_requires_its_password() {
        let dir = tempfile::tempdir().unwrap();
        let locked = fixture_encrypted(dir.path(), "a.pdf", 1, "old");
        let out = dir.path().join("out.pdf");
        assert!(matches!(protect(&Source::plain(&locked), "new", &out), Err(Error::NeedsPassword(_))));
        protect(&with(&locked, "old"), "new", &out).unwrap();
        assert!(matches!(open(&with(&out, "old")), Err(Error::WrongPassword(_))));
        assert!(open(&with(&out, "new")).is_ok());
    }

    #[test]
    fn protected_file_can_still_be_rendered_with_the_password() {
        // An independent reader (PDFium) accepts what we wrote.
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.pdf");
        protect(&Source::plain(fixture(dir.path(), "a.pdf", 2)), "s3cret", &out).unwrap();
        let info = crate::engine::render::test_renderer().info(&with(&out, "s3cret")).unwrap();
        assert_eq!(info.pages.len(), 2);
        assert!(info.encrypted);
    }

    #[test]
    fn unlock_removes_encryption() {
        let dir = tempfile::tempdir().unwrap();
        let locked = fixture_encrypted(dir.path(), "a.pdf", 3, "s3cret");
        let out = dir.path().join("out.pdf");
        unlock(&with(&locked, "s3cret"), &out).unwrap();
        assert_eq!(describe(&out, None), [(100, 0), (101, 0), (102, 0)]);
    }

    #[test]
    fn unlock_without_password_fails() {
        let dir = tempfile::tempdir().unwrap();
        let locked = fixture_encrypted(dir.path(), "a.pdf", 1, "s3cret");
        let out = dir.path().join("out.pdf");
        assert!(matches!(unlock(&Source::plain(&locked), &out), Err(Error::NeedsPassword(_))));
        assert!(!out.exists());
    }

    #[test]
    fn unlock_plain_file_succeeds_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.pdf");
        unlock(&Source::plain(fixture(dir.path(), "a.pdf", 2)), &out).unwrap();
        assert_eq!(describe(&out, None), [(100, 0), (101, 0)]);
    }

    #[test]
    fn unicode_password_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.pdf");
        protect(&Source::plain(fixture(dir.path(), "a.pdf", 1)), "pässwörd-日本", &out).unwrap();
        assert!(open(&with(&out, "pässwörd-日本")).is_ok());
        assert!(matches!(open(&with(&out, "password")), Err(Error::WrongPassword(_))));
    }

    #[test]
    fn output_equal_to_input_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = fixture(dir.path(), "a.pdf", 1);
        assert!(matches!(protect(&Source::plain(&path), "x", &path), Err(Error::OutputIsInput(_))));
        assert!(matches!(unlock(&Source::plain(&path), &path), Err(Error::OutputIsInput(_))));
    }
}
