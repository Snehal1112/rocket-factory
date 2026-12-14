//! The files an intake pass leaves in the intake folder: the claim file and the reason files.

use std::io::Write;
use std::path::{Path, PathBuf};

use factory_core::{normalize_id, write_atomic, Layout};
use serde::{Deserialize, Serialize};

use crate::WorkKey;

/// The claim file of one item folder.
const CLAIM_FILE: &str = "claim.json";

/// What `claim.json` holds. `item` is `WorkKey::dir_name()`.
#[derive(Serialize, Deserialize)]
struct ClaimFile {
    item: String,
    jobs: Vec<String>,
}

/// An item a pass took and has not settled yet.
#[derive(Debug, PartialEq)]
pub(crate) struct Claim {
    pub key: WorkKey,
    pub jobs: Vec<String>,
}

fn claim_path(layout: &Layout, key: &WorkKey) -> PathBuf {
    layout.intake_item_dir(&key.dir_name()).join(CLAIM_FILE)
}

/// Writes the claim file of `key`, with the jobs it has so far.
pub(crate) fn write_claim(layout: &Layout, key: &WorkKey, jobs: &[String]) -> std::io::Result<()> {
    let path = claim_path(layout, key);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let file = ClaimFile {
        item: key.dir_name(),
        jobs: jobs.to_vec(),
    };
    write_atomic(&path, &serde_json::to_vec_pretty(&file)?)
        .map_err(|e| std::io::Error::other(e.to_string()))
}

/// Deletes the claim file of `key`. A missing file is fine.
pub(crate) fn drop_claim(layout: &Layout, key: &WorkKey) -> std::io::Result<()> {
    remove_if_present(&claim_path(layout, key))
}

