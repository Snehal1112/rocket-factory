//! A request to run, approve or retry a job. Request files are same-user writable, so nothing here is trusted.

use factory_core::project::validate_name;
use serde::{Deserialize, Serialize};

const MAX_JOB_DIGITS: usize = 6;
const MAX_ID: usize = 120;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RequestError {
    #[error("bad project: {0}")]
    Project(String),
    #[error("job must be 1 to {MAX_JOB_DIGITS} ASCII digits, got {0:?}")]
    Job(String),
    #[error("series is only valid for a run request")]
    SeriesNotAllowed,
    #[error("without_review is only valid for an approve request")]
    WithoutReviewNotAllowed,
    #[error("waive_reason is only valid for an approve request")]
    WaiveNotAllowed,
    #[error("waive_reason and without_review cannot be combined")]
    WaiveWithoutReview,
    #[error("override_reason is only valid for an approve request")]
    OverrideNotAllowed,
    #[error("override_reason and without_review cannot be combined")]
    OverrideWithoutReview,
    #[error("head is only valid for an approve request")]
    HeadNotAllowed,
    #[error("head must be 40 hexadecimal characters, got {0:?}")]
    Head(String),
    #[error("bad request id {0:?}")]
    Id(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Run,
    Approve,
    /// Continue a parked job at the stage that parked it.
    Retry,
    /// One intake pass for a project. It has no job, so the job field holds `INTAKE_JOB`.
    Intake,
}

impl Action {
    /// The lower-case name, the same as in the request file.
    pub fn name(self) -> &'static str {
        match self {
            Action::Run => "run",
            Action::Approve => "approve",
            Action::Retry => "retry",
            Action::Intake => "intake",
        }
    }
}

/// The placeholder job of an intake request.
pub const INTAKE_JOB: &str = "000";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub id: String,
    pub project: String,
    pub action: Action,
    pub job: String,
    pub series: bool,
    pub ts_ms: u64,
    /// For an approve: merge even though the code review has not run. Absent in older request files.
    #[serde(default, skip_serializing_if = "is_false")]
    pub without_review: bool,
    /// For an approve: merge with open review blockers and record this reason. Absent in older request files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waive_reason: Option<String>,
    /// For an approve: merge a job that stopped on failed checks and record this reason. Absent in older request files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub override_reason: Option<String>,
    /// For an approve: the commit the owner saw, passed as `--head`. Absent in older request files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// The id of a request: `<ts_ms>-<project>-<job>` with a 13 digit timestamp.
pub fn make_id(ts_ms: u64, project: &str, job: &str) -> String {
    format!("{ts_ms:013}-{project}-{job}")
}

/// Checks that an id can be used as a file name: lowercase letters, digits and `-` only.
pub fn validate_id_chars(id: &str) -> Result<(), RequestError> {
    let ok = !id.is_empty()
        && id.len() <= MAX_ID
        && id.chars().next().is_some_and(|c| c.is_ascii_digit())
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if ok {
        Ok(())
    } else {
        Err(RequestError::Id(id.to_string()))
    }
}

pub fn validate_job(job: &str) -> Result<(), RequestError> {
    if !job.is_empty() && job.len() <= MAX_JOB_DIGITS && job.chars().all(|c| c.is_ascii_digit()) {
        Ok(())
    } else {
        Err(RequestError::Job(job.to_string()))
    }
}

impl Request {
    pub fn new(
        project: &str,
        action: Action,
        job: &str,
        series: bool,
        now_ms: u64,
    ) -> Result<Request, RequestError> {
        let req = Request {
            id: make_id(now_ms, project, job),
            project: project.to_string(),
            action,
            job: job.to_string(),
            series,
            ts_ms: now_ms,
            without_review: false,
            waive_reason: None,
            override_reason: None,
            head: None,
        };
        req.validate()?;
        Ok(req)
    }

    /// The same request with the approve flag set. Only an approve may carry it.
    pub fn without_review(mut self) -> Result<Request, RequestError> {
        self.without_review = true;
        self.validate()?;
        Ok(self)
    }

