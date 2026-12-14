//! The work an intake pass takes, whatever source it comes from.

use factory_core::{normalize_notion_id, Job};

use crate::{Driver, EngineError};

/// One item as its source read it. This text is the text that gets built.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkItem {
    pub key: WorkKey,
    pub title: String,
    pub body: String,
    /// A reason code: the pass claims the item, then fails it and runs no agent.
    pub refusal: Option<&'static str>,
}

/// Where the intake pass takes its work from and reports back to.
pub trait WorkSource {
    /// The next eligible item and the items ranked before it that were skipped. It changes nothing.
    fn pick(&self) -> Result<Picked, EngineError>;

    /// Posts the fixed comment about a skipped item, when its reason has one. The pass calls it at
    /// most once per label event.
    fn tell_skipped(&self, skip: &Skip) -> Result<(), EngineError>;

    /// Takes the item, so no later pass picks it again.
    fn claim(&self, item: &WorkItem) -> Result<(), EngineError>;

    /// True when the item is still marked as taken by a pass. An error when the source cannot say, or
    /// when the key belongs to another kind of source.
    fn is_claimed(&self, key: &WorkKey) -> Result<bool, EngineError>;

    /// The item got these jobs.
    fn picked_up(&self, item: &WorkItem, jobs: &[String]) -> Result<(), EngineError>;

    /// Every job of the item is merged.
    fn merged(&self, driver: &Driver, item: &WorkItem, jobs: &[String]) -> Result<(), EngineError>;

    /// The pass gave up with reason `code`. `job` is the job that stopped, if one exists.
    fn failed(&self, item: &WorkItem, code: &str, job: Option<&str>) -> Result<(), EngineError>;
}

/// Why a pick passed over an item.
#[derive(Debug, Clone, PartialEq)]
pub enum SkipReason {
    /// The body or title changed at or after the label event at this time.
    Edited { label_at: String },
    /// The label is not from a trusted user, or there is no label event.
    Untrusted,
    /// A lookup failed, or a time has another form.
    Unread,
    /// The card was not last edited by a trusted user.
    CardEditor,
    /// The card changed while it was read.
    CardChanged,
}

/// An item a pick passed over, and why.
#[derive(Debug, Clone, PartialEq)]
pub struct Skip {
    pub key: WorkKey,
    pub why: SkipReason,
}

impl Skip {
    /// The one fixed line that names the item, the reason and the remedy.
    pub fn line(&self) -> String {
        let label = self.key.label();
        match &self.why {
            SkipReason::Edited { .. } => format!(
                "skipped {label}: edited after the label was set. Remove the label and add it again."
            ),
            SkipReason::Untrusted => format!(
                "skipped {label}: the label is not from a trusted user. A user in intake_trusted must add it."
            ),
            SkipReason::Unread => {
                format!("skipped {label}: GitHub could not be read. The next pass tries again.")
            }
            SkipReason::CardEditor => {
                format!("skipped {label}: not last edited by a trusted user.")
            }
            SkipReason::CardChanged => format!(
                "skipped {label}: it changed while it was read. The next pass tries again."
            ),
        }
    }
}

/// The result of a pick: the item to build, if any, and what was skipped on the way.
#[derive(Debug, PartialEq)]
pub struct Picked {
    pub item: Option<WorkItem>,
    pub skipped: Vec<Skip>,
}

/// Names one item of work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkKey {
    /// A GitHub issue number.
    Issue(u32),
    /// A Notion page id, 32 lowercase hex characters. Build it with `WorkKey::card` only, because
    /// the id becomes a folder name.
    Card(String),
}

impl WorkKey {
    /// The key of a Notion page, or `None` when `raw` is not a page id.
    pub fn card(raw: &str) -> Option<WorkKey> {
        normalize_notion_id(raw).map(WorkKey::Card)
    }

    /// The key an intake job was marked with. `None` for every other job.
    pub fn of_job(job: &Job) -> Option<WorkKey> {
        match job.intake_issue {
            Some(number) => Some(WorkKey::Issue(number)),
            None => job.intake_card.as_deref().and_then(WorkKey::card),
        }
    }

    /// The marker a new job takes over from `job`. A marker that cannot be read is an error, because
    /// a job without it could write to GitHub.
    pub(crate) fn inherited(job: &Job) -> Result<Option<WorkKey>, EngineError> {
        let key = WorkKey::of_job(job);
        if key.is_none() && job.is_intake() {
            return Err(EngineError::Invalid(format!(
                "job {} has an unreadable intake marker",
                job.id
            )));
        }
        Ok(key)
    }

