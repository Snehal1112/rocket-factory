mod common;

use common::*;
use factory_git::{GitError, JobRef, MergeOutcome, Repo, Worktree};
use git2::Repository;

fn job() -> JobRef {
    JobRef {
        id: "001".into(),
        slug: "demo".into(),
        project: None,
    }
}

fn wt_repo(wt: &Worktree) -> Repository {
    Repository::open(&wt.path).expect("open worktree")
}

#[test]
fn create_worktree_makes_the_branch_and_the_directory() {
    let fx = Fixture::new();
    let repo = fx.repo();
    let wt = repo.create_worktree(&job()).expect("create");
    assert_eq!(wt.branch, "factory/001-demo");
    assert_eq!(wt.name, "factory-001-demo");
    assert_eq!(wt.base, fx.main_sha());
    assert!(
        wt.path.ends_with(".claude/worktrees/factory-001-demo"),
        "path: {:?}",
        wt.path
    );
    assert!(wt.path.join(".git").exists());
    assert!(wt.path.join("base.txt").is_file());
    assert_eq!(repo.tip("factory/001-demo").expect("tip"), fx.main_sha());
    // The worktree resolves back to the main checkout.
    let from_wt = Repo::open(&wt.path).expect("open from worktree");
    let want = std::fs::canonicalize(&fx.path).expect("canon");
    assert_eq!(std::fs::canonicalize(from_wt.root()).expect("canon"), want);
    // Creating it twice is refused.
    assert!(matches!(
        repo.create_worktree(&job()),
        Err(GitError::Refused(_))
    ));
}

#[test]
fn same_id_and_slug_in_two_projects_do_not_collide() {
    let fx = Fixture::new();
    let web = fx
        .repo()
        .with_scope("web", std::path::Path::new("apps/web"));
    let api = fx
        .repo()
        .with_scope("api", std::path::Path::new("apps/api"));
    let a = web
        .create_worktree(&web.job_ref("001", "x"))
        .expect("web worktree");
    let b = api
        .create_worktree(&api.job_ref("001", "x"))
        .expect("api worktree");
    assert_eq!(a.branch, "factory/web/001-x");
    assert_eq!(b.branch, "factory/api/001-x");
    assert_eq!(a.name, "factory-web-001-x");
    assert_eq!(b.name, "factory-api-001-x");
    assert_ne!(a.path, b.path);
    assert!(a.path.is_dir() && b.path.is_dir());
}

#[test]
fn a_worktree_name_clash_across_projects_fails_cleanly() {
    let fx = Fixture::new();
    let a001 = fx
        .repo()
        .with_scope("a-001", std::path::Path::new("apps/a1"));
    let a = fx.repo().with_scope("a", std::path::Path::new("apps/a"));
    a001.create_worktree(&a001.job_ref("001", "x"))
        .expect("first");
    let clash = a.job_ref("001", "001-x");
    let err = a.create_worktree(&clash).expect_err("clash");
    assert!(
        err.to_string()
            .contains("another job or project uses the worktree name factory-a-001-001-x"),
        "{err}"
    );
    let repo = Repository::open(&fx.path).expect("open");
    assert!(repo
        .find_branch(&clash.branch_name(), git2::BranchType::Local)
        .is_err());
}

#[test]
fn create_worktree_rejects_a_hostile_project_name() {
    let fx = Fixture::new();
    let repo = fx
        .repo()
        .with_scope("Bad/Name", std::path::Path::new("apps/web"));
    assert!(matches!(
        repo.create_worktree(&repo.job_ref("001", "x")),
        Err(GitError::BadInput(_))
    ));
}

#[test]
fn create_worktree_rejects_hostile_slugs_before_touching_the_disk() {
    let fx = Fixture::new();
    let repo = fx.repo();
    for slug in ["../evil", "Bad Slug", "a/b", "", "x\n"] {
        let bad = JobRef {
            id: "001".into(),
            slug: slug.into(),
            project: None,
        };
        assert!(
            matches!(repo.create_worktree(&bad), Err(GitError::BadInput(_))),
            "slug {slug:?}"
        );
    }
    let bad_id = JobRef {
        id: "1x".into(),
        slug: "ok".into(),
        project: None,
    };
    assert!(matches!(
        repo.create_worktree(&bad_id),
        Err(GitError::BadInput(_))
    ));
    assert!(
        !fx.path.join(".claude").exists(),
        "nothing may be created for a rejected job"
    );
}

