use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};

/// One line of `events.jsonl`, as written by the factory driver.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct Event {
    pub ts: f64,
    pub hook_event_name: String,
    #[serde(default)]
    pub agent_id: Option<String>,
    #[serde(default)]
    pub agent_type: Option<String>,
    #[serde(default)]
    pub tool_name: Option<String>,
    #[serde(default)]
    pub tool_target: Option<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub last_message: Option<String>,
    #[serde(default)]
    pub job_id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub tokens: Option<Tokens>,
}

/// Weighted and raw token usage.
///
/// The driver writes a plain number on events (weighted tokens of the job so far) and four
/// counters on the board. Both shapes and the `{weighted, raw}` form are read.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Tokens {
    pub weighted: u64,
    pub raw: u64,
}

impl<'de> Deserialize<'de> for Tokens {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(d)?;
        let bad = || serde::de::Error::custom("bad tokens value");
        if let Some(n) = value.as_u64() {
            return Ok(Tokens {
                weighted: n,
                raw: 0,
            });
        }
        let map = value.as_object().ok_or_else(bad)?;
        let num = |key: &str| map.get(key).and_then(serde_json::Value::as_u64);
        if let Some(weighted) = num("weighted") {
            return Ok(Tokens {
                weighted,
                raw: num("raw").unwrap_or(0),
            });
        }
        let (input, creation, output, read) = (
            num("input"),
            num("cache_creation"),
            num("output"),
            num("cache_read"),
        );
        if input.is_none() && creation.is_none() && output.is_none() && read.is_none() {
            return Err(bad());
        }
        let (input, creation, output, read) = (
            input.unwrap_or(0),
            creation.unwrap_or(0),
            output.unwrap_or(0),
            read.unwrap_or(0),
        );
        let raw = input
            .saturating_add(creation)
            .saturating_add(output)
            .saturating_add(read);
        // Same formula as factory-core: cache reads count one tenth.
        let weighted = input
            .saturating_add(creation)
            .saturating_add(output)
            .saturating_add(read / 10);
        Ok(Tokens { weighted, raw })
    }
}

/// One stage change in a job's history.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct StageEntry {
    pub stage: String,
    #[serde(alias = "at")]
    pub ts: f64,
}

/// Where a job sits in a multi-plan series. The index is 1-based.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct Series {
    pub index: u32,
    pub total: u32,
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub id: Option<String>,
    #[serde(default, alias = "plan_file")]
    pub next_plan: serde_json::Value,
}

/// A bad optional value becomes none, so it never makes the whole board unreadable.
fn lenient<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    let value = Option::<serde_json::Value>::deserialize(d)?;
    Ok(value.and_then(|v| serde_json::from_value(v).ok()))
}

/// Bad history entries are dropped one by one, and a non-array value gives an empty list.
fn lenient_history<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<StageEntry>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|v| serde_json::from_value(v.clone()).ok())
                .collect()
        })
        .unwrap_or_default())
}

/// One job in `board.json`, as written by the factory driver. Unknown fields are ignored.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct Job {
    pub id: String,
    pub dir: String,
    pub slug: String,
    pub created: String,
    pub feature: String,
    pub branch: String,
    #[serde(default)]
    pub worktree: Option<String>,
    #[serde(default)]
    pub builder_id: Option<String>,
    pub stage: String,
    pub round: u32,
    #[serde(default)]
    pub reason: Option<String>,
    pub stage_since: f64,
    pub reviews: BTreeMap<String, String>,
    #[serde(default, deserialize_with = "lenient_history")]
    pub stage_history: Vec<StageEntry>,
    #[serde(default, deserialize_with = "lenient")]
    pub series: Option<Series>,
    #[serde(default, deserialize_with = "lenient")]
    pub tokens: Option<Tokens>,
    #[serde(default, deserialize_with = "lenient")]
    pub budget_weighted: Option<u64>,
    /// True once the user cancelled the job. The driver writes it, a bad value is dropped.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub cancelled: Option<bool>,
    /// Why the job is parked, written by the driver. A bad value is dropped.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub park_kind: Option<String>,
    /// The stage a retry resumes at, written by the driver. A bad value is dropped.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub park_resume: Option<String>,
    /// Short text that says what the machine lacks while the job waits at build. A bad value is dropped.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub machine_wait: Option<String>,
    /// Unix seconds the job parked. A bad value is dropped.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub park_at: Option<u64>,
    /// One line that says why the job parked. A bad value is dropped.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub park_summary: Option<String>,
    /// The cost estimate made when the job was created. A bad value is dropped.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub estimate: Option<Estimate>,
    /// The issue an intake pass made this job from. A bad value is dropped.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub intake_issue: Option<u32>,
    /// A warning the driver wrote when the job was made from a draft. A bad value is dropped.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub spec_warning: Option<String>,
    /// The agent CLI that runs the job, such as "codex". A bad value is dropped.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub provider: Option<String>,
    /// The latest code review of the job, written by the driver. A bad value is dropped.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub last_review: Option<LastReviewView>,
    /// The sha the job branch was cut from, written by the driver. A bad value is dropped.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub base: Option<String>,
    /// The sha of the last commit of the job, written by the driver. A bad value is dropped.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub head: Option<String>,
}

