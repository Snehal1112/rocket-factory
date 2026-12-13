//! Pure helpers for the no-checks and no-tests gates.
use std::collections::BTreeSet;

use crate::config::Config;
use crate::risk::{glob_match, is_doc_path, normalize};

const DEFAULT_TEST_PATHS: &[&str] = &[
    "**/tests/**",
    "**/__tests__/**",
    "**/*.test.ts",
    "**/*.test.tsx",
    "**/*.spec.ts",
    "**/*_test.rs",
    "**/*_test.go",
];

const DEFAULT_TEST_MARKERS: &[&str] = &[
    "#[test]",
    "#[tokio::test]",
    "#[cfg(test)]",
    "describe(",
    "it(",
    "test(",
    "func Test",
];

fn matches_any(patterns: &[String], defaults: &[&str], path: &str) -> bool {
    let lower = normalize(path).to_lowercase();
    if patterns.is_empty() {
        defaults.iter().any(|p| glob_match(p, &lower))
    } else {
        patterns
            .iter()
            .any(|p| glob_match(&p.to_lowercase(), &lower))
    }
}

/// The paths that count as code, in input order. An empty `code_paths` means every path that is not a doc path.
pub fn code_paths_of<S: AsRef<str>>(paths: &[S], config: &Config) -> Vec<String> {
    paths
        .iter()
        .map(|p| p.as_ref())
        .filter(|p| {
            if config.code_paths.is_empty() {
                !is_doc_path(&normalize(p))
            } else {
                matches_any(&config.code_paths, &[], p)
            }
        })
        .map(|p| p.to_string())
        .collect()
}

/// A code path that no check command covers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Uncovered {
    pub path: String,
    /// True when a rule matches the path but planned no command for it.
    pub unplanned: bool,
}

/// The code paths that no `[[checks]]` rule maps or that a matching rule planned no command for.
/// Paths that `unchecked_paths` exempts are left out.
pub fn uncovered_paths(paths: &[String], config: &Config, unplanned: &[String]) -> Vec<Uncovered> {
    code_paths_of(paths, config)
        .into_iter()
        .filter(|p| !matches_any(&config.unchecked_paths, &[], p))
        .filter_map(|path| {
            let unplanned = unplanned.contains(&path);
            (unplanned || !config.checks.iter().any(|r| r.matches(&path)))
                .then_some(Uncovered { path, unplanned })
        })
        .collect()
}

/// The code paths that no `[[checks]]` rule maps and that `unchecked_paths` does not exempt.
pub fn uncovered_code_paths(paths: &[String], config: &Config) -> Vec<String> {
    uncovered_paths(paths, config, &[])
        .into_iter()
        .map(|u| u.path)
        .collect()
}

/// The code paths a gate did not cover: not in `covered` and not exempt by `unchecked_paths`.
/// `None` for `covered` means the gate covered nothing.
pub fn gate_uncovered(
    paths: &[String],
    covered: Option<&BTreeSet<String>>,
    config: &Config,
) -> Vec<String> {
    code_paths_of(paths, config)
        .into_iter()
        .filter(|p| !matches_any(&config.unchecked_paths, &[], p))
        .filter(|p| covered.is_none_or(|c| !c.contains(p)))
        .collect()
}

