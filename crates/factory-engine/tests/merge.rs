mod common;
use factory_engine::{merge_stage, MergeResult};

#[test]
fn merges_the_reviewed_head_with_the_driver_message() {
    let fx = common::approved_job();
    let before = common::main_tip(&fx.main);
    let MergeResult::Merged(sha) = merge_stage(&fx.driver, &fx.id).expect("merge") else {
        panic!("expected a merge");
    };
    assert_ne!(sha, before);
    let repo = git2::Repository::open(&fx.main).expect("open");
    let commit = repo
        .find_commit(git2::Oid::from_str(&sha).expect("oid"))
        .expect("commit");
    assert_eq!(
        commit.message().expect("msg").lines().next(),
        Some("feat: say hello")
    );
    assert_eq!(commit.parent_count(), 1);
    assert_eq!(commit.parent_id(0).expect("parent").to_string(), before);
    let head = repo
        .find_commit(git2::Oid::from_str(&fx.head).expect("oid"))
        .expect("head");
    assert_eq!(commit.tree_id(), head.tree_id());
    let job = fx.driver.job(&fx.id).expect("job");
    assert_eq!(job.stage, factory_core::Stage::Merged);
    let ledger =
        std::fs::read_to_string(fx.driver.job_dir(&job).join("progress.md")).expect("ledger");
    assert!(ledger.contains(&format!("Task 1: complete (merge {sha})")));
}

#[test]
fn a_base_moved_squash_is_retried_and_merges() {
    let fx = common::approved_job();
    fx.driver.repo().fail_next_merge_squash_with_base_moved();
    let before = common::main_tip(&fx.main);
    let MergeResult::Merged(sha) = merge_stage(&fx.driver, &fx.id).expect("merge") else {
        panic!("expected a merge after the retry");
    };
    assert_ne!(sha, before);
    let job = fx.driver.job(&fx.id).expect("job");
    assert_eq!(job.stage, factory_core::Stage::Merged);
}

#[test]
fn a_blocking_untracked_file_parks_the_job_and_leaves_main_alone() {
    let fx = common::approved_job();
    // The reviewed change adds docs/hello.txt, so an untracked file at that path blocks the merge.
    std::fs::create_dir_all(fx.main.join("docs")).expect("mkdir");
    std::fs::write(fx.main.join("docs/hello.txt"), "mine").expect("write");
    let before = common::main_tip(&fx.main);
    let MergeResult::Parked(reason) = merge_stage(&fx.driver, &fx.id).expect("stage") else {
        panic!("expected a park");
    };
    assert!(!reason.is_empty());
    assert_eq!(common::main_tip(&fx.main), before);
    assert_eq!(
        std::fs::read_to_string(fx.main.join("docs/hello.txt")).expect("read"),
        "mine"
    );
    let job = fx.driver.job(&fx.id).expect("job");
    assert_eq!(job.stage, factory_core::Stage::NeedsHuman);
    assert_eq!(job.reason.as_deref(), Some(reason.as_str()));
}

#[test]
fn merge_refuses_an_out_of_scope_head() {
    let fx = common::approved_scoped_job(&["apps/web/ok.txt", "README.md"]);
    let before = common::main_tip(&fx.main);
    let MergeResult::Parked(reason) = merge_stage(&fx.driver, &fx.id).expect("stage") else {
        panic!("expected a park");
    };
    assert_eq!(reason, "the job changed files outside apps/web: README.md");
    assert_eq!(common::main_tip(&fx.main), before);
    let job = fx.driver.job(&fx.id).expect("job");
    assert_eq!(job.stage, factory_core::Stage::NeedsHuman);
}

#[test]
fn an_in_scope_head_merges() {
    let fx = common::approved_scoped_job(&["apps/web/ok.txt"]);
    assert!(matches!(
        merge_stage(&fx.driver, &fx.id).expect("stage"),
        MergeResult::Merged(_)
    ));
}

#[test]
fn a_scoped_job_with_a_merged_base_resumes() {
    let fx = common::approved_scoped_job(&["apps/web/a.txt"]);
    let sha = common::merge_by_hand(&fx);
    let r = merge_stage(&fx.driver, &fx.id).expect("stage");
    assert_eq!(r, MergeResult::Merged(sha.clone()));
    assert_eq!(common::main_tip(&fx.main), sha);
}

#[test]
fn a_scoped_job_merged_with_a_merge_commit_resumes() {
    let fx = common::approved_scoped_job(&["apps/web/a.txt"]);
    let merge = common::merge_by_hand_no_ff(&fx);
    let later = common::commit_file(&fx.main, "apps/api/later.txt", "x");
    assert_ne!(later, merge);
    let r = merge_stage(&fx.driver, &fx.id).expect("stage");
    assert_eq!(r, MergeResult::Merged(later.clone()));
    assert_eq!(common::main_tip(&fx.main), later);
}

#[test]
fn a_moved_branch_tip_parks_without_merging() {
    let fx = common::approved_job();
    common::commit_file(&common::worktree_of(&fx), "late.txt", "x");
    let before = common::main_tip(&fx.main);
    assert!(matches!(
        merge_stage(&fx.driver, &fx.id).expect("stage"),
        MergeResult::Parked(_)
    ));
    assert_eq!(common::main_tip(&fx.main), before);
}

#[test]
fn a_dirty_main_parks_as_main_busy() {
    let fx = common::approved_job();
    std::fs::write(fx.main.join("README.md"), "dirty").expect("write");
    let r = merge_stage(&fx.driver, &fx.id).expect("stage");
    assert!(
        matches!(&r, MergeResult::Parked(m) if m.starts_with("main busy")),
        "got {r:?}"
    );
}

