mod common;
#[path = "../../factory-engine/tests/common/notion.rs"]
mod notion;

use std::sync::{Arc, Mutex};

use common::Fixture;
use factory_agent::{AgentRun, AgentRunner, AgentSpec};
use factory_engine::notion::NotionClient;
use factory_engine::{IssueInfo, LabelEvent, Tracker};
use notion::{
    blocks_json, no_sleep, page_json, schema_json, FakeNotion, Reply, Seen, EDITOR, OTHER, PAGE,
    SOURCE, STRANGER,
};
use serde_json::json;

/// A tracker that records the name of every call. A card job must make none.
#[derive(Default)]
struct Untouched {
    calls: Mutex<Vec<&'static str>>,
}

impl Untouched {
    fn call<T>(&self, name: &'static str) -> Result<T, String> {
        self.calls.lock().expect("lock").push(name);
        Err("a card must not reach GitHub".into())
    }
}

impl Tracker for Untouched {
    fn repo_name(&self) -> Result<String, String> {
        self.call("repo_name")
    }
    fn labels_of(&self, _: u32) -> Result<Vec<String>, String> {
        self.call("labels_of")
    }
    fn is_closed(&self, _: u32) -> Result<bool, String> {
        self.call("is_closed")
    }
    fn create(&self, _: &str, _: &str, _: &[String]) -> Result<u32, String> {
        self.call("create")
    }
    fn find_created(&self, _: &str, _: &str) -> Result<Option<u32>, String> {
        self.call("find_created")
    }
    fn comment(&self, _: u32, _: &str) -> Result<(), String> {
        self.call("comment")
    }
    fn close(&self, _: u32) -> Result<(), String> {
        self.call("close")
    }
    fn list_labelled(&self, _: &str) -> Result<Vec<IssueInfo>, String> {
        self.call("list_labelled")
    }
    fn labelled_by(&self, _: u32, _: &str) -> Result<Option<LabelEvent>, String> {
        self.call("labelled_by")
    }
    fn edited_at(&self, _: u32) -> Result<Option<String>, String> {
        self.call("edited_at")
    }
    fn edit_labels(&self, _: u32, _: &[String], _: &[String]) -> Result<(), String> {
        self.call("edit_labels")
    }
    fn current_user(&self) -> Result<String, String> {
        self.call("current_user")
    }
}

/// A drafter that refuses every card by writing `refused.md` into its draft folder.
struct Refuser {
    drafter_calls: Mutex<u32>,
}

impl AgentRunner for Refuser {
    fn run(&self, spec: &AgentSpec) -> AgentRun {
        if spec.role == "intake-drafter" {
            *self.drafter_calls.lock().expect("lock") += 1;
            let draft = spec
                .prompt
                .lines()
                .find_map(|l| l.strip_prefix("Draft folder (write only here): "))
                .expect("draft folder line");
            std::fs::create_dir_all(draft).expect("mkdir draft");
            std::fs::write(std::path::Path::new(draft).join("refused.md"), "too big\n")
                .expect("write refused");
        }
        AgentRun::done("done")
    }
}

/// A project that takes its work from Notion, with `token_file` as its token setting.
fn fixture(intake: bool, token_file: &str) -> (Fixture, Arc<Untouched>, Arc<Refuser>) {
    let mut fx = Fixture::new();
    write_config(
        &fx,
        &format!("intake = {intake}\nnotion_token_file = \"{token_file}\""),
    );
    let tracker = Arc::new(Untouched::default());
    let runner = Arc::new(Refuser {
        drafter_calls: Mutex::new(0),
    });
    let ctx = factory_cli::CliCtx::new(fx.root.clone(), runner.clone(), "tester");
    fx.ctx = ctx.with_tracker(tracker.clone());
    (fx, tracker, runner)
}

/// The fixture with a client that talks to a fake Notion instead of reading the token file.
fn served(replies: Vec<Reply>) -> (Fixture, FakeNotion, Arc<Untouched>, Arc<Refuser>) {
    let server = FakeNotion::start(replies);
    let (mut fx, tracker, runner) = fixture(true, "/nonexistent/notion.key");
    let client = NotionClient::with_base(&server.base(), server.secret(), no_sleep);
    fx.ctx = fx.ctx.clone().with_notion(Arc::new(client));
    (fx, server, tracker, runner)
}

fn list(results: Vec<serde_json::Value>) -> Reply {
    Reply::json(
        200,
        json!({"results": results, "has_more": false, "next_cursor": null}),
    )
}

/// The replies of one pick of the card `PAGE`: schema, query, text and the second read.
fn pick_replies() -> Vec<Reply> {
    let card = page_json(PAGE, "Add a thing", "Ready", "rocket", EDITOR);
    vec![
        Reply::json(200, schema_json()),
        list(vec![card.clone()]),
        Reply::json(200, blocks_json("Please.")),
        Reply::json(200, card),
    ]
}

