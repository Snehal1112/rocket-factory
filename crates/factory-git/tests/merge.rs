mod common;

use common::*;
use factory_git::{BaseState, GitError, MergeOutcome, Preflight};

const MSG: &str = "chore(factory): merge job 001 x";

#[test]
fn a_signed_merge_into_main_has_a_gpgsig() {
    let fx = Fixture::new();
    let gpg = fake_gpg(fx.dir.path());
    signing_on(
        &fx.git(),
        &[
            ("gpg.program", gpg.to_str().expect("utf8")),
            ("user.signingkey", "ABC"),
        ],
    );
    let (_, head) = fx.job_branch("factory/001-x", &[("job.txt", "j\n")]);
    let outcome = fx
        .repo()
        .merge_squash("factory/001-x", &head, MSG)
        .expect("merge");
    match outcome {
        MergeOutcome::Merged {
            merge_sha,
            unsigned,
        } => {
            assert_eq!(unsigned, None);
            assert_eq!(fx.main_sha(), merge_sha);
            assert_eq!(
                signature_of(&fx.git(), &merge_sha).as_deref(),
                Some(FAKE_SIGNATURE)
            );
        }
        other => panic!("expected Merged, got {other:?}"),
    }
}

#[test]
fn an_unsigned_merge_reports_the_reason() {
    let fx = Fixture::new();
    let failing = script(fx.dir.path(), "fail-gpg", "exit 2");
    signing_on(
        &fx.git(),
        &[
            ("gpg.program", failing.to_str().expect("utf8")),
            ("user.signingkey", "ABC"),
        ],
    );
    let (_, head) = fx.job_branch("factory/001-x", &[("job.txt", "j\n")]);
    let outcome = fx
        .repo()
        .merge_squash("factory/001-x", &head, MSG)
        .expect("merge");
    match outcome {
        MergeOutcome::Merged {
            merge_sha,
            unsigned,
        } => {
            let reason = unsigned.expect("unsigned reason");
            assert!(reason.contains("exited with 2"), "{reason}");
            assert_eq!(fx.main_sha(), merge_sha);
            assert_eq!(signature_of(&fx.git(), &merge_sha), None);
        }
        other => panic!("expected Merged, got {other:?}"),
    }
}

#[test]
fn preflight_is_ready_on_a_clean_main_and_ignores_untracked_files() {
    let fx = Fixture::new();
    std::fs::write(fx.path.join("scratch.txt"), "x").expect("write");
    match fx.repo().preflight_main().expect("preflight") {
        Preflight::Ready { main_sha } => assert_eq!(main_sha, fx.main_sha()),
        other => panic!("expected Ready, got {other:?}"),
    }
}

fn busy_reason(fx: &Fixture) -> String {
    match fx.repo().preflight_main().expect("preflight") {
        Preflight::Busy { reason, .. } => reason,
        other => panic!("expected Busy, got {other:?}"),
    }
}

fn busy_paths(fx: &Fixture) -> Vec<String> {
    match fx.repo().preflight_main().expect("preflight") {
        Preflight::Busy { paths, .. } => paths,
        other => panic!("expected Busy, got {other:?}"),
    }
}

#[test]
fn busy_lists_the_tracked_changes() {
    let fx = Fixture::new();
    let git = fx.git();
    commit_files(&git, &[("a.txt", "a\n"), ("b.txt", "b\n")], "more files");
    std::fs::write(fx.path.join("a.txt"), "changed\n").expect("write");
    std::fs::write(fx.path.join("b.txt"), "changed\n").expect("write");
    std::fs::write(fx.path.join("scratch.txt"), "x").expect("write");
    let mut paths = busy_paths(&fx);
    paths.sort();
    assert_eq!(paths, vec!["a.txt".to_string(), "b.txt".to_string()]);
}