#[test]
fn main_moved_triggers_a_sync_then_merges() {
    let fx = common::approved_job();
    common::commit_file(&fx.main, "other.md", "o");
    let before = fx.driver.job(&fx.id).expect("job").head.expect("head");
    let r = merge_stage(&fx.driver, &fx.id).expect("stage");
    assert!(matches!(r, MergeResult::Merged(_)), "got {r:?}");
    let job = fx.driver.job(&fx.id).expect("job");
    assert_eq!(job.syncs, 1);
    // The sync merge commit stays on the job branch and never reaches main.
    let synced = job.head.expect("head");
    assert_ne!(synced, before);
    let repo = git2::Repository::open(&fx.main).expect("open");
    let tip = repo
        .find_commit(git2::Oid::from_str(&common::main_tip(&fx.main)).expect("oid"))
        .expect("tip");
    assert_eq!(tip.parent_count(), 1);
    assert!(!fx
        .driver
        .repo()
        .is_ancestor(&synced, &tip.id().to_string())
        .expect("ancestor"));
}

#[test]
fn another_projects_merge_is_not_out_of_scope_after_a_sync() {
    let fx = common::approved_scoped_job(&["apps/web/ok.md"]);
    // Project api merges into main after the web job forked.
    common::commit_file(&fx.main, "apps/api/merged.txt", "api\n");
    let r = merge_stage(&fx.driver, &fx.id).expect("stage");
    assert!(matches!(r, MergeResult::Merged(_)), "got {r:?}");
    assert_eq!(fx.driver.job(&fx.id).expect("job").syncs, 1);
    // The synced head is still in scope.
    let job = fx.driver.job(&fx.id).expect("job");
    let head = job.head.expect("head");
    assert_eq!(
        factory_engine::scope_violation(fx.driver.repo(), &head).expect("scope"),
        None
    );
}

#[test]
fn another_projects_large_merge_does_not_trip_the_diff_cap_after_a_sync() {
    let config = factory_core::Config {
        diff_cap_lines: 10,
        ..factory_core::Config::default()
    };
    let fx = common::approved_scoped_job_with(&["apps/web/ok.md"], config);
    // Project api merges a change far over the cap after the web job forked.
    let big = "line\n".repeat(60);
    common::commit_file(&fx.main, "apps/api/big.txt", &big);
    let r = merge_stage(&fx.driver, &fx.id).expect("stage");
    assert!(matches!(r, MergeResult::Merged(_)), "got {r:?}");
    let job = fx.driver.job(&fx.id).expect("job");
    assert_eq!(job.syncs, 1);
    // The whole diff does not list the sibling project's file. The sync round diff, which starts
    // at the old head, does list it by design.
    let old_head = job.prev_head.clone().expect("prev head");
    let round_mark = format!("review-{}..", &old_head[..7]);
    let dir = fx.driver.job_dir(&job);
    for entry in std::fs::read_dir(&dir).expect("job dir").flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let whole = name.starts_with("review-") && !name.starts_with(&round_mark);
        if whole && (name.ends_with(".diff") || name.ends_with(".stat")) {
            let text = std::fs::read_to_string(entry.path()).unwrap_or_default();
            assert!(!text.contains("apps/api/big.txt"), "{name} lists it");
        }
    }
}

#[test]
fn a_sync_conflict_parks() {
    let fx = common::approved_job();
    let wt = common::worktree_of(&fx);
    common::commit_file(&wt, "same.txt", "branch");
    // Re-review is out of scope here: record the new head as the reviewed head.
    common::record_head(&fx, &common::branch_tip(&fx));
    common::commit_file(&fx.main, "same.txt", "main");
    let r = merge_stage(&fx.driver, &fx.id).expect("stage");
    assert!(
        matches!(&r, MergeResult::Parked(m) if m.contains("conflict")),
        "got {r:?}"
    );
    assert_eq!(
        fx.driver.job(&fx.id).expect("job").stage,
        factory_core::Stage::NeedsHuman
    );
}

#[test]
fn a_third_sync_is_refused() {
    let fx = common::approved_job();
    fx.driver
        .store()
        .update_job(&fx.id, |j| {
            j.syncs = 2;
            Ok(())
        })
        .expect("syncs");
    common::commit_file(&fx.main, "other.txt", "o");
    let before = common::main_tip(&fx.main);
    let r = merge_stage(&fx.driver, &fx.id).expect("stage");
    assert!(
        matches!(&r, MergeResult::Parked(m) if m.contains("syncs")),
        "got {r:?}"
    );
    assert_eq!(common::main_tip(&fx.main), before);
}

#[test]
fn park_on_an_unparked_job_writes_an_other_record() {
    let fx = common::approved_job();
    factory_engine::park(&fx.driver, &fx.id, "main busy").expect("park");
    let job = fx.driver.job(&fx.id).expect("job");
    assert_eq!(job.stage, factory_core::Stage::NeedsHuman);
    assert_eq!(job.park_kind.as_deref(), Some("other"));
    let rec = factory_core::ParkRecord::read(&fx.driver.job_dir(&job)).expect("park.json");
    assert_eq!(rec.kind, factory_core::ParkKind::Other);
    assert_eq!(rec.reason, "main busy");
}

#[test]
fn park_keeps_the_record_of_a_job_that_is_already_parked() {
    let fx = common::approved_job();
    let job = fx.driver.job(&fx.id).expect("job");
    let dir = fx.driver.job_dir(&job);
    // This is what a failed check inside the sync leaves behind.
    let part = factory_core::ParkPart::new("Checks", "checks.md", "FAIL cargo check");
    let rec = factory_core::ParkRecord::new(
        factory_core::ParkKind::ChecksFailed,
        "checks failed",
        &fx.id,
        job.round,
        7,
        vec![part],
    );
    rec.write(&dir).expect("write record");
    fx.driver
        .store()
        .update_job(&fx.id, |j| {
            j.park_kind = Some("checks-failed".to_string());
            j.park_at = Some(7);
            j.set_stage(
                factory_core::Stage::NeedsHuman,
                Some("checks failed"),
                false,
                7.0,
            )
        })
        .expect("park job");
    factory_engine::park(&fx.driver, &fx.id, "after sync: checks failed").expect("park");
    let job = fx.driver.job(&fx.id).expect("job");
    assert_eq!(job.park_kind.as_deref(), Some("checks-failed"));
    assert_eq!(job.park_at, Some(7));
    assert_eq!(job.reason.as_deref(), Some("after sync: checks failed"));
    let rec = factory_core::ParkRecord::read(&dir).expect("park.json");
    assert_eq!(rec.kind, factory_core::ParkKind::ChecksFailed);
    assert_eq!(rec.parts.len(), 1);
}

