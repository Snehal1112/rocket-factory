//! The files an intake pass leaves in the intake folder: here the reason files.

use std::io::Write;
use std::path::{Path, PathBuf};

/// How many reason files of one item are kept.
const KEEP_REASONS: usize = 20;
/// The longest detail text, in characters.
const DETAIL_CHARS: usize = 2000;

/// Writes one reason file and returns its path. A name that exists moves the seconds up by one.
/// Keeps the newest 20 files of the folder.
pub(crate) fn write_reason(
    dir: &Path,
    secs: u64,
    code: &str,
    text: &str,
) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let mut secs = secs;
    let path = loop {
        let path = dir.join(format!("{secs}-{code}.md"));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                file.write_all(text.as_bytes())?;
                break path;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => secs += 1,
            Err(e) => return Err(e),
        }
    };
    if let Err(e) = prune(dir) {
        tracing::warn!(event = "intake.reason", msg = %e);
    }
    Ok(path)
}

/// Removes all but the newest reason files. Files that are not `<seconds>-<code>.md` stay.
fn prune(dir: &Path) -> std::io::Result<()> {
    let mut files: Vec<(u64, PathBuf)> = std::fs::read_dir(dir)?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name();
            let (secs, _) = name.to_str()?.strip_suffix(".md")?.split_once('-')?;
            Some((secs.parse().ok()?, entry.path()))
        })
        .collect();
    if files.len() <= KEEP_REASONS {
        return Ok(());
    }
    files.sort();
    let extra = files.len() - KEEP_REASONS;
    for (_, path) in files.into_iter().take(extra) {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

/// The text as a person may see it. It keeps `\n`, printable ASCII (`' '..='~'`) and non-ASCII characters
/// that are alphanumeric. Every other character becomes a space. Trimmed, then cut at 2000 characters.
pub(crate) fn clean_detail(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .map(|c| {
            if c == '\n' || (' '..='~').contains(&c) || (!c.is_ascii() && c.is_alphanumeric()) {
                c
            } else {
                ' '
            }
        })
        .collect();
    cleaned.trim().chars().take(DETAIL_CHARS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reason_file_is_never_overwritten() {
        let dir = tempfile::tempdir().expect("dir");
        let first = write_reason(dir.path(), 100, "too-big", "one").expect("first");
        let second = write_reason(dir.path(), 100, "too-big", "two").expect("second");
        assert_eq!(first, dir.path().join("100-too-big.md"));
        assert_eq!(second, dir.path().join("101-too-big.md"));
        assert_eq!(std::fs::read_to_string(first).expect("read"), "one");
    }

    #[test]
    fn detail_drops_control_characters() {
        assert_eq!(
            clean_detail("a\u{1b}[31mb\r\nc\u{202e}d\u{7}"),
            "a [31mb \nc d"
        );
        // Hidden characters and other line breaks are not on the list of kept ones.
        for c in [
            '\u{ad}',
            '\u{180e}',
            '\u{85}',
            '\u{2028}',
            '\u{fff9}',
            '\u{e0041}',
        ] {
            assert_eq!(clean_detail(&format!("a{c}b")), "a b", "{c:?}");
        }
        assert_eq!(clean_detail("caf\u{e9} \u{65e5}"), "caf\u{e9} \u{65e5}");
        assert_eq!(clean_detail(&"x".repeat(2500)).chars().count(), 2000);
    }

    fn twenty_two(dir: &Path) {
        for secs in 98..120 {
            write_reason(dir, secs, "x", "text").expect("write");
        }
    }

    #[test]
    fn the_newest_twenty_reasons_are_kept() {
        let dir = tempfile::tempdir().expect("dir");
        twenty_two(dir.path());
        let count = std::fs::read_dir(dir.path()).expect("read").count();
        assert_eq!(count, 20);
        assert!(!dir.path().join("98-x.md").exists());
        assert!(!dir.path().join("99-x.md").exists());
        assert!(dir.path().join("100-x.md").exists());
    }

    #[test]
    fn the_prune_leaves_other_files_alone() {
        let dir = tempfile::tempdir().expect("dir");
        std::fs::write(dir.path().join("notes.txt"), "keep").expect("notes");
        twenty_two(dir.path());
        assert!(dir.path().join("notes.txt").exists());
    }
}