/// The part of the latest review the page shows.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LastReviewView {
    pub round: u32,
    pub verdict: String,
    pub blockers: u32,
    pub file: String,
}

/// The cost estimate the driver stored on a job when it created it.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct Estimate {
    pub group: String,
    pub median: u64,
    pub low: u64,
    pub high: u64,
    pub n: u32,
    pub n_approx: u32,
}

/// One interview draft in `board.json`. The driver writes it, and it has no job yet.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct Draft {
    pub slug: String,
    pub feature: String,
    pub stage: String,
    #[serde(default, deserialize_with = "lenient")]
    pub spec_file: Option<String>,
    pub created: String,
    pub updated_at: f64,
    /// The issue an intake pass is drafting. A bad value is dropped.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub issue: Option<u32>,
    /// The reason code of a failed draft. A bad value is dropped.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub note: Option<String>,
    /// The cleaned reason text of a failed draft. A bad value is dropped.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub detail: Option<String>,
    /// The path of the reason file. A bad value is dropped.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub detail_file: Option<String>,
}

/// Bad draft entries are dropped one by one, and a non-array value gives an empty list.
fn lenient_drafts<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Draft>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|v| serde_json::from_value(v.clone()).ok())
                .collect()
        })
        .unwrap_or_default())
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct Board {
    #[serde(default)]
    pub jobs: Vec<Job>,
    #[serde(default, deserialize_with = "lenient_drafts")]
    pub drafts: Vec<Draft>,
}

