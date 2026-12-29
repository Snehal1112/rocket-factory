//! The files a job changed, read from git for the Changes panel. The server never writes anything.

use std::io::Read;
use std::path::Path;

use factory_git::{ChangeLimits, FileChange, FileStatus, GitError, Repo};
use serde::Serialize;

use crate::events::LOG_WINDOW_BYTES;
use crate::job_cost::read_log;
use crate::model::Board;
use crate::park::{job_file, JobFile};
use crate::paths::Paths;

/// The driver's ledger in a job folder.
const LEDGER_FILE: &str = "progress.md";

/// The project config under a checkout, which names the base branch.
const CONFIG_FILE: &str = ".claude/factory/config.toml";

/// The builders' notes folder in a job folder.
const NOTES_FOLDER: &str = "commit-notes";

/// The most bytes of one note or of one merge body, and the most notes one reply reads.
const NOTE_LEN: usize = 16 * 1024;
const NOTE_BYTES: u64 = NOTE_LEN as u64;
const NOTES_MAX: usize = 20;

/// The most bytes of one patch, of all patches together, and the most files one reply lists.
const LIMITS: ChangeLimits = ChangeLimits {
    file_bytes: 200 * 1024,
    total_bytes: 2 * 1024 * 1024,
    files: 500,
};

/// Where the changes of a job come from.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Source {
    /// The merge commit of the job.
    Merged,
    /// The job branch against the base branch.
    Branch,
    /// The files were on the base branch before the job ended, so it added no commit.
    AlreadyThere,
}

/// One changed file as the page gets it.
#[derive(Debug, Serialize)]
pub struct FileView {
    pub path: String,
    pub old_path: Option<String>,
    pub status: &'static str,
    pub added: usize,
    pub removed: usize,
    pub binary: bool,
    pub patch: String,
    pub cut: bool,
}

impl From<FileChange> for FileView {
    fn from(file: FileChange) -> FileView {
        FileView {
            path: file.path,
            old_path: file.old_path,
            status: match file.status {
                FileStatus::Added => "added",
                FileStatus::Modified => "modified",
                FileStatus::Deleted => "deleted",
                FileStatus::Renamed => "renamed",
            },
            added: file.added,
            removed: file.removed,
            binary: file.binary,
            patch: file.patch,
            cut: file.cut,
        }
    }
}

/// A commit message, or a builder's note, split into its subject and body.
#[derive(Debug, Serialize)]
pub struct MessageView {
    pub subject: String,
    pub body: String,
}

#[derive(Debug, Serialize)]
pub struct ChangesView {
    pub source: Source,
    /// The first 7 characters of the commit the diff ends at, `None` when the job added no commit.
    pub commit: Option<String>,
    pub files: Vec<FileView>,
    /// Files past the limit that are not listed.
    pub omitted: usize,
    /// The merge commit message, or the builders' notes of a job that is not merged. Empty when
    /// there is none.
    pub messages: Vec<MessageView>,
}

/// What the changes lookup of one job found.
#[derive(Debug)]
pub enum ChangesLoad {
    Found(ChangesView),
    /// An unknown job, a job without a commit, or a merge commit that is not this job's own.
    NotRecorded,
    /// A commit the repository no longer has.
    Gone,
    /// The base branch is not a local branch of the repository.
    BaseMissing,
    /// The repository could not be opened or read.
    Unreadable,
    /// The project config could not be read.
    BadConfig,
}

/// `base_branch` of `<root>/.claude/factory/config.toml`, the default when the file or the setting
/// is absent, and `None` when the file cannot be read or parsed.
pub fn root_base_branch(root: &Path) -> Option<String> {
    let text = match std::fs::read_to_string(root.join(CONFIG_FILE)) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(_) => return None,
    };
    factory_core::Config::parse(&text)
        .ok()
        .map(|config| config.base_branch)
}

/// `sha` when it is 4 to 40 hex characters, so no other revision text reaches git.
fn hex_sha(sha: &str) -> Option<&str> {
    let hex = (4..=40).contains(&sha.len()) && sha.bytes().all(|b| b.is_ascii_hexdigit());
    hex.then_some(sha)
}

/// The sha of a ledger line like `Task 1: complete (merge <sha>)`.
fn merge_sha(line: &str) -> Option<&str> {
    let (_, rest) = line.split_once("complete (merge ")?;
    let (sha, _) = rest.split_once(')')?;
    hex_sha(sha)
}