#[test]
fn busy_lists_at_most_fifty_paths() {
    let fx = Fixture::new();
    let git = fx.git();
    let names: Vec<String> = (0..60).map(|n| format!("f{n:02}.txt")).collect();
    let files: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "x\n")).collect();
    commit_files(&git, &files, "many files");
    for n in &names {
        std::fs::write(fx.path.join(n), "changed\n").expect("write");
    }
    let paths = busy_paths(&fx);
    assert_eq!(paths.len(), 51, "{paths:?}");
    assert_eq!(paths[50], "(+10 more)");
}

#[test]
fn preflight_is_busy_for_tracked_changes() {
    let fx = Fixture::new();
    std::fs::write(fx.path.join("base.txt"), "changed\n").expect("write");
    assert!(busy_reason(&fx).contains("tracked changes"));
}

#[test]
fn preflight_is_busy_when_main_is_not_checked_out() {
    let fx = Fixture::new();
    let git = fx.git();
    let main = git
        .find_commit(git2::Oid::from_str(&fx.main_sha()).expect("oid"))
        .expect("c");
    git.branch("other", &main, false).expect("branch");
    git.set_head("refs/heads/other").expect("set head");
    assert!(busy_reason(&fx).contains("not on main"));
}

#[test]
fn preflight_is_busy_in_the_middle_of_a_merge() {
    let fx = Fixture::new();
    let merge_head = fx.path.join(".git").join("MERGE_HEAD");
    std::fs::write(merge_head, format!("{}\n", fx.main_sha())).expect("write");
    assert!(busy_reason(&fx).contains("in progress"));
}

#[test]
fn base_state_reports_current_main_moved_merged_and_tokens() {
    let fx = Fixture::new();
    let (base, head) = fx.job_branch("factory/001-x", &[("job.txt", "j\n")]);
    let repo = fx.repo();
    let check = repo
        .base_state("factory/001-x", &base, &head)
        .expect("state");
    assert_eq!(check.state, BaseState::Current);
    assert_eq!(check.main_sha, base);
    assert_eq!(check.state.as_token(), "ok");

    commit_files(&fx.git(), &[("other.txt", "o\n")], "main moves");
    let moved = repo
        .base_state("factory/001-x", &base, &head)
        .expect("moved");
    assert_eq!(moved.state, BaseState::MainMoved);
    assert_eq!(moved.state.as_token(), "main-moved");

    point_branch_at(&fx.git(), "main", &head);
    let merged = repo
        .base_state("factory/001-x", &base, &head)
        .expect("merged");
    assert_eq!(merged.state, BaseState::Merged);
    assert_eq!(merged.state.as_token(), "merged");
}

#[test]
fn base_state_says_base_not_main_when_the_base_has_unrelated_commits() {
    let fx = Fixture::new();
    let (_, unrelated) = fx.job_branch("factory/001-x", &[("unrelated.txt", "u\n")]);
    // The job base is the unrelated commit, which is not on main.
    let head =
        commit_to_branch(&fx.git(), "factory/001-x", &[("mine.txt", "m\n")], "mine").to_string();
    let check = fx
        .repo()
        .base_state("factory/001-x", &unrelated, &head)
        .expect("state");
    assert_eq!(check.state, BaseState::BaseNotMain);
    assert_eq!(check.state.as_token(), "base-not-main");
}

#[test]
fn base_state_refuses_a_job_with_no_commits() {
    let fx = Fixture::new();
    let sha = fx.main_sha();
    assert!(matches!(
        fx.repo().base_state("factory/001-x", &sha, &sha),
        Err(GitError::Refused(_))
    ));
}

