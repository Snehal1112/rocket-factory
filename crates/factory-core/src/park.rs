//! The park record: why a job stopped in `needs-human`, the evidence and the next commands.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::fsutil::write_atomic;

/// Largest evidence text kept per part, in bytes.
pub const PART_CAP: usize = 200 * 1024;

/// The file name inside the job folder.
pub const PARK_FILE: &str = "park.json";

/// The stage a retry continues from after a park.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ResumeAt {
    Build,
    Review,
    Rereview,
    Merge,
    Sync,
}

impl ResumeAt {
    pub fn as_str(self) -> &'static str {
        match self {
            ResumeAt::Build => "build",
            ResumeAt::Review => "review",
            ResumeAt::Rereview => "rereview",
            ResumeAt::Merge => "merge",
            ResumeAt::Sync => "sync",
        }
    }
}

/// The commands for a park. With a resume stage, `factory retry` comes first and the
/// `factory rework` and `factory retry` entries of the kind are dropped, except that a kind that
/// `keeps_rework` keeps its rework entry. A sync park also drops `factory approve`, which cannot
/// clear it.
pub fn next_with_resume(
    kind: ParkKind,
    id: &str,
    review_missing: bool,
    verdict: Option<&str>,
    resume: Option<ResumeAt>,
) -> Vec<String> {
    let next = kind.next_for(id, review_missing, verdict);
    if resume.is_none() {
        return next;
    }
    let rework = format!("factory rework {id} ");
    let retry = format!("factory retry {id}");
    let approve = format!("factory approve {id}");
    let drop_approve = resume == Some(ResumeAt::Sync);
    let keep_rework = kind.keeps_rework();
    let mut out = vec![retry.clone()];
    let dropped = |n: &String| {
        (!keep_rework && n.starts_with(&rework))
            || n.starts_with(&retry)
            || (drop_approve && n.starts_with(&approve))
    };
    out.extend(next.into_iter().filter(|n| !dropped(n)));
    out
}

/// Why a job parked. The names are stable, the dashboard reads them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ParkKind {
    ChecksFailed,
    ChangesRemain,
    RiskyDiff,
    DiffTooLarge,
    BudgetStopped,
    BuilderStopped,
    BuilderBlocked,
    BuilderCommitted,
    NothingChanged,
    BuilderTampered,
    CommitFailed,
    NoChecks,
    NoTests,
    ReviewFailed,
    SeriesWaiting,
    MachineWaiting,
    SetupFailed,
    Other,
}

