//! The live marker probe: builds each role's real spec, swaps the prompt, hides the tools and
//! reads back what the agent says reached its context.
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::path::{Path, PathBuf};

use factory_agent::AgentSpec;
use factory_core::{
    agents_file, allowed_skill_entries, evaluate_with_absent, parse_probe_answer, probe_prompt,
    write_atomic, AgentFile, Harness, ProbeAnswer, ProbeReport, ProbeRole, RoleProbe,
};

use crate::agents_file::write_agents_json_at;
use crate::clock::utc_stamp;
use crate::codex_skills::allowed;
use crate::ports::{core_err, io_err, JobView};
use crate::specs::spec_reviewer_agent;
use crate::{kb_spec, Engine, EngineError, ReviewerExtra};

/// Where the probe puts the marker so the agent can see it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Delivery {
    /// A job-folder agents file, passed with `--agents`.
    #[default]
    Agent,
    /// The `--append-system-prompt` flag.
    AppendSystemPrompt,
    /// The start of stdin. The caller builds the runner without the two flags.
    Stdin,
}

impl std::str::FromStr for Delivery {
    type Err = String;

    /// Reads the `--delivery` values `agent`, `append` and `stdin`.
    fn from_str(s: &str) -> Result<Delivery, String> {
        match s {
            "agent" => Ok(Delivery::Agent),
            "append" => Ok(Delivery::AppendSystemPrompt),
            "stdin" => Ok(Delivery::Stdin),
            other => Err(format!(
                "unknown delivery `{other}`, expected agent, append or stdin"
            )),
        }
    }
}

/// The weighted token cap of one probe run.
const PROBE_BUDGET: u64 = 50_000;

/// A fresh marker, `FPROBE-` and 12 hex digits.
fn fresh_marker() -> String {
    let bits = RandomState::new().build_hasher().finish();
    format!("FPROBE-{:012x}", bits & 0xffff_ffff_ffff)
}

fn probe_job_view() -> JobView {
    JobView {
        slug: "probe".to_string(),
        branch: "probe".to_string(),
        worktree: None,
        base: None,
        head: None,
        reviewed_head: None,
        prev_head: None,
        session_id: None,
        round: 1,
        task_index: 0,
        batch_snapshot: None,
        fix_source: None,
        escalated_model: None,
        builder_session_model: None,
        review_missing: false,
        reviews: Default::default(),
        park_kind: None,
        task_session: None,
        builder_last: None,
        rework_base: 0,
        last_review: None,
        checks_pass: None,
        stage: factory_core::Stage::Build,
        cancelled: false,
        no_change_round: None,
    }
}

