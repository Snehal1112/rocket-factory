use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use factory_agent::{
    AgentRun, AgentRunner, AgentSpec, ApiKeySource, Caps, ClaudeRunner, EventSink, FakeRunner,
    SessionHook, StopReason,
};

/// A hook that records every id it gets.
fn recording_hook() -> (SessionHook, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let into = Arc::clone(&seen);
    let hook = SessionHook::new(move |id| into.lock().expect("seen").push(id.to_string()));
    (hook, seen)
}

fn read_events(log: &std::path::Path) -> Vec<serde_json::Value> {
    std::fs::read_to_string(log)
        .expect("log")
        .lines()
        .map(|l| serde_json::from_str(l).expect("json"))
        .collect()
}

fn event_names(lines: &[serde_json::Value]) -> Vec<String> {
    lines
        .iter()
        .map(|v| v["hook_event_name"].as_str().expect("name").to_string())
        .collect()
}

#[test]
fn the_session_hook_is_called_once_with_the_init_id() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (hook, seen) = recording_hook();
    let mut s = spec("ok", tmp.path());
    s.on_session = Some(hook);
    let run = runner(EventSink::null("001")).run(&s);
    assert_eq!(run.stop_reason, StopReason::Done);
    assert_eq!(*seen.lock().expect("seen"), vec!["fake-1".to_string()]);
}

#[test]
fn a_session_event_is_emitted() {
    let tmp = tempfile::tempdir().expect("tmp");
    let log = tmp.path().join("events.jsonl");
    let (hook, _seen) = recording_hook();
    let mut s = spec("ok", tmp.path());
    s.on_session = Some(hook);
    runner(EventSink::new(&log, "001")).run(&s);
    let lines = read_events(&log);
    assert_eq!(
        event_names(&lines),
        vec![
            "SubagentStart",
            "FactorySession",
            "PostToolUse",
            "SubagentStop"
        ]
    );
    assert_eq!(lines[1]["last_message"], "fake-1");
    assert_eq!(lines[1]["agent_id"], "001-builder");
    assert_eq!(lines[1]["job_id"], "001");
}

