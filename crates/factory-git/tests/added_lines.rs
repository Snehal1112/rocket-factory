mod common;

use common::{sig, Fixture};
use factory_git::AddedLines;
use git2::{Commit, IndexAddOption};
use std::collections::BTreeSet;

/// Writes bytes, removes paths, stages everything, commits on HEAD and returns the sha.
fn commit(fx: &Fixture, write: &[(&str, &[u8])], remove: &[&str]) -> String {
    let git = fx.git();
    let workdir = git.workdir().expect("workdir");
    for (p, bytes) in write {
        let file = workdir.join(p);
        std::fs::create_dir_all(file.parent().expect("parent")).expect("mkdir");
        std::fs::write(file, bytes).expect("write");
    }
    for p in remove {
        std::fs::remove_file(workdir.join(p)).expect("remove");
    }
    let mut index = git.index().expect("index");
    index
        .add_all(["*"], IndexAddOption::DEFAULT, None)
        .expect("add all");
    index.update_all(["*"], None).expect("update all");
    index.write().expect("write index");
    let tree = git
        .find_tree(index.write_tree().expect("tree"))
        .expect("find tree");
    let parent: Commit = git
        .head()
        .expect("head")
        .peel_to_commit()
        .expect("head commit");
    git.commit(Some("HEAD"), &sig(), &sig(), "c", &tree, &[&parent])
        .expect("commit")
        .to_string()
}

fn ten_lines() -> String {
    (1..=10).map(|n| format!("line {n}\n")).collect()
}

fn added(path: &str, lines: &[&str]) -> AddedLines {
    AddedLines {
        path: path.into(),
        lines: lines.iter().map(|l| l.to_string()).collect(),
    }
}

#[test]
fn added_lines_lists_new_lines_per_file() {
    let fx = Fixture::new();
    let base = commit(&fx, &[("a.txt", b"one\n")], &[]);
    let head = commit(&fx, &[("a.txt", b"one\ntwo\n"), ("b.txt", b"x\r\ny")], &[]);
    let got = fx.repo().added_lines(&base, &head).expect("added lines");
    assert_eq!(got, [added("a.txt", &["two"]), added("b.txt", &["x", "y"])]);
}

#[test]
fn a_moved_and_edited_file_gives_only_its_new_lines() {
    let fx = Fixture::new();
    let body = ten_lines();
    let base = commit(&fx, &[("tests/a.rs", body.as_bytes())], &[]);
    let edited = format!("{body}new line\n");
    let head = commit(&fx, &[("tests/b.rs", edited.as_bytes())], &["tests/a.rs"]);
    let got = fx.repo().added_lines(&base, &head).expect("added lines");
    assert_eq!(got, [added("tests/b.rs", &["new line"])]);
}

#[test]
fn a_pure_move_has_no_added_lines() {
    let fx = Fixture::new();
    let body = ten_lines();
    let base = commit(&fx, &[("tests/a.rs", body.as_bytes())], &[]);
    let head = commit(&fx, &[("tests/b.rs", body.as_bytes())], &["tests/a.rs"]);
    let got = fx.repo().added_lines(&base, &head).expect("added lines");
    assert!(got.is_empty());
}

#[test]
fn a_latin1_file_does_not_hide_the_others() {
    let fx = Fixture::new();
    let base = fx.main_sha();
    let head = commit(
        &fx,
        &[("data.csv", b"caf\xe9\n"), ("z.rs", b"#[test]\n")],
        &[],
    );
    let got = fx.repo().added_lines(&base, &head).expect("added lines");
    assert_eq!(
        got,
        [
            added("data.csv", &["caf\u{fffd}"]),
            added("z.rs", &["#[test]"])
        ]
    );
}

#[test]
fn binary_and_deleted_files_are_left_out() {
    let fx = Fixture::new();
    let base = commit(&fx, &[("gone.txt", b"bye\n")], &[]);
    let head = commit(
        &fx,
        &[("x.bin", b"\0\x01\n"), ("k.txt", b"k\n")],
        &["gone.txt"],
    );
    let got = fx.repo().added_lines(&base, &head).expect("added lines");
    assert_eq!(got, [added("k.txt", &["k"])]);
}

#[test]
fn odd_file_names_are_returned_as_they_are() {
    let fx = Fixture::new();
    let base = fx.main_sha();
    let names = ["é.ts", "a b.ts", "q\"t.ts", "bell\u{7}.ts"];
    let files: Vec<(&str, &[u8])> = names.iter().map(|n| (*n, &b"x\n"[..])).collect();
    let head = commit(&fx, &files, &[]);
    let got = fx.repo().added_lines(&base, &head).expect("added lines");
    let paths: BTreeSet<String> = got.into_iter().map(|a| a.path).collect();
    let want: BTreeSet<String> = names.iter().map(|n| n.to_string()).collect();
    assert_eq!(paths, want);
}

#[test]
fn mnemonic_prefixes_do_not_change_the_paths() {
    let fx = Fixture::new();
    fx.git()
        .config()
        .expect("config")
        .set_bool("diff.mnemonicPrefix", true)
        .expect("mnemonic prefix");
    let base = fx.main_sha();
    let head = commit(&fx, &[("docs/b.txt", b"x\n")], &[]);
    let got = fx.repo().added_lines(&base, &head).expect("added lines");
    assert_eq!(got, [added("docs/b.txt", &["x"])]);
}

#[test]
fn changed_paths_still_lists_both_sides_of_a_move() {
    let fx = Fixture::new();
    let body = ten_lines();
    let base = commit(&fx, &[("tests/a.rs", body.as_bytes())], &[]);
    let head = commit(&fx, &[("tests/b.rs", body.as_bytes())], &["tests/a.rs"]);
    let got = fx
        .repo()
        .changed_paths(&base, &head)
        .expect("changed paths");
    assert_eq!(got, ["tests/a.rs", "tests/b.rs"]);
}
