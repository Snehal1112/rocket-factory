//! The reason codes of a failed intake pass, their fixed sentences and the parser of `refused.md`.

use std::path::Path;

/// What the drafter wrote in `refused.md`.
pub(crate) struct Refusal {
    pub code: &'static str,
    /// The file without its `Reason:` line, trimmed.
    pub text: String,
}

/// The codes the drafter may write.
const DRAFTER_CODES: [&str; 4] = ["already-built", "too-big", "unclear", "needs-decision"];

/// Every code with its one fixed sentence.
const SENTENCES: [(&str, &str); 13] = [
    (
        "already-built",
        "The drafter found this work on the base branch. Check it, then close the issue.",
    ),
    (
        "too-big",
        "The issue is too big for one unattended run. Split it.",
    ),
    (
        "unclear",
        "The issue does not say clearly enough what to build.",
    ),
    (
        "needs-decision",
        "The issue leaves a choice open that a person must make.",
    ),
    (
        "draft-refused",
        "The drafter would not build this unattended.",
    ),
    (
        "draft-invalid",
        "The drafter left no usable spec and plans.",
    ),
    ("drafter-failed", "The drafter could not run to its end."),
    ("spec-review", "The drafted spec was refused twice."),
    ("over-budget", "The drafter used up its token budget."),
    ("build-failed", "The job stopped before the merge."),
    ("interrupted", "The pass was cut off before it finished."),
    (
        "card-unsupported-content",
        "The card holds content that the factory does not read.",
    ),
    ("card-too-long", "The card is too long."),
];

/// The fixed line of a failure comment that points to the local details.
pub(crate) const DETAILS_LINE: &str = "Details are on the factory machine: run factory status.";

/// The one fixed sentence of a reason code. None for a code that is not known.
pub fn sentence_of(code: &str) -> Option<&'static str> {
    SENTENCES
        .iter()
        .find(|(known, _)| *known == code)
        .map(|(_, sentence)| *sentence)
}

/// Reads the code from the first non-empty line. `tree` is the export the `Found:` lines point into.
/// A missing or unknown code gives `draft-refused`, and so does `already-built` without a real line.
pub(crate) fn parse_refusal(text: &str, tree: &Path) -> Refusal {
    let whole = text.trim();
    let mut lines = text.lines().skip_while(|l| l.trim().is_empty());
    let code = lines
        .next()
        .and_then(|line| line.trim().strip_prefix("Reason:"))
        .map(|rest| rest.trim().trim_matches('`'))
        .and_then(|name| DRAFTER_CODES.iter().find(|known| **known == name).copied());
    let Some(code) = code else {
        return Refusal {
            code: "draft-refused",
            text: whole.to_string(),
        };
    };
    let rest = lines.collect::<Vec<_>>().join("\n").trim().to_string();
    let code = if code == "already-built" && !found_a_line(&rest, tree) {
        "draft-refused"
    } else {
        code
    };
    Refusal { code, text: rest }
}

/// True when a `Found:` line names at least one line of a real file inside `tree`.
fn found_a_line(text: &str, tree: &Path) -> bool {
    text.lines()
        .filter_map(|line| line.trim().strip_prefix("Found:"))
        .flat_map(|refs| refs.split(", "))
        .any(|reference| crate::spec_check::cites_line(reference.trim().trim_matches('`'), tree))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join("src")).expect("src");
        std::fs::write(dir.path().join("src/a.rs"), "one\ntwo\nthree\n").expect("a.rs");
        dir
    }

    #[test]
    fn a_known_code_is_read_and_its_line_is_cut() {
        let dir = tree();
        let got = parse_refusal("\nReason: too-big\n\nFour features in one.\n", dir.path());
        assert_eq!(got.code, "too-big");
        assert_eq!(got.text, "Four features in one.");
    }

    #[test]
    fn already_built_needs_one_real_line() {
        let dir = tree();
        for (found, code) in [
            ("Found: src/a.rs:2", "already-built"),
            ("Found: src/none.rs:1, src/a.rs:1-3", "already-built"),
            ("Found: src/a.rs", "draft-refused"),
            ("Found: src/a.rs:9", "draft-refused"),
            ("Found: ../a.rs:1", "draft-refused"),
            ("It is there already.", "draft-refused"),
        ] {
            let text = format!("Reason: already-built\n{found}\n");
            assert_eq!(parse_refusal(&text, dir.path()).code, code, "{found}");
        }
    }

    #[test]
    fn the_other_codes_are_read() {
        let dir = tree();
        for code in ["unclear", "needs-decision"] {
            let text = format!("Reason: `{code}`\nWhy.\n");
            assert_eq!(parse_refusal(&text, dir.path()).code, code);
        }
    }

    #[test]
    fn a_missing_or_unknown_code_is_draft_refused() {
        let dir = tree();
        for text in [
            "too big",
            "Reason: build-failed",
            "Reason: Too-Big",
            "Reason:",
            "",
        ] {
            let got = parse_refusal(text, dir.path());
            assert_eq!(got.code, "draft-refused", "{text:?}");
            assert_eq!(got.text, text.trim());
        }
    }

    #[test]
    fn every_code_has_one_sentence() {
        let codes = [
            "already-built",
            "too-big",
            "unclear",
            "needs-decision",
            "draft-refused",
            "draft-invalid",
            "drafter-failed",
            "spec-review",
            "over-budget",
            "build-failed",
            "interrupted",
            "card-unsupported-content",
            "card-too-long",
        ];
        for code in codes {
            let sentence = sentence_of(code).expect("a sentence");
            assert!(sentence.ends_with('.'), "{code}");
        }
        assert_eq!(
            sentence_of("needs-decision"),
            Some("The issue leaves a choice open that a person must make.")
        );
        assert_eq!(
            sentence_of("already-built"),
            Some("The drafter found this work on the base branch. Check it, then close the issue.")
        );
        assert_eq!(sentence_of("x"), None);
    }
}