    /// The same request with a waiver reason. Only an approve may carry it, and not with the other flag.
    pub fn waive(mut self, reason: &str) -> Result<Request, RequestError> {
        self.waive_reason = Some(reason.to_string());
        self.validate()?;
        Ok(self)
    }

    /// The same request with an override reason. Only an approve may carry it, and not with the other
    /// flag. It may come with a waiver reason.
    pub fn override_checks(mut self, reason: &str) -> Result<Request, RequestError> {
        self.override_reason = Some(reason.to_string());
        self.validate()?;
        Ok(self)
    }

    /// The same request with the commit the owner saw. Only an approve may carry it.
    pub fn at_head(mut self, head: &str) -> Result<Request, RequestError> {
        self.head = Some(head.to_string());
        self.validate()?;
        Ok(self)
    }

    pub fn validate(&self) -> Result<(), RequestError> {
        validate_name(&self.project).map_err(|e| RequestError::Project(e.to_string()))?;
        validate_job(&self.job)?;
        if self.action == Action::Intake && self.job != INTAKE_JOB {
            return Err(RequestError::Job(self.job.clone()));
        }
        if self.series && self.action != Action::Run {
            return Err(RequestError::SeriesNotAllowed);
        }
        if self.without_review && self.action != Action::Approve {
            return Err(RequestError::WithoutReviewNotAllowed);
        }
        if self.waive_reason.is_some() {
            if self.action != Action::Approve {
                return Err(RequestError::WaiveNotAllowed);
            }
            if self.without_review {
                return Err(RequestError::WaiveWithoutReview);
            }
        }
        if self.override_reason.is_some() {
            if self.action != Action::Approve {
                return Err(RequestError::OverrideNotAllowed);
            }
            if self.without_review {
                return Err(RequestError::OverrideWithoutReview);
            }
        }
        if let Some(head) = &self.head {
            if self.action != Action::Approve {
                return Err(RequestError::HeadNotAllowed);
            }
            // The value reaches a command line, so a hand-edited file must not smuggle a flag in.
            if !factory_core::is_full_sha(head) {
                return Err(RequestError::Head(head.clone()));
            }
        }
        validate_id_chars(&self.id)?;
        if self.id != make_id(self.ts_ms, &self.project, &self.job) {
            return Err(RequestError::Id(self.id.clone()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn action_name_matches_the_serde_name() {
        for a in [Action::Run, Action::Approve, Action::Retry, Action::Intake] {
            assert_eq!(
                serde_json::to_string(&a).expect("json"),
                format!("\"{}\"", a.name())
            );
        }
    }

    #[test]
    fn good_requests_are_accepted() {
        let r = Request::new("rocket", Action::Run, "1", true, 5).expect("ok");
        assert_eq!(r.id, "0000000000005-rocket-1");
        assert!(Request::new("rocket-vault", Action::Approve, "003", false, 99).is_ok());
    }

    #[test]
    fn bad_projects_jobs_and_series_are_refused() {
        for p in ["", "A", "../x", "a/b"] {
            assert!(
                Request::new(p, Action::Run, "1", false, 1).is_err(),
                "{p:?}"
            );
        }
        for j in ["", "abc", "1/2", "1234567", "-1"] {
            assert!(
                Request::new("p", Action::Run, j, false, 1).is_err(),
                "{j:?}"
            );
        }
        assert_eq!(
            Request::new("p", Action::Approve, "1", true, 1),
            Err(RequestError::SeriesNotAllowed)
        );
    }

    #[test]
    fn a_hand_made_id_must_match_and_be_path_safe() {
        let good = Request::new("p", Action::Run, "1", false, 1).expect("ok");
        for id in [
            "",
            "x",
            "a/b",
            "../x",
            "0000000000001-p-1/..",
            "0000000000002-p-1",
            "0000000000001-p-1.json",
        ] {
            let r = Request {
                id: id.to_string(),
                ..good.clone()
            };
            assert!(r.validate().is_err(), "{id:?}");
        }
        let r = Request {
            id: "a/b".into(),
            ..good
        };
        assert!(validate_id_chars(&r.id).is_err());
    }

    const GOOD_JSON: &str = r#"{"id":"0000000000001-p-1","project":"p","action":"run","job":"1","series":false,"ts_ms":1}"#;

    #[test]
    fn without_review_is_optional_approve_only_and_left_out_when_false() {
        // An older request file has no such field.
        let old: Request = serde_json::from_str(GOOD_JSON).expect("parse");
        assert!(!old.without_review);
        assert!(!serde_json::to_string(&old)
            .expect("json")
            .contains("without_review"));
        let r = Request::new("p", Action::Approve, "1", false, 1)
            .expect("ok")
            .without_review()
            .expect("approve");
        let back: Request =
            serde_json::from_str(&serde_json::to_string(&r).expect("json")).expect("parse");
        assert!(back.without_review);
        let run = Request::new("p", Action::Run, "1", false, 1).expect("ok");
        assert_eq!(
            run.without_review(),
            Err(RequestError::WithoutReviewNotAllowed)
        );
    }

    #[test]
    fn old_request_without_waive_reason_parses() {
        let old: Request = serde_json::from_str(GOOD_JSON).expect("parse");
        assert_eq!(old.waive_reason, None);
        assert!(!serde_json::to_string(&old)
            .expect("json")
            .contains("waive_reason"));
        let r = Request::new("p", Action::Approve, "1", false, 1)
            .expect("ok")
            .waive("known flake")
            .expect("approve");
        let back: Request =
            serde_json::from_str(&serde_json::to_string(&r).expect("json")).expect("parse");
        assert_eq!(back.waive_reason.as_deref(), Some("known flake"));
        let run = Request::new("p", Action::Run, "1", false, 1).expect("ok");
        assert_eq!(run.waive("x"), Err(RequestError::WaiveNotAllowed));
        let both = Request::new("p", Action::Approve, "1", false, 1)
            .expect("ok")
            .without_review()
            .expect("approve");
        assert_eq!(both.waive("x"), Err(RequestError::WaiveWithoutReview));
    }

    #[test]
    fn old_request_without_override_reason_parses() {
        let old: Request = serde_json::from_str(GOOD_JSON).expect("parse");
        assert_eq!(old.override_reason, None);
        assert!(!serde_json::to_string(&old)
            .expect("json")
            .contains("override_reason"));
        let approve = Request::new("p", Action::Approve, "1", false, 1).expect("ok");
        let r = approve
            .clone()
            .override_checks("flaky test")
            .expect("approve");
        let back: Request =
            serde_json::from_str(&serde_json::to_string(&r).expect("json")).expect("parse");
        assert_eq!(back.override_reason.as_deref(), Some("flaky test"));
        let with_waiver = approve.waive("x").expect("waive").override_checks("y");
        assert!(with_waiver.is_ok());
        let run = Request::new("p", Action::Run, "1", false, 1).expect("ok");
        assert_eq!(
            run.override_checks("x"),
            Err(RequestError::OverrideNotAllowed)
        );
        let without = Request::new("p", Action::Approve, "1", false, 1)
            .expect("ok")
            .without_review()
            .expect("approve");
        assert_eq!(
            without.override_checks("x"),
            Err(RequestError::OverrideWithoutReview)
        );
    }

    #[test]
    fn old_request_without_a_head_parses() {
        let old: Request = serde_json::from_str(GOOD_JSON).expect("parse");
        assert_eq!(old.head, None);
        assert!(!serde_json::to_string(&old).expect("json").contains("head"));
        let sha = "a".repeat(40);
        let r = Request::new("p", Action::Approve, "1", false, 1)
            .expect("ok")
            .at_head(&sha)
            .expect("approve");
        let back: Request =
            serde_json::from_str(&serde_json::to_string(&r).expect("json")).expect("parse");
        assert_eq!(back.head.as_deref(), Some(sha.as_str()));
    }

    #[test]
    fn a_head_is_only_for_an_approve() {
        let sha = "a".repeat(40);
        for action in [Action::Run, Action::Retry, Action::Intake] {
            let job = if action == Action::Intake { "000" } else { "1" };
            let r = Request::new("p", action, job, false, 1).expect("ok");
            assert_eq!(r.at_head(&sha), Err(RequestError::HeadNotAllowed));
        }
    }

    #[test]
    fn a_bad_head_in_a_request_file_is_refused() {
        let good = Request::new("p", Action::Approve, "1", false, 1).expect("ok");
        for head in [
            "--force",
            "/etc/passwd",
            "",
            &"a".repeat(39),
            &"a".repeat(41),
        ] {
            let r = Request {
                head: Some(head.to_string()),
                ..good.clone()
            };
            assert_eq!(r.validate(), Err(RequestError::Head(head.to_string())));
        }
        let r = Request {
            head: Some("A".repeat(40)),
            ..good
        };
        assert_eq!(r.validate(), Ok(()));
    }

    #[test]
    fn old_request_files_still_parse() {
        let run: Request = serde_json::from_str(GOOD_JSON).expect("parse");
        assert_eq!(run.action, Action::Run);
        run.validate().expect("valid");
        let approve = r#"{"id":"0000000000002-p-3","project":"p","action":"approve","job":"3","series":false,"ts_ms":2}"#;
        let approve: Request = serde_json::from_str(approve).expect("parse");
        assert_eq!(approve.action, Action::Approve);
        approve.validate().expect("valid");
    }

    #[test]
    fn an_intake_request_refuses_run_and_approve_flags() {
        let ok = Request::new("p", Action::Intake, "000", false, 1).expect("intake");
        assert_eq!(
            serde_json::to_string(&ok.action).expect("json"),
            "\"intake\""
        );
        assert_eq!(
            Request::new("p", Action::Intake, "000", true, 1),
            Err(RequestError::SeriesNotAllowed)
        );
        assert_eq!(
            ok.clone().without_review(),
            Err(RequestError::WithoutReviewNotAllowed)
        );
        assert_eq!(ok.waive("x"), Err(RequestError::WaiveNotAllowed));
        assert_eq!(
            Request::new("p", Action::Intake, "1", false, 1),
            Err(RequestError::Job("1".to_string()))
        );
    }

    #[test]
    fn retry_request_round_trips() {
        let r = Request::new("p", Action::Retry, "1", false, 1).expect("retry");
        let json = serde_json::to_string(&r).expect("json");
        assert!(json.contains("\"action\":\"retry\""), "{json}");
        let back: Request = serde_json::from_str(&json).expect("parse");
        assert_eq!(back, r);
    }

    #[test]
    fn retry_refuses_series_and_approve_flags() {
        assert_eq!(
            Request::new("p", Action::Retry, "1", true, 1),
            Err(RequestError::SeriesNotAllowed)
        );
        let ok = Request::new("p", Action::Retry, "1", false, 1).expect("retry");
        assert_eq!(
            ok.clone().without_review(),
            Err(RequestError::WithoutReviewNotAllowed)
        );
        assert_eq!(ok.waive("x"), Err(RequestError::WaiveNotAllowed));
    }

    #[test]
    fn an_unknown_action_word_is_rejected() {
        let bad = GOOD_JSON.replace("\"run\"", "\"explode\"");
        assert!(serde_json::from_str::<Request>(&bad).is_err());
    }

    #[test]
    fn json_with_unknown_or_missing_fields_is_refused() {
        let ok: Request = serde_json::from_str(GOOD_JSON).expect("parse");
        assert!(ok.validate().is_ok());
        let extra = GOOD_JSON.replace("\"ts_ms\":1", "\"ts_ms\":1,\"cmd\":\"x\"");
        assert!(serde_json::from_str::<Request>(&extra).is_err());
        let missing = GOOD_JSON.replace(",\"series\":false", "");
        assert!(serde_json::from_str::<Request>(&missing).is_err());
    }
}
