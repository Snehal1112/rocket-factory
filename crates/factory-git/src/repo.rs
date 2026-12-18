use crate::error::{GitError, Result};
use crate::worktree::JobRef;
use git2::{BranchType, Commit, Diff, ErrorCode, Repository};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// The base branch of a repo opened without `with_base_branch`.
pub const DEFAULT_BASE_BRANCH: &str = "main";

/// Handle on the main checkout of a repository.
pub struct Repo {
    pub(crate) inner: Repository,
    pub(crate) root: PathBuf,
    pub(crate) base: String,
    pub(crate) worktrees: PathBuf,
    /// The subfolder project name, `None` for a top-folder project.
    pub(crate) project: Option<String>,
    /// The project folder relative to the repo root.
    pub(crate) subpath: Option<PathBuf>,
    /// Test hook, see `fail_next_merge_squash_with_base_moved`.
    pub(crate) fail_next_squash: AtomicBool,
}

/// First 7 characters of a sha, or the whole string when it is shorter.
pub(crate) fn short(sha: &str) -> &str {
    sha.get(..7).map_or(sha, |s| s)
}

impl Repo {
    /// Test hook: the next `merge_squash` returns `BaseMoved` and changes nothing, once.
    /// Never call it outside tests.
    #[doc(hidden)]
    pub fn fail_next_merge_squash_with_base_moved(&self) {
        self.fail_next_squash.store(true, Ordering::SeqCst);
    }

    /// Opens the repository that contains `path`. From inside a linked worktree it
    /// resolves to the main checkout, like `git rev-parse --git-common-dir` did.
    pub fn open(path: &Path) -> Result<Repo> {
        let found = Repository::discover(path)?;
        let repo = if found.is_worktree() {
            // git2 0.19 has no commondir(). A linked worktree's git dir is
            // `<main>/.git/worktrees/<name>`, so three parents up is the checkout.
            let top = found
                .path()
                .parent()
                .and_then(Path::parent)
                .and_then(Path::parent)
                .ok_or_else(|| GitError::NotFound("main checkout of the worktree".into()))?;
            Repository::open(top)?
        } else {
            found
        };
        let root = repo
            .workdir()
            .ok_or_else(|| GitError::Refused("bare repositories are not supported".into()))?
            .to_path_buf();
        let worktrees = root.join(".claude").join("worktrees");
        Ok(Repo {
            inner: repo,
            root,
            base: DEFAULT_BASE_BRANCH.to_string(),
            worktrees,
            project: None,
            subpath: None,
            fail_next_squash: AtomicBool::new(false),
        })
    }

    /// Like `open`, but refuses a path that is not the top folder of the repository.
    pub fn open_top(path: &Path) -> Result<Repo> {
        let repo = Repo::open(path)?;
        let same = std::fs::canonicalize(repo.root()).ok() == std::fs::canonicalize(path).ok();
        if !same {
            return Err(GitError::NotTopFolder(path.to_path_buf()));
        }
        Ok(repo)
    }

    /// The same repo scoped to a subfolder project.
    pub fn with_scope(mut self, project: &str, subpath: &Path) -> Repo {
        self.project = Some(project.to_string());
        self.subpath = Some(subpath.to_path_buf());
        self
    }

    /// The subfolder project name, if the repo is scoped.
    pub fn project(&self) -> Option<&str> {
        self.project.as_deref()
    }

    /// The project folder relative to the repo root, if the repo is scoped.
    pub fn subpath(&self) -> Option<&Path> {
        self.subpath.as_deref()
    }

    /// The project folder inside a job worktree, or the worktree itself without a scope.
    pub fn workdir_in(&self, worktree: &Path) -> PathBuf {
        match &self.subpath {
            Some(sub) => worktree.join(sub),
            None => worktree.to_path_buf(),
        }
    }

    /// The job worktree folder under `worktrees_dir()` that holds `path`.
    /// The match is lexical: `..` is not resolved.
    pub fn worktree_root_of(&self, path: &Path) -> Option<PathBuf> {
        let rest = path.strip_prefix(&self.worktrees).ok()?;
        let first = rest.components().next()?;
        Some(self.worktrees.join(first))
    }