/// A query only reads, although it is a POST.
fn is_read(seen: &Seen) -> bool {
    seen.method == "GET" || (seen.method == "POST" && seen.url.ends_with("/query"))
}

#[test]
fn a_notion_project_picks_a_card() {
    let (fx, server, tracker, runner) = served(pick_replies());
    let out = fx.run(&["intake", "--dry-run"]).expect("intake");
    assert!(out.starts_with("would pick card 5b47500af6ce: "), "{out}");
    let seen = server.seen();
    assert_eq!(seen.len(), 4, "{seen:?}");
    assert!(seen.iter().all(is_read), "{seen:?}");
    assert!(tracker.calls.lock().expect("lock").is_empty());
    assert_eq!(*runner.drafter_calls.lock().expect("lock"), 0);
}

#[test]
fn a_refused_draft_prints_the_card_and_code() {
    let mut replies = pick_replies();
    // The claim, the failed status and the comment.
    replies.extend((0..3).map(|_| Reply::json(200, json!({}))));
    let (fx, server, tracker, runner) = served(replies);
    let out = fx
        .run(&["intake", "--once"])
        .expect("a refused draft is not an error");
    assert_eq!(
        out.lines().last(),
        Some("failed card 5b47500af6ce: draft-refused"),
        "{out}"
    );
    assert_eq!(*runner.drafter_calls.lock().expect("lock"), 1);
    assert_eq!(server.seen().len(), 7, "{:?}", server.seen());
    let calls = tracker.calls.lock().expect("lock");
    assert!(calls.is_empty(), "{calls:?}");
}

#[test]
fn no_ready_card_prints_no_card() {
    let (fx, _server, tracker, _) = served(vec![Reply::json(200, schema_json()), list(Vec::new())]);
    let out = fx.run(&["intake", "--once"]).expect("intake");
    assert_eq!(out, "no card");
    assert!(tracker.calls.lock().expect("lock").is_empty());
}

#[test]
fn a_missing_token_file_is_an_error_before_any_call() {
    let (fx, tracker, runner) = fixture(true, "/nonexistent/notion.key");
    let err = fx.run(&["intake", "--once"]).expect_err("no token");
    assert!(
        err.to_string().contains("cannot read notion_token_file"),
        "{err}"
    );
    assert!(tracker.calls.lock().expect("lock").is_empty());
    assert_eq!(*runner.drafter_calls.lock().expect("lock"), 0);
}

#[test]
fn intake_off_needs_no_token() {
    let (fx, _, _) = fixture(false, "/nonexistent/notion.key");
    let out = fx.run(&["intake", "--once"]).expect("intake");
    assert_eq!(out, "intake is off");
}

