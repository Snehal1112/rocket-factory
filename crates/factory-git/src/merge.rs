use crate::commits::write_commit;
use crate::error::Result;
use crate::repo::{short, Repo};
use crate::state::Preflight;
use git2::build::CheckoutBuilder;
use git2::{Commit, ErrorClass, ErrorCode, Repository, Signature};
use std::collections::BTreeSet;

/// What a merge did. Conflicts and refusals are values, not errors, so the
/// driver can park the job with a reason instead of crashing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeOutcome {
    /// A new commit: a two-parent merge commit for a sync, where it is the new job head, or
    /// the one-parent job commit of a squash on the base branch.
    /// `unsigned` is the reason it is unsigned when signing was on but failed.
    Merged {
        merge_sha: String,
        unsigned: Option<String>,
    },
    /// Nothing to merge, the target already contains the other side.
    UpToDate,
    /// The base branch has commits the head does not hold. Nothing was changed.
    BaseMoved,
    /// The merge conflicts. Nothing was changed on disk or in any ref.
    Conflict { paths: Vec<String> },
    /// A safety check failed. Nothing was changed.
    Refused { reason: String },
}

pub(crate) fn signature(repo: &Repository) -> Result<Signature<'static>> {
    match repo.signature() {
        Ok(sig) => Ok(sig),
        Err(_) => Ok(Signature::now("factory", "factory@localhost")?),
    }
}

/// Puts the working tree and index back on `ours` after a failed checkout.
fn restore(repo: &Repository, ours: &Commit<'_>) {
    let mut cb = CheckoutBuilder::new();
    cb.force();
    // Best effort. The original error is the one the caller sees.
    let _ = repo.checkout_tree(ours.as_object(), Some(&mut cb));
}

/// Checks `created` out without overwriting local files. A file in the way gives the refusal
/// to return. Any other error puts the checkout back on `ours` and is returned.
fn checkout_safe(
    repo: &Repository,
    created: &Commit<'_>,
    ours: &Commit<'_>,
) -> Result<Option<MergeOutcome>> {
    let mut cb = CheckoutBuilder::new();
    cb.safe();
    let Err(e) = repo.checkout_tree(created.as_object(), Some(&mut cb)) else {
        return Ok(None);
    };
    if e.code() == ErrorCode::Conflict || e.class() == ErrorClass::Checkout {
        return Ok(Some(MergeOutcome::Refused {
            reason: format!("local files would be overwritten: {}", e.message()),
        }));
    }
    restore(repo, ours);
    Err(e.into())
}

/// Merges `theirs` into `ours` and moves `branch_ref` to the result.
///
/// The merge is computed in memory and the commit is created without touching
/// any ref. Parents are verified, then a safe checkout updates the working
/// tree (it refuses to overwrite untracked or modified files), and only then
/// the branch ref moves. So every failure before the last step leaves the
/// branch where it was. `repo` must have `branch_ref` checked out.
pub(crate) fn commit_merge(
    repo: &Repository,
    branch_ref: &str,
    ours: &Commit<'_>,
    theirs: &Commit<'_>,
    message: &str,
) -> Result<MergeOutcome> {
    let mut index = repo.merge_commits(ours, theirs, None)?;
    if index.has_conflicts() {
        let mut paths = BTreeSet::new();
        for conflict in index.conflicts()? {
            let conflict = conflict?;
            for entry in [conflict.our, conflict.their, conflict.ancestor]
                .into_iter()
                .flatten()
            {
                paths.insert(String::from_utf8_lossy(&entry.path).into_owned());
            }
        }
        return Ok(MergeOutcome::Conflict {
            paths: paths.into_iter().collect(),
        });
    }
    let tree = repo.find_tree(index.write_tree_to(repo)?)?;
    let sig = signature(repo)?;
    let (new_id, unsigned) = write_commit(repo, None, &sig, message, &tree, &[ours, theirs])?;
    let created = repo.find_commit(new_id)?;
    let parents_ok = created.parent_count() == 2
        && created.parent_id(0)? == ours.id()
        && created.parent_id(1)? == theirs.id();
    if !parents_ok {
        return Ok(MergeOutcome::Refused {
            reason: "the merge commit has the wrong parents, nothing was changed".into(),
        });
    }

    if let Some(refused) = checkout_safe(repo, &created, ours)? {
        return Ok(refused);
    }
    let moved = repo
        .find_reference(branch_ref)
        .and_then(|mut r| r.set_target(new_id, "factory: merge").map(|_| ()));
    if let Err(e) = moved {
        restore(repo, ours);
        return Err(e.into());
    }
    Ok(MergeOutcome::Merged {
        merge_sha: new_id.to_string(),
        unsigned,
    })
}

