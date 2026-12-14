mod common;

use common::*;
use factory_git::{GitError, Repo};
use std::path::Path;

#[test]
fn open_reports_the_checkout_root_from_a_subdirectory() {
    let fx = Fixture::new();
    let sub = fx.path.join("sub");
    std::fs::create_dir_all(&sub).expect("mkdir");
    let repo = Repo::open(&sub).expect("open");
    let want = std::fs::canonicalize(&fx.path).expect("canon");
    let got = std::fs::canonicalize(repo.root()).expect("canon");
    assert_eq!(got, want);
}

#[test]
fn open_top_rejects_subfolder() {
    let fx = Fixture::new();
    let sub = fx.path.join("apps");
    std::fs::create_dir_all(&sub).expect("mkdir");
    let err = Repo::open_top(&sub).err().expect("subfolder is refused");
    assert!(matches!(err, GitError::NotTopFolder(_)));
    assert_eq!(
        err.to_string(),
        format!(
            "{} is not the top folder of a git repository",
            sub.display()
        )
    );
    assert!(Repo::open_top(&fx.path).is_ok());
}

#[test]
fn out_of_scope_uses_components_not_prefixes() {
    let fx = Fixture::new();
    let repo = fx.repo().with_scope("web", Path::new("apps/web"));
    let paths: Vec<String> = ["apps/web/a.rs", "apps/web2/b.rs", "README.md"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    assert_eq!(
        repo.out_of_scope(&paths),
        vec!["apps/web2/b.rs", "README.md"]
    );
    assert!(fx.repo().out_of_scope(&paths).is_empty());
}

#[test]
fn merge_base_is_the_fork_point_of_a_branch_and_main() {
    let fx = Fixture::new();
    let (base, head) = fx.job_branch("job", &[("job.txt", "j\n")]);
    // Main moves on after the fork.
    commit_files(&fx.git(), &[("later.txt", "l\n")], "later");
    let repo = fx.repo();
    assert_eq!(repo.merge_base("main", &head).expect("merge base"), base);
    assert_eq!(repo.merge_base(&head, "main").expect("merge base"), base);
}

#[test]
fn scoped_paths_strips_prefix() {
    let fx = Fixture::new();
    let repo = fx.repo().with_scope("web", Path::new("apps/web"));
    let paths = vec!["apps/web/src/a.rs".to_string()];
    assert_eq!(repo.scoped_paths(&paths), vec!["src/a.rs"]);
    assert_eq!(fx.repo().scoped_paths(&paths), paths);
}

#[test]
fn own_branch_names_ignore_other_projects() {
    let fx = Fixture::new();
    let git = fx.git();
    let main = git
        .find_branch("main", git2::BranchType::Local)
        .expect("main")
        .get()
        .peel_to_commit()
        .expect("commit");
    for name in ["factory/001-a", "factory/web/002-b", "factory/2fa/003-c"] {
        git.branch(name, &main, false).expect("branch");
    }
    // A top-folder repo also keeps branches outside `factory/`, such as main.
    let mut top = fx.repo().own_branch_names().expect("top");
    top.retain(|n| n.starts_with("factory/"));
    assert_eq!(top, vec!["factory/001-a"]);
    let web = fx.repo().with_scope("web", Path::new("apps/web"));
    assert_eq!(web.own_branch_names().expect("web"), vec!["factory/002-b"]);
    let tfa = fx.repo().with_scope("2fa", Path::new("apps/2fa"));
    assert_eq!(tfa.own_branch_names().expect("2fa"), vec!["factory/003-c"]);
}

#[test]
fn workdir_in_and_worktree_root_of() {
    let fx = Fixture::new();
    let repo = fx.repo().with_scope("web", Path::new("apps/web"));
    let wt = repo.worktrees_dir().join("factory-web-001-x");
    assert_eq!(repo.workdir_in(&wt), wt.join("apps/web"));
    assert_eq!(fx.repo().workdir_in(&wt), wt);
    let inside = wt.join("apps/web");
    assert_eq!(repo.worktree_root_of(&inside), Some(wt.clone()));
    assert_eq!(repo.worktree_root_of(Path::new("/elsewhere/x")), None);
}

#[test]
fn worktree_root_of_is_lexical() {
    let fx = Fixture::new();
    let repo = fx.repo();
    let a = repo.worktrees_dir().join("a");
    let sneaky = repo.worktrees_dir().join("a/../b");
    assert_eq!(repo.worktree_root_of(&sneaky), Some(a));
}

fn web_paths(paths: &[&str]) -> Vec<String> {
    let repo = Fixture::new()
        .repo()
        .with_scope("web", Path::new("apps/web"));
    let paths: Vec<String> = paths.iter().map(|p| p.to_string()).collect();
    repo.scoped_paths(&paths)
}

#[test]
fn scoped_paths_maps_both_sides_of_a_rename() {
    let got = web_paths(&["apps/web/old.rs", "apps/web/new.rs", "lib/x.rs"]);
    assert_eq!(got, ["old.rs", "new.rs", "lib/x.rs"]);
}

#[test]
fn scoped_paths_of_nothing_is_nothing() {
    assert!(web_paths(&[]).is_empty());
}

#[test]
fn out_of_scope_paths_pass_through_scoped_paths() {
    assert_eq!(web_paths(&["apps/webx/a.rs"]), ["apps/webx/a.rs"]);
}

#[test]
fn common_git_dir_is_the_main_dot_git_from_a_worktree() {
    let fx = Fixture::new();
    let repo = fx.repo();
    let wt = repo
        .create_worktree(&factory_git::JobRef {
            id: "001".into(),
            slug: "demo".into(),
            project: None,
        })
        .expect("create worktree");
    let want = std::fs::canonicalize(fx.path.join(".git")).expect("canon");
    let main = std::fs::canonicalize(repo.common_git_dir()).expect("canon");
    assert_eq!(main, want);
    let from_wt = Repo::open(&wt.path).expect("open worktree");
    let got = std::fs::canonicalize(from_wt.common_git_dir()).expect("canon");
    assert_eq!(got, want);
}

#[test]
fn tip_returns_the_branch_sha_and_not_found_for_a_missing_branch() {
    let fx = Fixture::new();
    let repo = fx.repo();
    assert_eq!(repo.tip("main").expect("tip"), fx.main_sha());
    assert!(matches!(repo.tip("nope"), Err(GitError::NotFound(_))));
}

#[test]
fn changed_paths_lists_added_and_modified_files_sorted() {
    let fx = Fixture::new();
    let (base, head) = fx.job_branch(
        "factory/001-x",
        &[("b.txt", "new\n"), ("base.txt", "base\nmore\n")],
    );
    let paths = fx.repo().changed_paths(&base, &head).expect("paths");
    assert_eq!(paths, vec!["b.txt".to_string(), "base.txt".to_string()]);
}

#[test]
fn diff_to_files_writes_diff_stat_and_names_files() {
    let fx = Fixture::new();
    let (base, head) = fx.job_branch(
        "factory/001-x",
        &[("b.txt", "new\n"), ("base.txt", "base\nmore\n")],
    );
    let out = fx.dir.path().join("out");
    let files = fx.repo().diff_to_files(&base, &head, &out).expect("diff");
    let diff = std::fs::read_to_string(&files.diff).expect("diff file");
    assert!(diff.contains("+++ b/b.txt"), "diff was: {diff}");
    assert!(diff.contains("+new"), "diff was: {diff}");
    assert!(diff.contains("+more"), "diff was: {diff}");
    let stat = std::fs::read_to_string(&files.stat).expect("stat file");
    assert!(stat.contains("2 files changed"), "stat was: {stat}");
    let names = std::fs::read_to_string(&files.names).expect("names file");
    assert_eq!(names, "b.txt\nbase.txt\n");
    assert_eq!((files.files, files.insertions, files.deletions), (2, 2, 0));
    assert_eq!(files.changed_lines(), 2);
    let file_name = files
        .diff
        .file_name()
        .expect("name")
        .to_string_lossy()
        .into_owned();
    assert!(
        file_name.starts_with("review-") && file_name.ends_with(".diff"),
        "name was {file_name}"
    );
}

#[test]
fn diff_counts_reports_files_and_changed_lines_without_writing_files() {
    let fx = Fixture::new();
    let (base, head) = fx.job_branch(
        "factory/001-x",
        &[("b.txt", "new\n"), ("base.txt", "base\nmore\n")],
    );
    let counts = fx.repo().diff_counts(&base, &head).expect("counts");
    assert_eq!(
        (counts.files, counts.insertions, counts.deletions),
        (2, 2, 0)
    );
    let out = fx.dir.path().join("out");
    assert!(!out.exists(), "diff_counts must not write anything");
}

#[test]
fn diff_counts_of_identical_commits_is_zero_and_of_an_unknown_commit_is_an_error() {
    let fx = Fixture::new();
    let tip = fx.main_sha();
    let counts = fx.repo().diff_counts(&tip, &tip).expect("counts");
    assert_eq!(
        (counts.files, counts.insertions, counts.deletions),
        (0, 0, 0)
    );
    assert!(fx
        .repo()
        .diff_counts("0000000000000000000000000000000000000000", &tip)
        .is_err());
}

#[test]
fn diff_to_files_of_identical_commits_writes_empty_files() {
    let fx = Fixture::new();
    let sha = fx.main_sha();
    let out = fx.dir.path().join("out");
    let files = fx.repo().diff_to_files(&sha, &sha, &out).expect("diff");
    assert_eq!(files.files, 0);
    assert_eq!(std::fs::read_to_string(&files.names).expect("names"), "");
    assert_eq!(std::fs::read_to_string(&files.diff).expect("diff"), "");
}

#[test]
fn log_oneline_lists_new_commits_oldest_first() {
    let fx = Fixture::new();
    let (base, first) = fx.job_branch("factory/001-x", &[("b.txt", "one\n")]);
    let second = commit_to_branch(
        &fx.git(),
        "factory/001-x",
        &[("c.txt", "two\n")],
        "second work",
    );
    let lines = fx
        .repo()
        .log_oneline(&base, &second.to_string())
        .expect("log");
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0], format!("{} job work", &first[..7]));
    assert!(lines[1].ends_with(" second work"), "lines were {lines:?}");
    assert!(fx
        .repo()
        .log_oneline(&second.to_string(), &second.to_string())
        .expect("empty")
        .is_empty());
}