#[test]
fn a_base_off_the_base_branch_parks_with_the_branch_name() {
    let config = factory_core::Config {
        base_branch: "trunk".to_string(),
        ..factory_core::Config::default()
    };
    let fx = common::approved_job_config(common::approving_runner(3), config);
    // The branch trunk has its own root commit, so the job base is not on it.
    let repo = git2::Repository::open(&fx.main).expect("open");
    let sig = git2::Signature::now("t", "t@example.com").expect("sig");
    let tree = repo
        .find_tree(repo.treebuilder(None).expect("tb").write().expect("tree"))
        .expect("find");
    let root = repo
        .commit(None, &sig, &sig, "root", &tree, &[])
        .expect("commit");
    repo.branch("trunk", &repo.find_commit(root).expect("commit"), true)
        .expect("branch");
    let r = merge_stage(&fx.driver, &fx.id).expect("stage");
    assert!(
        matches!(&r, MergeResult::Parked(m) if m.contains("not on trunk")),
        "got {r:?}"
    );
}

/// A fixture whose base is `trunk` while a local branch `main` also exists. The checkout sits on trunk.
fn trunk_fixture() -> common::MergeFixture {
    let config = factory_core::Config {
        base_branch: "trunk".to_string(),
        ..factory_core::Config::default()
    };
    let fx = common::approved_job_config(common::approving_runner(3), config);
    let repo = git2::Repository::open(&fx.main).expect("open");
    repo.set_head("refs/heads/trunk").expect("head on trunk");
    repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
        .expect("checkout");
    fx
}

fn tip_of(fx: &common::MergeFixture, branch: &str) -> String {
    let repo = git2::Repository::open(&fx.main).expect("open");
    let id = repo
        .revparse_single(branch)
        .expect("branch")
        .peel_to_commit()
        .expect("commit")
        .id();
    id.to_string()
}

#[test]
fn a_sync_merges_the_base_branch_and_leaves_main_alone() {
    let fx = trunk_fixture();
    let main_before = tip_of(&fx, "main");
    common::commit_file(&fx.main, "other.md", "o");
    let r = merge_stage(&fx.driver, &fx.id).expect("stage");
    assert!(matches!(r, MergeResult::Merged(_)), "got {r:?}");
    assert_eq!(fx.driver.job(&fx.id).expect("job").syncs, 1);
    assert_eq!(
        tip_of(&fx, "main"),
        main_before,
        "the branch main is untouched"
    );
    assert!(
        fx.main.join("docs/hello.txt").exists(),
        "the job reached trunk"
    );
}

#[test]
fn the_sync_cap_text_names_the_base_branch() {
    let fx = trunk_fixture();
    fx.driver
        .store()
        .update_job(&fx.id, |j| {
            j.syncs = 2;
            Ok(())
        })
        .expect("syncs");
    common::commit_file(&fx.main, "other.txt", "o");
    let r = merge_stage(&fx.driver, &fx.id).expect("stage");
    assert!(
        matches!(&r, MergeResult::Parked(m) if m.starts_with("trunk moved again after 2 syncs")),
        "got {r:?}"
    );
}

/// Holds the merge lock of the repo at `main` for `hold`, and signals once it is taken.
fn hold_merge_lock(
    main: &std::path::Path,
    hold: std::time::Duration,
) -> (std::thread::JoinHandle<()>, std::sync::mpsc::Receiver<()>) {
    let (tx, rx) = std::sync::mpsc::channel();
    let main = main.to_path_buf();
    let handle = std::thread::spawn(move || {
        let repo = factory_git::Repo::open(&main).expect("open");
        let _lock =
            factory_engine::lock_repo_merge(&repo, std::time::Duration::ZERO).expect("lock");
        tx.send(()).expect("signal");
        std::thread::sleep(hold);
    });
    (handle, rx)
}

#[test]
fn merge_waits_for_the_repo_lock() {
    let mut fx = common::approved_job();
    fx.driver
        .set_merge_lock_wait(std::time::Duration::from_secs(5));
    let (handle, taken) = hold_merge_lock(&fx.main, std::time::Duration::from_millis(300));
    taken.recv().expect("lock taken");
    let started = std::time::Instant::now();
    let r = merge_stage(&fx.driver, &fx.id).expect("stage");
    assert!(matches!(r, MergeResult::Merged(_)), "got {r:?}");
    assert!(
        started.elapsed() >= std::time::Duration::from_millis(200),
        "the merge did not wait for the lock"
    );
    handle.join().expect("holder");
}

#[test]
fn merge_parks_when_the_lock_wait_runs_out() {
    let mut fx = common::approved_job();
    fx.driver
        .set_merge_lock_wait(std::time::Duration::from_millis(100));
    let (handle, taken) = hold_merge_lock(&fx.main, std::time::Duration::from_millis(1500));
    taken.recv().expect("lock taken");
    let before = common::main_tip(&fx.main);
    let r = merge_stage(&fx.driver, &fx.id).expect("stage");
    assert!(
        matches!(&r, MergeResult::Parked(m) if m.contains("another project is merging")),
        "got {r:?}"
    );
    assert_eq!(common::main_tip(&fx.main), before);
    let job = fx.driver.job(&fx.id).expect("job");
    assert_eq!(job.stage, factory_core::Stage::NeedsHuman);
    handle.join().expect("holder");
}