impl Repo {
    /// Merges the reviewed head of `branch` into main with a no-ff merge commit.
    ///
    /// Refuses when the branch tip is not exactly `head_sha`, when main is not
    /// ready (see `preflight_main`) or when the head is already on main. Call
    /// `base_state` first and merge only on `Current`.
    pub fn merge_no_ff(&self, branch: &str, head_sha: &str, message: &str) -> Result<MergeOutcome> {
        let tip = self.tip(branch)?;
        let head = self.commit_of(head_sha)?;
        let head_id = head.id().to_string();
        if tip != head_id {
            return Ok(MergeOutcome::Refused {
                reason: format!(
                    "branch {branch} is at {} but the reviewed head is {}",
                    short(&tip),
                    short(&head_id)
                ),
            });
        }
        if let Preflight::Busy { reason, .. } = self.preflight_main()? {
            return Ok(MergeOutcome::Refused { reason });
        }
        let main = self.branch_commit(&self.base)?;
        if self.is_ancestor(&head_id, &main.id().to_string())? {
            return Ok(MergeOutcome::Refused {
                reason: format!("the head is already on {}", self.base),
            });
        }
        let branch_ref = format!("refs/heads/{}", self.base);
        commit_merge(&self.inner, &branch_ref, &main, &head, message)
    }

    /// Lands the reviewed head of `branch` on the base branch as one commit with the same files.
    ///
    /// The commit has the old base tip as its only parent and the tree of the head. Refuses
    /// when the branch tip is not exactly `head_sha` or when main is not ready (see
    /// `preflight_main`). Returns `BaseMoved` when the base tip is not on the head, and
    /// `UpToDate` when the base tip already has the files of the head. The two refs of
    /// `record_landed` are written before the base branch moves, so a crash in between
    /// leaves a ref that is not on the base branch and counts for nothing.
    pub fn merge_squash(
        &self,
        branch: &str,
        head_sha: &str,
        message: &str,
    ) -> Result<MergeOutcome> {
        let tip = self.tip(branch)?;
        let head = self.commit_of(head_sha)?;
        let head_id = head.id().to_string();
        if tip != head_id {
            return Ok(MergeOutcome::Refused {
                reason: format!(
                    "branch {branch} is at {} but the reviewed head is {}",
                    short(&tip),
                    short(&head_id)
                ),
            });
        }
        if let Preflight::Busy { reason, .. } = self.preflight_main()? {
            return Ok(MergeOutcome::Refused { reason });
        }
        let main = self.branch_commit(&self.base)?;
        let main_id = main.id().to_string();
        if !self.is_ancestor(&main_id, &head_id)? {
            return Ok(MergeOutcome::BaseMoved);
        }
        if main.tree_id() == head.tree_id() {
            self.record_landed(branch, &head_id, &main_id)?;
            return Ok(MergeOutcome::UpToDate);
        }
        let tree = head.tree()?;
        let sig = signature(&self.inner)?;
        let (new_id, unsigned) = write_commit(&self.inner, None, &sig, message, &tree, &[&main])?;
        let created = self.inner.find_commit(new_id)?;
        if created.parent_count() != 1
            || created.parent_id(0)? != main.id()
            || created.tree_id() != head.tree_id()
        {
            return Ok(MergeOutcome::Refused {
                reason: "the job commit has the wrong parent or tree, nothing was changed".into(),
            });
        }
        self.record_landed(branch, &head_id, &new_id.to_string())?;

        if let Some(refused) = checkout_safe(&self.inner, &created, &main)? {
            return Ok(refused);
        }
        let branch_ref = format!("refs/heads/{}", self.base);
        if !move_base(&self.inner, &branch_ref, &main, &created)? {
            return Ok(MergeOutcome::BaseMoved);
        }
        Ok(MergeOutcome::Merged {
            merge_sha: new_id.to_string(),
            unsigned,
        })
    }
}