#[test]
fn remove_worktree_removes_a_clean_worktree_and_its_branch() {
    let fx = Fixture::new();
    let repo = fx.repo();
    let wt = repo.create_worktree(&job()).expect("create");
    repo.remove_worktree(&wt, false).expect("remove");
    assert!(!wt.path.exists());
    assert!(matches!(
        repo.tip("factory/001-demo"),
        Err(GitError::NotFound(_))
    ));
}

#[test]
fn remove_worktree_refuses_untracked_work_unless_forced() {
    let fx = Fixture::new();
    let repo = fx.repo();
    let wt = repo.create_worktree(&job()).expect("create");
    std::fs::write(wt.path.join("scratch.txt"), "work in progress").expect("write");
    assert!(matches!(
        repo.remove_worktree(&wt, false),
        Err(GitError::Refused(_))
    ));
    assert!(wt.path.join("scratch.txt").is_file());
    assert!(repo.tip("factory/001-demo").is_ok());
    repo.remove_worktree(&wt, true).expect("forced remove");
    assert!(!wt.path.exists());
}

#[test]
fn remove_worktree_refuses_unmerged_commits_unless_forced() {
    let fx = Fixture::new();
    let repo = fx.repo();
    let wt = repo.create_worktree(&job()).expect("create");
    commit_files(&wt_repo(&wt), &[("job.txt", "j\n")], "job work");
    assert!(matches!(
        repo.remove_worktree(&wt, false),
        Err(GitError::Refused(_))
    ));
    assert!(wt.path.is_dir());
    assert!(repo.tip("factory/001-demo").is_ok());
    repo.remove_worktree(&wt, true).expect("forced remove");
    assert!(matches!(
        repo.tip("factory/001-demo"),
        Err(GitError::NotFound(_))
    ));
}

#[test]
fn remove_worktree_allows_a_merged_job() {
    let fx = Fixture::new();
    let repo = fx.repo();
    let wt = repo.create_worktree(&job()).expect("create");
    let head = commit_files(&wt_repo(&wt), &[("job.txt", "j\n")], "job work").to_string();
    point_branch_at(&fx.git(), "main", &head);
    repo.remove_worktree(&wt, false).expect("remove merged");
    assert!(!wt.path.exists());
}

#[test]
fn remove_worktree_never_touches_main_or_the_main_checkout() {
    let fx = Fixture::new();
    let repo = fx.repo();
    let on_main = Worktree {
        name: "x".into(),
        path: fx.path.join(".claude/worktrees/x"),
        branch: "main".into(),
        base: fx.main_sha(),
    };
    assert!(matches!(
        repo.remove_worktree(&on_main, true),
        Err(GitError::Refused(_))
    ));
    let at_root = Worktree {
        name: "factory-001-demo".into(),
        path: fx.path.clone(),
        branch: "factory/001-demo".into(),
        base: fx.main_sha(),
    };
    assert!(matches!(
        repo.remove_worktree(&at_root, true),
        Err(GitError::Refused(_))
    ));
    assert!(fx.path.join("base.txt").is_file());
    assert!(repo.tip("main").is_ok());
}

#[test]
fn merge_main_into_adds_a_merge_commit_without_rewriting_history() {
    let fx = Fixture::new();
    let repo = fx.repo();
    let wt = repo.create_worktree(&job()).expect("create");
    let old_head = commit_files(&wt_repo(&wt), &[("job.txt", "j\n")], "job work").to_string();
    commit_files(&fx.git(), &[("other.txt", "o\n")], "main moves");
    let main = fx.main_sha();
    let msg = "chore(factory): sync job 001 demo with main";
    let new_head = match repo.merge_main_into(&wt, msg).expect("sync") {
        MergeOutcome::Merged { merge_sha, .. } => merge_sha,
        other => panic!("expected Merged, got {other:?}"),
    };
    let git = fx.git();
    let commit = git
        .find_commit(git2::Oid::from_str(&new_head).expect("oid"))
        .expect("commit");
    assert_eq!(commit.parent_id(0).expect("p0").to_string(), old_head);
    assert_eq!(commit.parent_id(1).expect("p1").to_string(), main);
    assert_eq!(repo.tip("factory/001-demo").expect("tip"), new_head);
    assert!(repo.is_ancestor(&old_head, &new_head).expect("ancestor"));
    assert_eq!(fx.main_sha(), main, "main must not move");
    assert!(wt.path.join("job.txt").is_file() && wt.path.join("other.txt").is_file());
    // The stale base still reads as current after the sync.
    let check = repo
        .base_state(&wt.branch, &wt.base, &new_head)
        .expect("state");
    assert_eq!(check.state, factory_git::BaseState::Current);
}

