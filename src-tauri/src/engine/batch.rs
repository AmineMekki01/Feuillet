//! Running one operation over many files, reporting each file as it goes.
use super::error::{Error, Result};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Serialize)]
#[serde(tag = "type")]
pub enum JobEvent {
    Started { index: usize },
    /// `note` is something the user should know about a file that was written.
    Finished { index: usize, output: PathBuf, bytes_in: u64, bytes_out: u64, note: Option<String> },
    /// Nothing was written, and that is fine (e.g. the file would not get smaller).
    Skipped { index: usize, reason: String },
    Failed { index: usize, error: Error },
}

/// What processing one file produced.
pub enum Done {
    Wrote(PathBuf),
    /// Written, with a remark (e.g. the size asked for could not be reached).
    WroteBut(PathBuf, String),
    Skipped(String),
}

/// Processes `items` one after another. A file that fails is reported and the rest
/// still run.
pub fn run_batch<T>(
    items: &[T],
    input: impl Fn(&T) -> &Path,
    mut emit: impl FnMut(JobEvent),
    mut one: impl FnMut(&T) -> Result<Done>,
) {
    let size = |p: &Path| p.metadata().map_or(0, |m| m.len());
    for (index, item) in items.iter().enumerate() {
        emit(JobEvent::Started { index });
        let finished = |output: PathBuf, note| JobEvent::Finished {
            index,
            bytes_in: size(input(item)),
            bytes_out: size(&output),
            output,
            note,
        };
        emit(match one(item) {
            Ok(Done::Wrote(output)) => finished(output, None),
            Ok(Done::WroteBut(output, note)) => finished(output, Some(note)),
            Ok(Done::Skipped(reason)) => JobEvent::Skipped { index, reason },
            Err(error) => JobEvent::Failed { index, error },
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_failing_file_does_not_stop_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let inputs: Vec<PathBuf> = ["a", "b", "c", "d"].iter().map(|n| dir.path().join(n)).collect();
        for p in &inputs {
            fs::write(p, b"12345").unwrap();
        }
        let mut events = Vec::new();
        run_batch(
            &inputs,
            |p| p.as_path(),
            |e| events.push(serde_json::to_value(e).unwrap()),
            |p| match p.file_name().unwrap().to_str().unwrap() {
                "b" => Err(Error::NotAPdf(p.clone())),
                "c" => Ok(Done::Skipped("Already as small as it gets".into())),
                name => {
                    let out = dir.path().join(format!("{name}.out"));
                    fs::write(&out, b"123").unwrap();
                    Ok(Done::Wrote(out))
                }
            },
        );
        let kinds: Vec<_> = events.iter().map(|e| (e["type"].as_str().unwrap(), e["index"].as_u64().unwrap())).collect();
        assert_eq!(
            kinds,
            [("Started", 0), ("Finished", 0), ("Started", 1), ("Failed", 1), ("Started", 2), ("Skipped", 2), ("Started", 3), ("Finished", 3)]
        );
        assert_eq!(events[1]["bytes_in"], 5);
        assert_eq!(events[1]["bytes_out"], 3);
        assert_eq!(events[1]["output"], dir.path().join("a.out").to_str().unwrap());
        assert_eq!(events[3]["error"]["kind"], "NotAPdf");
        assert_eq!(events[5]["reason"], "Already as small as it gets");
    }
}