    /// The paths that are not under the project folder. Empty without a scope.
    pub fn out_of_scope(&self, paths: &[String]) -> Vec<String> {
        match &self.subpath {
            Some(sub) => paths
                .iter()
                .filter(|p| !Path::new(p).starts_with(sub))
                .cloned()
                .collect(),
            None => Vec::new(),
        }
    }

    /// The paths with the project folder removed. Unchanged without a scope.
    /// A path outside the project folder passes through unchanged.
    pub fn scoped_paths(&self, paths: &[String]) -> Vec<String> {
        match &self.subpath {
            Some(sub) => paths
                .iter()
                .map(|p| match Path::new(p).strip_prefix(sub) {
                    Ok(rest) => rest.to_string_lossy().into_owned(),
                    Err(_) => p.clone(),
                })
                .collect(),
            None => paths.to_vec(),
        }
    }

    /// A job reference for this repo's scope.
    pub fn job_ref(&self, id: &str, slug: &str) -> JobRef {
        JobRef {
            id: id.to_string(),
            slug: slug.to_string(),
            project: self.project.clone(),
        }
    }

    /// The factory branches this repo's project owns, as `factory/<id>-<slug>`.
    /// With a scope only `factory/<project>/` branches count. Without one, branches
    /// of subfolder projects (`factory/<name>/...`) are dropped.
    pub fn own_branch_names(&self) -> Result<Vec<String>> {
        let all = self.local_branch_names()?;
        Ok(match &self.project {
            Some(p) => {
                let prefix = format!("factory/{p}/");
                all.iter()
                    .filter_map(|n| n.strip_prefix(&prefix))
                    .map(|rest| format!("factory/{rest}"))
                    .collect()
            }
            None => all
                .into_iter()
                .filter(|n| {
                    n.strip_prefix("factory/")
                        .is_none_or(|rest| !rest.contains('/'))
                })
                .collect(),
        })
    }

    /// The same repo with another base branch.
    pub fn with_base_branch(mut self, name: &str) -> Repo {
        self.base = name.to_string();
        self
    }

    /// The same repo with the job worktrees kept in `dir`.
    pub fn with_worktrees_dir(mut self, dir: PathBuf) -> Repo {
        self.worktrees = dir;
        self
    }

    /// The branch jobs start from and merge into.
    pub fn base_branch(&self) -> &str {
        &self.base
    }

    /// The folder that holds the job worktrees.
    pub fn worktrees_dir(&self) -> &Path {
        &self.worktrees
    }

    /// The working directory of the main checkout.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The common git folder of the repository, the main `.git` even when opened from a worktree.
    pub fn common_git_dir(&self) -> PathBuf {
        self.inner.path().to_path_buf()
    }