/// Writes the complete Notion settings with `EDITOR` trusted. A line of `extra` replaces the line
/// of the same key, and a line with a key alone removes it.
fn write_config(fx: &Fixture, extra: &str) {
    let base = format!(
        "min_free_disk_mb = 0\nintake = true\nintake_source = \"notion\"\n\
         notion_token_file = \"/nonexistent/notion.key\"\nnotion_data_source = \"{SOURCE}\"\n\
         notion_app = \"rocket\"\nnotion_trusted = [\"{EDITOR}\"]\n"
    );
    let key = |line: &str| {
        line.split('=')
            .next()
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    let replaced: Vec<String> = extra.lines().map(key).collect();
    let config: String = base
        .lines()
        .filter(|line| !replaced.contains(&key(line)))
        .chain(extra.lines().filter(|line| line.contains('=')))
        .map(|line| format!("{line}\n"))
        .collect();
    std::fs::write(fx.root.join(".claude/factory/config.toml"), config).expect("config");
}

/// A project with those settings and an injected client for the server.
fn notion_fixture(server: &FakeNotion, extra: &str) -> Fixture {
    let (mut fx, _, _) = fixture(true, "/nonexistent/notion.key");
    write_config(&fx, extra);
    let client = NotionClient::with_base(&server.base(), server.secret(), no_sleep);
    fx.ctx = fx.ctx.clone().with_notion(Arc::new(client));
    fx
}

fn named(name: &str) -> Reply {
    Reply::json(200, json!({"object": "user", "name": name}))
}

/// The replies of a check of one card with `title` by `EDITOR`, then the reply for its name.
fn one_card(title: &str, user: Reply) -> FakeNotion {
    FakeNotion::start(vec![
        Reply::json(200, schema_json()),
        list(vec![page_json(PAGE, title, "Ready", "rocket", EDITOR)]),
        user,
    ])
}

fn check_error(fx: &Fixture) -> String {
    fx.run(&["intake", "--check"])
        .expect_err("a problem")
        .to_string()
}

#[test]
fn intake_check_lists_ready_cards_and_editors() {
    let server = FakeNotion::start(vec![
        Reply::json(200, schema_json()),
        list(vec![
            page_json(PAGE, "Add a button", "Ready", "rocket", EDITOR),
            page_json(OTHER, "Export to CSV", "Ready", "rocket", STRANGER),
        ]),
        named("Alice"),
        named("Bob"),
    ]);
    let fx = notion_fixture(&server, "");
    let out = fx.run(&["intake", "--check"]).expect("check");
    assert_eq!(
        out,
        format!(
            "setup: ok\nready cards for rocket: 2\n\
             - \"Add a button\": last edited by \"Alice\" ({EDITOR}), would be taken\n\
             - \"Export to CSV\": last edited by \"Bob\" ({STRANGER}), last editor is not trusted"
        )
    );
    assert!(server.seen().iter().all(is_read), "{:?}", server.seen());
}

#[test]
fn intake_check_looks_up_each_editor_once() {
    let server = FakeNotion::start(vec![
        Reply::json(200, schema_json()),
        list(vec![
            page_json(PAGE, "One", "Ready", "rocket", EDITOR),
            page_json(OTHER, "Two", "Ready", "rocket", EDITOR),
        ]),
        named("Alice"),
    ]);
    let fx = notion_fixture(&server, "");
    let out = fx.run(&["intake", "--check"]).expect("check");
    assert_eq!(out.matches("by \"Alice\" (").count(), 2, "{out}");
    assert_eq!(server.seen().len(), 3, "{:?}", server.seen());
}

#[test]
fn intake_check_works_with_no_trusted_ids() {
    let server = one_card("Add a button", named("Alice"));
    let fx = notion_fixture(&server, "intake = false\nnotion_trusted");
    let out = fx.run(&["intake", "--check"]).expect("check");
    let line = format!("by \"Alice\" ({EDITOR}), last editor is not trusted");
    assert!(out.ends_with(&line), "{out}");
}

#[test]
fn intake_check_names_missing_settings_and_changes_nothing() {
    let server = FakeNotion::start(Vec::new());
    let fx = notion_fixture(&server, "intake = false\nnotion_app");
    assert_eq!(check_error(&fx), "problem: notion_app is not set");
    assert!(server.seen().is_empty(), "{:?}", server.seen());
}

#[test]
fn intake_check_names_a_missing_token_file() {
    let (fx, _, _) = fixture(false, "/nonexistent/notion.key");
    write_config(&fx, "intake = false\nnotion_token_file\nnotion_data_source");
    assert_eq!(
        check_error(&fx),
        "problem: notion_token_file is not set\nproblem: notion_data_source is not set"
    );
}

/// The check's error for the fixture's settings with `extra`, after asserting it sent no request.
fn rejected_settings(extra: &str) -> String {
    let server = FakeNotion::start(Vec::new());
    let fx = notion_fixture(&server, extra);
    let err = check_error(&fx);
    assert!(server.seen().is_empty(), "{:?}", server.seen());
    err
}

#[test]
fn intake_check_names_an_empty_trusted_list_with_intake_on() {
    let err = rejected_settings("notion_trusted");
    assert!(err.starts_with("problem: "), "{err}");
    assert!(err.contains("notion_trusted"), "{err}");
}

#[test]
fn intake_check_names_an_invalid_id() {
    let err = rejected_settings("notion_data_source = \"nope\"");
    assert!(err.starts_with("problem: "), "{err}");
    assert!(
        err.contains("notion_data_source must be a Notion id"),
        "{err}"
    );
}

#[test]
fn intake_check_names_why_a_registered_project_is_blocked() {
    let (mut fx, _, _) = fixture(true, "/nonexistent/notion.key");
    fx.ctx.config = Some(factory_core::Config::fail_closed());
    fx.ctx.blocked = Some("project.toml does not parse".to_string());
    assert_eq!(check_error(&fx), "problem: project.toml does not parse");
}

#[test]
fn intake_check_reports_an_absent_token_file_as_a_problem() {
    let (fx, _, _) = fixture(false, "/nonexistent/notion.key");
    let err = check_error(&fx);
    assert!(
        err.starts_with("problem: cannot read notion_token_file /nonexistent/notion.key"),
        "{err}"
    );
}

#[cfg(unix)]
#[test]
fn intake_check_reports_a_token_file_others_can_read() {
    use std::os::unix::fs::PermissionsExt;
    let (fx, _, _) = fixture(false, "/nonexistent/notion.key");
    let key = fx.root.join("notion.key");
    std::fs::write(&key, "ntn_secret\n").expect("key");
    std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o644)).expect("mode");
    write_config(
        &fx,
        &format!("intake = false\nnotion_token_file = \"{}\"", key.display()),
    );
    let err = check_error(&fx);
    assert!(err.starts_with("problem: notion_token_file "), "{err}");
    assert!(err.ends_with("run chmod 600 on it"), "{err}");
    assert!(!err.contains("ntn_secret"), "{err}");
}

