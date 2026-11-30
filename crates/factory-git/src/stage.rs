use crate::error::Result;
use crate::repo::Repo;
use crate::worktree::Worktree;
use git2::{ErrorCode, IndexAddOption, Repository, Status, StatusOptions};

/// Options that see untracked files (but not ignored ones), like `git status`.
pub(crate) fn status_options() -> StatusOptions {
    let mut opts = StatusOptions::new();
    opts.include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_ignored(false);
    opts
}

/// Label and path of every staged change, sorted by path.
pub(crate) fn staged_entries(inside: &Repository) -> Result<Vec<(&'static str, String)>> {
    let mut entries = Vec::new();
    for entry in inside.statuses(Some(&mut status_options()))?.iter() {
        let status = entry.status();
        let label = if status.contains(Status::INDEX_NEW) {
            "new file:"
        } else if status.contains(Status::INDEX_DELETED) {
            "deleted:"
        } else if status.contains(Status::INDEX_RENAMED) {
            "renamed:"
        } else if status.contains(Status::INDEX_TYPECHANGE) {
            "typechange:"
        } else if status.contains(Status::INDEX_MODIFIED) {
            "modified:"
        } else {
            continue;
        };
        if let Some(path) = entry.path() {
            entries.push((label, path.to_string()));
        }
    }
    entries.sort_by(|a, b| a.1.cmp(&b.1));
    Ok(entries)
}

impl Repo {
    /// Stages every change in the job worktree that is not ignored: new, modified
    /// and deleted files. Returns the sorted staged paths. The worktree belongs to
    /// one job and one implementer, so every change belongs to the current task.
    pub fn stage_all(&self, wt: &Worktree) -> Result<Vec<String>> {
        let inside = Repository::open(&wt.path)?;
        let mut index = inside.index()?;
        index.add_all(["*"], IndexAddOption::DEFAULT, None)?;
        index.update_all(["*"], None)?;
        index.write()?;
        Ok(staged_entries(&inside)?
            .into_iter()
            .map(|(_, path)| path)
            .collect())
    }

    /// True when the tree written from the worktree's index has the same id as the
    /// tree of `rev`. It writes tree objects but never changes the index or the files.
    pub fn staged_tree_is(&self, wt: &Worktree, rev: &str) -> Result<bool> {
        let inside = Repository::open(&wt.path)?;
        let staged = inside.index()?.write_tree()?;
        let tree = inside.revparse_single(rev)?.peel_to_tree()?.id();
        Ok(staged == tree)
    }

    /// True when the worktree has no staged, unstaged or untracked (not ignored)
    /// changes.
    pub fn worktree_is_clean(&self, wt: &Worktree) -> Result<bool> {
        let inside = Repository::open(&wt.path)?;
        let clean = inside.statuses(Some(&mut status_options()))?.is_empty();
        Ok(clean)
    }

    /// The sorted paths with staged, unstaged or untracked (not ignored) changes.
    pub fn dirty_paths(&self, wt: &Worktree) -> Result<Vec<String>> {
        let inside = Repository::open(&wt.path)?;
        let mut paths: Vec<String> = inside
            .statuses(Some(&mut status_options()))?
            .iter()
            .map(|entry| String::from_utf8_lossy(entry.path_bytes()).into_owned())
            .collect();
        paths.sort();
        Ok(paths)
    }

    /// True when HEAD of the job worktree is on the job branch. A detached HEAD, another
    /// branch, or an unborn HEAD gives false.
    pub fn head_is_on_branch(&self, wt: &Worktree) -> Result<bool> {
        let inside = Repository::open(&wt.path)?;
        let on_branch = match inside.head() {
            Ok(head) => head.is_branch() && head.shorthand() == Some(wt.branch.as_str()),
            Err(e) if e.code() == ErrorCode::UnbornBranch || e.code() == ErrorCode::NotFound => {
                false
            }
            Err(e) => return Err(e.into()),
        };
        Ok(on_branch)
    }

    /// The full sha HEAD of the job worktree points at, whether or not it is on a branch.
    pub fn head_sha(&self, wt: &Worktree) -> Result<String> {
        let inside = Repository::open(&wt.path)?;
        let id = inside.head()?.peel_to_commit()?.id();
        Ok(id.to_string())
    }
}
