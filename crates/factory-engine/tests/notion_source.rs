mod common;

use std::path::Path;

use common::notion::{
    blocks_json, no_sleep, page_json, schema_json, FakeNotion, Reply, Seen, EDITOR, OTHER, PAGE,
    SOURCE, STRANGER,
};
use factory_core::config::Config;
use factory_engine::notion::NotionClient;
use factory_engine::{NotionSource, WorkItem, WorkKey, WorkSource};
use serde_json::{json, Value};

fn cfg() -> Config {
    Config {
        intake: true,
        intake_source: "notion".to_string(),
        notion_data_source: Some(SOURCE.to_string()),
        notion_app: Some("rocket".to_string()),
        notion_trusted: vec![EDITOR.to_string()],
        ..Config::default()
    }
}

fn client(server: &FakeNotion) -> NotionClient {
    NotionClient::with_base(&server.base(), server.secret(), no_sleep)
}

fn ready(id: &str) -> Value {
    page_json(id, "Add a button", "Ready", "rocket", EDITOR)
}

fn list(results: Vec<Value>) -> Reply {
    Reply::json(
        200,
        json!({"results": results, "has_more": false, "next_cursor": null}),
    )
}

fn ok() -> Reply {
    Reply::json(200, json!({}))
}

/// One pick against a server with these replies.
fn pick(replies: Vec<Reply>) -> (Option<WorkItem>, Vec<Seen>) {
    let server = FakeNotion::start(replies);
    let client = client(&server);
    let cfg = cfg();
    let item = NotionSource::new(&cfg, &client).pick().expect("pick");
    (item, server.seen())
}

fn item() -> WorkItem {
    WorkItem {
        key: WorkKey::card(PAGE).expect("id"),
        title: "Add a button".to_string(),
        body: "Please.".to_string(),
        refusal: None,
    }
}

/// The text of a request that must be a comment on the card.
fn comment_of(seen: &Seen) -> &str {
    assert_eq!(
        (seen.method.as_str(), seen.url.as_str()),
        ("POST", "/v1/comments")
    );
    assert_eq!(seen.body["parent"]["page_id"], PAGE);
    seen.body["rich_text"][0]["text"]["content"]
        .as_str()
        .expect("text")
}

#[test]
fn a_trusted_ready_card_is_picked_with_its_text() {
    let card = ready(PAGE);
    let (item, seen) = pick(vec![
        Reply::json(200, schema_json()),
        list(vec![card.clone()]),
        Reply::json(200, blocks_json("Please.")),
        Reply::json(200, card),
    ]);
    let item = item.expect("a card");
    assert_eq!(item.key, WorkKey::card(PAGE).expect("id"));
    assert_eq!(
        (item.title.as_str(), item.body.as_str()),
        ("Add a button", "Please.")
    );
    assert_eq!(item.refusal, None);
    assert!(
        seen.iter().all(|s| s.method != "PATCH"),
        "a pick changes nothing"
    );
    assert_eq!(
        seen[1].body["filter"],
        json!({"and": [
            {"property": "Status", "status": {"equals": "Ready"}},
            {"property": "App", "select": {"equals": "rocket"}}
        ]})
    );
}

#[test]
fn an_untrusted_last_editor_is_skipped() {
    let card = page_json(PAGE, "Add a button", "Ready", "rocket", STRANGER);
    let (item, seen) = pick(vec![Reply::json(200, schema_json()), list(vec![card])]);
    assert_eq!(item, None);
    assert_eq!(seen.len(), 2, "no blocks were read");
}

#[test]
fn a_card_edited_during_the_read_is_skipped() {
    let mut later = ready(PAGE);
    later["last_edited_time"] = json!("2026-12-01T10:05:00.000Z");
    let changed = [
        page_json(PAGE, "Add two buttons", "Ready", "rocket", EDITOR),
        page_json(PAGE, "Add a button", "Backlog", "rocket", EDITOR),
        page_json(PAGE, "Add a button", "Ready", "rocketvault", EDITOR),
        page_json(PAGE, "Add a button", "Ready", "rocket", STRANGER),
        later,
    ];
    for again in changed {
        let (item, seen) = pick(vec![
            Reply::json(200, schema_json()),
            list(vec![ready(PAGE)]),
            Reply::json(200, blocks_json("Please.")),
            Reply::json(200, again.clone()),
        ]);
        assert_eq!(item, None, "{again}");
        assert_eq!(seen.len(), 4, "{again}");
    }
}