    pub fn slug(&self) -> String {
        match self {
            WorkKey::Issue(number) => format!("issue-{number}"),
            WorkKey::Card(id) => format!("card-{}", short(id)),
        }
    }

    pub fn dir_name(&self) -> String {
        match self {
            WorkKey::Issue(number) => number.to_string(),
            WorkKey::Card(id) => format!("card-{id}"),
        }
    }

    /// The key whose `dir_name` is exactly `name`. `None` for any other text and for issue 0.
    pub fn from_dir_name(name: &str) -> Option<WorkKey> {
        let key = match name.strip_prefix("card-") {
            Some(id) => WorkKey::card(id)?,
            None => WorkKey::Issue(name.parse().ok().filter(|n| *n != 0)?),
        };
        (key.dir_name() == name).then_some(key)
    }

    pub fn label(&self) -> String {
        match self {
            WorkKey::Issue(number) => format!("#{number}"),
            WorkKey::Card(id) => format!("card {}", short(id)),
        }
    }

    pub fn issue_number(&self) -> Option<u32> {
        match self {
            WorkKey::Issue(number) => Some(*number),
            WorkKey::Card(_) => None,
        }
    }

    /// Sets the intake marker on `job`. The issue list is reset to the issue alone, or emptied for a
    /// card, so a number in a title cannot name another issue.
    pub fn mark(&self, job: &mut Job) {
        match self {
            WorkKey::Issue(number) => job.intake_issue = Some(*number),
            WorkKey::Card(id) => job.intake_card = Some(id.clone()),
        }
        job.issues = self.issue_number().into_iter().collect();
    }
}

/// The last 12 characters of a page id, short enough for a name a person reads.
fn short(id: &str) -> &str {
    id.get(id.len().saturating_sub(12)..).unwrap_or(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_names_its_slug_folder_and_label() {
        let issue = WorkKey::Issue(7);
        assert_eq!(issue.slug(), "issue-7");
        assert_eq!(issue.dir_name(), "7");
        assert_eq!(issue.label(), "#7");
        let card = WorkKey::card("d9824bdc-8445-4327-be8b-5b47500af6ce").expect("id");
        assert_eq!(card.slug(), "card-5b47500af6ce");
        assert_eq!(card.dir_name(), "card-d9824bdc84454327be8b5b47500af6ce");
        assert_eq!(card.label(), "card 5b47500af6ce");
        assert_eq!(WorkKey::card("../x"), None);
    }

    #[test]
    fn every_skip_has_its_line() {
        let issue = WorkKey::Issue(75);
        let card = WorkKey::card("d9824bdc84454327be8b5b47500af6ce").expect("id");
        let line = |key: &WorkKey, why| {
            Skip {
                key: key.clone(),
                why,
            }
            .line()
        };
        let edited = SkipReason::Edited {
            label_at: "2026-12-01T00:00:00Z".to_string(),
        };
        assert_eq!(
            line(&issue, edited),
            "skipped #75: edited after the label was set. Remove the label and add it again."
        );
        assert_eq!(
            line(&issue, SkipReason::Untrusted),
            "skipped #75: the label is not from a trusted user. A user in intake_trusted must add it."
        );
        assert_eq!(
            line(&issue, SkipReason::Unread),
            "skipped #75: GitHub could not be read. The next pass tries again."
        );
        assert_eq!(
            line(&card, SkipReason::CardEditor),
            "skipped card 5b47500af6ce: not last edited by a trusted user."
        );
        assert_eq!(
            line(&card, SkipReason::CardChanged),
            "skipped card 5b47500af6ce: it changed while it was read. The next pass tries again."
        );
    }

    #[test]
    fn a_dir_name_reads_back() {
        let id = "d9824bdc84454327be8b5b47500af6ce";
        assert_eq!(WorkKey::from_dir_name("7"), Some(WorkKey::Issue(7)));
        assert_eq!(
            WorkKey::from_dir_name(&format!("card-{id}")),
            WorkKey::card(id)
        );
        for bad in ["0", "07", "+7", "..", "card-x", "usage.jsonl", ""] {
            assert_eq!(WorkKey::from_dir_name(bad), None, "{bad:?}");
        }
        // A dashed id is a page id, but not the name the folder has.
        assert_eq!(
            WorkKey::from_dir_name("card-d9824bdc-8445-4327-be8b-5b47500af6ce"),
            None
        );
    }
}