#[test]
fn busy_checkout_that_clears_under_the_lock_does_not_park() {
    let mut fx = common::approved_job();
    fx.driver
        .set_merge_lock_wait(std::time::Duration::from_secs(5));
    // The holder plays a project mid-merge: it dirties main under the lock, then cleans up.
    let (tx, taken) = std::sync::mpsc::channel();
    let main = fx.main.clone();
    let holder = std::thread::spawn(move || {
        let repo = factory_git::Repo::open(&main).expect("open");
        let _lock =
            factory_engine::lock_repo_merge(&repo, std::time::Duration::ZERO).expect("lock");
        std::fs::write(main.join("README.md"), "dirty").expect("dirty");
        tx.send(()).expect("signal");
        std::thread::sleep(std::time::Duration::from_millis(300));
        std::fs::write(main.join("README.md"), "hello\n").expect("restore");
    });
    taken.recv().expect("main is dirty");
    let r = merge_stage(&fx.driver, &fx.id).expect("stage");
    assert!(matches!(r, MergeResult::Merged(_)), "got {r:?}");
    holder.join().expect("holder");
}

#[test]
fn really_dirty_checkout_still_parks() {
    let fx = common::approved_job();
    std::fs::write(fx.main.join("README.md"), "dirty").expect("write");
    let before = common::main_tip(&fx.main);
    let r = merge_stage(&fx.driver, &fx.id).expect("stage");
    assert!(
        matches!(&r, MergeResult::Parked(m) if m.starts_with("main busy")),
        "got {r:?}"
    );
    assert_eq!(common::main_tip(&fx.main), before);
}

/// A scoped driver with its own state and worktree folders, over the shared repo at `main`.
fn scoped_driver(
    tmp: &std::path::Path,
    main: &std::path::Path,
    project: &str,
    subpath: &str,
) -> factory_engine::Driver {
    let mut layout = factory_core::Layout::in_repo(main);
    layout.state_dir = tmp.join(project).join("state");
    layout.jobs_dir = tmp.join(project).join("jobs");
    layout.worktrees_dir = tmp.join(project).join("worktrees");
    layout.scope = Some(factory_core::Scope {
        project: project.into(),
        subpath: std::path::PathBuf::from(subpath),
    });
    let runner = common::approving_runner(3);
    let factory: factory_engine::RunnerFactory = Box::new(move |_job_id| runner.clone());
    factory_engine::Driver::new(
        layout,
        common::test_config(factory_core::Config::default()),
        factory,
    )
    .expect("driver")
}

/// Gives the driver an approved job `001` that adds `file`, inside its project folder.
fn add_approved_job(driver: &factory_engine::Driver, project: &str, file: &str) {
    let wt = driver
        .repo()
        .create_worktree(&factory_git::JobRef {
            id: "001".into(),
            slug: "hello".into(),
            project: Some(project.into()),
        })
        .expect("worktree");
    let head = common::commit_file(&wt.path, file, "x\n");
    let mut job = factory_core::Job::new(
        "001",
        "2026-10-13-001-hello",
        "hello",
        "2026-10-13",
        "say hello",
        0.0,
    );
    job.worktree = Some(wt.path.to_string_lossy().to_string());
    job.branch = wt.branch.clone();
    job.base = Some(wt.base.clone());
    job.head = Some(head);
    job.set_stage(factory_core::Stage::Approve, None, false, 1.0)
        .expect("stage");
    let dir = driver.job_dir(&job);
    std::fs::create_dir_all(&dir).expect("job dir");
    std::fs::write(dir.join("plan.md"), "- [ ] Task 1: hello\n").expect("plan");
    driver.ledger(&job).create("# SDD ledger").expect("ledger");
    driver
        .store()
        .update(|b| {
            b.jobs.push(job);
            Ok(())
        })
        .expect("board");
}

#[test]
fn two_projects_merge_into_one_repo() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let main = tmp.path().join("repo");
    common::init_repo(&main);
    common::commit_file(&main, "apps/web/index.txt", "web\n");
    common::commit_file(&main, "apps/api/index.txt", "api\n");
    // Drivers are not Send, so each thread builds its own. A mutex keeps the setup serial.
    let setup = std::sync::Arc::new(std::sync::Mutex::new(()));
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
    let mut handles = Vec::new();
    for (project, subpath, file) in [
        ("web", "apps/web", "apps/web/new.md"),
        ("api", "apps/api", "apps/api/new.md"),
    ] {
        let (tmp, main) = (tmp.path().to_path_buf(), main.clone());
        let (setup, barrier) = (setup.clone(), barrier.clone());
        handles.push(std::thread::spawn(move || {
            let driver = {
                let _serial = setup.lock().expect("setup");
                let driver = scoped_driver(&tmp, &main, project, subpath);
                add_approved_job(&driver, project, file);
                driver
            };
            barrier.wait();
            let r = merge_stage(&driver, "001").expect("stage");
            assert!(matches!(r, MergeResult::Merged(_)), "{project}: {r:?}");
            driver.job("001").expect("job").stage
        }));
    }
    for handle in handles {
        assert_eq!(handle.join().expect("thread"), factory_core::Stage::Merged);
    }
    // Both changes are in main's tree and both job commits are in its history.
    let repo = git2::Repository::open(&main).expect("open");
    let main_id = repo.revparse_single("main").expect("main").id();
    let tree = repo
        .find_commit(main_id)
        .expect("commit")
        .tree()
        .expect("tree");
    for file in ["apps/web/new.md", "apps/api/new.md"] {
        assert!(tree.get_path(std::path::Path::new(file)).is_ok(), "{file}");
    }
    for name in ["web/001-hello", "api/001-hello"] {
        let landed = repo
            .find_reference(&format!("refs/factory/landed/{name}"))
            .expect("landed ref")
            .target()
            .expect("target");
        assert!(
            landed == main_id || repo.graph_descendant_of(main_id, landed).expect("graph"),
            "{name} was lost"
        );
    }
}

