mod common;

use common::*;
use factory_git::{BaseState, GitError, JobRef};
use git2::{Oid, Repository};

/// Puts one commit with the files of `head` on main, as a squash does. Returns its sha.
fn squash_by_hand(fx: &Fixture, head: &str) -> String {
    let git = fx.git();
    let tree = git
        .find_commit(Oid::from_str(head).expect("oid"))
        .expect("head")
        .tree()
        .expect("tree");
    let main = git
        .find_commit(Oid::from_str(&fx.main_sha()).expect("oid"))
        .expect("main");
    git.commit(
        Some("refs/heads/main"),
        &sig(),
        &sig(),
        "squash",
        &tree,
        &[&main],
    )
    .expect("commit")
    .to_string()
}

fn ref_target(git: &Repository, name: &str) -> String {
    git.find_reference(name)
        .expect("ref")
        .target()
        .expect("target")
        .to_string()
}

#[test]
fn a_landed_commit_counts_as_merged() {
    let fx = Fixture::new();
    let (base, head) = fx.job_branch("factory/001-x", &[("job.txt", "j\n")]);
    let landed = squash_by_hand(&fx, &head);
    let repo = fx.repo();
    assert_eq!(
        repo.is_merged("factory/001-x", &base, &head)
            .expect("before"),
        None
    );
    repo.record_landed("factory/001-x", &head, &landed)
        .expect("record");
    assert!(repo.landed("factory/001-x", &head).expect("landed"));
    assert_eq!(
        repo.is_merged("factory/001-x", &base, &head)
            .expect("merged"),
        Some(landed.clone())
    );
    let check = repo
        .base_state("factory/001-x", &base, &head)
        .expect("state");
    assert_eq!(check.state, BaseState::Merged);
    let git = fx.git();
    for (name, sha) in [
        ("refs/factory/jobs/001-x", &head),
        ("refs/factory/landed/001-x", &landed),
    ] {
        assert_eq!(&ref_target(&git, name), sha, "{name}");
    }
    // A later commit on main changes nothing.
    commit_to_branch(&git, "main", &[("later.txt", "l\n")], "later");
    assert!(repo.landed("factory/001-x", &head).expect("later"));
}

#[test]
fn a_ref_off_the_base_is_not_landed() {
    let fx = Fixture::new();
    let (base, head) = fx.job_branch("factory/001-x", &[("job.txt", "j\n")]);
    let repo = fx.repo();
    repo.record_landed("factory/001-x", &head, &head)
        .expect("record");
    assert!(!repo.landed("factory/001-x", &head).expect("landed"));
    assert_eq!(
        repo.is_merged("factory/001-x", &base, &head)
            .expect("merged"),
        None
    );
    let check = repo
        .base_state("factory/001-x", &base, &head)
        .expect("state");
    assert_eq!(check.state, BaseState::Current);
}

#[test]
fn a_new_tree_is_not_landed() {
    let fx = Fixture::new();
    let (base, head) = fx.job_branch("factory/001-x", &[("job.txt", "j\n")]);
    let landed = squash_by_hand(&fx, &head);
    let repo = fx.repo();
    repo.record_landed("factory/001-x", &head, &landed)
        .expect("record");
    let new_head =
        commit_to_branch(&fx.git(), "factory/001-x", &[("more.txt", "m\n")], "rework").to_string();
    assert!(!repo.landed("factory/001-x", &new_head).expect("landed"));
    assert_eq!(
        repo.is_merged("factory/001-x", &base, &new_head)
            .expect("merged"),
        None
    );
}

#[test]
fn a_missing_ref_is_not_landed() {
    let fx = Fixture::new();
    let (_base, head) = fx.job_branch("factory/001-x", &[("job.txt", "j\n")]);
    squash_by_hand(&fx, &head);
    assert!(!fx.repo().landed("factory/001-x", &head).expect("landed"));
}

#[test]
fn two_projects_keep_their_own_refs() {
    let fx = Fixture::new();
    let (_b1, web) = fx.job_branch("factory/web/001-x", &[("web.txt", "w\n")]);
    let (_b2, api) = fx.job_branch("factory/api/001-x", &[("api.txt", "a\n")]);
    let landed = squash_by_hand(&fx, &web);
    let repo = fx.repo();
    repo.record_landed("factory/web/001-x", &web, &landed)
        .expect("record");
    let git = fx.git();
    assert_eq!(ref_target(&git, "refs/factory/landed/web/001-x"), landed);
    assert!(repo.landed("factory/web/001-x", &web).expect("web"));
    assert!(!repo.landed("factory/api/001-x", &api).expect("api"));
}

fn job() -> JobRef {
    JobRef {
        id: "001".into(),
        slug: "x".into(),
        project: None,
    }
}

#[test]
fn a_landed_branch_can_be_removed() {
    let fx = Fixture::new();
    let repo = fx.repo();
    let wt = repo.create_worktree(&job()).expect("create");
    let head = commit_files(
        &Repository::open(&wt.path).expect("open"),
        &[("job.txt", "j\n")],
        "job work",
    )
    .to_string();
    let landed = squash_by_hand(&fx, &head);
    repo.record_landed(&wt.branch, &head, &landed)
        .expect("record");
    repo.remove_worktree(&wt, false).expect("remove");
    assert!(!wt.path.exists());
    assert!(matches!(repo.tip(&wt.branch), Err(GitError::NotFound(_))));
    assert_eq!(ref_target(&fx.git(), "refs/factory/jobs/001-x"), head);
}

#[test]
fn a_branch_with_new_commits_is_kept() {
    let fx = Fixture::new();
    let repo = fx.repo();
    let wt = repo.create_worktree(&job()).expect("create");
    let inside = Repository::open(&wt.path).expect("open");
    let head = commit_files(&inside, &[("job.txt", "j\n")], "job work").to_string();
    let landed = squash_by_hand(&fx, &head);
    repo.record_landed(&wt.branch, &head, &landed)
        .expect("record");
    commit_files(&inside, &[("more.txt", "m\n")], "after the review");
    let err = repo.remove_worktree(&wt, false).expect_err("refused");
    assert!(
        matches!(&err, GitError::Refused(m) if m.contains("has commits that are not on main")),
        "{err}"
    );
    assert!(repo.tip(&wt.branch).is_ok());
}