#[test]
fn a_changed_card_does_not_block_the_next_one() {
    let changed = page_json(PAGE, "Add two buttons", "Ready", "rocket", EDITOR);
    let (item, _) = pick(vec![
        Reply::json(200, schema_json()),
        list(vec![ready(PAGE), ready(OTHER)]),
        Reply::json(200, blocks_json("First.")),
        Reply::json(200, changed),
        Reply::json(200, blocks_json("Second.")),
        Reply::json(200, ready(OTHER)),
    ]);
    let item = item.expect("the second card");
    assert_eq!(item.key, WorkKey::card(OTHER).expect("id"));
    assert_eq!(item.body, "Second.");
}

#[test]
fn a_missing_status_option_fails_before_the_claim() {
    let mut schema = schema_json();
    schema["properties"]["Status"]["status"]["options"]
        .as_array_mut()
        .expect("options")
        .retain(|o| o["name"] != "Done");
    let server = FakeNotion::start(vec![Reply::json(200, schema)]);
    let client = client(&server);
    let cfg = cfg();
    let error = NotionSource::new(&cfg, &client)
        .pick()
        .expect_err("a setup problem");
    assert_eq!(
        error.to_string(),
        "intake: the Notion database does not fit the settings: property \"Status\" has no option \"Done\""
    );
    assert_eq!(server.seen().len(), 1);
}

#[test]
fn a_refused_card_carries_its_code() {
    let blocks = json!({
        "results": [{"id": OTHER, "type": "synced_block", "has_children": false, "synced_block": {}}],
        "has_more": false,
        "next_cursor": null
    });
    let (item, _) = pick(vec![
        Reply::json(200, schema_json()),
        list(vec![ready(PAGE)]),
        Reply::json(200, blocks),
        Reply::json(200, ready(PAGE)),
    ]);
    let item = item.expect("a card");
    assert_eq!(item.refusal, Some("card-unsupported-content"));
    assert_eq!(item.body, "");
}

#[test]
fn claim_sets_the_running_status() {
    let server = FakeNotion::start(vec![Reply::json(200, schema_json()), ok()]);
    let client = client(&server);
    let cfg = cfg();
    NotionSource::new(&cfg, &client)
        .claim(&item())
        .expect("claim");
    let seen = server.seen();
    assert_eq!(seen.len(), 2);
    assert_eq!(
        (seen[1].method.as_str(), seen[1].url.clone()),
        ("PATCH", format!("/v1/pages/{PAGE}"))
    );
    assert_eq!(
        seen[1].body,
        json!({"properties": {"Status": {"status": {"name": "Building"}}}})
    );
}

#[test]
fn a_select_status_is_written_as_a_select() {
    let mut schema = schema_json();
    let options = schema["properties"]["Status"]["status"].clone();
    schema["properties"]["Status"] = json!({"type": "select", "select": options});
    let server = FakeNotion::start(vec![Reply::json(200, schema), ok()]);
    let client = client(&server);
    let cfg = cfg();
    NotionSource::new(&cfg, &client)
        .claim(&item())
        .expect("claim");
    assert_eq!(
        server.seen()[1].body,
        json!({"properties": {"Status": {"select": {"name": "Building"}}}})
    );
}

#[test]
fn picked_up_comments_the_job_ids() {
    let server = FakeNotion::start(vec![ok()]);
    let client = client(&server);
    let cfg = cfg();
    NotionSource::new(&cfg, &client)
        .picked_up(&item(), &["001".to_string(), "002".to_string()])
        .expect("comment");
    let seen = server.seen();
    assert_eq!(
        comment_of(&seen[0]),
        "factory picked this up as job 001, 002"
    );
}

#[test]
fn a_failed_card_comment_has_no_path_or_agent_text() {
    let server = FakeNotion::start(vec![
        Reply::json(200, schema_json()),
        ok(),
        ok(),
        ok(),
        ok(),
    ]);
    let client = client(&server);
    let cfg = cfg();
    let source = NotionSource::new(&cfg, &client);
    let draft = Path::new("/home/x/draft");
    source
        .failed(&item(), "build-failed", Some("002"), draft)
        .expect("failed");
    source
        .failed(&item(), "draft-refused", None, draft)
        .expect("failed");
    let seen = server.seen();
    // The schema is read once and kept.
    assert_eq!(seen.len(), 5);
    assert_eq!(
        seen[1].body,
        json!({"properties": {"Status": {"status": {"name": "Needs attention"}}}})
    );
    assert_eq!(comment_of(&seen[2]), "reason: build-failed\njob: 002");
    assert_eq!(comment_of(&seen[4]), "reason: draft-refused");
}