#[test]
fn merge_squash_adds_one_commit_with_the_reviewed_tree() {
    let fx = Fixture::new();
    let (base, _) = fx.job_branch("factory/001-x", &[("job.txt", "j\n")]);
    let head = commit_to_branch(
        &fx.git(),
        "factory/001-x",
        &[("two.txt", "2\n")],
        "wip: two",
    )
    .to_string();
    let repo = fx.repo();
    let merge_sha = match repo
        .merge_squash("factory/001-x", &head, MSG)
        .expect("merge")
    {
        MergeOutcome::Merged { merge_sha, .. } => merge_sha,
        other => panic!("expected Merged, got {other:?}"),
    };
    let git = fx.git();
    assert_eq!(fx.main_sha(), merge_sha);
    let commit = git
        .find_commit(git2::Oid::from_str(&merge_sha).expect("oid"))
        .expect("commit");
    assert_eq!(commit.parent_count(), 1);
    assert_eq!(commit.parent_id(0).expect("parent").to_string(), base);
    assert_eq!(commit.message().expect("msg").trim_end(), MSG);
    assert!(repo.same_tree(&merge_sha, &head).expect("tree"));
    assert!(!repo.is_ancestor(&head, &merge_sha).expect("ancestor"));
    assert!(
        fx.path.join("two.txt").is_file(),
        "the working tree must have the job files"
    );
    assert!(matches!(
        repo.preflight_main().expect("pf"),
        Preflight::Ready { .. }
    ));
    // A merged job stays merged after its branch is deleted.
    git.find_branch("factory/001-x", git2::BranchType::Local)
        .expect("b")
        .delete()
        .expect("del");
    assert_eq!(
        repo.is_merged("factory/001-x", &base, &head)
            .expect("merged"),
        Some(merge_sha)
    );
}

#[test]
fn the_base_moved_hook_fires_once_and_changes_nothing() {
    let fx = Fixture::new();
    let (_, head) = fx.job_branch("factory/001-x", &[("job.txt", "j\n")]);
    let repo = fx.repo();
    let main_before = fx.main_sha();
    repo.fail_next_merge_squash_with_base_moved();

    let first = repo
        .merge_squash("factory/001-x", &head, MSG)
        .expect("first");

    assert_eq!(first, MergeOutcome::BaseMoved);
    assert_eq!(fx.main_sha(), main_before);
    let second = repo
        .merge_squash("factory/001-x", &head, MSG)
        .expect("second");
    assert!(matches!(second, MergeOutcome::Merged { .. }), "{second:?}");
}

#[test]
fn merge_squash_refuses_when_the_branch_tip_is_not_the_reviewed_head() {
    let fx = Fixture::new();
    let (_, head) = fx.job_branch("factory/001-x", &[("job.txt", "j\n")]);
    commit_to_branch(
        &fx.git(),
        "factory/001-x",
        &[("late.txt", "l\n")],
        "unreviewed",
    );
    let before = fx.main_sha();
    match fx
        .repo()
        .merge_squash("factory/001-x", &head, MSG)
        .expect("outcome")
    {
        MergeOutcome::Refused { reason } => {
            assert!(reason.contains("reviewed head"), "reason: {reason}")
        }
        other => panic!("expected Refused, got {other:?}"),
    }
    assert_eq!(fx.main_sha(), before);
    assert!(!fx.path.join("late.txt").exists());
}

#[test]
fn merge_squash_records_both_refs() {
    let fx = Fixture::new();
    let (_, head) = fx.job_branch("factory/001-x", &[("job.txt", "j\n")]);
    let sha = match fx
        .repo()
        .merge_squash("factory/001-x", &head, MSG)
        .expect("merge")
    {
        MergeOutcome::Merged { merge_sha, .. } => merge_sha,
        other => panic!("expected Merged, got {other:?}"),
    };
    let git = fx.git();
    for (name, want) in [
        ("refs/factory/jobs/001-x", &head),
        ("refs/factory/landed/001-x", &sha),
    ] {
        let found = git
            .find_reference(name)
            .expect("ref")
            .target()
            .expect("target");
        assert_eq!(&found.to_string(), want, "{name}");
    }
}