#[test]
fn is_ancestor_handles_ancestor_equal_and_sibling() {
    let fx = Fixture::new();
    let (base, head) = fx.job_branch("factory/001-x", &[("a.txt", "a\n")]);
    let (_, other) = fx.job_branch("factory/002-y", &[("c.txt", "c\n")]);
    let repo = fx.repo();
    assert!(repo.is_ancestor(&base, &head).expect("a"));
    assert!(repo.is_ancestor(&head, &head).expect("eq"));
    assert!(!repo.is_ancestor(&head, &base).expect("rev"));
    assert!(!repo.is_ancestor(&head, &other).expect("sibling"));
}

#[test]
fn is_merged_refuses_a_job_with_no_commits_or_no_head() {
    let fx = Fixture::new();
    let sha = fx.main_sha();
    let repo = fx.repo();
    assert!(matches!(
        repo.is_merged("factory/001-x", &sha, &sha),
        Err(GitError::Refused(_))
    ));
    assert!(matches!(
        repo.is_merged("factory/001-x", &sha, " "),
        Err(GitError::Refused(_))
    ));
}

#[test]
fn is_merged_follows_main_and_survives_a_deleted_branch() {
    let fx = Fixture::new();
    let (base, head) = fx.job_branch("factory/001-x", &[("a.txt", "a\n")]);
    let repo = fx.repo();
    assert_eq!(
        repo.is_merged("factory/001-x", &base, &head)
            .expect("before"),
        None
    );
    // A manual merge: main now points at the job head.
    point_branch_at(&fx.git(), "main", &head);
    assert_eq!(
        repo.is_merged("factory/001-x", &base, &head)
            .expect("after"),
        Some(head.clone())
    );
    // Deleting the branch changes nothing, because the check uses shas.
    fx.git()
        .find_branch("factory/001-x", git2::BranchType::Local)
        .expect("branch")
        .delete()
        .expect("delete");
    assert_eq!(
        repo.is_merged("factory/001-x", &base, &head)
            .expect("deleted"),
        Some(head)
    );
}

#[test]
fn current_branch_names_the_checked_out_branch() {
    let fx = Fixture::on_branch("trunk");
    assert_eq!(fx.repo().current_branch().as_deref(), Some("trunk"));
    let sha = fx.branch_tip("trunk");
    fx.git()
        .set_head_detached(git2::Oid::from_str(&sha).expect("oid"))
        .expect("detach");
    assert_eq!(fx.repo().current_branch(), None);
}