/// Records a last review with the given verdict, before the merge.
fn set_verdict(fx: &common::MergeFixture, verdict: &str, blockers: u32) {
    fx.driver
        .store()
        .update_job(&fx.id, |j| {
            j.last_review = Some(factory_core::LastReview {
                round: 1,
                verdict: verdict.into(),
                blockers,
                file: "review-code-r1.md".into(),
                source: "build".into(),
            });
            let state = if verdict == "approve" {
                factory_core::ReviewState::Pass
            } else {
                factory_core::ReviewState::Changes
            };
            j.set_review("code", state);
            Ok(())
        })
        .expect("last review");
}

#[test]
fn a_main_busy_hint_names_waive_while_changes_are_open() {
    let fx = common::approved_job();
    set_verdict(&fx, "changes", 1);
    std::fs::write(fx.main.join("README.md"), "dirty").expect("write");
    let r = merge_stage(&fx.driver, &fx.id).expect("stage");
    assert!(
        matches!(&r, MergeResult::Parked(m) if m.starts_with("main busy")),
        "{r:?}"
    );
    let job = fx.driver.job(&fx.id).expect("job");
    let rec = factory_core::ParkRecord::read(&fx.driver.job_dir(&job)).expect("park.json");
    let part = rec
        .parts
        .iter()
        .find(|p| p.title == "Main checkout")
        .expect("main checkout part");
    assert!(
        part.text
            .contains("then run factory approve 001 --waive \"<reason>\" again."),
        "{}",
        part.text
    );
}

#[test]
fn a_main_busy_hint_is_plain_approve_after_an_approving_review() {
    let fx = common::approved_job();
    set_verdict(&fx, "approve", 0);
    std::fs::write(fx.main.join("README.md"), "dirty").expect("write");
    merge_stage(&fx.driver, &fx.id).expect("stage");
    let job = fx.driver.job(&fx.id).expect("job");
    let rec = factory_core::ParkRecord::read(&fx.driver.job_dir(&job)).expect("park.json");
    let text = &rec.parts.last().expect("part").text;
    assert!(
        text.contains("then run factory approve 001 again."),
        "{text}"
    );
}

#[test]
fn a_main_busy_park_says_approve_retries_the_merge() {
    let fx = common::approved_job();
    set_verdict(&fx, "approve", 0);
    std::fs::write(fx.main.join("README.md"), "dirty").expect("write");
    merge_stage(&fx.driver, &fx.id).expect("stage");
    let job = fx.driver.job(&fx.id).expect("job");
    let rec = factory_core::ParkRecord::read(&fx.driver.job_dir(&job)).expect("park.json");
    let text = &rec.parts.last().expect("part").text;
    assert!(text.contains("Plain approve retries the merge"), "{text}");
    assert!(text.contains("factory approve 001"), "{text}");
}

#[test]
fn a_root_job_does_not_park_no_checks_for_files_main_changed_after_a_sync() {
    let fx = common::approved_job();
    // Main gains a code file that no check covers after the job forked.
    common::commit_file(&fx.main, "scripts/x.sh", "echo x\n");
    let r = merge_stage(&fx.driver, &fx.id).expect("stage");
    assert!(matches!(r, MergeResult::Merged(_)), "got {r:?}");
    assert_eq!(fx.driver.job(&fx.id).expect("job").syncs, 1);
}

fn assert_resume(fx: &common::MergeFixture, want: Option<factory_core::ResumeAt>) {
    let job = fx.driver.job(&fx.id).expect("job");
    assert_eq!(job.stage, factory_core::Stage::NeedsHuman);
    assert_eq!(job.park_resume, want, "board");
    let rec = factory_core::ParkRecord::read(&fx.driver.job_dir(&job)).expect("park.json");
    assert_eq!(rec.resume, want, "park.json");
}

#[test]
fn main_busy_parks_with_resume_merge() {
    let fx = common::approved_job();
    std::fs::write(fx.main.join("README.md"), "dirty").expect("write");
    let r = merge_stage(&fx.driver, &fx.id).expect("stage");
    assert!(matches!(r, MergeResult::Parked(_)), "got {r:?}");
    assert_resume(&fx, Some(factory_core::ResumeAt::Merge));
    let job = fx.driver.job(&fx.id).expect("job");
    let rec = factory_core::ParkRecord::read(&fx.driver.job_dir(&job)).expect("park.json");
    assert_eq!(rec.next[0], "factory retry 001");
}

#[test]
fn merge_lock_busy_parks_with_resume_merge() {
    let mut fx = common::approved_job();
    fx.driver
        .set_merge_lock_wait(std::time::Duration::from_millis(100));
    let (handle, taken) = hold_merge_lock(&fx.main, std::time::Duration::from_millis(1500));
    taken.recv().expect("lock taken");
    let r = merge_stage(&fx.driver, &fx.id).expect("stage");
    assert!(
        matches!(&r, MergeResult::Parked(m) if m.contains("another project is merging")),
        "got {r:?}"
    );
    assert_resume(&fx, Some(factory_core::ResumeAt::Merge));
    handle.join().expect("holder");
}

#[test]
fn tip_differs_parks_with_resume_rereview() {
    let fx = common::approved_job();
    common::commit_file(&common::worktree_of(&fx), "late.txt", "x");
    let r = merge_stage(&fx.driver, &fx.id).expect("stage");
    assert!(matches!(r, MergeResult::Parked(_)), "got {r:?}");
    assert_resume(&fx, Some(factory_core::ResumeAt::Rereview));
}

#[test]
fn max_syncs_parks_with_resume_sync() {
    let fx = common::approved_job();
    fx.driver
        .store()
        .update_job(&fx.id, |j| {
            j.syncs = factory_engine::MAX_SYNCS;
            Ok(())
        })
        .expect("syncs");
    common::commit_file(&fx.main, "other.md", "o");
    let r = merge_stage(&fx.driver, &fx.id).expect("stage");
    assert!(
        matches!(&r, MergeResult::Parked(m) if m.contains("moved again after 2 syncs")),
        "got {r:?}"
    );
    assert_resume(&fx, Some(factory_core::ResumeAt::Sync));
}

