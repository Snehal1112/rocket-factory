//! Pure helpers for the no-checks and no-tests gates.
use std::collections::BTreeSet;

use crate::config::Config;
use crate::risk::{glob_match, is_doc_path, normalize};

const DEFAULT_TEST_PATHS: &[&str] = &[
    "**/tests/**",
    "**/__tests__/**",
    "**/*.test.ts",
    "**/*.test.tsx",
    "**/*.test.js",
    "**/*.test.jsx",
    "**/*.test.mjs",
    "**/*.spec.ts",
    "**/*.spec.tsx",
    "**/*.spec.js",
    "**/*.spec.jsx",
    "**/*.spec.mjs",
    "**/*_test.rs",
    "**/*_test.go",
    "**/*_test.ts",
    "**/tests.rs",
];

const DEFAULT_TEST_MARKERS: &[&str] = &[
    "#[test]",
    "#[tokio::test]",
    "#[cfg(test)]",
    "describe(",
    "it(",
    "test(",
    "test.describe(",
    "Deno.test(",
    "QUnit.test(",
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

/// The files that hold an added test, in input order. Each entry is a project path and its added lines.
/// A file counts when it is a test path with an added line, or a code path with an added line that holds a marker.
/// A doc path is a test path only when `code_paths` is set and matches it.
/// An empty `test_paths` or `test_markers` means the built-in list.
pub fn added_test_files(added: &[(String, Vec<String>)], config: &Config) -> Vec<String> {
    let markers: Vec<&str> = if config.test_markers.is_empty() {
        DEFAULT_TEST_MARKERS.to_vec()
    } else {
        config.test_markers.iter().map(String::as_str).collect()
    };
    added
        .iter()
        .filter(|(path, lines)| !lines.is_empty() && is_test_file(path, lines, &markers, config))
        .map(|(path, _)| path.clone())
        .collect()
}

/// True when a file with these added lines counts as holding a test.
fn is_test_file(path: &str, lines: &[String], markers: &[&str], config: &Config) -> bool {
    let is_code = !code_paths_of(&[path], config).is_empty();
    let doc_listed_as_code = !config.code_paths.is_empty() && is_code;
    (matches_any(&config.test_paths, DEFAULT_TEST_PATHS, path)
        && (!is_doc_path(&normalize(path)) || doc_listed_as_code))
        || (is_code
            && lines
                .iter()
                .any(|l| markers.iter().any(|m| holds_marker(l, m))))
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

    /// The files that hold an added test, for one added line in `path`.
    fn found(path: &str, line: &str, c: &Config) -> Vec<String> {
        added_test_files(&[(path.to_string(), vec![line.to_string()])], c)
    }

    #[test]
    fn a_dotted_test_call_from_the_list_counts() {
        for line in [
            "Deno.test(\"x\", () => {});",
            "test.describe(\"x\", () => {});",
            "QUnit.test('x', f);",
        ] {
            assert_eq!(found("src/a.ts", line, &cfg()), ["src/a.ts"], "{line}");
        }
    }

    #[test]
    fn a_regex_test_call_does_not_count() {
        for line in ["regex.test(x);", "/a/.test(x);", "MyDeno.test(x);"] {
            assert!(found("src/a.ts", line, &cfg()).is_empty(), "{line}");
        }
    }

    #[test]
    fn a_doc_folder_listed_as_code_can_hold_tests() {
        let mut c = cfg();
        assert!(found(".claude/tests/h.py", "x", &c).is_empty());
        c.code_paths = vec![".claude/**".into()];
        assert_eq!(found(".claude/tests/h.py", "x", &c), [".claude/tests/h.py"]);
        assert!(found("docs/tests/a.md", "x", &c).is_empty());
    }

    #[test]
    fn the_default_test_paths_cover_javascript_and_tests_rs() {
        for path in [
            "web/a.test.js",
            "web/a.test.jsx",
            "web/a.test.mjs",
            "web/a.spec.js",
            "web/a.spec.jsx",
            "web/a.spec.mjs",
            "web/a.spec.tsx",
            "main_test.ts",
            "src/agent/tests.rs",
        ] {
            assert_eq!(found(path, "x", &cfg()), [path], "{path}");
        }
        assert!(found("src/contests.rs", "x", &cfg()).is_empty());
        assert!(found("web/latest.js", "x", &cfg()).is_empty());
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
            assert!(
                found("src/a.ts", &format!("  {line}"), &cfg()).is_empty(),
                "{line}"
            );
        }
        for line in [
            "it(\"works\", () => {});",
            "test(\"x\");",
            "x; describe(\"a\");",
            "#[test]",
            "a #[test]",
            "func TestThing(t *testing.T) {",
        ] {
            assert_eq!(
                found("src/a.ts", &format!("  {line}"), &cfg()),
                ["src/a.ts"],
                "{line}"
            );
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
        let none = [("a/tests/b.rs".to_string(), Vec::new())];
        assert!(added_test_files(&none, &cfg()).is_empty());
    }

    #[test]
    fn an_added_line_in_a_test_file_counts() {
        assert_eq!(
            found("a/tests/b.rs", "let x = 1;", &cfg()),
            ["a/tests/b.rs"]
        );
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
        let lines = vec!["it(\"a\")".to_string(), "it(\"b\")".to_string()];
        let added = [
            ("src/b.ts".to_string(), lines.clone()),
            ("src/a.ts".to_string(), lines),
        ];
        assert_eq!(added_test_files(&added, &cfg()), ["src/b.ts", "src/a.ts"]);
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