#[test]
fn merge_squash_reports_a_moved_base() {
    let fx = Fixture::new();
    let (_, head) = fx.job_branch("factory/001-x", &[("job.txt", "j\n")]);
    let moved = commit_files(&fx.git(), &[("person.txt", "p\n")], "someone else").to_string();
    match fx
        .repo()
        .merge_squash("factory/001-x", &head, MSG)
        .expect("outcome")
    {
        MergeOutcome::BaseMoved => {}
        other => panic!("expected BaseMoved, got {other:?}"),
    }
    assert_eq!(fx.main_sha(), moved);
    assert!(fx.path.join("person.txt").is_file());
    assert!(!fx.path.join("job.txt").exists());
}

#[test]
fn merge_squash_adds_nothing_when_the_files_are_there() {
    let fx = Fixture::new();
    fx.job_branch("factory/001-x", &[("base.txt", "changed\n")]);
    // The second commit puts the files back to the ones of main.
    let head =
        commit_to_branch(&fx.git(), "factory/001-x", &[("base.txt", "base\n")], "wip").to_string();
    let repo = fx.repo();
    let before = fx.main_sha();
    match repo
        .merge_squash("factory/001-x", &head, MSG)
        .expect("outcome")
    {
        MergeOutcome::AlreadyLanded { base_sha } => assert_eq!(base_sha, before),
        other => panic!("expected AlreadyLanded, got {other:?}"),
    }
    assert_eq!(fx.main_sha(), before);
    assert!(repo.landed("factory/001-x", &head).expect("landed"));
}

#[test]
fn merge_squash_fails_and_keeps_main_when_the_refs_cannot_be_written() {
    let fx = Fixture::new();
    let (_, head) = fx.job_branch("factory/001-x", &[("job.txt", "j\n")]);
    // A lock file on the landed ref makes the write fail.
    let lock_dir = fx.path.join(".git/refs/factory/landed");
    std::fs::create_dir_all(&lock_dir).expect("mkdir");
    std::fs::write(lock_dir.join("001-x.lock"), "").expect("lock");
    let before = fx.main_sha();
    fx.repo()
        .merge_squash("factory/001-x", &head, MSG)
        .expect_err("the refs cannot be written");
    assert_eq!(fx.main_sha(), before);
    assert!(!fx.path.join("job.txt").exists());
    assert_eq!(
        fx.repo().preflight_main().expect("preflight"),
        Preflight::Ready { main_sha: before }
    );
}

#[test]
fn merge_squash_refuses_when_an_untracked_file_would_be_overwritten() {
    let fx = Fixture::new();
    let (_, head) = fx.job_branch("factory/001-x", &[("clash.txt", "from job\n")]);
    std::fs::write(fx.path.join("clash.txt"), "mine\n").expect("write");
    let before = fx.main_sha();
    match fx
        .repo()
        .merge_squash("factory/001-x", &head, MSG)
        .expect("outcome")
    {
        MergeOutcome::Refused { .. } => {}
        other => panic!("expected Refused, got {other:?}"),
    }
    assert_eq!(fx.main_sha(), before);
    assert_eq!(
        std::fs::read_to_string(fx.path.join("clash.txt")).expect("read"),
        "mine\n"
    );
    assert!(matches!(
        fx.repo().preflight_main().expect("pf"),
        Preflight::Ready { .. }
    ));
}

#[test]
fn merge_squash_refuses_a_busy_main_and_keeps_the_local_edit() {
    let fx = Fixture::new();
    let (_, head) = fx.job_branch("factory/001-x", &[("job.txt", "j\n")]);
    std::fs::write(fx.path.join("base.txt"), "local edit\n").expect("write");
    let before = fx.main_sha();
    match fx
        .repo()
        .merge_squash("factory/001-x", &head, MSG)
        .expect("outcome")
    {
        MergeOutcome::Refused { reason } => {
            assert!(reason.contains("tracked changes"), "reason: {reason}")
        }
        other => panic!("expected Refused, got {other:?}"),
    }
    assert_eq!(fx.main_sha(), before);
    assert_eq!(
        std::fs::read_to_string(fx.path.join("base.txt")).expect("read"),
        "local edit\n"
    );
}