#[test]
fn intake_check_names_a_missing_status_option() {
    let mut schema = schema_json();
    schema["properties"]["Status"]["status"]["options"]
        .as_array_mut()
        .expect("options")
        .retain(|option| option["name"] != "Done");
    let server = FakeNotion::start(vec![Reply::json(200, schema)]);
    let fx = notion_fixture(&server, "");
    assert_eq!(
        check_error(&fx),
        "problem: property \"Status\" has no option \"Done\""
    );
}

#[test]
fn intake_check_reports_a_refused_token() {
    let reply = json!({"code": "unauthorized", "message": "bad ntn_topsecret"});
    let server = FakeNotion::start(vec![Reply::json(401, reply)]);
    let fx = notion_fixture(&server, "");
    assert_eq!(check_error(&fx), "problem: Notion replied 401 unauthorized");
    assert_eq!(server.seen().len(), 1, "{:?}", server.seen());
}

#[test]
fn intake_check_reports_a_failed_query() {
    let server = FakeNotion::start(vec![
        Reply::json(200, schema_json()),
        Reply::json(400, json!({"code": "validation_error"})),
    ]);
    let fx = notion_fixture(&server, "");
    let err = check_error(&fx);
    assert!(err.starts_with("problem: "), "{err}");
    assert!(
        err.ends_with("Notion replied 400 validation_error"),
        "{err}"
    );
}

#[test]
fn intake_check_refuses_a_github_project() {
    let server = FakeNotion::start(Vec::new());
    let fx = notion_fixture(&server, "intake_source = \"github\"");
    assert_eq!(
        check_error(&fx),
        "intake --check needs intake_source = \"notion\""
    );
    assert!(server.seen().is_empty(), "{:?}", server.seen());
}

#[test]
fn an_unreadable_user_name_prints_the_id() {
    let refused = Reply::json(403, json!({"code": "restricted_resource"}));
    let server = one_card("Add a button", refused);
    let fx = notion_fixture(&server, "");
    let out = fx.run(&["intake", "--check"]).expect("check");
    let line = format!("- \"Add a button\": last edited by {EDITOR}, would be taken");
    assert!(out.ends_with(&line), "{out}");
}

#[test]
fn a_card_title_is_printed_without_control_characters() {
    // The name is only control characters, so the id stands alone.
    let server = one_card("Red\u{1b}[31m\nline", named("\u{7}\n"));
    let fx = notion_fixture(&server, "");
    let out = fx.run(&["intake", "--check"]).expect("check");
    let line = format!("- \"Red [31m line\": last edited by {EDITOR}, would be taken");
    assert!(out.ends_with(&line), "{out}");
}

#[test]
fn a_card_title_is_printed_without_hidden_format_characters() {
    // Bidirectional and zero width characters can reorder or hide what the line shows.
    let title = "one\u{202e}two\u{2066}three\u{200b}four\u{feff}five\u{2028}six";
    let server = one_card(title, named("Al\u{202d}ice"));
    let fx = notion_fixture(&server, "");
    let out = fx.run(&["intake", "--check"]).expect("check");
    let line = format!(
        "- \"one two three four five six\": last edited by \"Al ice\" ({EDITOR}), would be taken"
    );
    assert!(out.ends_with(&line), "{out}");
}

#[test]
fn a_title_or_name_cannot_close_its_quotes() {
    let server = one_card("x\": last edited by \"y", named("z\" (0), would be taken"));
    let fx = notion_fixture(&server, "");
    let out = fx.run(&["intake", "--check"]).expect("check");
    let line = format!(
        "- \"x': last edited by 'y\": last edited by \"z' (0), would be taken\" ({EDITOR}), would be taken"
    );
    assert!(out.ends_with(&line), "{out}");
}

#[test]
fn intake_check_cuts_a_long_title_and_name() {
    let server = one_card(&"é".repeat(90), named(&"ü".repeat(90)));
    let fx = notion_fixture(&server, "");
    let out = fx.run(&["intake", "--check"]).expect("check");
    let line = format!(
        "- \"{}\": last edited by \"{}\" ({EDITOR}), would be taken",
        "é".repeat(80),
        "ü".repeat(80)
    );
    assert!(out.ends_with(&line), "{out}");
}

#[test]
fn no_ready_cards_is_not_a_problem() {
    let server = FakeNotion::start(vec![Reply::json(200, schema_json()), list(Vec::new())]);
    let fx = notion_fixture(&server, "");
    let out = fx.run(&["intake", "--check"]).expect("check");
    assert_eq!(out, "setup: ok\nready cards for rocket: 0");
}
