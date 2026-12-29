mod common;

use common::{commit_files, sig, Fixture};
use factory_git::{ChangeLimits, FileStatus, GitError};
use git2::Oid;

const LIMITS: ChangeLimits = ChangeLimits {
    file_bytes: 200 * 1024,
    total_bytes: 2 * 1024 * 1024,
    files: 500,
};

/// Commits on top of `parent` a tree with `insert` added and `remove` dropped. Returns the sha.
fn rewrite(fx: &Fixture, insert: &[(&str, &str)], remove: &[&str]) -> String {
    let git = fx.git();
    let parent = git
        .find_commit(Oid::from_str(&fx.main_sha()).expect("oid"))
        .expect("parent");
    let mut tb = git
        .treebuilder(Some(&parent.tree().expect("tree")))
        .expect("treebuilder");
    for (path, content) in insert {
        let blob = git.blob(content.as_bytes()).expect("blob");
        tb.insert(path, blob, 0o100644).expect("insert");
    }
    for path in remove {
        tb.remove(path).expect("remove");
    }
    let tree = git
        .find_tree(tb.write().expect("write"))
        .expect("find tree");
    git.commit(None, &sig(), &sig(), "rewrite", &tree, &[&parent])
        .expect("commit")
        .to_string()
}

#[test]
fn added_and_modified_files_carry_counts_and_hunks() {
    let fx = Fixture::new();
    let base = fx.main_sha();
    let (_, head) = fx.job_branch("factory/x", &[("a.txt", "one\ntwo\n")]);
    let changes = fx
        .repo()
        .file_changes(&base, &head, &LIMITS)
        .expect("changes");
    assert_eq!(changes.omitted, 0);
    let file = &changes.files[0];
    assert_eq!(
        (file.path.as_str(), file.status),
        ("a.txt", FileStatus::Added)
    );
    assert_eq!(
        (file.added, file.removed, file.binary, file.cut),
        (2, 0, false, false)
    );
    assert!(file.patch.starts_with("@@ "), "{}", file.patch);
    assert!(file.patch.contains("+one\n+two\n"));
}

#[test]
fn a_modified_file_counts_added_and_removed_lines() {
    let fx = Fixture::new();
    let base = fx.main_sha();
    let (_, head) = fx.job_branch("factory/x", &[("base.txt", "changed\nmore\n")]);
    let changes = fx
        .repo()
        .file_changes(&base, &head, &LIMITS)
        .expect("changes");
    let file = &changes.files[0];
    assert_eq!(file.status, FileStatus::Modified);
    assert_eq!((file.added, file.removed), (2, 1));
    assert!(file.patch.contains("-base\n"), "{}", file.patch);
}

#[test]
fn deleted_and_renamed_files_are_named() {
    let fx = Fixture::new();
    commit_files(
        &fx.git(),
        &[
            ("gone.txt", "bye\nbye\n"),
            ("old.txt", "keep\nkeep\nkeep\n"),
        ],
        "more",
    );
    let base = fx.main_sha();
    let head = rewrite(
        &fx,
        &[("new.txt", "keep\nkeep\nkeep\n")],
        &["gone.txt", "old.txt"],
    );
    let changes = fx
        .repo()
        .file_changes(&base, &head, &LIMITS)
        .expect("changes");
    assert_eq!(changes.files.len(), 2);
    let deleted = changes
        .files
        .iter()
        .find(|f| f.status == FileStatus::Deleted)
        .expect("deleted");
    assert_eq!(
        (deleted.path.as_str(), deleted.old_path.as_deref()),
        ("gone.txt", None)
    );
    let renamed = changes
        .files
        .iter()
        .find(|f| f.status == FileStatus::Renamed)
        .expect("renamed");
    assert_eq!(
        (renamed.path.as_str(), renamed.old_path.as_deref()),
        ("new.txt", Some("old.txt"))
    );
}

#[test]
fn a_binary_file_has_no_patch() {
    let fx = Fixture::new();
    let base = fx.main_sha();
    let (_, head) = fx.job_branch("factory/x", &[("img.bin", "ab\0cd\n")]);
    let changes = fx
        .repo()
        .file_changes(&base, &head, &LIMITS)
        .expect("changes");
    let file = &changes.files[0];
    assert!(file.binary);
    assert_eq!(file.patch, "");
    assert!(!file.cut);
}