/// What the registry knows about one subagent.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct AgentState {
    pub agent_id: String,
    pub agent_type: String,
    /// "running" or "done". The state builder may report "stale" instead of "running".
    pub status: String,
    pub started_ts: f64,
    pub ended_ts: Option<f64>,
    pub last_tool: Option<String>,
    pub last_target: Option<String>,
    pub last_tool_ts: Option<f64>,
    pub tool_count: u32,
    pub last_message: Option<String>,
    pub cwd: Option<String>,
    pub job_id: Option<String>,
    pub tokens_weighted: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job_with(extra: serde_json::Value) -> Job {
        let mut value = serde_json::json!({
            "id": "001", "dir": "d", "slug": "s", "created": "2026-10-13", "feature": "f",
            "branch": "b", "stage": "build", "round": 0, "stage_since": 0.0, "reviews": {},
        });
        if let (Some(base), Some(more)) = (value.as_object_mut(), extra.as_object()) {
            base.extend(more.clone());
        }
        serde_json::from_value(value).expect("job parses")
    }

    #[test]
    fn a_draft_keeps_its_detail_and_drops_a_bad_one() {
        let draft = |extra: serde_json::Value| -> Draft {
            let mut value = serde_json::json!({
                "slug": "issue-7", "feature": "f", "stage": "draft-failed",
                "created": "2026-12-14", "updated_at": 1.0,
            });
            if let (Some(base), Some(more)) = (value.as_object_mut(), extra.as_object()) {
                base.extend(more.clone());
            }
            let board: Board =
                serde_json::from_value(serde_json::json!({ "drafts": [value] })).expect("board");
            board.drafts.into_iter().next().expect("the draft stays")
        };
        let kept = draft(serde_json::json!({ "detail": "x", "detail_file": "/s/r.md" }));
        assert_eq!(kept.detail.as_deref(), Some("x"));
        assert_eq!(kept.detail_file.as_deref(), Some("/s/r.md"));
        let bad = draft(serde_json::json!({ "detail": 5, "detail_file": 6 }));
        assert_eq!((bad.detail, bad.detail_file), (None, None));
    }

    #[test]
    fn a_job_provider_is_read_and_optional() {
        let with = job_with(serde_json::json!({ "provider": "codex" }));
        assert_eq!(with.provider.as_deref(), Some("codex"));
        let without = job_with(serde_json::json!({}));
        assert_eq!(without.provider, None);
    }

    #[test]
    fn park_resume_is_optional_and_round_trips() {
        let with = job_with(serde_json::json!({ "park_resume": "rereview" }));
        assert_eq!(with.park_resume.as_deref(), Some("rereview"));
        let json = serde_json::to_string(&with).expect("job serializes");
        assert!(json.contains("\"park_resume\":\"rereview\""), "{json}");
        let without = job_with(serde_json::json!({}));
        assert_eq!(without.park_resume, None);
        let json = serde_json::to_string(&without).expect("job serializes");
        assert!(!json.contains("park_resume"), "{json}");
    }

    #[test]
    fn machine_wait_is_optional_and_round_trips() {
        let with = job_with(serde_json::json!({ "machine_wait": "network" }));
        assert_eq!(with.machine_wait.as_deref(), Some("network"));
        let json = serde_json::to_string(&with).expect("job serializes");
        assert!(json.contains("\"machine_wait\":\"network\""), "{json}");
        let without = job_with(serde_json::json!({}));
        assert_eq!(without.machine_wait, None);
        let json = serde_json::to_string(&without).expect("job serializes");
        assert!(!json.contains("machine_wait"), "{json}");
        assert_eq!(
            job_with(serde_json::json!({ "machine_wait": 5 })).machine_wait,
            None
        );
    }

    #[test]
    fn a_non_string_park_resume_loads_as_none() {
        assert_eq!(
            job_with(serde_json::json!({ "park_resume": 5 })).park_resume,
            None
        );
    }

    #[test]
    fn park_summary_is_read_lenient_and_optional() {
        let with = job_with(serde_json::json!({ "park_summary": "verdict changes, round 2" }));
        assert_eq!(
            with.park_summary.as_deref(),
            Some("verdict changes, round 2")
        );
        assert_eq!(job_with(serde_json::json!({})).park_summary, None);
        assert_eq!(
            job_with(serde_json::json!({ "park_summary": 5 })).park_summary,
            None
        );
    }

    #[test]
    fn last_review_is_read_lenient_and_optional() {
        let with = job_with(serde_json::json!({
            "last_review": {"round": 2, "verdict": "changes", "blockers": 3, "file": "review-2.md", "source": "review"}
        }));
        let review = with.last_review.expect("last review");
        assert_eq!((review.round, review.blockers), (2, 3));
        assert_eq!(review.verdict, "changes");
        assert_eq!(review.file, "review-2.md");
        assert_eq!(job_with(serde_json::json!({})).last_review, None);
        assert_eq!(
            job_with(serde_json::json!({ "last_review": 5 })).last_review,
            None
        );
    }

    #[test]
    fn a_bad_provider_value_is_dropped() {
        let job = job_with(serde_json::json!({ "provider": 5 }));
        assert_eq!(job.provider, None);
    }

    #[test]
    fn a_job_carries_intake_issue_and_drops_a_bad_value() {
        assert_eq!(
            job_with(serde_json::json!({ "intake_issue": 7 })).intake_issue,
            Some(7)
        );
        assert_eq!(
            job_with(serde_json::json!({ "intake_issue": "x" })).intake_issue,
            None
        );
        assert_eq!(job_with(serde_json::json!({})).intake_issue, None);
    }
}