impl ParkKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ParkKind::ChecksFailed => "checks-failed",
            ParkKind::ChangesRemain => "changes-remain",
            ParkKind::RiskyDiff => "risky-diff",
            ParkKind::DiffTooLarge => "diff-too-large",
            ParkKind::BudgetStopped => "budget-stopped",
            ParkKind::BuilderStopped => "builder-stopped",
            ParkKind::BuilderBlocked => "builder-blocked",
            ParkKind::BuilderCommitted => "builder-committed",
            ParkKind::NothingChanged => "nothing-changed",
            ParkKind::BuilderTampered => "builder-tampered",
            ParkKind::CommitFailed => "commit-failed",
            ParkKind::NoChecks => "no-checks",
            ParkKind::NoTests => "no-tests",
            ParkKind::ReviewFailed => "review-failed",
            ParkKind::SeriesWaiting => "series-waiting",
            ParkKind::MachineWaiting => "machine-waiting",
            ParkKind::SetupFailed => "setup-failed",
            ParkKind::Other => "other",
        }
    }

    /// The kind whose `as_str` name this is, or `None` for an unknown name.
    pub fn from_name(name: &str) -> Option<ParkKind> {
        Some(match name {
            "checks-failed" => ParkKind::ChecksFailed,
            "changes-remain" => ParkKind::ChangesRemain,
            "risky-diff" => ParkKind::RiskyDiff,
            "diff-too-large" => ParkKind::DiffTooLarge,
            "budget-stopped" => ParkKind::BudgetStopped,
            "builder-stopped" => ParkKind::BuilderStopped,
            "builder-blocked" => ParkKind::BuilderBlocked,
            "builder-committed" => ParkKind::BuilderCommitted,
            "nothing-changed" => ParkKind::NothingChanged,
            "builder-tampered" => ParkKind::BuilderTampered,
            "commit-failed" => ParkKind::CommitFailed,
            "no-checks" => ParkKind::NoChecks,
            "no-tests" => ParkKind::NoTests,
            "review-failed" => ParkKind::ReviewFailed,
            "series-waiting" => ParkKind::SeriesWaiting,
            "machine-waiting" => ParkKind::MachineWaiting,
            "setup-failed" => ParkKind::SetupFailed,
            "other" => ParkKind::Other,
            _ => return None,
        })
    }

    /// True for the parks a builder can fix, so a plain rework stays open next to a retry.
    /// The dashboard mirrors this rule in `projects.js` and `board.js`.
    pub fn keeps_rework(self) -> bool {
        matches!(
            self,
            ParkKind::MachineWaiting
                | ParkKind::BuilderStopped
                | ParkKind::ChecksFailed
                | ParkKind::SetupFailed
        )
    }

    /// The stage a plain retry continues from, if this kind has one.
    pub fn resume(self) -> Option<ResumeAt> {
        match self {
            ParkKind::ReviewFailed | ParkKind::NoChecks => Some(ResumeAt::Review),
            ParkKind::SeriesWaiting | ParkKind::MachineWaiting | ParkKind::SetupFailed => {
                Some(ResumeAt::Build)
            }
            _ => None,
        }
    }

    /// Like `next`, but a park that offers approve says what a plain approve would hit: while the
    /// review has not run or did not finish it offers `approve --without-review`, while changes are open
    /// `approve --waive`, and while changes are open and a review has no verdict no approve at all.
    /// A failed-checks park offers `approve --override`, with `--waive` while changes are open.
    /// `verdict` is the word of the last review, if any.
    pub fn next_for(self, id: &str, review_missing: bool, verdict: Option<&str>) -> Vec<String> {
        let mut next = self.next(id);
        if self == ParkKind::ChecksFailed {
            let waive = if verdict == Some("changes") {
                " --waive \"<reason>\""
            } else {
                ""
            };
            next.push(format!(
                "factory approve {id} --override \"<reason>\"{waive}"
            ));
            return next;
        }
        let approve = format!("factory approve {id}");
        let Some(at) = next.iter().position(|n| *n == approve) else {
            return next;
        };
        // A waiver never covers a review with no verdict, so such a park offers no approve at all.
        if verdict == Some("changes") && review_missing {
            next.remove(at);
            return next;
        }
        if verdict == Some("changes") {
            next[at] = format!("factory approve {id} --waive \"<reason>\"");
            return next;
        }
        let unfinished = verdict == Some("missing");
        if !review_missing && !unfinished {
            return next;
        }
        let why = if unfinished {
            "the review did not finish"
        } else {
            "the review has not run"
        };
        vec![
            format!("factory rework {id} <note>"),
            format!("factory cancel {id}"),
            format!("factory approve {id} --without-review ({why})"),
        ]
    }

    /// The commands worth running next, with the job id filled in.
    pub fn next(self, id: &str) -> Vec<String> {
        let approve = format!("factory approve {id}");
        let rework = format!("factory rework {id} <note>");
        let cancel = format!("factory cancel {id}");
        match self {
            ParkKind::ChecksFailed
            | ParkKind::BuilderStopped
            | ParkKind::BuilderBlocked
            | ParkKind::BuilderCommitted
            | ParkKind::CommitFailed => {
                vec![rework]
            }
            ParkKind::ChangesRemain
            | ParkKind::RiskyDiff
            | ParkKind::DiffTooLarge
            | ParkKind::NoChecks
            | ParkKind::NoTests => vec![approve, rework],
            ParkKind::BudgetStopped => vec![approve, cancel],
            ParkKind::ReviewFailed | ParkKind::SeriesWaiting => {
                vec![format!("factory retry {id}"), cancel]
            }
            ParkKind::MachineWaiting | ParkKind::SetupFailed => {
                vec![format!("factory retry {id}"), rework, cancel]
            }
            ParkKind::NothingChanged | ParkKind::BuilderTampered => vec![rework, cancel],
            ParkKind::Other => vec![approve, rework, cancel],
        }
    }
}