/// The line the driver writes for a job whose files were already on the base branch.
fn is_already_there(line: &str) -> bool {
    line.contains("the files of this job were already on ") && line.ends_with(", no commit added")
}

/// True when the commit message has the line `Factory-Job: <id>`.
fn has_trailer(message: &str, id: &str) -> bool {
    let trailer = format!("Factory-Job: {id}");
    message.lines().any(|line| line == trailer)
}

fn short(sha: &str) -> String {
    sha.chars().take(7).collect()
}

fn git_failed(error: GitError) -> ChangesLoad {
    match error {
        GitError::NotFound(_) => ChangesLoad::Gone,
        _ => ChangesLoad::Unreadable,
    }
}

fn open(path: &Path) -> Result<Repo, ChangesLoad> {
    Repo::open(path).map_err(|_| ChangesLoad::Unreadable)
}

/// The merge commit message split at its first line, with a long body cut.
fn merge_message(message: &str) -> MessageView {
    let (subject, rest) = message.split_once('\n').unwrap_or((message, ""));
    let blank: usize = rest
        .split_inclusive('\n')
        .take_while(|line| line.trim().is_empty())
        .map(str::len)
        .sum();
    let mut body = rest[blank..].to_string();
    if body.len() > NOTE_LEN {
        let end = (0..=NOTE_LEN)
            .rev()
            .find(|&at| body.is_char_boundary(at))
            .unwrap_or(0);
        body.truncate(end);
        body.push_str("\n(cut)");
    }
    MessageView {
        subject: subject.trim().to_string(),
        body,
    }
}

/// Where a note file sorts: `build.md` first, then `task-N.md` and `round-N.md` by number.
/// `None` for any other name.
fn note_order(name: &str) -> Option<(u8, u32)> {
    if name == "build.md" {
        return Some((0, 0));
    }
    let number = |prefix: &str| {
        name.strip_prefix(prefix)?
            .strip_suffix(".md")?
            .parse::<u32>()
            .ok()
    };
    number("task-")
        .map(|n| (1, n))
        .or_else(|| number("round-").map(|n| (2, n)))
}

/// The note in `path`, when it is a small regular file inside the jobs folder that parses.
fn read_note(path: &Path, real_sdd: &Path) -> Option<MessageView> {
    let real = path.canonicalize().ok()?;
    if !real.starts_with(real_sdd) {
        return None;
    }
    // Opening a named pipe waits for a writer, so the kind is checked before the open.
    if !std::fs::metadata(&real).ok()?.is_file() {
        return None;
    }
    let file = std::fs::File::open(real).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    // One byte past the limit tells a file over the limit from one at it.
    file.take(NOTE_BYTES + 1).read_to_string(&mut text).ok()?;
    if text.len() > NOTE_LEN {
        return None;
    }
    let note = factory_core::CommitNote::from_file_text(&text)?;
    Some(MessageView {
        subject: note.subject,
        body: note.body,
    })
}

/// The builders' notes of a job that is not merged, in build order. A missing folder gives none.
fn note_messages(paths: &Paths, board: &Board, id: &str) -> Vec<MessageView> {
    let JobFile::Found(folder) = job_file(paths, board, id, NOTES_FOLDER) else {
        return Vec::new();
    };
    let (Ok(entries), Ok(real_sdd)) = (std::fs::read_dir(&folder), paths.sdd.canonicalize()) else {
        return Vec::new();
    };
    let mut names: Vec<_> = entries
        .filter_map(|entry| {
            let name = entry.ok()?.file_name().into_string().ok()?;
            Some((note_order(&name)?, name))
        })
        .collect();
    names.sort();
    names
        .iter()
        .take(NOTES_MAX)
        .filter_map(|(_, name)| read_note(&folder.join(name), &real_sdd))
        .collect()
}

fn view(
    repo: &Repo,
    source: Source,
    base: &str,
    head: &str,
    messages: Vec<MessageView>,
) -> Result<ChangesView, ChangesLoad> {
    let changes = repo.file_changes(base, head, &LIMITS).map_err(git_failed)?;
    Ok(ChangesView {
        source,
        commit: Some(short(head)),
        files: changes.files.into_iter().map(FileView::from).collect(),
        omitted: changes.omitted,
        messages,
    })
}