#[test]
fn a_sync_conflict_in_the_merge_stage_parks_without_resume() {
    let fx = common::approved_job();
    let wt = common::worktree_of(&fx);
    common::commit_file(&wt, "same.txt", "branch");
    common::record_head(&fx, &common::branch_tip(&fx));
    common::commit_file(&fx.main, "same.txt", "main");
    let r = merge_stage(&fx.driver, &fx.id).expect("stage");
    assert!(
        matches!(&r, MergeResult::Parked(m) if m.contains("conflict")),
        "got {r:?}"
    );
    assert_resume(&fx, None);
}

#[test]
fn a_failed_auto_sync_review_parks_with_resume_rereview() {
    let inner = common::approving_runner(3);
    let failing = common::RoleFailing::new(
        "reviewer",
        factory_agent::StopReason::Failed,
        1,
        inner.clone(),
    );
    let fx = common::approved_job_dyn(
        std::sync::Arc::new(failing),
        inner,
        factory_core::Config::default(),
    );
    common::commit_file(&fx.main, "other.md", "o");
    let r = merge_stage(&fx.driver, &fx.id).expect("stage");
    assert!(
        matches!(&r, MergeResult::Parked(m) if m.contains("review failed")),
        "got {r:?}"
    );
    let job = fx.driver.job(&fx.id).expect("job");
    assert_eq!(job.park_kind.as_deref(), Some("review-failed"));
    assert_resume(&fx, Some(factory_core::ResumeAt::Rereview));
}

/// Runs the inner runner, but first blocks the sync review file so that writing it fails.
struct BlockSyncReviewFile {
    dir: std::sync::Mutex<Option<std::path::PathBuf>>,
    inner: std::sync::Arc<common::ScriptedRunner>,
}

impl factory_agent::AgentRunner for BlockSyncReviewFile {
    fn run(&self, spec: &factory_agent::AgentSpec) -> factory_agent::AgentRun {
        if spec.role == "reviewer" {
            if let Some(dir) = self.dir.lock().expect("dir").as_ref() {
                // A directory where the review file belongs makes the write fail.
                for round in 0..=3 {
                    let _ = std::fs::create_dir(dir.join(format!("review-code-r{round}-sync1.md")));
                }
            }
        }
        self.inner.run(spec)
    }
}

#[test]
fn an_error_after_an_auto_sync_parks_with_resume_rereview() {
    let inner = common::approving_runner(3);
    let blocker = std::sync::Arc::new(BlockSyncReviewFile {
        dir: std::sync::Mutex::new(None),
        inner: inner.clone(),
    });
    let fx = common::approved_job_dyn(blocker.clone(), inner, factory_core::Config::default());
    let job = fx.driver.job(&fx.id).expect("job");
    *blocker.dir.lock().expect("dir") = Some(fx.driver.job_dir(&job));
    common::commit_file(&fx.main, "other.md", "o");
    let r = merge_stage(&fx.driver, &fx.id).expect("stage");
    assert!(
        matches!(&r, MergeResult::Parked(m) if m.starts_with("merge failed")),
        "got {r:?}"
    );
    // The head moved in the sync and was never reviewed, so a retry must not merge it.
    assert_resume(&fx, Some(factory_core::ResumeAt::Rereview));
}

#[test]
fn a_merge_commit_carries_the_driver_built_message() {
    let fx = common::approved_job();
    let job = fx.driver.job(&fx.id).expect("job");
    std::fs::write(
        fx.driver.job_dir(&job).join("plan.md"),
        "# Hello\n\n**Commit:** feat(docs): add the hello file\n\n### Task 1: hello\n",
    )
    .expect("plan");
    let MergeResult::Merged(sha) = merge_stage(&fx.driver, &fx.id).expect("merge") else {
        panic!("expected a merge");
    };
    let repo = git2::Repository::open(&fx.main).expect("open");
    let commit = repo
        .find_commit(git2::Oid::from_str(&sha).expect("oid"))
        .expect("commit");
    let message = commit.message().expect("msg");
    assert!(
        message.starts_with("feat(docs): add the hello file\n"),
        "{message}"
    );
    assert!(message.contains("Factory-Job: 001"), "{message}");
}

#[test]
fn no_message_agent_runs_for_a_merge_or_a_sync() {
    let fx = common::approved_job_with(std::sync::Arc::new(common::scripted(vec![common::reply(
        "ok\nVERDICT: APPROVE",
    )])));
    // Main moves on, so the merge syncs it into the job branch first.
    common::commit_file(&fx.main, "other.md", "o");
    assert!(matches!(
        merge_stage(&fx.driver, &fx.id).expect("merge"),
        MergeResult::Merged(_)
    ));
}

/// Puts the files of the job head on main as one commit without its history, as a person would.
fn squash_by_hand(fx: &common::MergeFixture) -> String {
    common::commit_file(&fx.main, "docs/hello.txt", "hello\n");
    // Another message keeps this commit from equaling the job head when both are made in one second.
    common::amend_head(&fx.main, "squash by hand")
}

/// The branch name of the job.
fn branch_of(fx: &common::MergeFixture) -> String {
    fx.driver.job(&fx.id).expect("job").branch
}

/// The commits reachable from main, newest first, as `(summary, parent count)`.
fn main_log(fx: &common::MergeFixture) -> Vec<(String, usize)> {
    let repo = git2::Repository::open(&fx.main).expect("open");
    let mut walk = repo.revwalk().expect("revwalk");
    walk.push_ref("refs/heads/main").expect("main");
    walk.map(|id| {
        let commit = repo.find_commit(id.expect("id")).expect("commit");
        (
            commit.summary().unwrap_or("").to_string(),
            commit.parent_count(),
        )
    })
    .collect()
}