/// One block of evidence, such as the failing check output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParkPart {
    pub title: String,
    pub source: String,
    pub text: String,
    pub truncated: bool,
}

impl ParkPart {
    /// Keeps at most `PART_CAP` bytes of `text`, the end of it, cut on a character boundary.
    pub fn new(title: &str, source: &str, text: &str) -> ParkPart {
        let (text, truncated) = if text.len() <= PART_CAP {
            (text.to_string(), false)
        } else {
            let mut start = text.len() - PART_CAP;
            while !text.is_char_boundary(start) {
                start += 1;
            }
            (text[start..].to_string(), true)
        };
        ParkPart {
            title: title.to_string(),
            source: source.to_string(),
            text,
            truncated,
        }
    }
}

/// The content of `park.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParkRecord {
    pub kind: ParkKind,
    pub reason: String,
    /// Unix seconds.
    pub at: u64,
    pub round: u32,
    pub next: Vec<String>,
    pub parts: Vec<ParkPart>,
    /// The review verdict word at the park. New in the act-on-review-findings series.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verdict: Option<String>,
    /// Whether the diff was risky at the park. New in the act-on-review-findings series.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risky: Option<bool>,
    /// The stage `factory retry` continues from. New in the retry-at-parked-stage series.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume: Option<ResumeAt>,
}

impl ParkRecord {
    pub fn new(
        kind: ParkKind,
        reason: &str,
        id: &str,
        round: u32,
        at: u64,
        parts: Vec<ParkPart>,
    ) -> ParkRecord {
        ParkRecord {
            kind,
            reason: reason.to_string(),
            at,
            round,
            next: kind.next(id),
            parts,
            verdict: None,
            risky: None,
            resume: None,
        }
    }

    pub fn write(&self, dir: &Path) -> Result<(), CoreError> {
        // `CoreError::Json` converts from a serde_json error, so `?` is enough.
        let bytes = serde_json::to_vec_pretty(self)?;
        write_atomic(&dir.join(PARK_FILE), &bytes)
    }

    /// A missing or unreadable file is `None`, because old jobs have no record.
    pub fn read(dir: &Path) -> Option<ParkRecord> {
        let text = std::fs::read_to_string(dir.join(PARK_FILE)).ok()?;
        serde_json::from_str(&text).ok()
    }
}

/// The commands a park offers: those in `park.json`, else those of the board's park kind.
pub fn park_commands(
    dir: &Path,
    id: &str,
    park_kind: Option<&str>,
    review_missing: bool,
    verdict: Option<&str>,
) -> Vec<String> {
    if let Some(record) = ParkRecord::read(dir) {
        if !record.next.is_empty() {
            return record.next;
        }
    }
    park_kind
        .and_then(ParkKind::from_name)
        .unwrap_or(ParkKind::Other)
        .next_for(id, review_missing, verdict)
}

/// The refusal for a retry of a parked job that has no resume stage, naming its next commands.
pub fn no_resume_refusal(
    dir: &Path,
    id: &str,
    park_kind: Option<&str>,
    review_missing: bool,
    verdict: Option<&str>,
) -> String {
    format!(
        "job {id} has no stage to retry at; use {}",
        park_commands(dir, id, park_kind, review_missing, verdict).join(", ")
    )
}

/// Longest board summary, in characters.
const SUMMARY_CAP: usize = 160;

