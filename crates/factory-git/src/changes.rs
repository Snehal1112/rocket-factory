use crate::error::{GitError, Result};
use crate::repo::Repo;
use git2::{Delta, DiffFindOptions, Patch};

/// How a file changed between two commits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileStatus {
    Added,
    Modified,
    Deleted,
    Renamed,
}

/// One changed file with its line counts and a capped patch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    pub path: String,
    /// The old path, only for a rename.
    pub old_path: Option<String>,
    pub status: FileStatus,
    pub added: usize,
    pub removed: usize,
    pub binary: bool,
    /// The hunks only, from the first `@@` line. Empty for a binary file.
    pub patch: String,
    /// True when the patch was cut or left out to stay inside the limits.
    pub cut: bool,
}

/// The size limits of `file_changes`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChangeLimits {
    /// The most patch bytes of one file.
    pub file_bytes: usize,
    /// The most patch bytes of all files together.
    pub total_bytes: usize,
    /// The most files listed.
    pub files: usize,
}

/// The changed files of two commits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changes {
    pub files: Vec<FileChange>,
    /// Files past `ChangeLimits::files` that are not listed.
    pub omitted: usize,
}

impl Repo {
    /// The changed files between two commits in diff order, with renames found and the patches
    /// capped by `limits`. A byte that is not UTF-8 is replaced.
    pub fn file_changes(&self, base: &str, head: &str, limits: &ChangeLimits) -> Result<Changes> {
        let mut diff = self.tree_diff(base, head)?;
        let mut find = DiffFindOptions::new();
        find.renames(true);
        diff.find_similar(Some(&mut find))?;
        let count = diff.deltas().len();
        let listed = count.min(limits.files);
        let mut files = Vec::with_capacity(listed);
        let mut left = limits.total_bytes;
        for idx in 0..listed {
            let file = file_change(&diff, idx, limits.file_bytes.min(left))?;
            left = left.saturating_sub(file.patch.len());
            files.push(file);
        }
        Ok(Changes {
            files,
            omitted: count - listed,
        })
    }

    /// The whole message of the commit `rev` names. A byte that is not UTF-8 is replaced.
    pub fn commit_message(&self, rev: &str) -> Result<String> {
        let commit = self.commit_of(rev)?;
        Ok(String::from_utf8_lossy(commit.message_bytes()).into_owned())
    }
}

/// The change of delta `idx`, with a patch of at most `room` bytes.
fn file_change(diff: &git2::Diff<'_>, idx: usize, room: usize) -> Result<FileChange> {
    let delta = diff
        .get_delta(idx)
        .ok_or_else(|| GitError::NotFound(format!("diff entry {idx}")))?;
    let status = match delta.status() {
        Delta::Added => FileStatus::Added,
        Delta::Deleted => FileStatus::Deleted,
        Delta::Renamed => FileStatus::Renamed,
        _ => FileStatus::Modified,
    };
    let name = |file: git2::DiffFile<'_>| {
        file.path()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    // A deleted file has no new path.
    let path = match status {
        FileStatus::Deleted => name(delta.old_file()),
        _ => name(delta.new_file()),
    };
    let old_path = (status == FileStatus::Renamed).then(|| name(delta.old_file()));
    let mut change = FileChange {
        path,
        old_path,
        status,
        added: 0,
        removed: 0,
        binary: false,
        patch: String::new(),
        cut: false,
    };
    // Libgit2 has no patch for a delta without content, such as a mode-only change.
    if let Some(mut patch) = Patch::from_diff(diff, idx)? {
        (_, change.added, change.removed) = patch.line_stats()?;
        change.binary = patch.delta().flags().is_binary();
        if !change.binary && room == 0 {
            // No room is left, so skip building a patch that would be thrown away.
            change.cut = patch.num_hunks() > 0;
        } else if !change.binary {
            let buf = patch.to_buf()?;
            let text = String::from_utf8_lossy(&buf);
            (change.patch, change.cut) = cap(hunks_of(&text), room);
        }
    }
    Ok(change)
}

/// The text from the first `@@` line on, or nothing when the patch has no hunk.
fn hunks_of(patch: &str) -> &str {
    patch.find("\n@@ ").map_or("", |at| &patch[at + 1..])
}

/// `text` cut at the last line end within `room` bytes, and whether it was cut.
fn cap(text: &str, room: usize) -> (String, bool) {
    if text.len() <= room {
        return (text.to_string(), false);
    }
    // A cut at a newline is always on a char boundary.
    let end = text.as_bytes()[..room]
        .iter()
        .rposition(|b| *b == b'\n')
        .map_or(0, |at| at + 1);
    (text[..end].to_string(), true)
}