#[test]
fn the_session_hook_fires_before_a_stalled_run_is_killed() {
    let tmp = tempfile::tempdir().expect("tmp");
    let (hook, seen) = recording_hook();
    let mut s = spec("silent", tmp.path());
    s.on_session = Some(hook);
    s.stall_after = Some(Duration::from_millis(400));
    let started = Instant::now();
    let run = runner(EventSink::null("001")).run(&s);
    assert_eq!(run.stop_reason, StopReason::Stalled);
    assert_eq!(*seen.lock().expect("seen"), vec!["fake-1".to_string()]);
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn the_session_hook_is_called_once_even_with_two_init_lines() {
    let tmp = tempfile::tempdir().expect("tmp");
    let log = tmp.path().join("events.jsonl");
    let (hook, seen) = recording_hook();
    let mut s = spec("reinit", tmp.path());
    s.on_session = Some(hook);
    let run = runner(EventSink::new(&log, "001")).run(&s);
    assert_eq!(run.stop_reason, StopReason::Done);
    assert_eq!(*seen.lock().expect("seen"), vec!["fake-1".to_string()]);
    let lines = read_events(&log);
    let count = event_names(&lines)
        .iter()
        .filter(|n| *n == "FactorySession")
        .count();
    assert_eq!(count, 1);
}

#[test]
fn a_run_without_a_hook_emits_no_session_event() {
    let tmp = tempfile::tempdir().expect("tmp");
    let log = tmp.path().join("events.jsonl");
    runner(EventSink::new(&log, "001")).run(&spec("ok", tmp.path()));
    let names = event_names(&read_events(&log));
    assert!(!names.iter().any(|n| n == "FactorySession"));
    assert_eq!(names, vec!["SubagentStart", "PostToolUse", "SubagentStop"]);
}

#[test]
fn a_new_spec_has_no_session_hook_and_debug_hides_the_closure() {
    let tmp = tempfile::tempdir().expect("tmp");
    let s = AgentSpec::new("001", "builder", tmp.path(), "p");
    assert!(s.on_session.is_none());
    assert!(format!("{s:?}").contains("on_session: None"));
    let hook = SessionHook::new(|_| {});
    assert_eq!(format!("{hook:?}"), "SessionHook(..)");
    assert!(Arc::ptr_eq(&hook.0, &hook.clone().0));
}

fn runner(sink: EventSink) -> ClaudeRunner {
    ClaudeRunner::new(
        env!("CARGO_BIN_EXE_fake-claude"),
        Caps {
            agent: true,
            max_turns: false,
            append_system_prompt: true,
            agents_file: true,
        },
        sink,
    )
}

fn spec(mode: &str, dir: &std::path::Path) -> AgentSpec {
    AgentSpec::new("001", "builder", dir, mode)
}

#[test]
fn ok_run_collects_session_usage_result_and_events() {
    let tmp = tempfile::tempdir().expect("tmp");
    let log = tmp.path().join("events.jsonl");
    let r = runner(EventSink::new(&log, "001"));
    let run = r.run(&spec("ok", tmp.path()));
    assert_eq!(run.stop_reason, StopReason::Done);
    assert_eq!(run.session_id.as_deref(), Some("fake-1"));
    assert_eq!(run.result_text, "all good");
    // m1 counts once at 50, m2 at 10.
    assert_eq!(run.usage.output_tokens, 60);
    assert_eq!(run.weighted, 60);
    assert_eq!(run.turns, 2);
    let lines: Vec<serde_json::Value> = std::fs::read_to_string(&log)
        .expect("log")
        .lines()
        .map(|l| serde_json::from_str(l).expect("json"))
        .collect();
    let names: Vec<&str> = lines
        .iter()
        .map(|v| v["hook_event_name"].as_str().expect("name"))
        .collect();
    assert_eq!(names, vec!["SubagentStart", "PostToolUse", "SubagentStop"]);
    assert_eq!(lines[1]["tool_name"], "Bash");
    assert_eq!(lines[1]["tool_target"], "echo hi");
    assert!(lines
        .iter()
        .all(|v| v["job_id"] == "001" && v["agent_id"] == "001-builder"));
    assert_eq!(lines[2]["tokens"], 60);
}

#[test]
fn args_reach_the_child_and_prompt_goes_to_stdin() {
    let tmp = tempfile::tempdir().expect("tmp");
    let mut s = spec("args", tmp.path());
    s.model = Some("sonnet".into());
    s.resume = Some("sess-9".into());
    let run = runner(EventSink::null("001")).run(&s);
    assert_eq!(run.stop_reason, StopReason::Done);
    assert!(run
        .result_text
        .starts_with("-p --output-format stream-json --verbose"));
    assert!(run.result_text.contains("--model sonnet --resume sess-9"));
}

#[test]
fn a_plugin_list_reaches_the_child_as_settings() {
    let tmp = tempfile::tempdir().expect("tmp");
    let mut s = spec("args", tmp.path());
    s.plugins = Some(vec!["superpowers".into()]);
    let run = runner(EventSink::null("001")).run(&s);
    assert_eq!(run.stop_reason, StopReason::Done);
    let settings = r#"--settings {"enabledPlugins":{"frontend-design@official":false,"superpowers@official":true}}"#;
    assert!(
        run.result_text.contains(settings),
        "args: {}",
        run.result_text
    );
}

#[test]
fn no_plugin_list_sends_no_settings() {
    let tmp = tempfile::tempdir().expect("tmp");
    let run = runner(EventSink::null("001")).run(&spec("args", tmp.path()));
    assert!(
        !run.result_text.contains("--settings"),
        "args: {}",
        run.result_text
    );
}

#[test]
fn builder_run_receives_permission_mode_allow_and_deny_flags() {
    let tmp = tempfile::tempdir().expect("tmp");
    let mut s = spec("args", tmp.path());
    s.permission_mode = Some("acceptEdits".into());
    s.allowed_tools = vec!["Read".into()];
    s.disallowed_tools = vec!["Edit(//j/**)".into()];
    s.add_dirs = vec![tmp.path().to_path_buf()];
    let run = runner(EventSink::null("001")).run(&s);
    assert_eq!(run.stop_reason, StopReason::Done);
    assert!(
        run.result_text.contains(
            "--permission-mode acceptEdits --allowedTools Read --disallowedTools Edit(//j/**) --add-dir"
        ),
        "args: {}",
        run.result_text
    );
}

#[test]
fn error_result_is_failed() {
    let tmp = tempfile::tempdir().expect("tmp");
    let run = runner(EventSink::null("001")).run(&spec("error", tmp.path()));
    assert_eq!(run.stop_reason, StopReason::Failed);
    assert_eq!(run.result_text, "it broke");
}

#[test]
fn a_missing_session_resume_is_classified_as_failed() {
    let tmp = tempfile::tempdir().expect("tmp");
    let mut s = spec("missing-session", tmp.path());
    s.resume = Some("no-such-session".into());
    let run = runner(EventSink::null("001")).run(&s);
    assert_eq!(run.stop_reason, StopReason::Failed);
}

#[test]
fn missing_session_text_reaches_error() {
    let tmp = tempfile::tempdir().expect("tmp");
    let mut s = spec("missing-session", tmp.path());
    s.resume = Some("no-such-session".into());
    let run = runner(EventSink::null("001")).run(&s);
    let error = run.error.expect("error text");
    assert!(error.contains("No conversation found"), "{error}");
}

#[test]
fn claude_api_error_text_reaches_error() {
    let tmp = tempfile::tempdir().expect("tmp");
    let run = runner(EventSink::null("001")).run(&spec(
        "api-error\nAPI Error: 401 Invalid API key",
        tmp.path(),
    ));
    assert_eq!(run.stop_reason, StopReason::Failed);
    let error = run.error.expect("error text");
    assert!(error.contains("Invalid API key"), "{error}");
}

#[test]
fn claude_success_then_nonzero_exit_is_done() {
    let tmp = tempfile::tempdir().expect("tmp");
    let run = runner(EventSink::null("001")).run(&spec("result-then-exit3", tmp.path()));
    assert_eq!(run.stop_reason, StopReason::Done);
    assert_eq!(run.exit_code, Some(3));
    assert!(run.error.is_none());
}

#[test]
fn no_result_is_failed() {
    let tmp = tempfile::tempdir().expect("tmp");
    let run = runner(EventSink::null("001")).run(&spec("noresult", tmp.path()));
    assert_eq!(run.stop_reason, StopReason::Failed);
    assert_eq!(run.exit_code, Some(3));
    let err = run.error.expect("error text");
    assert!(err.contains("boom"), "stderr tail missing: {err}");
}

#[test]
fn noresult_message_names_the_program() {
    let tmp = tempfile::tempdir().expect("tmp");
    let run = runner(EventSink::null("001")).run(&spec("noresult", tmp.path()));
    let err = run.error.expect("error text");
    assert!(err.contains("claude exited without a result"), "{err}");
}

#[test]
fn spawn_error_names_the_program() {
    let tmp = tempfile::tempdir().expect("tmp");
    let r = ClaudeRunner::new(
        "no-such-claude-binary",
        Caps::default(),
        EventSink::null("001"),
    );
    let run = r.run(&spec("ok", tmp.path()));
    let err = run.error.expect("error text");
    assert!(err.contains("cannot start no-such-claude-binary"), "{err}");
}

#[test]
fn missing_program_is_failed_not_a_panic() {
    let tmp = tempfile::tempdir().expect("tmp");
    let r = ClaudeRunner::new(
        "/nonexistent/claude-binary",
        Caps::default(),
        EventSink::null("001"),
    );
    let run = r.run(&spec("ok", tmp.path()));
    assert_eq!(run.stop_reason, StopReason::Failed);
    assert!(run.error.is_some());
}

#[test]
fn flood_does_not_deadlock() {
    let tmp = tempfile::tempdir().expect("tmp");
    let start = Instant::now();
    let run = runner(EventSink::null("001")).run(&spec("flood", tmp.path()));
    assert_eq!(run.stop_reason, StopReason::Done);
    assert_eq!(run.result_text, "flooded");
    assert!(start.elapsed() < Duration::from_secs(20));
}

#[test]
fn silent_child_is_stalled_and_killed() {
    let tmp = tempfile::tempdir().expect("tmp");
    let mut s = spec("silent", tmp.path());
    s.stall_after = Some(Duration::from_millis(400));
    let start = Instant::now();
    let run = runner(EventSink::null("001")).run(&s);
    assert_eq!(run.stop_reason, StopReason::Stalled);
    // The child sleeps 30 seconds, so a quick return proves it was killed.
    assert!(start.elapsed() < Duration::from_secs(10));
}

#[test]
fn budget_stop_kills_the_child() {
    let tmp = tempfile::tempdir().expect("tmp");
    let mut s = spec("budget", tmp.path());
    s.budget_weighted = Some(5000);
    let start = Instant::now();
    let run = runner(EventSink::null("001")).run(&s);
    assert_eq!(run.stop_reason, StopReason::BudgetStop);
    assert!(
        run.weighted >= 5000 && run.weighted < 20000,
        "weighted {}",
        run.weighted
    );
    assert!(start.elapsed() < Duration::from_secs(10));
}

#[test]
fn used_before_counts_toward_the_budget() {
    let tmp = tempfile::tempdir().expect("tmp");
    let mut s = spec("budget", tmp.path());
    s.budget_weighted = Some(5000);
    s.used_before = 4000;
    let run = runner(EventSink::null("001")).run(&s);
    assert_eq!(run.stop_reason, StopReason::BudgetStop);
    // Only 1000 more weighted tokens were needed, so well under 5000 came from this run.
    assert!(run.weighted < 5000, "weighted {}", run.weighted);
}

#[test]
fn turn_limit_is_enforced_by_the_driver() {
    let tmp = tempfile::tempdir().expect("tmp");
    let mut s = spec("turns", tmp.path());
    s.max_turns = Some(3);
    let run = runner(EventSink::null("001")).run(&s);
    assert_eq!(run.stop_reason, StopReason::TurnLimit);
    assert!(run.turns >= 4 && run.turns < 50, "turns {}", run.turns);
}

#[test]
fn event_log_failure_does_not_fail_the_run() {
    let tmp = tempfile::tempdir().expect("tmp");
    let blocker = tmp.path().join("file");
    std::fs::write(&blocker, "x").expect("write");
    let sink = EventSink::new(blocker.join("events.jsonl"), "001");
    let r = runner(sink);
    let run = r.run(&spec("ok", tmp.path()));
    assert_eq!(run.stop_reason, StopReason::Done);
}

#[test]
fn fake_runner_replays_script_and_records_calls() {
    let fake = FakeRunner::new(vec![AgentRun::done("one"), AgentRun::failed("two")]);
    let tmp = tempfile::tempdir().expect("tmp");
    let a = fake.run(&spec("a", tmp.path()));
    let b = fake.run(&spec("b", tmp.path()));
    let c = fake.run(&spec("c", tmp.path()));
    assert_eq!(a.result_text, "one");
    assert_eq!(b.stop_reason, StopReason::Failed);
    assert_eq!(c.error.as_deref(), Some("fake script exhausted"));
    let prompts: Vec<String> = fake.calls().into_iter().map(|s| s.prompt).collect();
    assert_eq!(prompts, vec!["a", "b", "c"]);
}

#[test]
fn env_reaches_the_child() {
    let tmp = tempfile::tempdir().expect("tmp");
    let mut s = spec("env\nFACTORY_TEST_ENV", tmp.path());
    s.env = vec![("FACTORY_TEST_ENV".into(), "from-spec".into())];
    let run = runner(EventSink::null("001")).run(&s);
    assert_eq!(run.stop_reason, StopReason::Done);
    assert_eq!(run.result_text, "from-spec");
}

#[test]
fn env_is_unset_when_the_spec_does_not_set_it() {
    let tmp = tempfile::tempdir().expect("tmp");
    let run = runner(EventSink::null("001")).run(&spec("env\nFACTORY_TEST_ENV", tmp.path()));
    assert_eq!(run.result_text, "<unset>");
}

fn env_report(var: &str, spec_env: &[(&str, &str)], allowed: bool) -> String {
    let tmp = tempfile::tempdir().expect("tmp");
    let mut s = AgentSpec::new("001", "builder", tmp.path(), &format!("env\n{var}"));
    s.env = spec_env
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect();
    let run = runner(EventSink::null("001"))
        .with_api_key_allowed(allowed)
        .run(&s);
    assert_eq!(run.stop_reason, StopReason::Done);
    run.result_text
}

#[test]
fn api_key_never_reaches_the_child_by_default() {
    let got = env_report(
        "ANTHROPIC_API_KEY",
        &[("ANTHROPIC_API_KEY", "sk-test")],
        false,
    );
    assert_eq!(got, "<unset>");
}

#[test]
fn auth_token_never_reaches_the_child_by_default() {
    let got = env_report(
        "ANTHROPIC_AUTH_TOKEN",
        &[("ANTHROPIC_AUTH_TOKEN", "tok-test")],
        false,
    );
    assert_eq!(got, "<unset>");
}

#[test]
fn api_key_reaches_the_child_only_when_allowed_on_purpose() {
    let got = env_report(
        "ANTHROPIC_API_KEY",
        &[("ANTHROPIC_API_KEY", "sk-test")],
        true,
    );
    assert_eq!(got, "sk-test");
}

#[test]
fn other_variables_still_reach_the_child() {
    let got = env_report("HARNESS_GATE", &[("HARNESS_GATE", "0")], false);
    assert_eq!(got, "0");
}

fn key_report(
    source: ApiKeySource,
    var: &str,
    spec_env: &[(&str, &str)],
) -> factory_agent::AgentRun {
    let tmp = tempfile::tempdir().expect("tmp");
    let mut s = AgentSpec::new("001", "builder", tmp.path(), &format!("env\n{var}"));
    s.env = spec_env
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect();
    runner(EventSink::null("001"))
        .with_api_key_source(source)
        .run(&s)
}

fn key_file(dir: &std::path::Path, text: &str, mode: u32) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join("anthropic.key");
    std::fs::write(&path, text).expect("write key");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).expect("chmod");
    path
}