/// The merge commit of a merged job, found through its ledger.
fn merged(paths: &Paths, board: &Board, repo: &Path, id: &str) -> Result<ChangesView, ChangesLoad> {
    let ledger = match job_file(paths, board, id, LEDGER_FILE) {
        JobFile::Found(path) => {
            read_log(&path, LOG_WINDOW_BYTES).map_err(|_| ChangesLoad::NotRecorded)?
        }
        JobFile::Missing | JobFile::Unknown => return Err(ChangesLoad::NotRecorded),
    };
    if ledger.lines().any(is_already_there) {
        return Ok(ChangesView {
            source: Source::AlreadyThere,
            commit: None,
            files: Vec::new(),
            omitted: 0,
            messages: Vec::new(),
        });
    }
    let sha = ledger
        .lines()
        .filter_map(merge_sha)
        .next_back()
        .ok_or(ChangesLoad::NotRecorded)?;
    let repo = open(repo)?;
    let message = repo.commit_message(sha).map_err(git_failed)?;
    if !has_trailer(&message, id) {
        return Err(ChangesLoad::NotRecorded);
    }
    let messages = vec![merge_message(&message)];
    view(&repo, Source::Merged, &format!("{sha}^1"), sha, messages)
}

/// The job branch against the base branch, from the merge base to the head.
fn branch(
    repo: &Path,
    base_branch: &str,
    head: &str,
    messages: Vec<MessageView>,
) -> Result<ChangesView, ChangesLoad> {
    let repo = open(repo)?;
    let tip = repo.tip(base_branch).map_err(|error| match error {
        GitError::NotFound(_) => ChangesLoad::BaseMissing,
        other => git_failed(other),
    })?;
    let base = repo.merge_base(&tip, head).map_err(git_failed)?;
    view(&repo, Source::Branch, &base, head, messages)
}

/// The changes of job `id`. A merged job uses only its ledger. Any other job with a head uses
/// its branch against `base_branch`.
pub fn load_changes(
    paths: &Paths,
    board: &Board,
    repo: &Path,
    base_branch: &str,
    id: &str,
) -> ChangesLoad {
    // A bad id never matches a board job.
    let Some(job) = board.jobs.iter().find(|job| job.id == id) else {
        return ChangesLoad::NotRecorded;
    };
    let found = if job.stage == "merged" {
        merged(paths, board, repo, id)
    } else {
        match job.head.as_deref().and_then(hex_sha) {
            Some(head) => branch(repo, base_branch, head, note_messages(paths, board, id)),
            None => Err(ChangesLoad::NotRecorded),
        }
    };
    match found {
        Ok(view) => ChangesLoad::Found(view),
        Err(other) => other,
    }
}