#[test]
fn files_already_on_the_base_end_as_merged() {
    let fx = common::approved_job();
    let sha = squash_by_hand(&fx);
    let r = merge_stage(&fx.driver, &fx.id).expect("stage");
    assert_eq!(r, MergeResult::Merged(sha.clone()));
    assert_eq!(common::main_tip(&fx.main), sha);
    let job = fx.driver.job(&fx.id).expect("job");
    assert_eq!(job.stage, factory_core::Stage::Merged);
    assert_eq!(job.syncs, 0);
    assert!(
        fx.ledger()
            .contains("the files of this job were already on main, no commit added"),
        "{}",
        fx.ledger()
    );
    assert!(fx
        .driver
        .repo()
        .landed(&job.branch, &fx.head)
        .expect("landed"));
}

#[test]
fn a_job_lands_as_one_commit_without_wip_commits() {
    let fx = common::approved_job();
    let wt = common::worktree_of(&fx);
    common::commit_file(&wt, "second.txt", "two\n");
    let head = common::amend_head(&wt, "wip: fix round 2");
    common::record_head(&fx, &head);
    let before = main_log(&fx).len();
    let old_tip = common::main_tip(&fx.main);
    let MergeResult::Merged(sha) = merge_stage(&fx.driver, &fx.id).expect("merge") else {
        panic!("expected a merge");
    };
    let log = main_log(&fx);
    assert_eq!(log.len(), before + 1);
    assert!(log.iter().all(|(s, _)| !s.starts_with("wip:")), "{log:?}");
    assert_eq!(log[0], ("feat: say hello".to_string(), 1));
    let repo = git2::Repository::open(&fx.main).expect("open");
    let commit = repo
        .find_commit(git2::Oid::from_str(&sha).expect("oid"))
        .expect("commit");
    assert_eq!(commit.parent_id(0).expect("parent").to_string(), old_tip);
    let head = repo
        .find_commit(git2::Oid::from_str(&head).expect("oid"))
        .expect("head");
    assert_eq!(commit.tree_id(), head.tree_id());
}

#[test]
fn a_crash_after_the_landing_adds_no_second_commit() {
    let fx = common::approved_job();
    let factory_git::MergeOutcome::Merged { merge_sha, .. } = fx
        .driver
        .repo()
        .merge_squash(&branch_of(&fx), &fx.head, "feat: say hello")
        .expect("squash")
    else {
        panic!("expected a squash");
    };
    let r = merge_stage(&fx.driver, &fx.id).expect("stage");
    assert_eq!(r, MergeResult::Merged(merge_sha.clone()));
    assert_eq!(common::main_tip(&fx.main), merge_sha);
}

#[test]
fn a_crash_before_the_landing_merges_again() {
    let fx = common::approved_job();
    let branch = branch_of(&fx);
    // The refs were written, but main did not move, so the landed commit is not on main.
    fx.driver
        .repo()
        .record_landed(&branch, &fx.head, &fx.head)
        .expect("record");
    let before = main_log(&fx).len();
    let MergeResult::Merged(sha) = merge_stage(&fx.driver, &fx.id).expect("stage") else {
        panic!("expected a merge");
    };
    assert_eq!(main_log(&fx).len(), before + 1);
    assert_eq!(common::main_tip(&fx.main), sha);
    let repo = git2::Repository::open(&fx.main).expect("open");
    let landed = repo
        .find_reference("refs/factory/landed/001-hello")
        .expect("landed ref")
        .target()
        .expect("target");
    assert_eq!(landed.to_string(), sha);
}

#[test]
fn a_hand_squash_with_newer_commits_syncs_and_ends_as_merged() {
    let fx = common::approved_job();
    squash_by_hand(&fx);
    let later = common::commit_file(&fx.main, "later.md", "later\n");
    let r = merge_stage(&fx.driver, &fx.id).expect("stage");
    assert!(matches!(r, MergeResult::Merged(_)), "got {r:?}");
    assert_eq!(common::main_tip(&fx.main), later);
    assert_eq!(fx.driver.job(&fx.id).expect("job").syncs, 1);
}

#[test]
fn a_deleted_branch_after_a_hand_squash_ends_as_merged() {
    let fx = common::approved_job();
    let sha = squash_by_hand(&fx);
    let job = fx.driver.job(&fx.id).expect("job");
    let path = std::path::PathBuf::from(job.worktree.clone().expect("worktree"));
    let wt = factory_git::Worktree {
        name: path
            .file_name()
            .expect("name")
            .to_string_lossy()
            .into_owned(),
        path,
        branch: job.branch.clone(),
        base: job.base.clone().expect("base"),
    };
    fx.driver.repo().remove_worktree(&wt, true).expect("remove");
    let r = merge_stage(&fx.driver, &fx.id).expect("stage");
    assert_eq!(r, MergeResult::Merged(sha));
}

#[test]
fn a_rework_after_a_landing_lands_again() {
    let fx = common::approved_job();
    let first = fx
        .driver
        .repo()
        .merge_squash(&branch_of(&fx), &fx.head, "feat: say hello")
        .expect("squash");
    assert!(matches!(first, factory_git::MergeOutcome::Merged { .. }));
    let landed_once = main_log(&fx).len();
    let wt = common::worktree_of(&fx);
    let head = common::commit_file(&wt, "docs/rework.txt", "again\n");
    common::record_head(&fx, &head);
    let r = merge_stage(&fx.driver, &fx.id).expect("stage");
    assert!(matches!(r, MergeResult::Merged(_)), "got {r:?}");
    assert_eq!(main_log(&fx).len(), landed_once + 1);
    assert!(fx.main.join("docs/hello.txt").exists());
    assert!(fx.main.join("docs/rework.txt").exists());
}

const CARRIED: &str = "approval carried over after sync: same 1 files, same contents";

/// A job that adds `docs/hello.txt` under a config where every `docs/**` change is risky.
fn risky_job() -> common::MergeFixture {
    let cfg = factory_core::Config {
        risk_paths: vec!["docs/**".into()],
        gate_record: true,
        ..Default::default()
    };
    common::approved_job_config(common::approving_runner(6), cfg)
}