#[test]
fn a_denied_key_never_reaches_the_child() {
    let run = key_report(
        ApiKeySource::Deny,
        "ANTHROPIC_API_KEY",
        &[("ANTHROPIC_API_KEY", "sk-test")],
    );
    assert_eq!(run.result_text, "<unset>");
}

#[test]
fn the_env_source_passes_the_key_through() {
    let run = key_report(
        ApiKeySource::Env,
        "ANTHROPIC_API_KEY",
        &[("ANTHROPIC_API_KEY", "sk-test")],
    );
    assert_eq!(run.stop_reason, StopReason::Done);
    assert_eq!(run.result_text, "sk-test");
}

#[test]
fn the_env_source_fails_closed_without_a_key() {
    if std::env::var_os("ANTHROPIC_API_KEY").is_some()
        || std::env::var_os("ANTHROPIC_AUTH_TOKEN").is_some()
    {
        return;
    }
    let run = key_report(ApiKeySource::Env, "ANTHROPIC_API_KEY", &[]);
    assert_eq!(run.stop_reason, StopReason::Failed);
    let err = run.error.expect("error");
    assert!(
        err.contains("allow_api_key") && err.contains("ANTHROPIC_API_KEY"),
        "{err}"
    );
}

#[test]
fn a_key_file_sets_the_key_for_this_run_only() {
    let tmp = tempfile::tempdir().expect("tmp");
    let path = key_file(tmp.path(), "sk-file\n", 0o600);
    let run = key_report(ApiKeySource::File(path), "ANTHROPIC_API_KEY", &[]);
    assert_eq!(run.stop_reason, StopReason::Done);
    assert_eq!(run.result_text, "sk-file");
}