#[test]
fn a_signed_sync_merge_has_a_gpgsig() {
    let fx = Fixture::new();
    let gpg = fake_gpg(fx.dir.path());
    signing_on(
        &fx.git(),
        &[
            ("gpg.program", gpg.to_str().expect("utf8")),
            ("user.signingkey", "ABC"),
        ],
    );
    let repo = fx.repo();
    let wt = repo.create_worktree(&job()).expect("create");
    commit_files(&wt_repo(&wt), &[("job.txt", "j\n")], "job work");
    commit_files(&fx.git(), &[("other.txt", "o\n")], "main moves");
    match repo.merge_main_into(&wt, "chore: sync").expect("sync") {
        MergeOutcome::Merged {
            merge_sha,
            unsigned,
        } => {
            assert_eq!(unsigned, None);
            assert_eq!(repo.tip(&wt.branch).expect("tip"), merge_sha);
            assert_eq!(
                signature_of(&fx.git(), &merge_sha).as_deref(),
                Some(FAKE_SIGNATURE)
            );
        }
        other => panic!("expected Merged, got {other:?}"),
    }
}

#[test]
fn merge_main_into_is_up_to_date_when_main_has_not_moved() {
    let fx = Fixture::new();
    let repo = fx.repo();
    let wt = repo.create_worktree(&job()).expect("create");
    commit_files(&wt_repo(&wt), &[("job.txt", "j\n")], "job work");
    let outcome = repo.merge_main_into(&wt, "sync").expect("sync");
    assert_eq!(outcome, MergeOutcome::UpToDate);
}

#[test]
fn merge_main_into_reports_a_conflict_and_leaves_the_worktree_untouched() {
    let fx = Fixture::new();
    let repo = fx.repo();
    let wt = repo.create_worktree(&job()).expect("create");
    let old_head = commit_files(&wt_repo(&wt), &[("base.txt", "job\n")], "job edit").to_string();
    commit_files(&fx.git(), &[("base.txt", "main\n")], "main edit");
    match repo.merge_main_into(&wt, "sync").expect("sync") {
        MergeOutcome::Conflict { paths } => assert_eq!(paths, vec!["base.txt".to_string()]),
        other => panic!("expected Conflict, got {other:?}"),
    }
    assert_eq!(repo.tip("factory/001-demo").expect("tip"), old_head);
    assert_eq!(
        std::fs::read_to_string(wt.path.join("base.txt")).expect("read"),
        "job\n"
    );
}

#[test]
fn merge_main_into_refuses_a_worktree_with_tracked_changes() {
    let fx = Fixture::new();
    let repo = fx.repo();
    let wt = repo.create_worktree(&job()).expect("create");
    commit_files(&fx.git(), &[("other.txt", "o\n")], "main moves");
    std::fs::write(wt.path.join("base.txt"), "dirty\n").expect("write");
    match repo.merge_main_into(&wt, "sync").expect("sync") {
        MergeOutcome::Refused { reason } => {
            assert!(reason.contains("tracked changes"), "reason: {reason}")
        }
        other => panic!("expected Refused, got {other:?}"),
    }
    assert_eq!(
        std::fs::read_to_string(wt.path.join("base.txt")).expect("read"),
        "dirty\n"
    );
}