/// The one line the board and the card show for a park: the first two non-empty lines of the
/// first part, or the reason when there is none. Whitespace is folded and the line is capped.
pub fn park_summary(reason: &str, parts: &[ParkPart]) -> String {
    let lines: Vec<&str> = parts
        .first()
        .map(|p| {
            p.text
                .lines()
                .filter(|l| !l.trim().is_empty())
                .take(2)
                .collect()
        })
        .unwrap_or_default();
    let joined = if lines.is_empty() {
        reason.to_string()
    } else {
        lines.join(" · ")
    };
    let folded = joined.split_whitespace().collect::<Vec<_>>().join(" ");
    if folded.chars().count() <= SUMMARY_CAP {
        return folded;
    }
    let mut cut: String = folded.chars().take(SUMMARY_CAP - 1).collect();
    cut.push('…');
    cut
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_resume_refusal_joins_the_commands() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert_eq!(
            no_resume_refusal(dir.path(), "001", Some("nothing-changed"), false, None),
            "job 001 has no stage to retry at; use factory rework 001 <note>, factory cancel 001"
        );
    }

    #[test]
    fn fallback_commands_follow_the_review_state() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert_eq!(
            park_commands(dir.path(), "001", Some("other"), true, None),
            ParkKind::Other.next_for("001", true, None)
        );
        assert_eq!(
            park_commands(dir.path(), "001", Some("other"), true, None),
            vec![
                "factory rework 001 <note>".to_string(),
                "factory cancel 001".to_string(),
                "factory approve 001 --without-review (the review has not run)".to_string(),
            ]
        );
    }

    #[test]
    fn park_commands_prefer_the_park_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut record = ParkRecord::new(ParkKind::Other, "r", "001", 1, 1, vec![]);
        record.next = vec!["factory rework 001 <note>".to_string()];
        record.write(dir.path()).expect("write");
        assert_eq!(
            park_commands(dir.path(), "001", Some("other"), true, None),
            vec!["factory rework 001 <note>".to_string()]
        );
    }

    #[test]
    fn park_commands_fall_back_to_the_kind() {
        let empty = tempfile::tempdir().expect("tempdir");
        let no_next = tempfile::tempdir().expect("tempdir");
        let mut record = ParkRecord::new(ParkKind::Other, "r", "001", 1, 1, vec![]);
        record.next = vec![];
        record.write(no_next.path()).expect("write");
        let broken = tempfile::tempdir().expect("tempdir");
        std::fs::write(broken.path().join(PARK_FILE), "not json").expect("write broken");
        for dir in [&empty, &no_next, &broken] {
            assert_eq!(
                park_commands(dir.path(), "001", Some("nothing-changed"), false, None),
                ParkKind::NothingChanged.next("001")
            );
        }
    }

    #[test]
    fn park_commands_read_an_unknown_kind_as_other() {
        let dir = tempfile::tempdir().expect("tempdir");
        for kind in [None, Some("nonsense")] {
            assert_eq!(
                park_commands(dir.path(), "001", kind, false, None),
                ParkKind::Other.next("001")
            );
        }
    }

    #[test]
    fn summary_joins_the_first_two_lines() {
        let part = ParkPart::new(
            "Review",
            "review.md",
            "verdict changes, round 2\n\n- [blocker] no test\n- [blocker] two",
        );
        assert_eq!(
            park_summary("why", &[part]),
            "verdict changes, round 2 · - [blocker] no test"
        );
    }

    #[test]
    fn summary_falls_back_to_the_reason() {
        assert_eq!(park_summary("the  reason", &[]), "the reason");
        let blank = ParkPart::new("Why", "driver", " \n\n");
        assert_eq!(park_summary("the reason", &[blank]), "the reason");
    }

    #[test]
    fn summary_is_one_capped_line() {
        let text = format!("{}\t\n{}", "é".repeat(500), "tail");
        let part = ParkPart::new("Why", "driver", &text);
        let got = park_summary("why", &[part]);
        assert!(got.chars().count() <= 160, "{}", got.chars().count());
        assert!(!got.contains('\n') && !got.contains('\t'));
        assert!(got.ends_with('…'));
    }

    #[test]
    fn kind_names_are_stable_kebab_case() {
        assert_eq!(ParkKind::ChecksFailed.as_str(), "checks-failed");
        assert_eq!(ParkKind::ChangesRemain.as_str(), "changes-remain");
        assert_eq!(ParkKind::RiskyDiff.as_str(), "risky-diff");
        assert_eq!(ParkKind::DiffTooLarge.as_str(), "diff-too-large");
        assert_eq!(ParkKind::BudgetStopped.as_str(), "budget-stopped");
        assert_eq!(ParkKind::BuilderStopped.as_str(), "builder-stopped");
        assert_eq!(ParkKind::BuilderBlocked.as_str(), "builder-blocked");
        assert_eq!(ParkKind::BuilderCommitted.as_str(), "builder-committed");
        assert_eq!(ParkKind::NothingChanged.as_str(), "nothing-changed");
        assert_eq!(ParkKind::BuilderTampered.as_str(), "builder-tampered");
        assert_eq!(ParkKind::CommitFailed.as_str(), "commit-failed");
        assert_eq!(ParkKind::SeriesWaiting.as_str(), "series-waiting");
        assert_eq!(ParkKind::Other.as_str(), "other");
    }

    #[test]
    fn builder_tampered_offers_rework_and_cancel_only() {
        assert_eq!(
            ParkKind::BuilderTampered.next("007"),
            vec!["factory rework 007 <note>", "factory cancel 007"]
        );
    }

    #[test]
    fn next_commands_carry_the_job_id() {
        assert_eq!(
            ParkKind::ChecksFailed.next("012"),
            vec!["factory rework 012 <note>"]
        );
        assert_eq!(
            ParkKind::RiskyDiff.next("012"),
            vec!["factory approve 012", "factory rework 012 <note>"]
        );
        assert_eq!(
            ParkKind::BudgetStopped.next("012"),
            vec!["factory approve 012", "factory cancel 012"]
        );
        assert_eq!(
            ParkKind::NothingChanged.next("012"),
            vec!["factory rework 012 <note>", "factory cancel 012"]
        );
        assert_eq!(
            ParkKind::Other.next("012"),
            vec![
                "factory approve 012",
                "factory rework 012 <note>",
                "factory cancel 012"
            ]
        );
    }

    #[test]
    fn next_without_a_review_offers_approve_without_review() {
        let wr = "factory approve 012 --without-review (the review has not run)";
        let want = vec![
            "factory rework 012 <note>".to_string(),
            "factory cancel 012".to_string(),
            wr.to_string(),
        ];
        for kind in [ParkKind::Other, ParkKind::BudgetStopped] {
            assert_eq!(kind.next_for("012", true, None), want, "{kind:?}");
        }
        // Parks without an approve option, and parks with a review, stay as they were.
        for kind in [
            ParkKind::NothingChanged,
            ParkKind::BuilderStopped,
            ParkKind::BuilderBlocked,
        ] {
            assert_eq!(
                kind.next_for("012", true, None),
                kind.next("012"),
                "{kind:?}"
            );
        }
        for kind in [
            ParkKind::Other,
            ParkKind::RiskyDiff,
            ParkKind::BudgetStopped,
        ] {
            assert_eq!(
                kind.next_for("012", false, None),
                kind.next("012"),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn next_for_checks_failed_lists_rework_then_the_override() {
        let want = vec![
            "factory rework 012 <note>".to_string(),
            "factory approve 012 --override \"<reason>\"".to_string(),
        ];
        for (review_missing, verdict) in [
            (true, None),
            (false, Some("approve")),
            (true, Some("missing")),
        ] {
            assert_eq!(
                ParkKind::ChecksFailed.next_for("012", review_missing, verdict),
                want
            );
        }
        for review_missing in [true, false] {
            let next = ParkKind::ChecksFailed.next_for("012", review_missing, Some("changes"));
            assert_eq!(next[0], want[0]);
            assert_eq!(
                next[1],
                "factory approve 012 --override \"<reason>\" --waive \"<reason>\""
            );
            assert_eq!(next.len(), 2);
        }
    }

    #[test]
    fn next_offers_waive_while_changes_are_open() {
        let next = ParkKind::ChangesRemain.next_for("012", false, Some("changes"));
        assert!(
            next.contains(&"factory approve 012 --waive \"<reason>\"".to_string()),
            "{next:?}"
        );
        assert!(
            !next.contains(&"factory approve 012".to_string()),
            "{next:?}"
        );
    }

    #[test]
    fn next_offers_no_approve_while_changes_wait_on_a_missing_review() {
        let next = ParkKind::ChangesRemain.next_for("012", true, Some("changes"));
        assert!(
            next.iter().all(|n| !n.starts_with("factory approve")),
            "{next:?}"
        );
        assert!(
            next.contains(&"factory rework 012 <note>".to_string()),
            "{next:?}"
        );
    }

    #[test]
    fn next_offers_without_review_after_a_missing_review() {
        let next = ParkKind::ChangesRemain.next_for("012", false, Some("missing"));
        assert!(
            next.contains(
                &"factory approve 012 --without-review (the review did not finish)".to_string()
            ),
            "{next:?}"
        );
        assert!(
            !next.contains(&"factory approve 012".to_string()),
            "{next:?}"
        );
    }

    #[test]
    fn no_checks_and_no_tests_have_stable_names() {
        assert_eq!(ParkKind::NoChecks.as_str(), "no-checks");
        assert_eq!(ParkKind::NoTests.as_str(), "no-tests");
    }

    #[test]
    fn no_checks_and_no_tests_offer_approve_and_rework() {
        for kind in [ParkKind::NoChecks, ParkKind::NoTests] {
            assert_eq!(
                kind.next("012"),
                vec![
                    "factory approve 012".to_string(),
                    "factory rework 012 <note>".to_string()
                ],
                "{kind:?}"
            );
        }
    }

    #[test]
    fn a_park_before_the_review_offers_approve_without_review() {
        let next = ParkKind::NoChecks.next_for("012", true, None);
        assert!(
            next.iter()
                .any(|n| n.contains("factory approve 012 --without-review")),
            "{next:?}"
        );
        assert!(
            !next.contains(&"factory approve 012".to_string()),
            "{next:?}"
        );
    }

    #[test]
    fn an_old_park_record_still_parses() {
        let json = r#"{"kind":"checks-failed","reason":"r","at":1,"round":1,"next":[],"parts":[]}"#;
        let rec: ParkRecord = serde_json::from_str(json).expect("old record parses");
        assert_eq!(rec.kind, ParkKind::ChecksFailed);
    }

    #[test]
    fn verdict_and_risky_are_omitted_when_unset_and_round_trip() {
        let mut rec = ParkRecord::new(ParkKind::RiskyDiff, "why", "012", 1, 1, Vec::new());
        let text = serde_json::to_string(&rec).expect("serialize");
        assert!(!text.contains("verdict"), "{text}");
        assert!(!text.contains("risky\""), "{text}");
        rec.verdict = Some("changes".into());
        rec.risky = Some(true);
        let text = serde_json::to_string(&rec).expect("serialize");
        let back: ParkRecord = serde_json::from_str(&text).expect("parse");
        assert_eq!(back, rec);
    }

    #[test]
    fn the_new_kinds_round_trip_through_park_json() {
        for kind in [ParkKind::NoChecks, ParkKind::NoTests] {
            let rec = ParkRecord::new(kind, "why", "012", 5, 1, Vec::new());
            let text = serde_json::to_string(&rec).expect("serialize");
            assert!(text.contains(kind.as_str()), "{text}");
            let back: ParkRecord = serde_json::from_str(&text).expect("parse");
            assert_eq!(back.kind, kind);
        }
    }

    #[test]
    fn a_series_waiting_park_round_trips_and_resumes_at_build() {
        let kind = ParkKind::SeriesWaiting;
        assert_eq!(kind.resume(), Some(ResumeAt::Build));
        let rec = ParkRecord::new(kind, "why", "086", 1, 1, Vec::new());
        assert_eq!(rec.next, vec!["factory retry 086", "factory cancel 086"]);
        let text = serde_json::to_string(&rec).expect("serialize");
        assert!(text.contains("series-waiting"), "{text}");
        let back: ParkRecord = serde_json::from_str(&text).expect("parse");
        assert_eq!(back.kind, kind);
        assert_eq!(
            next_with_resume(kind, "086", false, None, Some(ResumeAt::Build)),
            vec!["factory retry 086", "factory cancel 086"]
        );
    }

    #[test]
    fn machine_waiting_round_trips_and_resumes_at_build() {
        let kind = ParkKind::MachineWaiting;
        assert_eq!(kind.as_str(), "machine-waiting");
        assert_eq!(kind.resume(), Some(ResumeAt::Build));
        assert_eq!(ParkKind::BuilderStopped.resume(), None);
        let rec = ParkRecord::new(kind, "why", "001", 1, 1, Vec::new());
        let text = serde_json::to_string(&rec).expect("serialize");
        assert!(text.contains("machine-waiting"), "{text}");
        let back: ParkRecord = serde_json::from_str(&text).expect("parse");
        assert_eq!(back.kind, kind);
    }

    #[test]
    fn machine_waiting_next_lists_retry_rework_cancel() {
        let want = vec![
            "factory retry 001",
            "factory rework 001 <note>",
            "factory cancel 001",
        ];
        assert_eq!(ParkKind::MachineWaiting.next("001"), want);
        assert_eq!(
            next_with_resume(
                ParkKind::MachineWaiting,
                "001",
                false,
                None,
                Some(ResumeAt::Build)
            ),
            want
        );
    }

    #[test]
    fn builder_stopped_with_build_resume_keeps_rework() {
        assert_eq!(
            next_with_resume(
                ParkKind::BuilderStopped,
                "001",
                false,
                None,
                Some(ResumeAt::Build)
            ),
            vec!["factory retry 001", "factory rework 001 <note>"]
        );
    }

    #[test]
    fn keeps_rework_covers_builder_fixable_parks() {
        for kind in [
            ParkKind::MachineWaiting,
            ParkKind::BuilderStopped,
            ParkKind::ChecksFailed,
        ] {
            assert!(kind.keeps_rework(), "{kind:?}");
        }
        for kind in [
            ParkKind::ReviewFailed,
            ParkKind::NoChecks,
            ParkKind::SeriesWaiting,
            ParkKind::Other,
        ] {
            assert!(!kind.keeps_rework(), "{kind:?}");
        }
    }

    #[test]
    fn setup_failed_has_a_stable_name_and_offers_retry_and_rework() {
        let kind = ParkKind::SetupFailed;
        assert_eq!(kind.as_str(), "setup-failed");
        assert_eq!(kind.resume(), Some(ResumeAt::Build));
        assert!(kind.keeps_rework());
        let want = vec![
            "factory retry 001",
            "factory rework 001 <note>",
            "factory cancel 001",
        ];
        assert_eq!(kind.next("001"), want);
        assert_eq!(
            next_with_resume(kind, "001", false, None, Some(ResumeAt::Build)),
            want
        );
        let text = serde_json::to_string(&kind).expect("serialize");
        assert_eq!(text, "\"setup-failed\"");
    }

    #[test]
    fn from_name_reads_every_as_str_name() {
        let all = [
            ParkKind::ChecksFailed,
            ParkKind::ChangesRemain,
            ParkKind::RiskyDiff,
            ParkKind::DiffTooLarge,
            ParkKind::BudgetStopped,
            ParkKind::BuilderStopped,
            ParkKind::BuilderBlocked,
            ParkKind::BuilderCommitted,
            ParkKind::NothingChanged,
            ParkKind::BuilderTampered,
            ParkKind::CommitFailed,
            ParkKind::NoChecks,
            ParkKind::NoTests,
            ParkKind::ReviewFailed,
            ParkKind::SeriesWaiting,
            ParkKind::MachineWaiting,
            ParkKind::SetupFailed,
            ParkKind::Other,
        ];
        for kind in all {
            assert_eq!(ParkKind::from_name(kind.as_str()), Some(kind), "{kind:?}");
        }
        assert_eq!(ParkKind::from_name("nope"), None);
    }

    #[test]
    fn a_checks_failed_park_with_a_resume_offers_retry_and_rework() {
        let next = next_with_resume(
            ParkKind::ChecksFailed,
            "001",
            false,
            None,
            Some(ResumeAt::Rereview),
        );
        assert_eq!(next[0], "factory retry 001");
        assert!(
            next.iter().any(|n| n.starts_with("factory rework 001 ")),
            "{next:?}"
        );
    }

    #[test]
    fn a_short_part_is_kept_whole() {
        let p = ParkPart::new("Checks", "checks.md", "FAIL cargo check");
        assert_eq!(p.text, "FAIL cargo check");
        assert!(!p.truncated);
    }

    #[test]
    fn a_long_part_keeps_its_end_and_is_marked_truncated() {
        let text = format!("{}END", "x".repeat(PART_CAP + 10));
        let p = ParkPart::new("Log", "log", &text);
        assert!(p.truncated);
        assert!(p.text.len() <= PART_CAP);
        assert!(p.text.ends_with("END"));
    }

    #[test]
    fn the_cap_cuts_on_a_character_boundary() {
        // Each char is 3 bytes, so a byte cut in the middle of one must move forward.
        let text = "€".repeat(PART_CAP / 3 + 5);
        let p = ParkPart::new("Log", "log", &text);
        assert!(p.truncated);
        assert!(p.text.chars().all(|c| c == '€'));
    }

    #[test]
    fn a_record_round_trips_through_park_json() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let rec = ParkRecord::new(
            ParkKind::ChecksFailed,
            "checks failed after 2 fix rounds",
            "012",
            3,
            1_760_000_000,
            vec![ParkPart::new(
                "Failing checks",
                "checks.md",
                "FAIL cargo check",
            )],
        );
        rec.write(dir.path())?;
        let back = ParkRecord::read(dir.path());
        assert_eq!(back, Some(rec));
        let raw = std::fs::read_to_string(dir.path().join("park.json"))?;
        assert!(raw.contains("\"kind\": \"checks-failed\""), "{raw}");
        Ok(())
    }

    #[test]
    fn read_of_a_missing_or_broken_file_is_none() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        assert_eq!(ParkRecord::read(dir.path()), None);
        std::fs::write(dir.path().join("park.json"), "not json")?;
        assert_eq!(ParkRecord::read(dir.path()), None);
        Ok(())
    }

    #[test]
    fn write_into_a_missing_unwritable_place_is_an_error_not_a_panic() {
        let rec = ParkRecord::new(ParkKind::Other, "x", "001", 1, 1, Vec::new());
        // A path under a regular file cannot be created.
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("f");
        std::fs::write(&file, "x").expect("file");
        assert!(rec.write(&file.join("sub")).is_err());
    }

    #[test]
    fn resume_at_round_trips() {
        for (at, word) in [
            (ResumeAt::Build, "build"),
            (ResumeAt::Review, "review"),
            (ResumeAt::Rereview, "rereview"),
            (ResumeAt::Merge, "merge"),
            (ResumeAt::Sync, "sync"),
        ] {
            let text = serde_json::to_string(&at).expect("serialize");
            assert_eq!(text, format!("\"{word}\""));
            assert_eq!(at.as_str(), word);
            let back: ResumeAt = serde_json::from_str(&text).expect("parse");
            assert_eq!(back, at);
        }
    }

    #[test]
    fn review_failed_kind_resumes_at_review() {
        assert_eq!(ParkKind::ReviewFailed.as_str(), "review-failed");
        assert_eq!(ParkKind::ReviewFailed.resume(), Some(ResumeAt::Review));
        assert_eq!(ParkKind::NoChecks.resume(), Some(ResumeAt::Review));
        assert_eq!(ParkKind::NoTests.resume(), None);
        assert_eq!(ParkKind::ChecksFailed.resume(), None);
    }

    #[test]
    fn next_with_resume_puts_retry_first_and_drops_rework() {
        assert_eq!(
            next_with_resume(
                ParkKind::NoChecks,
                "086",
                false,
                None,
                Some(ResumeAt::Review)
            ),
            vec!["factory retry 086", "factory approve 086"]
        );
        assert_eq!(
            next_with_resume(
                ParkKind::ReviewFailed,
                "001",
                false,
                None,
                Some(ResumeAt::Review)
            ),
            vec!["factory retry 001", "factory cancel 001"]
        );
        assert_eq!(
            next_with_resume(ParkKind::NoChecks, "086", false, None, None),
            ParkKind::NoChecks.next_for("086", false, None)
        );
    }

    #[test]
    fn next_with_resume_drops_approve_for_a_sync_park() {
        assert_eq!(
            next_with_resume(ParkKind::Other, "007", false, None, Some(ResumeAt::Sync)),
            vec!["factory retry 007", "factory cancel 007"]
        );
    }

    #[test]
    fn an_old_park_record_loads_without_resume() {
        let json = r#"{"kind":"checks-failed","reason":"r","at":1,"round":1,"next":[],"parts":[]}"#;
        let rec: ParkRecord = serde_json::from_str(json).expect("old record parses");
        assert_eq!(rec.resume, None);
        let text = serde_json::to_string(&rec).expect("serialize");
        assert!(!text.contains("resume"), "{text}");
    }
}