#[test]
fn a_key_file_beats_a_key_in_the_spec_env_and_drops_the_auth_token() {
    let tmp = tempfile::tempdir().expect("tmp");
    let path = key_file(tmp.path(), "sk-file", 0o400);
    let spec_env = [
        ("ANTHROPIC_API_KEY", "sk-other"),
        ("ANTHROPIC_AUTH_TOKEN", "tok"),
    ];
    let run = key_report(
        ApiKeySource::File(path.clone()),
        "ANTHROPIC_API_KEY",
        &spec_env,
    );
    assert_eq!(run.result_text, "sk-file");
    let run = key_report(ApiKeySource::File(path), "ANTHROPIC_AUTH_TOKEN", &spec_env);
    assert_eq!(run.result_text, "<unset>");
}

#[test]
fn a_bad_key_file_fails_the_run_without_leaking_the_key() {
    let tmp = tempfile::tempdir().expect("tmp");
    let missing = tmp.path().join("nope.key");
    let wide = key_file(tmp.path(), "sk-secret-value", 0o644);
    let empty = {
        let dir = tempfile::tempdir().expect("tmp2");
        let p = key_file(dir.path(), "  \n", 0o600);
        (dir, p)
    };
    let multi = {
        let dir = tempfile::tempdir().expect("tmp3");
        let p = key_file(dir.path(), "sk-one\nsk-two\n", 0o600);
        (dir, p)
    };
    let cases = [
        (missing, "cannot read"),
        (wide, "chmod 600"),
        (empty.1.clone(), "is empty"),
        (multi.1.clone(), "single line"),
    ];
    for (path, want) in cases {
        let run = key_report(ApiKeySource::File(path), "ANTHROPIC_API_KEY", &[]);
        assert_eq!(run.stop_reason, StopReason::Failed, "{want}");
        let err = run.error.expect("error");
        assert!(err.contains(want), "{err}");
        assert!(!err.contains("sk-"), "{err}");
    }
}