#[test]
fn prune_worktrees_under_removes_registrations_in_the_folder_and_keeps_branches() {
    let fx = Fixture::new();
    let repo = fx.repo();
    let a = repo.create_worktree(&job()).expect("create a");
    let b = repo
        .create_worktree(&JobRef {
            id: "002".into(),
            slug: "gone".into(),
            project: None,
        })
        .expect("create b");
    // A stale registration: the folder is gone but the registration is left.
    std::fs::remove_dir_all(&b.path).expect("rm b");
    repo.create_worktree(&JobRef {
        id: "003".into(),
        slug: "third".into(),
        project: None,
    })
    .expect("create c");
    let mut pruned = repo
        .prune_worktrees_under(repo.worktrees_dir())
        .expect("prune")
        .pruned;
    pruned.sort();
    assert_eq!(
        pruned,
        ["factory-001-demo", "factory-002-gone", "factory-003-third"]
    );
    assert!(!a.path.exists());
    let raw = Repository::open(&fx.path).expect("open");
    assert!(raw.worktrees().expect("worktrees").is_empty());
    for branch in ["factory/001-demo", "factory/002-gone", "factory/003-third"] {
        assert!(repo.tip(branch).is_ok(), "{branch} must stay");
    }
}

#[test]
fn prune_worktrees_under_leaves_worktrees_elsewhere() {
    let fx = Fixture::new();
    let repo = fx.repo();
    let wt = repo.create_worktree(&job()).expect("create");
    let other = fx.path.join("not-the-worktrees-folder");
    std::fs::create_dir_all(&other).expect("mkdir");
    assert!(repo
        .prune_worktrees_under(&other)
        .expect("prune")
        .pruned
        .is_empty());
    assert!(wt.path.exists());
}

/// A real worktree whose folder is moved to `elsewhere`, so the test controls where it really is.
fn moved_outside(
    fx: &Fixture,
    repo: &Repo,
    id: &str,
    slug: &str,
) -> (Worktree, std::path::PathBuf) {
    let wt = repo
        .create_worktree(&JobRef {
            id: id.into(),
            slug: slug.into(),
            project: None,
        })
        .expect("create");
    let elsewhere = fx.path.join(format!("outside-{id}"));
    std::fs::rename(&wt.path, &elsewhere).expect("move");
    (wt, elsewhere)
}

#[test]
fn prune_skips_a_registered_path_with_a_parent_component() {
    let fx = Fixture::new();
    let repo = fx.repo();
    let (wt, elsewhere) = moved_outside(&fx, &repo, "001", "dots");
    // Hand-edit the registration so the path climbs out of the folder by text.
    let sneaky = repo
        .worktrees_dir()
        .join("..")
        .join("..")
        .join("outside-001/.git");
    let gitdir = fx.path.join(".git/worktrees").join(&wt.name).join("gitdir");
    std::fs::write(&gitdir, format!("{}\n", sneaky.display())).expect("gitdir");
    let report = repo
        .prune_worktrees_under(repo.worktrees_dir())
        .expect("prune");
    assert!(report.pruned.is_empty(), "{report:?}");
    assert!(
        elsewhere.join("base.txt").is_file(),
        "the folder outside must survive"
    );
}

#[test]
fn prune_skips_a_path_that_resolves_outside_through_a_symlink() {
    let fx = Fixture::new();
    let repo = fx.repo();
    let (wt, elsewhere) = moved_outside(&fx, &repo, "001", "link");
    std::os::unix::fs::symlink(&elsewhere, &wt.path).expect("symlink");
    let report = repo
        .prune_worktrees_under(repo.worktrees_dir())
        .expect("prune");
    assert!(report.pruned.is_empty(), "{report:?}");
    assert_eq!(report.skipped, std::slice::from_ref(&wt.name));
    assert!(elsewhere.join("base.txt").is_file());
}

#[test]
fn prune_leaves_a_sibling_folder_with_a_shared_prefix() {
    let fx = Fixture::new();
    let repo = fx.repo();
    let mine = fx.path.join("projects/p/worktrees");
    let sibling = fx.path.join("projects/p2/worktrees");
    let theirs = repo
        .create_worktree(&JobRef {
            id: "001".into(),
            slug: "sib".into(),
            project: None,
        })
        .expect("create");
    std::fs::create_dir_all(&sibling).expect("mkdir");
    let moved = sibling.join(&theirs.name);
    std::fs::create_dir_all(&mine).expect("mkdir");
    std::fs::rename(&theirs.path, &moved).expect("move");
    let gitdir = fx
        .path
        .join(".git/worktrees")
        .join(&theirs.name)
        .join("gitdir");
    std::fs::write(&gitdir, format!("{}\n", moved.join(".git").display())).expect("gitdir");
    let report = repo.prune_worktrees_under(&mine).expect("prune");
    assert_eq!(report, factory_git::PruneReport::default());
    assert!(moved.join("base.txt").is_file());
}