/// The files that hold an added test, in diff order, each once.
/// A file counts when it is a test path with an added line, or a code path with an added line that holds a marker.
/// An empty `test_paths` or `test_markers` means the built-in list.
pub fn added_test_files(diff_text: &str, config: &Config) -> Vec<String> {
    let markers: Vec<&str> = if config.test_markers.is_empty() {
        DEFAULT_TEST_MARKERS.to_vec()
    } else {
        config.test_markers.iter().map(String::as_str).collect()
    };
    let mut files: Vec<String> = Vec::new();
    let mut path: Option<String> = None;
    // Lines left in the current hunk on the old and the new side.
    let (mut old_left, mut new_left) = (0usize, 0usize);
    for line in diff_text.lines() {
        if old_left > 0 || new_left > 0 {
            match line.as_bytes().first() {
                Some(b'+') => {
                    new_left = new_left.saturating_sub(1);
                    if let Some(p) = path.as_deref() {
                        if !files.iter().any(|f| f == p)
                            && is_test_line(p, &line[1..], &markers, config)
                        {
                            files.push(p.to_string());
                        }
                    }
                }
                Some(b'-') => old_left = old_left.saturating_sub(1),
                Some(b'\\') => {}
                _ => {
                    old_left = old_left.saturating_sub(1);
                    new_left = new_left.saturating_sub(1);
                }
            }
        } else if line.starts_with("diff --git ") {
            path = None;
        } else if let Some(header) = line.strip_prefix("+++ ") {
            path = header_path(header);
        } else if let Some(range) = line.strip_prefix("@@ ") {
            (old_left, new_left) = hunk_sizes(range);
        }
    }
    files
}

/// True when an added line of `path` makes the file count as holding a test.
fn is_test_line(path: &str, added: &str, markers: &[&str], config: &Config) -> bool {
    (matches_any(&config.test_paths, DEFAULT_TEST_PATHS, path) && !is_doc_path(&normalize(path)))
        || (!code_paths_of(&[path], config).is_empty()
            && markers.iter().any(|m| holds_marker(added, m)))
}

/// True when `line` holds `marker`. A marker that starts with a word character must not follow one or a dot.
fn holds_marker(line: &str, marker: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let needs_boundary = marker.chars().next().is_some_and(word);
    line.match_indices(marker).any(|(at, _)| {
        !needs_boundary
            || !line[..at]
                .chars()
                .next_back()
                .is_some_and(|c| word(c) || c == '.')
    })
}

/// The old and new line counts of a hunk header such as `-1,9 +1,9 @@`. A missing count means one line.
fn hunk_sizes(range: &str) -> (usize, usize) {
    let count = |sign: char| {
        range
            .split_whitespace()
            .find_map(|part| part.strip_prefix(sign))
            .map(|r| r.split_once(',').map_or(r, |(_, n)| n))
            .and_then(|n| n.parse().ok())
            .unwrap_or(0)
    };
    (count('-'), count('+'))
}

/// The path of a `+++ ` header, without the `b/` prefix and without git's quotes. None for `/dev/null`.
fn header_path(header: &str) -> Option<String> {
    let header = header.trim_end_matches('\t');
    let path = match header.strip_prefix('"').and_then(|h| h.strip_suffix('"')) {
        Some(quoted) => unquote(quoted),
        None => header.to_string(),
    };
    (path != "/dev/null").then(|| path.strip_prefix("b/").unwrap_or(&path).to_string())
}