impl Engine<'_> {
    /// The scratch folder of one role. It holds the written agent file of the `Agent` delivery.
    fn probe_scratch(&self, role: ProbeRole) -> PathBuf {
        self.job_dir.join("probe").join(role.as_str())
    }

    /// Probes one role. The second value is the raw answer text for the transcript.
    pub fn probe_role_with(
        &self,
        role: ProbeRole,
        harness: Harness,
        delivery: Delivery,
        marker: &str,
        work_dir: &Path,
    ) -> Result<(RoleProbe, String), EngineError> {
        let (probe, answer, _) = self.probe_run(role, harness, delivery, marker, work_dir)?;
        Ok((probe, answer))
    }

    /// The real spec of a role, shaped for the harness, with the prompt still the role's own.
    fn probe_base_spec(&self, role: ProbeRole, work_dir: &Path) -> AgentSpec {
        match role {
            ProbeRole::Builder => self.builder_first_spec(&probe_job_view(), work_dir, None),
            ProbeRole::Reviewer => self.reviewer_spec(
                work_dir,
                &work_dir.join("probe.diff"),
                &work_dir.join("probe.names"),
                1,
                &[],
                &ReviewerExtra::default(),
            ),
            ProbeRole::SpecReviewer => spec_reviewer_agent(
                self.repo,
                &self.config,
                self.repo.root(),
                &work_dir.join("spec.md"),
                &[work_dir.join("plan.md")],
            ),
            ProbeRole::Kb => {
                let kb_dir = self
                    .config
                    .kb_dir()
                    .unwrap_or_else(|| work_dir.to_path_buf());
                kb_spec(
                    &self.job_id,
                    &self.config,
                    self.repo.root(),
                    &kb_dir,
                    "probe",
                )
            }
        }
    }

    /// The allowlist entries of a Codex role that no found skill matches.
    fn absent_codex_skills(&self, role: ProbeRole, cwd: &Path) -> Vec<String> {
        let entries = allowed_skill_entries(role, Harness::Codex, &self.config);
        if entries.is_empty() {
            return entries;
        }
        let found = self.codex_found_skills(cwd);
        entries
            .into_iter()
            .filter(|entry| {
                !found
                    .iter()
                    .any(|s| allowed(s, std::slice::from_ref(entry)))
            })
            .collect()
    }

    fn probe_run(
        &self,
        role: ProbeRole,
        harness: Harness,
        delivery: Delivery,
        marker: &str,
        work_dir: &Path,
    ) -> Result<(RoleProbe, String, AgentSpec), EngineError> {
        let mut spec = self.probe_base_spec(role, work_dir);
        let absent = match harness {
            Harness::Claude => Vec::new(),
            Harness::Codex => self.absent_codex_skills(role, &spec.cwd),
        };
        self.shape_spec(&mut spec, harness)
            .map_err(|e| EngineError::Msg(with_project_hint(e)))?;
        spec.prompt = probe_prompt(marker);
        spec.resume = None;
        spec.used_before = 0;
        spec.budget_weighted = Some(PROBE_BUDGET);
        spec.cwd = work_dir.to_path_buf();
        match harness {
            Harness::Claude => self.hide_claude_tools(&mut spec, delivery, marker, work_dir)?,
            Harness::Codex => hide_codex_tools(&mut spec, marker),
        }
        let run = self.runner.run(&spec);
        let failure = match (&run.stop_reason, run.result_text.trim().is_empty()) {
            (factory_agent::StopReason::Done, false) => None,
            (factory_agent::StopReason::Done, true) => Some("empty answer".to_string()),
            _ => Some(
                run.error
                    .clone()
                    .unwrap_or_else(|| format!("run ended with {:?}", run.stop_reason)),
            ),
        };
        let probe = match failure {
            None => {
                let answer = parse_probe_answer(&run.result_text, marker);
                evaluate_with_absent(role, harness, &self.config, &answer, &absent)
            }
            Some(why) => {
                let mut probe = evaluate_with_absent(
                    role,
                    harness,
                    &self.config,
                    &ProbeAnswer::default(),
                    &absent,
                );
                for channel in &mut probe.channels {
                    if channel.expected {
                        channel.present = false;
                        channel.detail = why.clone();
                    }
                }
                probe
            }
        };
        let probe = RoleProbe {
            model: spec.model.clone(),
            ..probe
        };
        Ok((probe, run.result_text, spec))
    }

    /// Claude: keep the role's tool and skill lists, but deny every tool call and stop after one turn.
    fn hide_claude_tools(
        &self,
        spec: &mut AgentSpec,
        delivery: Delivery,
        marker: &str,
        work_dir: &Path,
    ) -> Result<(), EngineError> {
        spec.allowed_tools.clear();
        spec.disallowed_tools.clear();
        spec.permission_mode = Some("dontAsk".to_string());
        spec.max_turns = Some(1);
        let name = spec
            .agent
            .clone()
            .ok_or_else(|| EngineError::Msg(format!("{} spec names no agent file", spec.role)))?;
        let file = self
            .agent_files
            .iter()
            .find(|f| f.name == name || f.name == format!("{name}.md"))
            .ok_or_else(|| {
                EngineError::Msg(with_project_hint(format!("agent file {name} not found")))
            })?;
        let text = format!("{}\n\nProbe marker: {marker}\n", file.content);
        match delivery {
            Delivery::Agent => {
                let path = agents_file(work_dir);
                let probe_file = AgentFile {
                    name: file.name.clone(),
                    content: text,
                };
                write_agents_json_at(&path, &[probe_file]).map_err(core_err)?;
                spec.agents_file = Some(path);
            }
            Delivery::AppendSystemPrompt | Delivery::Stdin => {
                spec.agent = None;
                spec.agent_prompt = Some(text);
            }
        }
        Ok(())
    }
}