#[test]
fn the_runner_debug_output_holds_no_key() {
    let tmp = tempfile::tempdir().expect("tmp");
    let path = key_file(tmp.path(), "sk-secret-value", 0o600);
    let r = runner(EventSink::null("001")).with_api_key_source(ApiKeySource::File(path));
    assert!(!format!("{r:?}").contains("sk-secret-value"));
}

/// Writes an executable shell script into `dir` and runs it as the agent with `spec`.
///
/// A child forked by a parallel test can still hold the script's write handle until it execs.
/// Starting the script then fails with "Text file busy", so a busy start is retried.
#[cfg(unix)]
fn run_script(dir: &std::path::Path, body: &str, spec: &AgentSpec) -> AgentRun {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join("agent.sh");
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("write script");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    let runner = ClaudeRunner::new(
        path,
        Caps {
            agent: true,
            max_turns: false,
            append_system_prompt: true,
            agents_file: true,
        },
        EventSink::null("001"),
    );
    let busy = |run: &AgentRun| {
        run.error
            .as_deref()
            .is_some_and(|e| e.contains("Text file busy"))
    };
    let mut run = runner.run(spec);
    for _ in 0..50 {
        if !busy(&run) {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
        run = runner.run(spec);
    }
    run
}

#[cfg(unix)]
#[test]
fn an_agent_child_is_a_group_leader() {
    let tmp = tempfile::tempdir().expect("tmp");
    let body = "echo \"$$ $(ps -o pgid= -p $$ | tr -d ' ')\" > pids.txt\n\
        echo '{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ok\",\"session_id\":\"fake-1\"}'";
    let run = run_script(tmp.path(), body, &spec("ok", tmp.path()));
    assert_eq!(run.stop_reason, StopReason::Done, "{:?}", run.error);
    let text = std::fs::read_to_string(tmp.path().join("pids.txt")).expect("pids");
    let nums: Vec<&str> = text.split_whitespace().collect();
    assert_eq!(nums.len(), 2, "{text}");
    assert_eq!(nums[0], nums[1], "the child is not a group leader");
}

#[cfg(unix)]
#[test]
fn a_stopped_agent_group_is_killed() {
    let tmp = tempfile::tempdir().expect("tmp");
    let body = "sleep 60 &\necho $! > grandchild.txt\nwait";
    let mut s = spec("ok", tmp.path());
    s.stall_after = Some(Duration::from_millis(400));
    let run = run_script(tmp.path(), body, &s);
    assert_eq!(run.stop_reason, StopReason::Stalled, "{:?}", run.error);
    let pid: i32 = std::fs::read_to_string(tmp.path().join("grandchild.txt"))
        .expect("grandchild")
        .trim()
        .parse()
        .expect("pid");
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        // SAFETY: signal 0 only checks that the pid exists.
        let gone = unsafe { libc::kill(pid, 0) } != 0
            && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH);
        if gone {
            break;
        }
        assert!(Instant::now() < deadline, "the grandchild survived");
        std::thread::sleep(Duration::from_millis(20));
    }
}