/// Undoes git's C-style quoting: an escaped quote, backslash, tab or newline, and three-digit octal bytes.
fn unquote(quoted: &str) -> String {
    let bytes = quoted.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'\\' || i + 1 >= bytes.len() {
            out.push(bytes[i]);
            i += 1;
            continue;
        }
        let octal = bytes
            .get(i + 1..i + 4)
            .and_then(|d| std::str::from_utf8(d).ok())
            .and_then(|d| u8::from_str_radix(d, 8).ok());
        if let Some(byte) = octal {
            out.push(byte);
            i += 4;
            continue;
        }
        out.push(match bytes[i + 1] {
            b't' => b'\t',
            b'n' => b'\n',
            other => other,
        });
        i += 2;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::CheckRule;

    fn cfg() -> Config {
        Config::default()
    }

    #[test]
    fn docs_only_paths_are_not_code_by_default() {
        let paths = ["README.md", "docs/a.md", ".claude/x.toml"];
        assert!(code_paths_of(&paths, &cfg()).is_empty());
    }

    #[test]
    fn a_source_file_is_code_by_default() {
        let paths = ["crates/a/src/lib.rs", "docs/a.md"];
        assert_eq!(
            code_paths_of(&paths, &cfg()),
            vec!["crates/a/src/lib.rs".to_string()]
        );
    }

    #[test]
    fn code_paths_from_config_replace_the_default() {
        let mut c = cfg();
        c.code_paths = vec!["src/**".into()];
        let paths = ["docs/a.md", "build.rs", "src/a.ts"];
        assert_eq!(code_paths_of(&paths, &c), vec!["src/a.ts".to_string()]);
    }

    #[test]
    fn an_empty_code_paths_list_means_the_default() {
        let mut c = cfg();
        c.code_paths = Vec::new();
        assert_eq!(code_paths_of(&["a.rs"], &c), vec!["a.rs".to_string()]);
    }

    #[test]
    fn a_degraded_config_counts_every_path_as_code() {
        let c = Config::fail_closed();
        assert_eq!(
            code_paths_of(&["docs/a.md"], &c),
            vec!["docs/a.md".to_string()]
        );
        assert!(!c.require_tests);
    }

    #[test]
    fn test_paths_default_covers_the_common_layouts() {
        for p in [
            "crates/a/tests/x.rs",
            "src/a/__tests__/b.ts",
            "src/a.test.tsx",
            "src/a.spec.ts",
            "crates/a/src/x_test.rs",
            "pkg/x_test.go",
        ] {
            assert_eq!(found(p, "x", &cfg()), [p], "{p}");
        }
        assert!(found("crates/a/src/lib.rs", "x", &cfg()).is_empty());
    }

    #[test]
    fn an_empty_test_paths_list_means_the_default() {
        let mut c = cfg();
        c.test_paths = Vec::new();
        assert_eq!(found("a/tests/b.rs", "x", &c), ["a/tests/b.rs"]);
    }

    #[test]
    fn test_paths_from_config_replace_the_default() {
        let mut c = cfg();
        c.test_paths = vec!["spec/**".into()];
        assert_eq!(found("spec/a.rb", "x", &c), ["spec/a.rb"]);
        assert!(found("crates/a/tests/x.rs", "x", &c).is_empty());
    }

    #[test]
    fn paths_match_ignoring_case_and_a_leading_dot_slash() {
        assert_eq!(
            found("./Crates/A/Tests/X.rs", "x", &cfg()),
            ["./Crates/A/Tests/X.rs"]
        );
        assert_eq!(
            code_paths_of(&["./Src/A.RS"], &cfg()),
            vec!["./Src/A.RS".to_string()]
        );
    }

    #[test]
    fn an_empty_test_markers_list_means_the_default() {
        let mut c = cfg();
        c.test_markers = Vec::new();
        assert_eq!(found("src/a.rs", "#[cfg(test)]", &c), ["src/a.rs"]);
    }

    #[test]
    fn test_markers_from_config_replace_the_default() {
        let mut c = cfg();
        c.test_markers = vec!["@Test".into()];
        assert_eq!(found("src/A.java", "@Test", &c), ["src/A.java"]);
        assert!(found("src/A.java", "#[test]", &c).is_empty());
    }

    /// A diff of one file with one hunk. `body` holds whole lines with their prefix.
    fn one_file(path: &str, body: &str) -> String {
        let old = body.lines().filter(|l| !l.starts_with('+')).count();
        let new = body.lines().filter(|l| !l.starts_with('-')).count();
        format!(
            "diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -1,{old} +1,{new} @@\n{body}"
        )
    }

    /// The files that hold an added test, for one added line in `path`.
    fn found(path: &str, line: &str, c: &Config) -> Vec<String> {
        added_test_files(&one_file(path, &format!("+{line}\n")), c)
    }

    #[test]
    fn a_doc_under_a_test_path_is_not_a_test() {
        let c = cfg();
        assert!(found("crates/a/tests/README.md", "# notes", &c).is_empty());
        assert!(found("docs/tests/a.md", "text", &c).is_empty());
        assert_eq!(
            found("crates/a/tests/it.rs", "x", &c),
            ["crates/a/tests/it.rs"]
        );
    }

    #[test]
    fn a_marker_counts_only_as_a_whole_word() {
        for line in [
            "commit(x);",
            "wait(x);",
            "latest(x);",
            "a.test(x);",
            "my_it(x);",
        ] {
            let diff = one_file("src/a.ts", &format!("+  {line}\n"));
            assert!(added_test_files(&diff, &cfg()).is_empty(), "{line}");
        }
        for line in [
            "it(\"works\", () => {});",
            "test(\"x\");",
            "x; describe(\"a\");",
            "#[test]",
            "a #[test]",
            "func TestThing(t *testing.T) {",
        ] {
            let diff = one_file("src/a.ts", &format!("+  {line}\n"));
            assert_eq!(added_test_files(&diff, &cfg()), ["src/a.ts"], "{line}");
        }
    }

    #[test]
    fn a_second_match_on_the_line_is_found() {
        assert_eq!(found("src/a.ts", "commit(it(\"x\"))", &cfg()), ["src/a.ts"]);
    }

    #[test]
    fn a_marker_in_a_doc_is_not_a_test() {
        assert!(found("docs/a.md", "#[test]", &cfg()).is_empty());
    }

    #[test]
    fn a_test_file_needs_an_added_line() {
        let removed = one_file("a/tests/b.rs", "-let x = 1;\n");
        assert!(added_test_files(&removed, &cfg()).is_empty());
        let renamed = "diff --git a/a/x.rs b/a/tests/b.rs\nsimilarity index 100%\nrename from a/x.rs\nrename to a/tests/b.rs\n";
        assert!(added_test_files(renamed, &cfg()).is_empty());
    }

    #[test]
    fn an_added_line_in_a_test_file_counts() {
        assert_eq!(
            found("a/tests/b.rs", "let x = 1;", &cfg()),
            ["a/tests/b.rs"]
        );
    }

    #[test]
    fn removed_and_context_lines_never_count() {
        let diff = one_file("src/a.rs", "-#[test]\n #[test]\n");
        assert!(added_test_files(&diff, &cfg()).is_empty());
    }

    #[test]
    fn content_that_looks_like_a_header_is_read() {
        let diff = one_file("src/a.ts", "+++it(\"x\")\n");
        assert_eq!(added_test_files(&diff, &cfg()), ["src/a.ts"]);
    }

    #[test]
    fn quoted_and_spaced_paths_are_read() {
        assert_eq!(found("src/a b.ts", "it(\"x\")", &cfg()), ["src/a b.ts"]);
        let quoted = "diff --git \"a/src/\\303\\251.ts\" \"b/src/\\303\\251.ts\"\n--- \"a/src/\\303\\251.ts\"\n+++ \"b/src/\\303\\251.ts\"\n@@ -1,1 +1,1 @@\n+it(\"x\")\n";
        assert_eq!(added_test_files(quoted, &cfg()), ["src/é.ts"]);
    }

    #[test]
    fn configured_markers_use_the_same_word_rule() {
        let mut c = cfg();
        c.test_markers = vec!["spec(".into()];
        assert!(found("src/a.ts", "inspec(x)", &c).is_empty());
        assert_eq!(found("src/a.ts", "spec(x)", &c), ["src/a.ts"]);
    }

    #[test]
    fn every_file_is_listed_once_in_order() {
        let body = "+it(\"a\")\n+it(\"b\")\n";
        let diff = format!(
            "{}{}",
            one_file("src/b.ts", body),
            one_file("src/a.ts", body)
        );
        assert_eq!(added_test_files(&diff, &cfg()), ["src/b.ts", "src/a.ts"]);
    }

    #[test]
    fn a_hunk_without_a_count_still_ends() {
        let second = "diff --git a/src/b.ts b/src/b.ts\n--- a/src/b.ts\n+++ b/src/b.ts\n@@ -1 +1 @@\n-a\n+it(\"x\")\n";
        let diff = format!("{}{second}", one_file("src/a.rs", "+let x = 1;\n"));
        assert_eq!(added_test_files(&diff, &cfg()), ["src/b.ts"]);
    }

    fn rule(glob: &str) -> CheckRule {
        CheckRule {
            paths: vec![glob.into()],
            commands: vec!["true".into()],
            ..CheckRule::default()
        }
    }

    fn strings(p: &[&str]) -> Vec<String> {
        p.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn docs_and_unchecked_paths_are_not_uncovered() {
        let mut c = cfg();
        c.unchecked_paths = vec!["LICENSE".into()];
        let paths = strings(&["docs/a.md", "LICENSE", "src/a.rs", "src/b.rs"]);
        let covered: BTreeSet<String> = ["src/b.rs".to_string()].into();
        assert_eq!(
            gate_uncovered(&paths, Some(&covered), &c),
            strings(&["src/a.rs"])
        );
        assert_eq!(
            gate_uncovered(&paths, None, &c),
            strings(&["src/a.rs", "src/b.rs"])
        );
    }

    #[test]
    fn uncovered_paths_skip_rule_matches() {
        let mut c = cfg();
        c.checks = vec![rule("src/**")];
        let got = uncovered_code_paths(&strings(&["src/a.rs", "Cargo.lock"]), &c);
        assert_eq!(got, strings(&["Cargo.lock"]));
    }

    #[test]
    fn unchecked_paths_are_exempt() {
        let mut c = cfg();
        c.unchecked_paths = vec!["LICENSE".into(), ".gitignore".into()];
        let got = uncovered_code_paths(&strings(&["LICENSE", ".gitignore", "a.rs"]), &c);
        assert_eq!(got, strings(&["a.rs"]));
    }

    #[test]
    fn an_unplanned_path_is_uncovered_and_flagged() {
        let mut c = cfg();
        c.checks = vec![rule("**")];
        let got = uncovered_paths(
            &strings(&["Cargo.toml", "src/a.rs"]),
            &c,
            &strings(&["Cargo.toml"]),
        );
        assert_eq!(
            got,
            vec![Uncovered {
                path: "Cargo.toml".into(),
                unplanned: true
            }]
        );
    }

    #[test]
    fn an_exempt_unplanned_path_is_not_uncovered() {
        let mut c = cfg();
        c.checks = vec![rule("**")];
        c.unchecked_paths = vec!["Cargo.toml".into()];
        let got = uncovered_paths(&strings(&["Cargo.toml"]), &c, &strings(&["Cargo.toml"]));
        assert!(got.is_empty(), "{got:?}");
    }

    #[test]
    fn an_unplanned_doc_path_is_not_code() {
        let got = uncovered_paths(&strings(&["README.md"]), &cfg(), &strings(&["README.md"]));
        assert!(got.is_empty(), "{got:?}");
    }

    #[test]
    fn uncovered_paths_keep_input_order_and_both_kinds() {
        let got = uncovered_paths(
            &strings(&["a.rs", "Cargo.toml"]),
            &cfg(),
            &strings(&["Cargo.toml"]),
        );
        assert_eq!(
            got,
            vec![
                Uncovered {
                    path: "a.rs".into(),
                    unplanned: false
                },
                Uncovered {
                    path: "Cargo.toml".into(),
                    unplanned: true
                }
            ]
        );
    }

    #[test]
    fn uncovered_code_paths_is_unchanged_without_a_plan() {
        let mut c = cfg();
        c.checks = vec![rule("src/**")];
        let got = uncovered_code_paths(&strings(&["src/a.rs", "Cargo.lock"]), &c);
        assert_eq!(got, strings(&["Cargo.lock"]));
    }

    #[test]
    fn doc_paths_are_never_uncovered() {
        let got = uncovered_code_paths(&strings(&["README.md", "docs/a.txt"]), &cfg());
        assert!(got.is_empty(), "{got:?}");
    }
}