/// Adds the `--project` hint to a missing agent file error. Only the probe adds it, because the
/// same error in a real job has no project flag to pass.
fn with_project_hint(error: String) -> String {
    if error.starts_with("agent file ") && error.ends_with(" not found") {
        format!("{error}; pass --project <name>, or run inside a registered project")
    } else {
        error
    }
}

/// Codex has no tool switch, so the sandbox is read-only with no network and no writable folder.
/// The agent text already sits in `agent_prompt`, and the marker goes after it.
fn hide_codex_tools(spec: &mut AgentSpec, marker: &str) {
    spec.sandbox = Some("read-only".to_string());
    spec.network = false;
    spec.writable_roots.clear();
    let text = spec.agent_prompt.take().unwrap_or_default();
    spec.agent_prompt = Some(format!("{text}\n\nProbe marker: {marker}\n"));
}

fn transcript(spec: &AgentSpec, answer: &str) -> String {
    format!(
        "== prompt ==\n{}\n\n== spec ==\n{spec:#?}\n\n== answer ==\n{answer}\n",
        spec.prompt
    )
}

/// The first of `stamp`, `stamp-2`, `stamp-3` and so on with no report and no transcript folder.
fn free_stamp(stamp: &str, probes_dir: &Path, harness: Harness) -> String {
    let name = harness.as_str();
    let taken = |s: &str| {
        probes_dir.join(format!("{s}-{name}")).exists()
            || probes_dir.join(format!("{s}-{name}.json")).exists()
    };
    if !taken(stamp) {
        return stamp.to_string();
    }
    (2..)
        .map(|n| format!("{stamp}-{n}"))
        .find(|candidate| !taken(candidate))
        .unwrap_or_else(|| stamp.to_string())
}

/// A run stamp that no earlier probe of this harness in `probes_dir` has used.
pub fn unique_stamp(probes_dir: &Path, harness: Harness) -> String {
    free_stamp(&utc_stamp(), probes_dir, harness)
}

/// Probes the roles one after the other and writes the report and one transcript per role.
pub fn run_probe(
    engine: &Engine<'_>,
    harness: Harness,
    roles: &[ProbeRole],
    delivery: Delivery,
    cli_version: &str,
    probes_dir: &Path,
    stamp: &str,
) -> Result<ProbeReport, EngineError> {
    let transcript_dir = probes_dir.join(format!("{stamp}-{}", harness.as_str()));
    std::fs::create_dir_all(&transcript_dir).map_err(io_err)?;
    let mut probes = Vec::new();
    for &role in roles {
        let work_dir = engine.probe_scratch(role);
        std::fs::create_dir_all(&work_dir).map_err(io_err)?;
        let result = engine
            .probe_run(role, harness, delivery, &fresh_marker(), &work_dir)
            .and_then(|(probe, answer, spec)| {
                std::fs::write(
                    transcript_dir.join(format!("{}.txt", role.as_str())),
                    transcript(&spec, &answer),
                )
                .map_err(io_err)?;
                Ok(probe)
            });
        // The scratch folder only holds the agents file, so it goes on success and on error.
        let _ = std::fs::remove_dir_all(&work_dir);
        probes.push(result?);
    }
    let report = ProbeReport {
        harness,
        cli_version: cli_version.to_string(),
        roles: probes,
        transcript_dir,
    };
    let json =
        serde_json::to_string_pretty(&report).map_err(|e| EngineError::Msg(e.to_string()))?;
    let file = probes_dir.join(format!("{stamp}-{}.json", harness.as_str()));
    write_atomic(&file, json.as_bytes()).map_err(core_err)?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_stamp_keeps_a_free_stamp() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert_eq!(
            free_stamp("20261112-101530", dir.path(), Harness::Claude),
            "20261112-101530"
        );
    }

    #[test]
    fn unique_stamp_adds_a_suffix_when_taken() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(dir.path().join("20261112-101530-claude")).expect("mkdir");
        assert_eq!(
            free_stamp("20261112-101530", dir.path(), Harness::Claude),
            "20261112-101530-2"
        );
        std::fs::write(dir.path().join("20261112-101530-2-claude.json"), "{}").expect("write");
        assert_eq!(
            free_stamp("20261112-101530", dir.path(), Harness::Claude),
            "20261112-101530-3"
        );
    }
}