#[test]
fn a_long_patch_is_cut_at_a_line_end() {
    let fx = Fixture::new();
    let base = fx.main_sha();
    let text: String = (1..=10).map(|n| format!("line {n}\n")).collect();
    let (_, head) = fx.job_branch("factory/x", &[("long.txt", &text)]);
    let limits = ChangeLimits {
        file_bytes: 40,
        ..LIMITS
    };
    let changes = fx
        .repo()
        .file_changes(&base, &head, &limits)
        .expect("changes");
    let file = &changes.files[0];
    assert!(file.cut);
    assert!(file.patch.len() <= 40, "{}", file.patch.len());
    assert!(file.patch.ends_with('\n'), "{:?}", file.patch);
    assert!(file.patch.starts_with("@@ "));
    assert_eq!(file.added, 10);
}

#[test]
fn files_over_the_total_have_no_patch() {
    let fx = Fixture::new();
    let base = fx.main_sha();
    let (_, head) = fx.job_branch(
        "factory/x",
        &[("a.txt", "x\n"), ("b.txt", "x\n"), ("c.txt", "x\n")],
    );
    let limits = ChangeLimits {
        total_bytes: 40,
        ..LIMITS
    };
    let changes = fx
        .repo()
        .file_changes(&base, &head, &limits)
        .expect("changes");
    assert_eq!(changes.files.len(), 3);
    let first = &changes.files[0];
    assert!(first.patch.starts_with("@@ "));
    assert!(!first.cut);
    let last = &changes.files[2];
    assert_eq!(last.patch, "");
    assert!(last.cut);
    assert_eq!((last.added, last.removed), (1, 0));
    assert!(!last.binary);
    let total: usize = changes.files.iter().map(|f| f.patch.len()).sum();
    assert!(total <= 40, "{total}");
}

#[test]
fn files_over_the_count_are_omitted() {
    let fx = Fixture::new();
    let base = fx.main_sha();
    let (_, head) = fx.job_branch(
        "factory/x",
        &[("a.txt", "x\n"), ("b.txt", "x\n"), ("c.txt", "x\n")],
    );
    let limits = ChangeLimits { files: 1, ..LIMITS };
    let changes = fx
        .repo()
        .file_changes(&base, &head, &limits)
        .expect("changes");
    assert_eq!(changes.files.len(), 1);
    assert_eq!(changes.omitted, 2);
}

#[test]
fn an_empty_change_lists_no_files() {
    let fx = Fixture::new();
    let base = fx.main_sha();
    let changes = fx
        .repo()
        .file_changes(&base, &base, &LIMITS)
        .expect("changes");
    assert!(changes.files.is_empty());
    assert_eq!(changes.omitted, 0);
}

#[test]
fn a_non_utf8_byte_is_replaced() {
    let fx = Fixture::new();
    let base = fx.main_sha();
    let git = fx.git();
    let parent = git
        .find_commit(Oid::from_str(&base).expect("oid"))
        .expect("parent");
    let mut tb = git
        .treebuilder(Some(&parent.tree().expect("tree")))
        .expect("treebuilder");
    let blob = git.blob(b"caf\xe9\n").expect("blob");
    tb.insert("latin.txt", blob, 0o100644).expect("insert");
    let tree = git
        .find_tree(tb.write().expect("write"))
        .expect("find tree");
    let head = git
        .commit(None, &sig(), &sig(), "latin", &tree, &[&parent])
        .expect("commit")
        .to_string();
    let changes = fx
        .repo()
        .file_changes(&base, &head, &LIMITS)
        .expect("changes");
    assert!(changes.files[0].patch.contains("+caf\u{fffd}\n"));
}

#[test]
fn a_missing_commit_is_not_found() {
    let fx = Fixture::new();
    let base = fx.main_sha();
    let err = fx
        .repo()
        .file_changes(&base, "0000000000000000000000000000000000000000", &LIMITS)
        .expect_err("missing commit");
    let not_found = match &err {
        GitError::NotFound(_) => true,
        GitError::Git(e) => e.code() == git2::ErrorCode::NotFound,
        _ => false,
    };
    assert!(not_found, "{err:?}");
}

#[test]
fn commit_message_returns_the_whole_message() {
    let fx = Fixture::new();
    let message = "feat: x\n\nbody line\n\nFactory-Job: 148\n";
    commit_files(&fx.git(), &[("a.txt", "a\n")], message);
    let sha = fx.main_sha();
    assert_eq!(fx.repo().commit_message(&sha).expect("message"), message);
}

#[test]
fn commit_message_of_a_missing_commit_is_not_found() {
    let fx = Fixture::new();
    let err = fx
        .repo()
        .commit_message("0000000000000000000000000000000000000000")
        .expect_err("missing commit");
    assert!(matches!(err, GitError::NotFound(_)), "{err:?}");
}
