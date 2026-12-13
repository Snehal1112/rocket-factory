mod common;
#[path = "../../factory-engine/tests/common/notion.rs"]
mod notion;

use std::sync::{Arc, Mutex};

use common::Fixture;
use factory_agent::{AgentRun, AgentRunner, AgentSpec};
use factory_engine::notion::NotionClient;
use factory_engine::{IssueInfo, LabelEvent, Tracker};
use notion::{
    blocks_json, no_sleep, page_json, schema_json, FakeNotion, Reply, Seen, EDITOR, PAGE, SOURCE,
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
    let config = format!(
        "min_free_disk_mb = 0\nintake = {intake}\nintake_source = \"notion\"\n\
         notion_token_file = \"{token_file}\"\nnotion_data_source = \"{SOURCE}\"\n\
         notion_app = \"rocket\"\nnotion_trusted = [\"{EDITOR}\"]\n"
    );
    std::fs::write(fx.root.join(".claude/factory/config.toml"), config).expect("config");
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
    assert_eq!(out, "failed card 5b47500af6ce: draft-refused");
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
