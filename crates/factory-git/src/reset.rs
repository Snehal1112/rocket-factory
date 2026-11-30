use crate::error::Result;
use crate::repo::Repo;
use crate::stage::status_options;
use crate::worktree::Worktree;
use git2::build::CheckoutBuilder;
use git2::{Repository, ResetType, Status};
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;

impl Repo {
    /// Moves the job branch to `rev` and keeps the index and the files, so the work above `rev` stays staged.
    pub fn reset_soft(&self, wt: &Worktree, rev: &str) -> Result<()> {
        let inside = Repository::open(&wt.path)?;
        let target = inside.revparse_single(rev)?;
        inside.reset(&target, ResetType::Soft, None)?;
        Ok(())
    }

    /// Moves the job branch to `rev` and makes the index and the files match it.
    pub fn reset_hard(&self, wt: &Worktree, rev: &str) -> Result<()> {
        let inside = Repository::open(&wt.path)?;
        let target = inside.revparse_single(rev)?;
        inside.reset(&target, ResetType::Hard, None)?;
        Ok(())
    }

    /// Drops every change above HEAD, including untracked files. Ignored files stay.
    pub fn restore_to_head(&self, wt: &Worktree) -> Result<()> {
        self.reset_hard(wt, "HEAD")?;
        // A checkout that removes an untracked folder also drops its ignored files, so each file goes alone.
        let inside = Repository::open(&wt.path)?;
        for entry in inside.statuses(Some(&mut status_options()))?.iter() {
            if !entry.status().contains(Status::WT_NEW) {
                continue;
            }
            let path = wt.path.join(OsStr::from_bytes(entry.path_bytes()));
            // A nested repository is listed as one folder.
            if path.symlink_metadata()?.is_dir() {
                std::fs::remove_dir_all(&path)?;
            } else {
                std::fs::remove_file(&path)?;
            }
            // Removing a folder fails while it still holds a file, which ends the walk up.
            for dir in path.ancestors().skip(1).take_while(|d| *d != wt.path) {
                if std::fs::remove_dir(dir).is_err() {
                    break;
                }
            }
        }
        Ok(())
    }

    /// Makes the index and the files match the tree of `rev` and leaves the branch where it is.
    pub fn restore_tree(&self, wt: &Worktree, rev: &str) -> Result<()> {
        let inside = Repository::open(&wt.path)?;
        let commit = inside.revparse_single(rev)?.peel_to_commit()?;
        let mut opts = CheckoutBuilder::new();
        opts.force();
        inside.checkout_tree(commit.tree()?.as_object(), Some(&mut opts))?;
        Ok(())
    }
}