/// What the user approved on the fixture job.
fn approval_of(fx: &common::MergeFixture) -> factory_engine::Approval {
    let job = fx.driver.job(&fx.id).expect("job");
    factory_engine::Approval {
        head: job.head.expect("head"),
        base: job.base.expect("base"),
    }
}

fn ledger_text(fx: &common::MergeFixture) -> String {
    let job = fx.driver.job(&fx.id).expect("job");
    std::fs::read_to_string(fx.driver.job_dir(&job).join("progress.md")).expect("ledger")
}

fn assert_parked_risky(result: &MergeResult) {
    match result {
        MergeResult::Parked(why) => assert!(why.contains("risky"), "{why}"),
        other => panic!("expected a park, got {other:?}"),
    }
}

#[test]
fn an_approved_risky_job_merges_after_a_clean_sync() {
    let fx = risky_job();
    common::commit_file(&fx.main, "other.md", "o");
    let approval = approval_of(&fx);
    let out =
        factory_engine::merge_stage_approved(&fx.driver, &fx.id, Some(approval)).expect("merge");
    assert!(
        matches!(out.result, MergeResult::Merged(_)),
        "got {:?}",
        out.result
    );
    assert_eq!(out.carried, Some(1));
    let ledger = ledger_text(&fx);
    assert!(ledger.contains(CARRIED), "{ledger}");
}

#[test]
fn a_changed_touched_file_after_sync_parks_again() {
    let fx = risky_job();
    // The job also edits README.md below its first line, and main edits it above.
    let wt = common::worktree_of(&fx);
    let head = common::commit_file(&wt, "README.md", "hello\njob\n");
    common::record_head(&fx, &head);
    common::commit_file(&fx.main, "README.md", "main\nhello\n");
    let approval = approval_of(&fx);
    let out =
        factory_engine::merge_stage_approved(&fx.driver, &fx.id, Some(approval)).expect("merge");
    assert_parked_risky(&out.result);
    assert_eq!(out.carried, None);
}

#[test]
fn a_changed_override_file_after_sync_parks_again() {
    let fx = risky_job();
    common::commit_file(&fx.main, ".factory/override.toml", "# rules moved\n");
    let approval = approval_of(&fx);
    let out =
        factory_engine::merge_stage_approved(&fx.driver, &fx.id, Some(approval)).expect("merge");
    assert_parked_risky(&out.result);
    assert_eq!(out.carried, None);
}

#[test]
fn a_call_without_an_approval_parks_after_sync() {
    let fx = risky_job();
    common::commit_file(&fx.main, "other.md", "o");
    let result = merge_stage(&fx.driver, &fx.id).expect("merge");
    assert_parked_risky(&result);
}

#[test]
fn a_git_error_while_comparing_parks_after_sync() {
    let fx = risky_job();
    common::commit_file(&fx.main, "other.md", "o");
    let approval = factory_engine::Approval {
        head: "deadbeef".into(),
        base: approval_of(&fx).base,
    };
    let out =
        factory_engine::merge_stage_approved(&fx.driver, &fx.id, Some(approval)).expect("merge");
    assert_parked_risky(&out.result);
    assert_eq!(out.carried, None);
}

#[test]
fn a_carry_over_runs_the_final_gate() {
    let dir = tempfile::tempdir().expect("tempdir");
    // The check leaves an untracked file in the worktree, so the final gate cannot reuse its pass
    // and runs it again. The second run fails.
    let script = dir.path().join("check.sh");
    std::fs::write(
        &script,
        "#!/bin/sh\nif [ -e left-behind.tmp ]; then exit 1; fi\ntouch left-behind.tmp\n",
    )
    .expect("write");
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755))
        .expect("chmod");
    let cfg = factory_core::Config {
        risk_paths: vec!["docs/**".into()],
        checks: vec![factory_core::CheckRule {
            paths: vec!["**".into()],
            commands: vec![script.display().to_string()],
            ..factory_core::CheckRule::default()
        }],
        ..Default::default()
    };
    let fx = common::approved_job_config(common::approving_runner(6), cfg);
    common::commit_file(&fx.main, "other.md", "o");
    let tip = common::main_tip(&fx.main);
    let approval = approval_of(&fx);
    let out =
        factory_engine::merge_stage_approved(&fx.driver, &fx.id, Some(approval)).expect("merge");
    match &out.result {
        MergeResult::Parked(why) => assert!(why.contains("final checks"), "{why}"),
        other => panic!("expected a park, got {other:?}"),
    }
    assert_eq!(out.carried, None);
    assert_eq!(common::main_tip(&fx.main), tip);
}

#[test]
fn a_carry_over_writes_the_gate_line_and_the_event() {
    use factory_core::gate_record::{ApprovedBy, GateKey, GateResult};
    let fx = risky_job();
    common::commit_file(&fx.main, "other.md", "o");
    let approval = approval_of(&fx);
    let (res, lines) = factory_telemetry::capture("info", || {
        factory_engine::merge_stage_approved(&fx.driver, &fx.id, Some(approval))
    });
    assert!(matches!(res.expect("merge").result, MergeResult::Merged(_)));
    let events: Vec<_> = lines
        .iter()
        .filter(|l| l["event"] == "merge.approval_carried")
        .collect();
    assert_eq!(events.len(), 1, "{lines:?}");
    assert_eq!(events[0]["files"], 1);
    let job = fx.driver.job(&fx.id).expect("job");
    let gates = factory_core::gate_record::read(&fx.driver.job_dir(&job));
    let approves: Vec<_> = gates
        .iter()
        .filter(|l| l.gate == GateKey::Approve)
        .collect();
    assert!(
        approves.iter().any(|l| l.result == GateResult::Pass
            && l.by == Some(ApprovedBy::User)
            && l.detail == CARRIED),
        "{gates:?}"
    );
    assert!(
        !approves.iter().any(|l| l.by == Some(ApprovedBy::Auto)),
        "{gates:?}"
    );
    assert!(!ledger_text(&fx).contains("auto-merge approved"));
}