    /// Resolves a sha or other revision to a commit.
    pub(crate) fn commit_of(&self, rev: &str) -> Result<Commit<'_>> {
        let obj = self.inner.revparse_single(rev).map_err(|e| {
            if e.code() == ErrorCode::NotFound {
                GitError::NotFound(format!("revision {rev}"))
            } else {
                GitError::Git(e)
            }
        })?;
        Ok(obj.peel_to_commit()?)
    }

    /// The commit a local branch points at.
    pub(crate) fn branch_commit(&self, branch: &str) -> Result<Commit<'_>> {
        let found = self
            .inner
            .find_branch(branch, BranchType::Local)
            .map_err(|e| {
                if e.code() == ErrorCode::NotFound {
                    GitError::NotFound(format!("branch {branch}"))
                } else {
                    GitError::Git(e)
                }
            })?;
        Ok(found.get().peel_to_commit()?)
    }

    /// The short name of the branch HEAD is on, or `None` when HEAD is detached or unborn.
    pub fn current_branch(&self) -> Option<String> {
        let head = self.inner.head().ok()?;
        if !head.is_branch() {
            return None;
        }
        head.shorthand().map(str::to_string)
    }

    /// The names of all local branches, sorted.
    pub fn local_branch_names(&self) -> Result<Vec<String>> {
        let mut names = Vec::new();
        for entry in self.inner.branches(Some(BranchType::Local))? {
            let (branch, _) = entry?;
            if let Some(name) = branch.name()? {
                names.push(name.to_string());
            }
        }
        names.sort();
        Ok(names)
    }

    /// True when a local branch with this name exists.
    pub fn branch_exists(&self, name: &str) -> bool {
        self.inner.find_branch(name, BranchType::Local).is_ok()
    }

    /// Full sha of a local branch tip.
    pub fn tip(&self, branch: &str) -> Result<String> {
        Ok(self.branch_commit(branch)?.id().to_string())
    }

    /// Writes the tracked regular files of a branch tip into `dest`.
    ///
    /// Symlinks, submodules and `.git` entries are skipped. A `dest` that holds anything is refused.
    pub fn export_tree(&self, branch: &str, dest: &Path) -> Result<()> {
        let commit = self.branch_commit(branch)?;
        self.export_from(&commit, dest)
    }

    /// Writes the tracked regular files of a commit into `dest`, with the rules of `export_tree`.
    pub fn export_commit(&self, commit: &str, dest: &Path) -> Result<()> {
        let commit = self.commit_of(commit)?;
        self.export_from(&commit, dest)
    }

    /// Writes the tree of `commit` into `dest`.
    fn export_from(&self, commit: &Commit<'_>, dest: &Path) -> Result<()> {
        let tree = commit.tree()?;
        match std::fs::read_dir(dest) {
            Ok(mut entries) => {
                if entries.next().is_some() {
                    return Err(GitError::Refused(format!(
                        "export folder {} is not empty",
                        dest.display()
                    )));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        std::fs::create_dir_all(dest)?;
        let mut failure: Option<GitError> = None;
        let walked = tree.walk(git2::TreeWalkMode::PreOrder, |root, entry| {
            match self.export_entry(dest, root, entry) {
                Ok(result) => result,
                Err(e) => {
                    failure = Some(e);
                    git2::TreeWalkResult::Abort
                }
            }
        });
        if let Some(e) = failure {
            return Err(e);
        }
        Ok(walked?)
    }

    /// Writes one tree entry below `dest` and tells the walk whether to descend.
    fn export_entry(
        &self,
        dest: &Path,
        root: &str,
        entry: &git2::TreeEntry<'_>,
    ) -> Result<git2::TreeWalkResult> {
        let Some(name) = entry_name(entry.name(), root)? else {
            return Ok(git2::TreeWalkResult::Skip);
        };
        let path = dest.join(root).join(name);
        match entry.filemode() {
            0o040000 => std::fs::create_dir_all(&path)?,
            mode @ (0o100644 | 0o100755) => {
                let blob = self.inner.find_blob(entry.id())?;
                std::fs::write(&path, blob.content())?;
                if mode == 0o100755 {
                    use std::os::unix::fs::PermissionsExt;
                    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
                }
            }
            _ => {}
        }
        Ok(git2::TreeWalkResult::Ok)
    }

    /// The commits in `base..head` as `<short sha> <subject>` lines, oldest first.
    pub fn log_oneline(&self, base: &str, head: &str) -> Result<Vec<String>> {
        let mut walk = self.inner.revwalk()?;
        walk.push(self.commit_of(head)?.id())?;
        walk.hide(self.commit_of(base)?.id())?;
        walk.set_sorting(git2::Sort::TOPOLOGICAL | git2::Sort::REVERSE)?;
        let mut lines = Vec::new();
        for oid in walk {
            let commit = self.inner.find_commit(oid?)?;
            let id = commit.id().to_string();
            lines.push(format!("{} {}", short(&id), commit.summary().unwrap_or("")));
        }
        Ok(lines)
    }

    /// Tree-to-tree diff, the same as `git diff base..head`.
    pub(crate) fn tree_diff(&self, base: &str, head: &str) -> Result<Diff<'_>> {
        let b = self.commit_of(base)?.tree()?;
        let h = self.commit_of(head)?.tree()?;
        Ok(self.inner.diff_tree_to_tree(Some(&b), Some(&h), None)?)
    }

    /// Paths changed between two commits. Renames list both paths on purpose,
    /// so risk classification sees the old location too.
    pub fn changed_paths(&self, base: &str, head: &str) -> Result<Vec<String>> {
        Ok(paths_of(&self.tree_diff(base, head)?))
    }

    /// `Some(n)` when the change `old_base..old_head` and the change `new_base..new_head`
    /// touch the same `n` paths and every one of those files has the same blob and mode in
    /// both heads, or is absent in both. `None` when they differ. Any git error is returned,
    /// so callers can refuse.
    pub fn same_change(
        &self,
        old_base: &str,
        old_head: &str,
        new_base: &str,
        new_head: &str,
    ) -> Result<Option<usize>> {
        let old = self.changed_paths(old_base, old_head)?;
        let new = self.changed_paths(new_base, new_head)?;
        if old != new {
            return Ok(None);
        }
        let old_tree = self.commit_of(old_head)?.tree()?;
        let new_tree = self.commit_of(new_head)?.tree()?;
        for path in &old {
            if tree_entry(&old_tree, path)? != tree_entry(&new_tree, path)? {
                return Ok(None);
            }
        }
        Ok(Some(old.len()))
    }

    /// The best common ancestor of two revisions, as a sha.
    pub fn merge_base(&self, a: &str, b: &str) -> Result<String> {
        let a = self.commit_of(a)?.id();
        let b = self.commit_of(b)?.id();
        Ok(self.inner.merge_base(a, b)?.to_string())
    }

    /// True when `older` is `newer` or one of its ancestors.
    pub fn is_ancestor(&self, older: &str, newer: &str) -> Result<bool> {
        let a = self.commit_of(older)?.id();
        let b = self.commit_of(newer)?.id();
        if a == b {
            return Ok(true);
        }
        Ok(self.inner.graph_descendant_of(b, a)?)
    }

    /// True when two commits have the same tree, whatever their history.
    pub fn same_tree(&self, a: &str, b: &str) -> Result<bool> {
        Ok(self.commit_of(a)?.tree_id() == self.commit_of(b)?.tree_id())
    }

    /// `Some(base sha)` when `head` is already on the base branch, `None` when it is not.
    /// That is so when `head` is an ancestor of the base branch, or when the job of `branch`
    /// landed as one commit with the tree of `head`. Works after a manual merge and after
    /// the branch was deleted, because it takes shas. A job with no commits is refused, as
    /// `ctl is-merged` did.
    pub fn is_merged(&self, branch: &str, base: &str, head: &str) -> Result<Option<String>> {
        if head.trim().is_empty() {
            return Err(GitError::Refused("job has no recorded head".into()));
        }
        let head_id = self.commit_of(head)?.id();
        if head_id == self.commit_of(base)?.id() {
            return Err(GitError::Refused(
                "job has no commits, head equals base".into(),
            ));
        }
        let main = self.tip(&self.base)?;
        if self.is_ancestor(head, &main)? || self.landed(branch, head)? {
            Ok(Some(main))
        } else {
            Ok(None)
        }
    }

    /// Saves the reviewed head and the base branch commit that holds its files, under hidden refs.
    pub fn record_landed(&self, branch: &str, head: &str, landed: &str) -> Result<()> {
        let head_id = self.commit_of(head)?.id();
        let landed_id = self.commit_of(landed)?.id();
        let name = job_name(branch);
        self.inner.reference(
            &format!("{JOBS_REF_PREFIX}{name}"),
            head_id,
            true,
            "factory: landed",
        )?;
        self.inner.reference(
            &format!("{LANDED_REF_PREFIX}{name}"),
            landed_id,
            true,
            "factory: landed",
        )?;
        Ok(())
    }

    /// True when the recorded commit of `branch` is on the base branch and has the tree of `head`.
    pub fn landed(&self, branch: &str, head: &str) -> Result<bool> {
        let name = format!("{LANDED_REF_PREFIX}{}", job_name(branch));
        let recorded = match self.inner.find_reference(&name) {
            Ok(found) => found.target(),
            Err(e) if e.code() == ErrorCode::NotFound => return Ok(false),
            Err(e) => return Err(e.into()),
        };
        let Some(recorded) = recorded else {
            return Ok(false);
        };
        let recorded = match self.commit_of(&recorded.to_string()) {
            Ok(commit) => commit.id().to_string(),
            Err(GitError::NotFound(_)) => return Ok(false),
            Err(e) => return Err(e),
        };
        let main = self.tip(&self.base)?;
        Ok(self.is_ancestor(&recorded, &main)? && self.same_tree(&recorded, head)?)
    }
}

/// The ref that keeps the reviewed head of a job.
const JOBS_REF_PREFIX: &str = "refs/factory/jobs/";
/// The ref that keeps the base branch commit that holds the files of a job.
const LANDED_REF_PREFIX: &str = "refs/factory/landed/";

/// The blob id and file mode of `path` in `tree`, or `None` when the path is absent.
fn tree_entry(tree: &git2::Tree<'_>, path: &str) -> Result<Option<(git2::Oid, i32)>> {
    match tree.get_path(Path::new(path)) {
        Ok(entry) => Ok(Some((entry.id(), entry.filemode()))),
        Err(e) if e.code() == ErrorCode::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// The job branch without its leading `factory/`, or the whole name when it has none.
fn job_name(branch: &str) -> &str {
    branch.strip_prefix("factory/").map_or(branch, |n| n)
}

/// The name of a tree entry to write under `root`, or `None` to skip it.
/// A non-UTF-8 name is refused. `.git` in any ASCII case is skipped, because case-insensitive
/// filesystems would put it in the real `.git`. `""`, `.`, `..` and names holding `/`, `\` or
/// `\0` are refused, since they could leave the export folder.
fn entry_name<'a>(name: Option<&'a str>, root: &str) -> Result<Option<&'a str>> {
    let name =
        name.ok_or_else(|| GitError::BadInput(format!("a path under {root:?} is not UTF-8")))?;
    if name.eq_ignore_ascii_case(".git") {
        return Ok(None);
    }
    if matches!(name, "" | "." | "..") || name.contains(['/', '\\', '\0']) {
        return Err(GitError::BadInput(format!(
            "unsafe path component {name:?} under {root:?}"
        )));
    }
    Ok(Some(name))
}

/// Sorted, deduplicated paths of a diff.
pub(crate) fn paths_of(diff: &Diff<'_>) -> Vec<String> {
    let mut set = BTreeSet::new();
    for delta in diff.deltas() {
        for file in [delta.old_file(), delta.new_file()] {
            if let Some(p) = file.path() {
                set.insert(p.to_string_lossy().into_owned());
            }
        }
    }
    set.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_name_refuses_a_non_utf8_name() {
        let err = entry_name(None, "src").expect_err("non-utf8");
        assert!(err.to_string().contains("is not UTF-8"), "{err}");
    }

    #[test]
    fn entry_name_skips_dot_git() {
        for name in [".git", ".GIT", ".Git"] {
            assert_eq!(entry_name(Some(name), "src").expect("skip"), None, "{name}");
        }
    }

    #[test]
    fn entry_name_refuses_unsafe_names() {
        for name in ["", ".", "..", "a/b", "a\\b", "a\0b"] {
            let err = entry_name(Some(name), "src").expect_err(name);
            assert!(
                err.to_string().contains("unsafe path component"),
                "{name:?}: {err}"
            );
        }
    }

    #[test]
    fn entry_name_accepts_a_plain_name() {
        for name in ["main.rs", ".env", "a.b"] {
            assert_eq!(
                entry_name(Some(name), "src").expect("ok"),
                Some(name),
                "{name}"
            );
        }
    }
}
