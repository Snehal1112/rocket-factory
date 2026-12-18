use crate::commits::write_commit;
use crate::error::Result;
use crate::repo::{short, Repo};
use crate::state::Preflight;
use git2::build::CheckoutBuilder;
use git2::{Commit, ErrorClass, ErrorCode, ObjectType, Oid, Repository, Signature};
use std::collections::BTreeSet;
use std::sync::atomic::Ordering;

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
    /// A squash found the base tip already holding the files of the head. No commit was added,
    /// and the landed refs point to `base_sha`, the tip the squash compared.
    AlreadyLanded { base_sha: String },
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
    /// Lands the reviewed head of `branch` on the base branch as one commit with the same files.
    ///
    /// The commit has the old base tip as its only parent and the tree of the head. Refuses
    /// when the branch tip is not exactly `head_sha` or when main is not ready (see
    /// `preflight_main`). Returns `BaseMoved` when the base tip is not on the head, and
    /// `AlreadyLanded` when the base tip already has the files of the head. The two refs of
    /// `record_landed` are written before the base branch moves, so a crash in between
    /// leaves a ref that is not on the base branch and counts for nothing.
    pub fn merge_squash(
        &self,
        branch: &str,
        head_sha: &str,
        message: &str,
    ) -> Result<MergeOutcome> {
        if self.fail_next_squash.swap(false, Ordering::SeqCst) {
            return Ok(MergeOutcome::BaseMoved);
        }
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
            return Ok(MergeOutcome::AlreadyLanded { base_sha: main_id });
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
        match move_base(&self.inner, &branch_ref, &main, &created)? {
            BaseMove::Moved => Ok(MergeOutcome::Merged {
                merge_sha: new_id.to_string(),
                unsigned,
            }),
            BaseMove::RefMoved => Ok(MergeOutcome::BaseMoved),
            BaseMove::Refused(reason) => Ok(MergeOutcome::Refused { reason }),
        }
    }
}

/// What `move_base` did with the base branch ref.
#[derive(Debug)]
enum BaseMove {
    /// The ref moved from `ours` to `new`.
    Moved,
    /// The ref moved meanwhile and the checkout was put on the current tip.
    RefMoved,
    /// The ref moved meanwhile and tracked files have edits. Nothing was touched.
    Refused(String),
}

/// The most edited files a refusal names.
const MAX_NAMED_EDITS: usize = 10;

/// The tracked files of the working directory that differ from `new` and also from `current`,
/// sorted. A file equal to `current` is the other person's own commit, not an edit.
fn tracked_edits(repo: &Repository, new: &Commit<'_>, current: &Commit<'_>) -> Result<Vec<String>> {
    let Some(workdir) = repo.workdir() else {
        return Ok(Vec::new());
    };
    let diff = repo.diff_tree_to_workdir(Some(&new.tree()?), None)?;
    let current_tree = current.tree()?;
    let mut edits = BTreeSet::new();
    for delta in diff.deltas() {
        let Some(path) = delta.new_file().path().or_else(|| delta.old_file().path()) else {
            continue;
        };
        let in_tip = current_tree.get_path(path).ok().map(|entry| entry.id());
        let on_disk = Oid::hash_file(ObjectType::Blob, workdir.join(path)).ok();
        if in_tip != on_disk {
            edits.insert(path.to_string_lossy().into_owned());
        }
    }
    Ok(edits.into_iter().collect())
}