/// Deletes a file. A missing one is fine.
fn remove_if_present(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Reads one claim file. The item must name the folder the file is in.
fn read_claim(path: &Path, folder: &str) -> Result<Claim, String> {
    let file: ClaimFile = serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let key = WorkKey::from_dir_name(&file.item)
        .filter(|_| file.item == folder)
        .ok_or_else(|| format!("the item {:?} does not match its folder", file.item))?;
    // A job id reaches a public comment, so only a plain numeric id is kept.
    let jobs = file
        .jobs
        .into_iter()
        .filter(|id| normalize_id(id).is_ok())
        .collect();
    Ok(Claim { key, jobs })
}

/// Every readable claim, sorted by folder name. One that cannot be read is logged and left alone.
pub(crate) fn read_claims(layout: &Layout) -> Vec<Claim> {
    let Ok(entries) = std::fs::read_dir(layout.intake_dir()) else {
        return Vec::new();
    };
    let mut folders: Vec<(String, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|e| Some((e.file_name().into_string().ok()?, e.path().join(CLAIM_FILE))))
        .filter(|(_, path)| path.exists())
        .collect();
    folders.sort();
    folders
        .into_iter()
        .filter_map(|(folder, path)| match read_claim(&path, &folder) {
            Ok(claim) => Some(claim),
            Err(msg) => {
                tracing::warn!(event = "intake.claim", file = %path.display(), msg);
                None
            }
        })
        .collect()
}

/// The list of lines the last pass skipped, in the intake folder.
const SKIPPED_FILE: &str = "skipped.json";
/// The time of the label event an edited issue was told about, in the item folder.
const TOLD_FILE: &str = "edit-told.json";

/// What `edit-told.json` holds.
#[derive(Serialize, Deserialize)]
struct ToldFile {
    label_at: String,
}

/// Replaces the list of skipped lines. An empty list creates no file, and replaces one that exists.
pub(crate) fn write_skipped(layout: &Layout, lines: &[String]) -> std::io::Result<()> {
    let path = layout.intake_dir().join(SKIPPED_FILE);
    if lines.is_empty() && !path.exists() {
        return Ok(());
    }
    std::fs::create_dir_all(layout.intake_dir())?;
    write_atomic(&path, &serde_json::to_vec_pretty(lines)?)
        .map_err(|e| std::io::Error::other(e.to_string()))
}

/// The lines the last pass skipped. Empty when the file is missing or broken.
pub fn read_skipped(layout: &Layout) -> Vec<String> {
    std::fs::read(layout.intake_dir().join(SKIPPED_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn told_path(layout: &Layout, key: &WorkKey) -> PathBuf {
    layout.intake_item_dir(&key.dir_name()).join(TOLD_FILE)
}

/// The label event time the item was last told about, or `None` when it never was.
pub(crate) fn told_at(layout: &Layout, key: &WorkKey) -> Option<String> {
    let bytes = std::fs::read(told_path(layout, key)).ok()?;
    serde_json::from_slice::<ToldFile>(&bytes)
        .ok()
        .map(|f| f.label_at)
}

/// Records that the item is told about the label event at `label_at`.
pub(crate) fn set_told(layout: &Layout, key: &WorkKey, label_at: &str) -> std::io::Result<()> {
    let path = told_path(layout, key);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let file = ToldFile {
        label_at: label_at.to_string(),
    };
    write_atomic(&path, &serde_json::to_vec_pretty(&file)?)
        .map_err(|e| std::io::Error::other(e.to_string()))
}

/// Deletes the told file of `key`. A missing file is fine.
pub(crate) fn clear_told(layout: &Layout, key: &WorkKey) -> std::io::Result<()> {
    remove_if_present(&told_path(layout, key))
}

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

    fn layout(dir: &Path) -> Layout {
        Layout::in_repo(dir)
    }

    #[test]
    fn a_claim_round_trips_and_drops() {
        let dir = tempfile::tempdir().expect("dir");
        let layout = layout(dir.path());
        let key = WorkKey::Issue(7);
        write_claim(&layout, &key, &[]).expect("write");
        write_claim(&layout, &key, &["001".to_string(), "002".to_string()]).expect("again");
        assert_eq!(
            read_claims(&layout),
            vec![Claim {
                key: key.clone(),
                jobs: vec!["001".to_string(), "002".to_string()]
            }]
        );
        drop_claim(&layout, &key).expect("drop");
        assert!(read_claims(&layout).is_empty());
        drop_claim(&layout, &key).expect("a second drop");
    }

    #[test]
    fn a_claim_keeps_only_plain_job_ids() {
        let dir = tempfile::tempdir().expect("dir");
        let layout = layout(dir.path());
        let path = layout.intake_item_dir("7").join(CLAIM_FILE);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        let text = r#"{"item": "7", "jobs": ["001", "see /etc/passwd", "", "12x", "1002"]}"#;
        std::fs::write(&path, text).expect("write");
        let claims = read_claims(&layout);
        assert_eq!(claims.len(), 1);
        assert_eq!(claims[0].jobs, vec!["001".to_string(), "1002".to_string()]);
    }

    #[test]
    fn a_broken_claim_is_not_read() {
        let dir = tempfile::tempdir().expect("dir");
        let layout = layout(dir.path());
        let broken = layout.intake_item_dir("7").join(CLAIM_FILE);
        let moved = layout.intake_item_dir("8").join(CLAIM_FILE);
        for (path, text) in [(&broken, "{"), (&moved, r#"{"item": "7", "jobs": []}"#)] {
            std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            std::fs::write(path, text).expect("write");
        }
        assert!(read_claims(&layout).is_empty());
        assert!(broken.exists() && moved.exists());
    }

    #[test]
    fn skipped_lines_round_trip_and_are_replaced() {
        let dir = tempfile::tempdir().expect("dir");
        let layout = layout(dir.path());
        assert!(read_skipped(&layout).is_empty());
        write_skipped(&layout, &[]).expect("empty");
        assert!(!layout.intake_dir().join(SKIPPED_FILE).exists());
        let lines = vec!["skipped #7: x".to_string()];
        write_skipped(&layout, &lines).expect("write");
        assert_eq!(read_skipped(&layout), lines);
        write_skipped(&layout, &[]).expect("replace");
        assert!(read_skipped(&layout).is_empty());
        std::fs::write(layout.intake_dir().join(SKIPPED_FILE), "{").expect("break");
        assert!(read_skipped(&layout).is_empty());
    }

    #[test]
    fn a_told_file_round_trips_and_clears() {
        let dir = tempfile::tempdir().expect("dir");
        let layout = layout(dir.path());
        let key = WorkKey::Issue(7);
        assert_eq!(told_at(&layout, &key), None);
        set_told(&layout, &key, "2026-12-01T00:00:00Z").expect("set");
        assert_eq!(
            told_at(&layout, &key).as_deref(),
            Some("2026-12-01T00:00:00Z")
        );
        clear_told(&layout, &key).expect("clear");
        assert_eq!(told_at(&layout, &key), None);
        clear_told(&layout, &key).expect("a second clear");
    }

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