/// Like `load_changes` for a `--root` checkout, with the base branch from its project config.
pub fn load_root_changes(paths: &Paths, board: &Board, root: &Path, id: &str) -> ChangesLoad {
    match root_base_branch(root) {
        Some(base_branch) => load_changes(paths, board, root, &base_branch, id),
        None => ChangesLoad::BadConfig,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use git2::{Oid, Repository, RepositoryInitOptions, Signature};

    const ID: &str = "148";
    const ZEROS: &str = "0000000000000000000000000000000000000000";

    /// A temporary repository with a `main` branch, plus the job folder of job 148.
    struct Fx {
        dir: tempfile::TempDir,
        git: Repository,
        paths: Paths,
    }

    impl Fx {
        fn new() -> Fx {
            let dir = tempfile::tempdir().expect("tempdir");
            let mut opts = RepositoryInitOptions::new();
            opts.initial_head("main");
            let git = Repository::init_opts(dir.path().join("repo"), &opts).expect("init");
            let jobs = dir.path().join("jobs");
            std::fs::create_dir_all(jobs.join("d")).expect("job folder");
            let paths = Paths::from_project(&dir.path().join("state"), &jobs);
            let fx = Fx { dir, git, paths };
            fx.commit(Some("main"), &[], &[("base.txt", "base\n")], "init");
            fx
        }

        fn repo_path(&self) -> std::path::PathBuf {
            self.dir.path().join("repo")
        }

        /// Commits `files` on top of `parents` (the first one gives the tree) and moves `branch` to it.
        fn commit(
            &self,
            branch: Option<&str>,
            parents: &[&str],
            files: &[(&str, &str)],
            message: &str,
        ) -> String {
            let parents: Vec<git2::Commit> = parents
                .iter()
                .map(|p| {
                    self.git
                        .find_commit(Oid::from_str(p).expect("oid"))
                        .expect("parent")
                })
                .collect();
            let base_tree = parents.first().map(|p| p.tree().expect("tree"));
            let mut tb = self.git.treebuilder(base_tree.as_ref()).expect("builder");
            for (path, content) in files {
                let blob = self.git.blob(content.as_bytes()).expect("blob");
                tb.insert(path, blob, 0o100644).expect("insert");
            }
            let tree = self
                .git
                .find_tree(tb.write().expect("tree"))
                .expect("find tree");
            let sig = Signature::now("t", "t@t").expect("sig");
            let refs: Vec<&git2::Commit> = parents.iter().collect();
            let name = branch.map(|b| format!("refs/heads/{b}"));
            self.git
                .commit(name.as_deref(), &sig, &sig, message, &tree, &refs)
                .expect("commit")
                .to_string()
        }

        fn main_tip(&self) -> String {
            let main = self
                .git
                .find_branch("main", git2::BranchType::Local)
                .expect("main");
            main.get().peel_to_commit().expect("tip").id().to_string()
        }

        /// A commit on `main` whose message carries the trailer of `job`.
        fn merge_commit(&self, job: &str, files: &[(&str, &str)]) -> String {
            let message = format!("chore(factory): merge job {job} x\n\nFactory-Job: {job}\n");
            self.commit(Some("main"), &[&self.main_tip()], files, &message)
        }

        fn ledger(&self, text: &str) {
            std::fs::write(self.paths.sdd.join("d/progress.md"), text).expect("ledger");
        }

        fn board(&self, stage: &str, head: Option<&str>) -> Board {
            let head = head.map_or(String::new(), |h| format!(r#","head":"{h}""#));
            let text = format!(
                r#"{{"jobs":[{{"id":"{ID}","dir":"d","slug":"s","created":"2026-12-29","feature":"f","branch":"factory/x","stage":"{stage}","round":0,"stage_since":1.0,"reviews":{{}}{head}}}]}}"#
            );
            serde_json::from_str(&text).expect("board")
        }

        fn load(&self, stage: &str, head: Option<&str>) -> ChangesLoad {
            self.load_id(ID, stage, head)
        }

        fn load_id(&self, id: &str, stage: &str, head: Option<&str>) -> ChangesLoad {
            load_changes(
                &self.paths,
                &self.board(stage, head),
                &self.repo_path(),
                "main",
                id,
            )
        }
    }

    fn found(load: ChangesLoad) -> ChangesView {
        match load {
            ChangesLoad::Found(view) => view,
            other => panic!("expected changes, got {other:?}"),
        }
    }

    fn paths_of(view: &ChangesView) -> Vec<&str> {
        view.files.iter().map(|f| f.path.as_str()).collect()
    }

    fn not_recorded(load: ChangesLoad) {
        assert!(matches!(load, ChangesLoad::NotRecorded), "{load:?}");
    }

    #[test]
    fn a_merged_job_shows_its_merge_commit() {
        let fx = Fx::new();
        fx.merge_commit("147", &[("other.txt", "other\n")]);
        let sha = fx.merge_commit(ID, &[("a.txt", "a\n"), ("b.txt", "b\n")]);
        fx.ledger(&format!("Task 1: complete (merge {sha})\n"));
        let view = found(fx.load("merged", None));
        assert_eq!(view.source, Source::Merged);
        assert_eq!(view.commit.as_deref(), Some(&sha[..7]));
        assert_eq!(paths_of(&view), ["a.txt", "b.txt"]);
        assert_eq!(view.omitted, 0);
        assert_eq!(view.files[0].status, "added");
        assert_eq!(view.files[0].added, 1);
        assert!(view.files[0].patch.contains("+a\n"));
    }

    fn note(fx: &Fx, name: &str, text: &str) {
        let dir = fx.paths.sdd.join("d/commit-notes");
        std::fs::create_dir_all(&dir).expect("notes folder");
        std::fs::write(dir.join(name), text).expect("note");
    }

    fn subjects(view: &ChangesView) -> Vec<&str> {
        view.messages.iter().map(|m| m.subject.as_str()).collect()
    }

    /// A waiting job with one commit on its branch.
    fn waiting_head(fx: &Fx) -> String {
        fx.commit(
            Some("factory/x"),
            &[&fx.main_tip()],
            &[("a.txt", "a\n")],
            "wip",
        )
    }

    #[test]
    fn a_merged_job_carries_its_commit_message() {
        let fx = Fx::new();
        let sha = fx.merge_commit(ID, &[("a.txt", "a\n")]);
        fx.ledger(&format!("Task 1: complete (merge {sha})\n"));
        let view = found(fx.load("merged", None));
        assert_eq!(
            subjects(&view),
            [format!("chore(factory): merge job {ID} x")]
        );
        assert_eq!(view.messages[0].body, format!("Factory-Job: {ID}\n"));
    }

    #[test]
    fn a_waiting_job_carries_its_notes_in_order() {
        let fx = Fx::new();
        let head = waiting_head(&fx);
        note(&fx, "round-2.md", "Fix two\n\nround body\n");
        note(&fx, "task-10.md", "Ten\n\nb\n");
        note(&fx, "task-2.md", "Two\n\nb\n");
        note(&fx, "build.md", "Build\n\nb\n");
        note(&fx, "other.md", "Other\n\nb\n");
        let view = found(fx.load("needs-human", Some(&head)));
        assert_eq!(subjects(&view), ["Build", "Two", "Ten", "Fix two"]);
        assert_eq!(view.messages[3].body, "round body");
    }

    #[test]
    fn a_waiting_job_without_a_notes_folder_has_no_message() {
        let fx = Fx::new();
        let head = waiting_head(&fx);
        let view = found(fx.load("needs-human", Some(&head)));
        assert!(view.messages.is_empty());
    }

    #[test]
    fn at_most_twenty_notes_are_read() {
        let fx = Fx::new();
        let head = waiting_head(&fx);
        for n in 1..=25 {
            note(&fx, &format!("task-{n}.md"), &format!("Note {n}\n\nb\n"));
        }
        let view = found(fx.load("needs-human", Some(&head)));
        assert_eq!(view.messages.len(), 20);
        assert_eq!(view.messages[19].subject, "Note 20");
    }

    #[cfg(unix)]
    #[test]
    fn a_note_outside_the_jobs_folder_is_skipped() {
        let fx = Fx::new();
        let head = waiting_head(&fx);
        note(&fx, "task-2.md", "Two\n\nb\n");
        let outside = fx.dir.path().join("outside.md");
        std::fs::write(&outside, "Outside\n\nb\n").expect("outside");
        let link = fx.paths.sdd.join("d/commit-notes/task-1.md");
        std::os::unix::fs::symlink(&outside, link).expect("link");
        let view = found(fx.load("needs-human", Some(&head)));
        assert_eq!(subjects(&view), ["Two"]);
    }

    #[test]
    fn a_note_that_is_not_a_regular_file_is_skipped() {
        let fx = Fx::new();
        let head = waiting_head(&fx);
        note(&fx, "task-2.md", "Two\n\nb\n");
        let folder = fx.paths.sdd.join("d/commit-notes/task-1.md");
        std::fs::create_dir(folder).expect("folder named like a note");
        let view = found(fx.load("needs-human", Some(&head)));
        assert_eq!(subjects(&view), ["Two"]);
    }

    #[test]
    fn a_large_note_is_skipped() {
        let fx = Fx::new();
        let head = waiting_head(&fx);
        note(&fx, "task-1.md", &"a".repeat(16 * 1024 + 1));
        note(&fx, "task-2.md", "Two\n\nb\n");
        note(&fx, "task-3.md", "");
        let view = found(fx.load("needs-human", Some(&head)));
        assert_eq!(subjects(&view), ["Two"]);
    }

    #[test]
    fn a_large_merge_body_is_cut() {
        let fx = Fx::new();
        let message = format!(
            "chore(factory): merge job {ID} x\n\n{}\n\nFactory-Job: {ID}\n",
            "é".repeat(10_000)
        );
        let sha = fx.commit(
            Some("main"),
            &[&fx.main_tip()],
            &[("a.txt", "a\n")],
            &message,
        );
        fx.ledger(&format!("Task 1: complete (merge {sha})\n"));
        let view = found(fx.load("merged", None));
        let body = &view.messages[0].body;
        assert!(body.ends_with("\n(cut)"), "{body:?}");
        assert!(body.len() <= 16 * 1024 + 6);
    }

    #[test]
    fn an_already_there_job_has_no_message() {
        let fx = Fx::new();
        fx.ledger("the files of this job were already on main, no commit added\n");
        let view = found(fx.load("merged", None));
        assert!(view.messages.is_empty());
    }

    #[test]
    fn a_short_recorded_sha_is_resolved() {
        let fx = Fx::new();
        let sha = fx.merge_commit(ID, &[("a.txt", "a\n")]);
        fx.ledger(&format!("Task 1: complete (merge {})\n", &sha[..7]));
        let view = found(fx.load("merged", None));
        assert_eq!(paths_of(&view), ["a.txt"]);
    }

    #[test]
    fn a_recorded_commit_of_another_job_is_not_shown() {
        let fx = Fx::new();
        let other = fx.merge_commit("999", &[("a.txt", "a\n")]);
        let plain = fx.commit(
            Some("main"),
            &[&other],
            &[("b.txt", "b\n")],
            "fix: by hand\n",
        );
        let longer = fx.merge_commit("1480", &[("c.txt", "c\n")]);
        for sha in [other, plain, longer] {
            fx.ledger(&format!("Task 1: complete (merge {sha})\n"));
            not_recorded(fx.load("merged", None));
        }
    }

    #[test]
    fn the_last_merge_line_wins() {
        let fx = Fx::new();
        let first = fx.merge_commit(ID, &[("a.txt", "a\n")]);
        let second = fx.merge_commit(ID, &[("b.txt", "b\n")]);
        fx.ledger(&format!(
            "Task 1: complete (merge {first})\nTask 2: complete (merge {second})\n"
        ));
        let view = found(fx.load("merged", None));
        assert_eq!(view.commit.as_deref(), Some(&second[..7]));
        assert_eq!(paths_of(&view), ["b.txt"]);
    }

    #[test]
    fn an_unmerged_job_shows_its_branch() {
        let fx = Fx::new();
        let head = fx.commit(
            Some("factory/x"),
            &[&fx.main_tip()],
            &[("a.txt", "a\n")],
            "job work",
        );
        let view = found(fx.load("needs-human", Some(&head)));
        assert_eq!(view.source, Source::Branch);
        assert_eq!(view.commit.as_deref(), Some(&head[..7]));
        assert_eq!(paths_of(&view), ["a.txt"]);
    }

    #[test]
    fn a_cancelled_job_with_a_head_shows_its_branch() {
        let fx = Fx::new();
        let head = fx.commit(
            Some("factory/x"),
            &[&fx.main_tip()],
            &[("a.txt", "a\n")],
            "job work",
        );
        let view = found(fx.load("cancelled", Some(&head)));
        assert_eq!(view.source, Source::Branch);
    }

    #[test]
    fn a_branch_diff_leaves_out_files_merged_from_the_base() {
        let fx = Fx::new();
        let old_main = fx.main_tip();
        let work = fx.commit(
            Some("factory/x"),
            &[&old_main],
            &[("job.txt", "job\n")],
            "job work",
        );
        let new_main = fx.merge_commit("147", &[("moved.txt", "moved\n")]);
        let head = fx.commit(
            Some("factory/x"),
            &[&work, &new_main],
            &[("moved.txt", "moved\n")],
            "sync main",
        );
        let view = found(fx.load("needs-human", Some(&head)));
        assert_eq!(paths_of(&view), ["job.txt"]);
    }

    #[test]
    fn a_merged_job_without_a_merge_line_is_not_found() {
        let fx = Fx::new();
        let head = fx.commit(
            Some("factory/x"),
            &[&fx.main_tip()],
            &[("a.txt", "a\n")],
            "job work",
        );
        fx.ledger("Task 1: dispatched\n");
        not_recorded(fx.load("merged", Some(&head)));
        // A job without a ledger file is the same.
        std::fs::remove_file(fx.paths.sdd.join("d/progress.md")).expect("remove ledger");
        not_recorded(fx.load("merged", Some(&head)));
    }

    #[test]
    fn an_already_there_job_has_no_files() {
        let fx = Fx::new();
        let tip = fx.merge_commit("147", &[("a.txt", "a\n")]);
        fx.ledger(&format!(
            "the files of this job were already on main, no commit added\nTask 1: complete (merge {tip})\n"
        ));
        let view = found(fx.load("merged", None));
        assert_eq!(view.source, Source::AlreadyThere);
        assert_eq!(view.commit, None);
        assert!(view.files.is_empty());
        assert_eq!(view.omitted, 0);
    }

    #[test]
    fn a_job_without_a_head_is_not_found() {
        let fx = Fx::new();
        not_recorded(fx.load("build", None));
    }

    #[test]
    fn a_head_that_is_not_a_sha_is_not_recorded() {
        let fx = Fx::new();
        for head in ["main~1", "@{-1}", "factory/x", "abc"] {
            not_recorded(fx.load("needs-human", Some(head)));
        }
    }

    #[test]
    fn a_commit_that_is_gone_is_not_found() {
        let fx = Fx::new();
        fx.ledger(&format!("Task 1: complete (merge {ZEROS})\n"));
        assert!(matches!(fx.load("merged", None), ChangesLoad::Gone));
        assert!(matches!(
            fx.load("needs-human", Some(ZEROS)),
            ChangesLoad::Gone
        ));
    }

    #[test]
    fn a_missing_base_branch_is_its_own_error() {
        let fx = Fx::new();
        let head = fx.commit(
            Some("factory/x"),
            &[&fx.main_tip()],
            &[("a.txt", "a\n")],
            "job work",
        );
        let load = load_changes(
            &fx.paths,
            &fx.board("needs-human", Some(&head)),
            &fx.repo_path(),
            "trunk",
            ID,
        );
        assert!(matches!(load, ChangesLoad::BaseMissing), "{load:?}");
    }

    #[test]
    fn a_folder_that_is_no_repository_is_an_error() {
        let fx = Fx::new();
        let empty = fx.dir.path().join("empty");
        std::fs::create_dir(&empty).expect("empty folder");
        let load = load_changes(
            &fx.paths,
            &fx.board("needs-human", Some(ZEROS)),
            &empty,
            "main",
            ID,
        );
        assert!(matches!(load, ChangesLoad::Unreadable), "{load:?}");
    }

    #[test]
    fn a_bad_job_id_is_not_found() {
        let fx = Fx::new();
        for id in ["zz", "149", ""] {
            not_recorded(fx.load_id(id, "needs-human", Some(ZEROS)));
        }
    }

    #[test]
    fn a_ledger_outside_the_jobs_folder_is_not_read() {
        let fx = Fx::new();
        let sha = fx.merge_commit(ID, &[("a.txt", "a\n")]);
        let outside = fx.dir.path().join("outside.md");
        std::fs::write(&outside, format!("Task 1: complete (merge {sha})\n")).expect("outside");
        std::os::unix::fs::symlink(&outside, fx.paths.sdd.join("d/progress.md")).expect("link");
        not_recorded(fx.load("merged", None));
    }

    #[test]
    fn a_ledger_that_cannot_be_read_is_not_found() {
        let fx = Fx::new();
        std::fs::create_dir(fx.paths.sdd.join("d/progress.md")).expect("folder");
        not_recorded(fx.load("merged", None));
    }

    #[test]
    fn a_missing_project_config_gives_the_default_base_branch() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert_eq!(
            root_base_branch(dir.path()).as_deref(),
            Some(factory_core::Config::default().base_branch.as_str())
        );
    }

    #[test]
    fn the_project_config_names_the_base_branch() {
        let dir = tempfile::tempdir().expect("tempdir");
        let folder = dir.path().join(".claude/factory");
        std::fs::create_dir_all(&folder).expect("folder");
        std::fs::write(folder.join("config.toml"), "base_branch = \"trunk\"\n").expect("config");
        assert_eq!(root_base_branch(dir.path()).as_deref(), Some("trunk"));
        std::fs::write(folder.join("config.toml"), "read_first = []\n").expect("config");
        assert_eq!(
            root_base_branch(dir.path()).as_deref(),
            Some(factory_core::Config::default().base_branch.as_str())
        );
    }

    #[test]
    fn a_broken_project_config_gives_no_base_branch() {
        let dir = tempfile::tempdir().expect("tempdir");
        let folder = dir.path().join(".claude/factory");
        std::fs::create_dir_all(&folder).expect("folder");
        std::fs::write(folder.join("config.toml"), "base_branch = [\n").expect("config");
        assert_eq!(root_base_branch(dir.path()), None);
        // A config that is a folder cannot be read.
        std::fs::remove_file(folder.join("config.toml")).expect("remove");
        std::fs::create_dir(folder.join("config.toml")).expect("folder");
        assert_eq!(root_base_branch(dir.path()), None);
    }
}
