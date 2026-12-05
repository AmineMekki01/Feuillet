use super::error::{Error, Result};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// Calls `write` with a temp path in the same folder as `out`, then renames it onto `out`.
/// Removes the temp file if `write` fails. Rejects `out` if it is one of `inputs`.
pub fn write_atomic(out: &Path, inputs: &[&Path], write: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    // `out` can only be an input if it already exists, so canonicalize is enough.
    if let Ok(target) = out.canonicalize() {
        if inputs.iter().any(|i| i.canonicalize().is_ok_and(|i| i == target)) {
            return Err(Error::OutputIsInput(out.to_path_buf()));
        }
    }
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let name = out.file_name().ok_or_else(|| Error::Other("Output has no file name".into()))?;
    let tmp = out.with_file_name(format!(
        ".{}.{}-{}.tmp",
        name.to_string_lossy(),
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let result = write(&tmp).and_then(|()| Ok(std::fs::rename(&tmp, out)?));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// `dir/stem.ext`, or `dir/stem (2).ext`, `(3)`, ... if taken.
pub fn unique_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let first = dir.join(format!("{stem}.{ext}"));
    if !first.exists() {
        return first;
    }
    (2u32..)
        .map(|n| dir.join(format!("{stem} ({n}).{ext}")))
        .find(|p| !p.exists())
        .expect("ran out of numbers")
}

/// `dir/{stem}-{n}.{ext}` for item `index` of `count`: n starts at 1 and is zero-padded
/// to the width of `count`, so the files sort in order.
pub fn numbered(dir: &Path, stem: &str, index: usize, count: usize, ext: &str) -> PathBuf {
    let width = count.to_string().len();
    dir.join(format!("{stem}-{:0width$}.{ext}", index + 1))
}

/// First of `stem`, `stem (2)`, `stem (3)`, ... that `taken` does not claim. Used so a
/// numbered set of outputs never overwrites an earlier set.
pub fn free_stem(stem: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(stem) {
        return stem.to_string();
    }
    (2u32..).map(|n| format!("{stem} ({n})")).find(|s| !taken(s)).expect("ran out of numbers")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn writes_through_a_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.bin");
        write_atomic(&out, &[], |tmp| {
            assert_ne!(tmp, out);
            assert_eq!(tmp.parent(), out.parent());
            Ok(fs::write(tmp, b"hi")?)
        })
        .unwrap();
        assert_eq!(fs::read(&out).unwrap(), b"hi");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn failed_write_leaves_no_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.bin");
        let r = write_atomic(&out, &[], |tmp| {
            fs::write(tmp, b"partial")?;
            Err(Error::Other("boom".into()))
        });
        assert!(matches!(r, Err(Error::Other(_))));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn output_equal_to_input_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("in.bin");
        fs::write(&input, b"original").unwrap();
        // Same file reached through a different spelling of the path.
        let alias = dir.path().join(".").join("in.bin");
        let r = write_atomic(&alias, &[&input], |tmp| Ok(fs::write(tmp, b"new")?));
        assert!(matches!(r, Err(Error::OutputIsInput(_))));
        assert_eq!(fs::read(&input).unwrap(), b"original");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn numbered_pads_to_the_count() {
        let dir = Path::new("d");
        assert_eq!(numbered(dir, "doc", 0, 3, "pdf"), dir.join("doc-1.pdf"));
        assert_eq!(numbered(dir, "doc", 0, 12, "png"), dir.join("doc-01.png"));
        assert_eq!(numbered(dir, "doc", 11, 12, "png"), dir.join("doc-12.png"));
    }

    #[test]
    fn free_stem_skips_stems_whose_files_exist() {
        let dir = tempfile::tempdir().unwrap();
        let taken = |stem: &str| (0..3).any(|i| numbered(dir.path(), stem, i, 3, "pdf").exists());
        assert_eq!(free_stem("doc", taken), "doc");
        fs::write(dir.path().join("doc-2.pdf"), b"").unwrap();
        assert_eq!(free_stem("doc", taken), "doc (2)");
        fs::write(dir.path().join("doc (2)-1.pdf"), b"").unwrap();
        assert_eq!(free_stem("doc", taken), "doc (3)");
    }

    #[test]
    fn unique_path_counts_up() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(unique_path(dir.path(), "a", "pdf"), dir.path().join("a.pdf"));
        fs::write(dir.path().join("a.pdf"), b"").unwrap();
        assert_eq!(unique_path(dir.path(), "a", "pdf"), dir.path().join("a (2).pdf"));
        fs::write(dir.path().join("a (2).pdf"), b"").unwrap();
        assert_eq!(unique_path(dir.path(), "a", "pdf"), dir.path().join("a (3).pdf"));
    }
}
