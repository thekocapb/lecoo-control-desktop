//! The watcher's journal, `watcher.log`, always next to the program.

use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::PathBuf;

#[cfg(test)]
use std::path::Path;

use anyhow::Context;

use crate::win;

const FILE_NAME: &str = "watcher.log";
/// The journal is cut back once it grows past this size.
const TRIM_ABOVE_BYTES: usize = 256 * 1024;
/// How many of the newest lines survive the cut at most.
const KEEP_LINES: usize = 1000;

/// One text file the watcher writes its actions to.
#[derive(Debug, Clone)]
pub struct Journal {
    path: PathBuf,
}

impl Journal {
    /// A journal at the given path. The file is made on the first entry.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// The journal that lives in the same folder as the running program.
    pub fn next_to_program() -> Option<Self> {
        let program = std::env::current_exe().ok()?;
        Some(Self::new(program.parent()?.join(FILE_NAME)))
    }

    /// Where the journal is.
    #[cfg(test)]
    fn path(&self) -> &Path {
        &self.path
    }

    /// Appends one line with the local date and time in front of it.
    pub fn append(&self, message: &str) -> io::Result<()> {
        let bytes = fs::metadata(&self.path).map_or(0, |info| info.len());
        if bytes as usize > TRIM_ABOVE_BYTES {
            self.trim()?;
        }
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        file.write_all(format!("{} {message}\r\n", win::local_date_time()).as_bytes())
    }

    /// Cuts the journal down to its newest lines. What stays takes at most half the limit, so
    /// the next cut is not due right away.
    fn trim(&self) -> io::Result<()> {
        let mut kept = String::new();
        for line in newest_within(&self.lines()?, TRIM_ABOVE_BYTES / 2) {
            kept.push_str(line);
            kept.push_str("\r\n");
        }
        fs::write(&self.path, kept)
    }

    fn lines(&self) -> io::Result<Vec<String>> {
        let mut file = match fs::File::open(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        Ok(String::from_utf8_lossy(&bytes)
            .lines()
            .map(str::to_owned)
            .collect())
    }

    /// The newest `count` entries, oldest first. An empty journal gives an empty text.
    pub fn tail(&self, count: usize) -> anyhow::Result<String> {
        let lines = self
            .lines()
            .with_context(|| format!("не удалось прочитать журнал {}", self.path.display()))?;
        let from = lines.len().saturating_sub(count);
        Ok(lines[from..].join("\n"))
    }
}

/// The newest lines (oldest first) that together take at most `bytes`, and never more than
/// [`KEEP_LINES`]. The newest line is always kept.
fn newest_within(lines: &[String], bytes: usize) -> Vec<&str> {
    let mut used = 0;
    lines
        .iter()
        .rev()
        .take_while(|line| {
            let keep = used == 0 || used + line.len() + 2 <= bytes;
            used += line.len() + 2;
            keep
        })
        .take(KEEP_LINES)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A journal in a fresh temporary folder; the folder is removed with it.
    struct Scratch(PathBuf);

    impl Scratch {
        fn journal(name: &str) -> (Self, Journal) {
            let folder = std::env::temp_dir()
                .join(format!("lecco-journal-test-{name}-{}", std::process::id()));
            fs::create_dir_all(&folder).expect("temporary folder can be made");
            (Self(folder.clone()), Journal::new(folder.join(FILE_NAME)))
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn entries_get_a_timestamp_and_tail_keeps_the_newest() {
        let (_folder, journal) = Scratch::journal("tail");
        assert_eq!(journal.tail(10).expect("empty journal reads"), "");
        for number in 0..5 {
            journal
                .append(&format!("entry {number}"))
                .expect("entry is written");
        }
        let tail = journal.tail(3).expect("journal reads");
        let lines: Vec<&str> = tail.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].ends_with("entry 2"), "{tail}");
        assert!(
            lines[0].contains(' '),
            "the entry has a date and time in front: {tail}"
        );
        assert!(tail.ends_with("entry 4"));
        assert!(journal.path().is_file());
    }

    #[test]
    fn newest_lines_are_chosen_by_count_and_size() {
        let lines: Vec<String> = (0..10).map(|number| format!("{number}")).collect();
        assert_eq!(
            newest_within(&lines, 1000),
            ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"]
        );
        // "9" and "8" fit into 7 bytes (with their line ends), "7" does not.
        assert_eq!(newest_within(&lines, 7), ["8", "9"]);
        // The newest line is kept even when it is too long on its own.
        assert_eq!(newest_within(&lines, 1), ["9"]);
        assert_eq!(newest_within(&[], 100), Vec::<&str>::new());
    }

    #[test]
    fn a_long_journal_is_cut_back_and_stays_small() {
        let (_folder, journal) = Scratch::journal("trim");
        let filler = "x".repeat(900);
        for number in 0..400 {
            journal
                .append(&format!("{number} {filler}"))
                .expect("entry is written");
        }
        let bytes = fs::read_to_string(journal.path())
            .expect("journal reads")
            .len();
        // The journal may grow again after the cut, but never far past the limit.
        assert!(
            bytes <= TRIM_ABOVE_BYTES + 1000,
            "{bytes} bytes left after the cut"
        );
        let lines: Vec<String> = journal.lines().expect("journal reads");
        assert!(
            lines.len() < 400,
            "{} lines left after the cut",
            lines.len()
        );
        assert!(
            lines.last().is_some_and(|line| line.contains(" 399 ")),
            "{:?}",
            lines.last()
        );
    }
}
