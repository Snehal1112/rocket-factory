mod common;

use common::*;
use git2::{BranchType, Oid};

/// The four commits `same_change` compares.
struct Synced {
    fx: Fixture,
    b1: String,
    h1: String,
    b2: String,
    h2: String,
}

impl Synced {
    fn same_change(&self) -> bool {
        self.same_count().is_some()
    }

    fn same_count(&self) -> Option<usize> {
        self.fx
            .repo()
            .same_change(&self.b1, &self.h1, &self.b2, &self.h2)
            .expect("same_change")
    }
}

/// A job that adds `job_files` on base B1, a base B2 that adds `base_files` to main,
/// and a synced head H2 that is B2 plus `synced_files`. H2 stands in for the sync merge.
fn synced(
    job_files: &[(&str, &str)],
    base_files: &[(&str, &str)],
    synced_files: &[(&str, &str)],
) -> Synced {
    let fx = Fixture::new();
    let (b1, h1) = fx.job_branch("factory/job", job_files);
    commit_files(&fx.git(), base_files, "main moves");
    let b2 = fx.main_sha();
    let git = fx.git();
    let b2_commit = git
        .find_commit(Oid::from_str(&b2).expect("oid"))
        .expect("commit");
    git.branch("factory/synced", &b2_commit, false)
        .expect("branch");
    let h2 = commit_to_branch(&git, "factory/synced", synced_files, "sync").to_string();
    drop(b2_commit);
    drop(git);
    Synced { fx, b1, h1, b2, h2 }
}

#[test]
fn same_change_is_true_when_paths_and_bytes_match() {
    let t = synced(
        &[("x.md", "job\n")],
        &[("other.txt", "other\n")],
        &[("x.md", "job\n")],
    );
    assert_eq!(t.same_count(), Some(1));
}

#[test]
fn same_change_is_false_when_a_touched_file_changed_on_the_base() {
    let t = synced(
        &[("x.md", "job\n")],
        &[("other.txt", "other\n")],
        &[("x.md", "job\nand main\n")],
    );
    assert!(!t.same_change());
}

#[test]
fn same_change_is_false_when_the_path_sets_differ() {
    let t = synced(
        &[("x.md", "job\n")],
        &[("other.txt", "other\n")],
        &[("x.md", "job\n"), ("extra.md", "more\n")],
    );
    assert!(!t.same_change());
}

#[test]
fn same_change_ignores_a_base_edit_in_an_untouched_file() {
    let t = synced(
        &[("x.md", "job\n")],
        &[("base.txt", "edited on main\n")],
        &[("x.md", "job\n")],
    );
    assert!(t.same_change());
}

#[test]
fn same_change_counts_a_deleted_file_as_absent_in_both() {
    let fx = Fixture::new();
    let git = fx.git();
    let b1 = fx.main_sha();
    let b1_commit = git
        .find_commit(Oid::from_str(&b1).expect("oid"))
        .expect("commit");
    git.branch("factory/job", &b1_commit, false)
        .expect("branch");
    let h1 = delete_on_branch(&git, "factory/job", "base.txt");
    commit_files(&git, &[("other.txt", "other\n")], "main moves");
    let b2 = fx.main_sha();
    let b2_commit = git
        .find_commit(Oid::from_str(&b2).expect("oid"))
        .expect("commit");
    git.branch("factory/synced", &b2_commit, false)
        .expect("branch");
    let h2 = delete_on_branch(&git, "factory/synced", "base.txt");
    assert_eq!(
        fx.repo()
            .same_change(&b1, &h1, &b2, &h2)
            .expect("same_change"),
        Some(1)
    );
}

#[test]
fn same_change_is_an_error_for_an_unknown_commit() {
    let t = synced(
        &[("x.md", "job\n")],
        &[("other.txt", "o\n")],
        &[("x.md", "job\n")],
    );
    t.fx.repo()
        .same_change(&t.b1, "deadbeef", &t.b2, &t.h2)
        .expect_err("unknown commit");
}

/// A job that adds `icon.bin` with the `job` bytes and mode, and a synced head that adds it with
/// the `synced` bytes and mode on top of a base that moved.
fn synced_blob(job: (&[u8], i32), synced: (&[u8], i32)) -> Synced {
    let fx = Fixture::new();
    let git = fx.git();
    let b1 = fx.main_sha();
    let b1_commit = git
        .find_commit(Oid::from_str(&b1).expect("oid"))
        .expect("commit");
    git.branch("factory/job", &b1_commit, false)
        .expect("branch");
    let h1 = add_blob(&git, "factory/job", job).to_string();
    commit_files(&git, &[("other.txt", "other\n")], "main moves");
    let b2 = fx.main_sha();
    let b2_commit = git
        .find_commit(Oid::from_str(&b2).expect("oid"))
        .expect("commit");
    git.branch("factory/synced", &b2_commit, false)
        .expect("branch");
    let h2 = add_blob(&git, "factory/synced", synced).to_string();
    drop((b1_commit, b2_commit));
    drop(git);
    Synced { fx, b1, h1, b2, h2 }
}

/// Commits `icon.bin` with the given bytes and mode onto `branch`.
fn add_blob(repo: &git2::Repository, branch: &str, (bytes, mode): (&[u8], i32)) -> Oid {
    let parent = repo
        .find_branch(branch, BranchType::Local)
        .expect("branch")
        .get()
        .peel_to_commit()
        .expect("parent");
    let mut tb = repo
        .treebuilder(Some(&parent.tree().expect("tree")))
        .expect("treebuilder");
    let blob = repo.blob(bytes).expect("blob");
    tb.insert("icon.bin", blob, mode).expect("insert");
    let tree = repo
        .find_tree(tb.write().expect("write tree"))
        .expect("find tree");
    repo.commit(
        Some(&format!("refs/heads/{branch}")),
        &sig(),
        &sig(),
        "add blob",
        &tree,
        &[&parent],
    )
    .expect("commit")
}

#[test]
fn same_change_accepts_identical_binary_bytes() {
    let bytes: &[u8] = &[0xff, 0xfe, 0x00, 0x80];
    let t = synced_blob((bytes, 0o100644), (bytes, 0o100644));
    assert_eq!(t.same_count(), Some(1));
}

#[test]
fn same_change_is_false_for_different_binary_bytes() {
    let t = synced_blob((&[0xff, 0x00], 0o100644), (&[0xff, 0x01], 0o100644));
    assert!(!t.same_change());
}

#[test]
fn same_change_is_false_when_only_the_mode_differs() {
    let bytes: &[u8] = b"#!/bin/sh\n";
    let t = synced_blob((bytes, 0o100644), (bytes, 0o100755));
    assert!(!t.same_change());
}

/// Commits the removal of `path` onto `branch` and returns the new sha.
fn delete_on_branch(repo: &git2::Repository, branch: &str, path: &str) -> String {
    let parent = repo
        .find_branch(branch, BranchType::Local)
        .expect("branch")
        .get()
        .peel_to_commit()
        .expect("parent");
    let mut tb = repo
        .treebuilder(Some(&parent.tree().expect("tree")))
        .expect("treebuilder");
    tb.remove(path).expect("remove");
    let tree = repo
        .find_tree(tb.write().expect("write tree"))
        .expect("find tree");
    repo.commit(
        Some(&format!("refs/heads/{branch}")),
        &sig(),
        &sig(),
        "delete",
        &tree,
        &[&parent],
    )
    .expect("commit")
    .to_string()
}
