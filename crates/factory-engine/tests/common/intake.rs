//! The scripted drafter and the drafts of an intake pass.

use std::path::Path;
use std::sync::{Arc, Mutex};

use factory_agent::{AgentRun, AgentRunner, AgentSpec};

pub const GOOD_SPEC: &str = "# Spec: Demo\n\n## Goal\n\nBuild the demo so that a user can finish the task in one step.\n\n## Acceptance criteria\n\n- It is done.\n\n## Decisions\n\n- Use the readme. Source: README.md:1. Decided by: call\n";

/// What the scripted drafter writes into its draft folder, and what the spec reviewer answers.
pub struct Script {
    pub draft: Box<dyn Fn(&Path) + Send + Sync>,
    pub review: String,
    pub drafter_reply: fn() -> AgentRun,
    pub drafter_specs: Mutex<Vec<AgentSpec>>,
    /// The job whose reviewers ask for changes, if any.
    pub changes_for: Option<&'static str>,
}

pub type DrafterReply = fn() -> AgentRun;

pub fn drafted() -> AgentRun {
    AgentRun::done("drafted")
}

/// Plays the drafter and the spec reviewer from the script and hands every other role to the
/// series fixture's runner.
pub struct IntakeRunner {
    pub inner: super::RoleRunner,
    pub script: Arc<Script>,
}

impl AgentRunner for IntakeRunner {
    fn run(&self, spec: &AgentSpec) -> AgentRun {
        match spec.role.as_str() {
            "intake-drafter" => {
                self.script
                    .drafter_specs
                    .lock()
                    .expect("specs")
                    .push(spec.clone());
                let draft = spec.cwd.parent().expect("issue folder").join("draft");
                (self.script.draft)(&draft);
                (self.script.drafter_reply)()
            }
            "spec-reviewer" => AgentRun::done(&self.script.review),
            role if self.script.changes_for == Some(spec.job_id.as_str())
                && !["builder", "committer"].contains(&role) =>
            {
                AgentRun::done("[blocker] wrong\nVERDICT: CHANGES")
            }
            _ => self.inner.run(spec),
        }
    }
}

pub fn plan(tasks: u32, next: &str) -> String {
    let mut s = String::from("# Plan\n\n");
    for n in 1..=tasks {
        s.push_str(&format!("### Task {n}: t\n\n"));
    }
    s.push_str(&format!("Next plan: {next}\n"));
    s
}

/// A draft of one plan.
pub fn one_plan(draft: &Path) {
    std::fs::write(draft.join("spec.md"), GOOD_SPEC).expect("spec");
    std::fs::write(draft.join("plan-01-a.md"), plan(1, "none")).expect("plan");
}

/// A draft of two plans.
pub fn two_plans(draft: &Path) {
    std::fs::write(draft.join("spec.md"), GOOD_SPEC).expect("spec");
    std::fs::write(draft.join("plan-01-a.md"), plan(1, "plan-02-b.md")).expect("plan 1");
    std::fs::write(draft.join("plan-02-b.md"), plan(1, "none")).expect("plan 2");
}

const SPEC_WITH_FOLLOW_UPS: &str = "# Spec: Demo\n\n## Goal\n\nBuild the demo so that a user can finish the task in one step.\n\n## Acceptance criteria\n\n- It is done.\n\n## Follow-ups\n\n- SECRET-TITLE other work. More detail.\n\n## Decisions\n\n- Use the readme. Source: README.md:1. Decided by: call\n";

/// A draft of one plan with a follow-up in the spec.
pub fn one_plan_with_follow_ups(draft: &Path) {
    std::fs::write(draft.join("spec.md"), SPEC_WITH_FOLLOW_UPS).expect("spec");
    std::fs::write(draft.join("plan-01-a.md"), plan(1, "none")).expect("plan");
}

/// A draft of one plan with two follow-ups in the spec.
pub fn one_plan_with_two_follow_ups(draft: &Path) {
    one_plan_with_follow_ups(draft);
    let spec = SPEC_WITH_FOLLOW_UPS.replace("More detail.\n", "More detail.\n- Second work.\n");
    std::fs::write(draft.join("spec.md"), spec).expect("spec");
}

/// A draft of two plans with a follow-up in the spec.
pub fn two_plans_with_follow_ups(draft: &Path) {
    std::fs::write(draft.join("spec.md"), SPEC_WITH_FOLLOW_UPS).expect("spec");
    std::fs::write(draft.join("plan-01-a.md"), plan(1, "plan-02-b.md")).expect("plan 1");
    std::fs::write(draft.join("plan-02-b.md"), plan(1, "none")).expect("plan 2");
}