/// Moves `branch_ref` from `ours` to `new`. False when the ref moved meanwhile, and then the
/// checkout is put on the current tip. The caller has `new` checked out.
fn move_base(
    repo: &Repository,
    branch_ref: &str,
    ours: &Commit<'_>,
    new: &Commit<'_>,
) -> Result<bool> {
    match repo.reference_matching(branch_ref, new.id(), true, ours.id(), "factory: merge") {
        Ok(_) => Ok(true),
        Err(e) if e.code() == ErrorCode::Modified => {
            let current = repo.find_reference(branch_ref)?.peel_to_commit()?;
            restore(repo, &current);
            Ok(false)
        }
        Err(e) => {
            restore(repo, ours);
            Err(e.into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit_on_main(repo: &Repository, file: &str, parent: &Commit<'_>) -> git2::Oid {
        let sig = Signature::now("t", "t@t").expect("sig");
        std::fs::write(repo.workdir().expect("workdir").join(file), "x\n").expect("write");
        let mut index = repo.index().expect("index");
        index.add_path(std::path::Path::new(file)).expect("add");
        let tree = repo
            .find_tree(index.write_tree().expect("tree"))
            .expect("find tree");
        repo.commit(Some("refs/heads/main"), &sig, &sig, file, &tree, &[parent])
            .expect("commit")
    }

    #[test]
    fn a_commit_in_the_window_is_kept() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let repo = Repository::init(dir.path()).expect("init");
        repo.config()
            .expect("config")
            .set_bool("commit.gpgsign", false)
            .expect("gpgsign");
        repo.set_head("refs/heads/main").expect("head");
        let sig = Signature::now("t", "t@t").expect("sig");
        let empty = repo
            .find_tree(repo.treebuilder(None).expect("tb").write().expect("write"))
            .expect("tree");
        let ours = repo
            .commit(Some("refs/heads/main"), &sig, &sig, "ours", &empty, &[])
            .expect("ours");
        let ours = repo.find_commit(ours).expect("ours commit");
        // The commit object of the job, with no ref on it.
        let blob = repo.blob(b"j\n").expect("blob");
        let mut tb = repo.treebuilder(Some(&empty)).expect("tb");
        tb.insert("job.txt", blob, 0o100644).expect("insert");
        let job_tree = repo.find_tree(tb.write().expect("write")).expect("tree");
        let new = repo
            .commit(None, &sig, &sig, "job", &job_tree, &[&ours])
            .expect("new");
        let new = repo.find_commit(new).expect("new commit");
        let theirs = commit_on_main(&repo, "person.txt", &ours);
        let mut cb = CheckoutBuilder::new();
        cb.force();
        repo.checkout_tree(new.as_object(), Some(&mut cb))
            .expect("checkout");

        let moved = move_base(&repo, "refs/heads/main", &ours, &new).expect("move");

        assert!(!moved);
        let tip = repo.find_reference("refs/heads/main").expect("main");
        assert_eq!(tip.target(), Some(theirs));
        assert!(dir.path().join("person.txt").is_file());
        assert!(!dir.path().join("job.txt").exists());
        assert!(repo.statuses(None).expect("statuses").is_empty());
    }
}