/// Moves `branch_ref` from `ours` to `new`. When the ref moved meanwhile, the checkout is put on
/// the current tip, unless a tracked file has edits that this would overwrite. The caller has
/// `new` checked out.
fn move_base(
    repo: &Repository,
    branch_ref: &str,
    ours: &Commit<'_>,
    new: &Commit<'_>,
) -> Result<BaseMove> {
    match repo.reference_matching(branch_ref, new.id(), true, ours.id(), "factory: merge") {
        Ok(_) => Ok(BaseMove::Moved),
        Err(e) if e.code() == ErrorCode::Modified => {
            let current = repo.find_reference(branch_ref)?.peel_to_commit()?;
            let edits = tracked_edits(repo, new, &current)?;
            if edits.is_empty() {
                restore(repo, &current);
                return Ok(BaseMove::RefMoved);
            }
            let mut names = edits
                .iter()
                .take(MAX_NAMED_EDITS)
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(", ");
            if edits.len() > MAX_NAMED_EDITS {
                names.push_str(&format!(" and {} more", edits.len() - MAX_NAMED_EDITS));
            }
            Ok(BaseMove::Refused(format!(
                "main moved during the merge and these tracked files have edits: {names}; \
                 check them with git status, then retry the job"
            )))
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

    /// Commits `file` with `content` on main through the checkout: workdir, index, then commit.
    fn commit_file(repo: &Repository, file: &str, content: &str, parent: &Commit<'_>) -> Oid {
        let sig = Signature::now("t", "t@t").expect("sig");
        std::fs::write(repo.workdir().expect("workdir").join(file), content).expect("write");
        let mut index = repo.index().expect("index");
        index.add_path(std::path::Path::new(file)).expect("add");
        let tree = repo
            .find_tree(index.write_tree().expect("tree"))
            .expect("find tree");
        repo.commit(Some("refs/heads/main"), &sig, &sig, file, &tree, &[parent])
            .expect("commit")
    }

    fn commit_on_main(repo: &Repository, file: &str, parent: &Commit<'_>) -> Oid {
        commit_file(repo, file, "x\n", parent)
    }

    fn force_checkout(repo: &Repository, commit: &Commit<'_>) {
        let mut cb = CheckoutBuilder::new();
        cb.force();
        repo.checkout_tree(commit.as_object(), Some(&mut cb))
            .expect("checkout");
    }

    /// A repo on main whose first commit tracks `files`. The job commit keeps them and adds
    /// `job.txt`. Nothing of the job is checked out yet.
    fn window(files: &[&str]) -> (tempfile::TempDir, Repository, Oid, Oid) {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let repo = Repository::init(dir.path()).expect("init");
        repo.config()
            .expect("config")
            .set_bool("commit.gpgsign", false)
            .expect("gpgsign");
        repo.set_head("refs/heads/main").expect("head");
        let sig = Signature::now("t", "t@t").expect("sig");
        let (ours, new) = {
            let blob = repo.blob(b"k\n").expect("blob");
            let mut tb = repo.treebuilder(None).expect("tb");
            for file in files {
                tb.insert(file, blob, 0o100644).expect("insert");
            }
            let base_tree = repo.find_tree(tb.write().expect("write")).expect("tree");
            let ours = repo
                .commit(Some("refs/heads/main"), &sig, &sig, "ours", &base_tree, &[])
                .expect("ours");
            let ours_commit = repo.find_commit(ours).expect("ours commit");
            force_checkout(&repo, &ours_commit);
            // The commit object of the job, with no ref on it.
            let job_blob = repo.blob(b"j\n").expect("blob");
            let mut tb = repo.treebuilder(Some(&base_tree)).expect("tb");
            tb.insert("job.txt", job_blob, 0o100644).expect("insert");
            let job_tree = repo.find_tree(tb.write().expect("write")).expect("tree");
            let new = repo
                .commit(None, &sig, &sig, "job", &job_tree, &[&ours_commit])
                .expect("new");
            (ours, new)
        };
        (dir, repo, ours, new)
    }

    #[test]
    fn a_commit_in_the_window_is_kept() {
        let (dir, repo, ours, new) = window(&[]);
        let ours = repo.find_commit(ours).expect("ours commit");
        let new = repo.find_commit(new).expect("new commit");
        let theirs = commit_on_main(&repo, "person.txt", &ours);
        force_checkout(&repo, &new);

        let moved = move_base(&repo, "refs/heads/main", &ours, &new).expect("move");

        assert!(matches!(moved, BaseMove::RefMoved));
        let tip = repo.find_reference("refs/heads/main").expect("main");
        assert_eq!(tip.target(), Some(theirs));
        assert!(dir.path().join("person.txt").is_file());
        assert!(!dir.path().join("job.txt").exists());
        assert!(repo.statuses(None).expect("statuses").is_empty());
    }

    /// Runs `move_base` after another commit landed and `edit` changed the working directory.
    fn move_after_edit(files: &[&str], edit: impl FnOnce(&std::path::Path)) -> BaseMove {
        let (dir, repo, ours, new) = window(files);
        let ours = repo.find_commit(ours).expect("ours commit");
        let new = repo.find_commit(new).expect("new commit");
        commit_on_main(&repo, "person.txt", &ours);
        force_checkout(&repo, &new);
        edit(dir.path());
        move_base(&repo, "refs/heads/main", &ours, &new).expect("move")
    }

    #[test]
    fn an_edit_made_in_the_window_is_not_overwritten() {
        let (dir, repo, ours, new) = window(&["keep.txt"]);
        let ours = repo.find_commit(ours).expect("ours commit");
        let new = repo.find_commit(new).expect("new commit");
        let theirs = commit_on_main(&repo, "person.txt", &ours);
        force_checkout(&repo, &new);
        std::fs::write(dir.path().join("keep.txt"), "mine\n").expect("edit");

        let moved = move_base(&repo, "refs/heads/main", &ours, &new).expect("move");

        let BaseMove::Refused(reason) = moved else {
            panic!("expected a refusal")
        };
        assert!(reason.contains("keep.txt"), "{reason}");
        assert_eq!(
            std::fs::read_to_string(dir.path().join("keep.txt")).expect("read"),
            "mine\n"
        );
        let tip = repo.find_reference("refs/heads/main").expect("main");
        assert_eq!(tip.target(), Some(theirs));
    }

    #[test]
    fn the_refusal_names_the_edited_files() {
        let moved = move_after_edit(&["a.txt", "b.txt"], |dir| {
            std::fs::write(dir.join("b.txt"), "mine\n").expect("edit b");
            std::fs::write(dir.join("a.txt"), "mine\n").expect("edit a");
        });

        let BaseMove::Refused(reason) = moved else {
            panic!("expected a refusal")
        };
        assert!(reason.contains("a.txt, b.txt;"), "{reason}");
    }

    #[test]
    fn more_than_ten_edited_files_are_counted() {
        let names: Vec<String> = (0..12).map(|i| format!("f{i:02}.txt")).collect();
        let files: Vec<&str> = names.iter().map(String::as_str).collect();
        let moved = move_after_edit(&files, |dir| {
            for name in &names {
                std::fs::write(dir.join(name), "mine\n").expect("edit");
            }
        });

        let BaseMove::Refused(reason) = moved else {
            panic!("expected a refusal")
        };
        assert!(reason.contains("f09.txt"), "{reason}");
        assert!(!reason.contains("f10.txt"), "{reason}");
        assert!(reason.contains("and 2 more"), "{reason}");
    }

    #[test]
    fn an_untracked_file_does_not_stop_the_restore() {
        let (dir, repo, ours, new) = window(&["keep.txt"]);
        let ours = repo.find_commit(ours).expect("ours commit");
        let new = repo.find_commit(new).expect("new commit");
        commit_on_main(&repo, "person.txt", &ours);
        force_checkout(&repo, &new);
        std::fs::write(dir.path().join("scratch.txt"), "s\n").expect("scratch");

        let moved = move_base(&repo, "refs/heads/main", &ours, &new).expect("move");

        assert!(matches!(moved, BaseMove::RefMoved));
        assert!(dir.path().join("scratch.txt").is_file());
    }

    #[test]
    fn a_commit_made_from_the_checkout_is_not_an_edit() {
        let (dir, repo, ours, new) = window(&["keep.txt"]);
        let ours = repo.find_commit(ours).expect("ours commit");
        let new = repo.find_commit(new).expect("new commit");
        force_checkout(&repo, &new);
        // The other person changes a tracked file and commits through this checkout, so the
        // workdir already holds the new content.
        commit_file(&repo, "keep.txt", "theirs\n", &ours);

        let moved = move_base(&repo, "refs/heads/main", &ours, &new).expect("move");

        assert!(matches!(moved, BaseMove::RefMoved));
        assert_eq!(
            std::fs::read_to_string(dir.path().join("keep.txt")).expect("read"),
            "theirs\n"
        );
        assert!(repo.statuses(None).expect("statuses").is_empty());
    }

    #[test]
    fn a_deletion_committed_from_the_checkout_is_not_an_edit() {
        let (dir, repo, ours, new) = window(&["keep.txt"]);
        let ours = repo.find_commit(ours).expect("ours commit");
        let new = repo.find_commit(new).expect("new commit");
        force_checkout(&repo, &new);
        // The other person runs git rm on a tracked file and commits.
        std::fs::remove_file(dir.path().join("keep.txt")).expect("remove");
        let mut index = repo.index().expect("index");
        index
            .remove_path(std::path::Path::new("keep.txt"))
            .expect("remove from index");
        let tree = repo
            .find_tree(index.write_tree().expect("tree"))
            .expect("find tree");
        let sig = Signature::now("t", "t@t").expect("sig");
        repo.commit(Some("refs/heads/main"), &sig, &sig, "rm", &tree, &[&ours])
            .expect("commit");

        let moved = move_base(&repo, "refs/heads/main", &ours, &new).expect("move");

        assert!(matches!(moved, BaseMove::RefMoved));
        assert!(!dir.path().join("keep.txt").exists());
    }
}
