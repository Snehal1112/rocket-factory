//! Git layer for the factory driver. Built on git2, never shells out to git.

mod changes;
mod commits;
mod diff;
mod error;
mod exclude;
mod fingerprint;
mod merge;
mod repo;
mod report;
mod reset;
mod sign;
mod stage;
mod state;
mod tip;
mod worktree;

pub use changes::{ChangeLimits, Changes, FileChange, FileStatus};
pub use commits::{CommitInfo, Committed};
pub use diff::{AddedLines, DiffCounts, DiffFiles};
pub use error::{GitError, Result};
pub use merge::MergeOutcome;
pub use repo::{Repo, DEFAULT_BASE_BRANCH};
pub use report::StagedReport;
pub use state::{BaseCheck, BaseState, Preflight};
pub use worktree::{JobRef, PruneReport, Worktree};
