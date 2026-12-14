mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use common::intake::{
    drafted, one_plan, one_plan_with_follow_ups, one_plan_with_two_follow_ups, two_plans,
    IntakeRunner, Script,
};
use common::notion::{
    blocks_json, no_sleep, page_json, schema_json, FakeNotion, Reply, Seen, EDITOR, OTHER, PAGE,
    SOURCE, STRANGER,
};
use common::{FakeTracker, SeriesFixture};
use factory_core::config::Config;
use factory_engine::notion::NotionClient;
use factory_engine::{
    minor_tickets_step, run_intake, tickets_step, waiver_tickets_step, Driver, EngineError,
    IntakeOutcome, NotionSource, Picked, Skip, SkipReason, WorkItem, WorkKey, WorkSource,
};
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

/// A children reply with a block the factory does not read.
fn synced_block() -> Value {
    json!({
        "results": [{"id": OTHER, "type": "synced_block", "has_children": false, "synced_block": {}}],
        "has_more": false,
        "next_cursor": null
    })
}

/// One pick against a server with these replies.
fn pick(replies: Vec<Reply>) -> (Option<WorkItem>, Vec<Seen>) {
    let (picked, seen) = pick_with_skips(replies);
    (picked.item, seen)
}

/// Like `pick`, and keeps the skips.
fn pick_with_skips(replies: Vec<Reply>) -> (Picked, Vec<Seen>) {
    let server = FakeNotion::start(replies);
    let client = client(&server);
    let cfg = cfg();
    let picked = NotionSource::new(&cfg, &client).pick().expect("pick");
    (picked, server.seen())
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
    let (picked, seen) = pick_with_skips(vec![Reply::json(200, schema_json()), list(vec![card])]);
    assert_eq!(picked.item, None);
    assert_eq!(
        picked.skipped,
        vec![Skip {
            key: WorkKey::card(PAGE).expect("id"),
            why: SkipReason::CardEditor
        }]
    );
    assert_eq!(seen.len(), 2, "no blocks were read");
}

#[test]
fn a_query_result_that_does_not_match_is_not_read() {
    let other_status = page_json(PAGE, "Add a button", "Ready for review", "rocket", EDITOR);
    let other_app = page_json(OTHER, "Add a button", "Ready", "rocketvault", EDITOR);
    let (item, seen) = pick(vec![
        Reply::json(200, schema_json()),
        list(vec![other_status, other_app]),
    ]);
    assert_eq!(item, None);
    assert_eq!(seen.len(), 2, "no blocks were read");
}

#[test]
fn a_card_edited_during_the_read_is_skipped() {
    let mut later = ready(PAGE);
    later["last_edited_time"] = json!("2026-12-01T10:05:00.000Z");
    let mut trashed = ready(PAGE);
    trashed["in_trash"] = json!(true);
    let changed = [
        page_json(PAGE, "Add two buttons", "Ready", "rocket", EDITOR),
        page_json(PAGE, "Add a button", "Backlog", "rocket", EDITOR),
        page_json(PAGE, "Add a button", "Ready", "rocketvault", EDITOR),
        page_json(PAGE, "Add a button", "Ready", "rocket", STRANGER),
        later,
        trashed,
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
    let (picked, _) = pick_with_skips(vec![
        Reply::json(200, schema_json()),
        list(vec![ready(PAGE), ready(OTHER)]),
        Reply::json(200, blocks_json("First.")),
        Reply::json(200, changed),
        Reply::json(200, blocks_json("Second.")),
        Reply::json(200, ready(OTHER)),
    ]);
    assert_eq!(
        picked.skipped,
        vec![Skip {
            key: WorkKey::card(PAGE).expect("id"),
            why: SkipReason::CardChanged
        }]
    );
    let item = picked.item.expect("the second card");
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
    let (item, _) = pick(vec![
        Reply::json(200, schema_json()),
        list(vec![ready(PAGE)]),
        Reply::json(200, synced_block()),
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
fn is_claimed_reads_the_status() {
    let key = WorkKey::card(PAGE).expect("id");
    let claimed = |reply: Vec<Reply>| {
        let server = FakeNotion::start(reply);
        let client = client(&server);
        let cfg = cfg();
        NotionSource::new(&cfg, &client).is_claimed(&key)
    };
    let card = |status: &str| page_json(PAGE, "Add a button", status, "rocket", EDITOR);
    let mut trashed = card("Building");
    trashed["in_trash"] = json!(true);
    assert!(claimed(vec![Reply::json(200, card("Building"))]).expect("building"));
    assert!(!claimed(vec![Reply::json(200, card("Ready"))]).expect("ready"));
    assert!(!claimed(vec![Reply::json(200, trashed)]).expect("trashed"));
    let down = || Reply::json(500, json!({"code": "internal_server_error"}));
    claimed((0..6).map(|_| down()).collect()).expect_err("a 500 reply");
    // An issue key is refused before any call.
    let server = FakeNotion::start(Vec::new());
    let client = client(&server);
    let cfg = cfg();
    NotionSource::new(&cfg, &client)
        .is_claimed(&WorkKey::Issue(7))
        .expect_err("an issue key");
    assert!(server.seen().is_empty());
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
fn a_failed_card_comment_says_card_not_issue() {
    let server = FakeNotion::start(vec![Reply::json(200, schema_json()), ok(), ok()]);
    let client = client(&server);
    let cfg = cfg();
    let source = NotionSource::new(&cfg, &client);
    source.failed(&item(), "too-big", None).expect("failed");
    let seen = server.seen();
    assert_eq!(
        comment_of(&seen[2]),
        "reason: too-big\nThe card is too big for one unattended run. Split it.\n\
         Details are on the factory machine: run factory status."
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
    source
        .failed(&item(), "build-failed", Some("002"))
        .expect("failed");
    source
        .failed(&item(), "draft-refused", None)
        .expect("failed");
    let seen = server.seen();
    // The schema is read once and kept.
    assert_eq!(seen.len(), 5);
    assert_eq!(
        seen[1].body,
        json!({"properties": {"Status": {"status": {"name": "Needs attention"}}}})
    );
    assert_eq!(
        comment_of(&seen[2]),
        "reason: build-failed\nThe job stopped before the merge.\n\
         Details are on the factory machine: run factory status.\njob: 002"
    );
    assert_eq!(
        comment_of(&seen[4]),
        "reason: draft-refused\nThe drafter would not build this unattended.\n\
         Details are on the factory machine: run factory status."
    );
}

/// The status name of a `PATCH`, and the comment text or card title of a `POST`.
fn short_body(seen: &Seen) -> &str {
    let value = match seen.method.as_str() {
        "PATCH" => &seen.body["properties"]["Status"]["status"]["name"],
        _ if seen.url == "/v1/comments" => &seen.body["rich_text"][0]["text"]["content"],
        _ => &seen.body["properties"]["Name"]["title"][0]["text"]["content"],
    };
    value.as_str().expect("a short body")
}

/// Every request after the four picking ones.
fn writes(server: &FakeNotion) -> Vec<String> {
    server.seen()[4..]
        .iter()
        .map(|s| format!("{} {}", s.method, short_body(s)))
        .collect()
}

/// One intake pass over the card `PAGE` and what it left behind.
struct Pass<T> {
    outcome: T,
    server: FakeNotion,
    tracker: FakeTracker,
    driver: Driver,
    script: Arc<Script>,
    main: PathBuf,
    _tmp: tempfile::TempDir,
}

/// Picks the card with `blocks` as its text, then answers with `extra_replies`.
fn try_pass(
    blocks: Value,
    draft: fn(&Path),
    extra_replies: Vec<Reply>,
) -> Pass<Result<IntakeOutcome, EngineError>> {
    let mut replies = vec![
        Reply::json(200, schema_json()),
        list(vec![ready(PAGE)]),
        Reply::json(200, blocks),
        Reply::json(200, ready(PAGE)),
    ];
    replies.extend(extra_replies);
    let server = FakeNotion::start(replies);
    let script = Arc::new(Script {
        draft: Box::new(draft),
        review: "fine\nVERDICT: APPROVE".to_string(),
        drafter_reply: drafted,
        drafter_specs: Mutex::new(Vec::new()),
        changes_for: None,
    });
    let wrapped = script.clone();
    let fx = SeriesFixture::build("fine\nVERDICT: APPROVE", cfg(), move |inner| {
        Arc::new(IntakeRunner {
            inner,
            script: wrapped.clone(),
        })
    });
    let tracker = FakeTracker::new("o/r");
    let SeriesFixture { tmp, main, driver } = fx;
    let driver = driver.with_tracker(Box::new(tracker.clone()));
    let client = client(&server);
    let outcome = run_intake(&driver, &NotionSource::new(driver.config(), &client), false)
        .map(|report| report.outcome);
    Pass {
        outcome,
        server,
        tracker,
        driver,
        script,
        main,
        _tmp: tmp,
    }
}

/// A pass over a card with one paragraph that must not end in an error.
fn notion_pass(draft: fn(&Path), extra_replies: Vec<Reply>) -> Pass<IntakeOutcome> {
    let run = try_pass(blocks_json("Please."), draft, extra_replies);
    Pass {
        outcome: run.outcome.expect("run_intake"),
        server: run.server,
        tracker: run.tracker,
        driver: run.driver,
        script: run.script,
        main: run.main,
        _tmp: run._tmp,
    }
}

#[test]
fn a_merged_card_is_done_with_fixed_comments() {
    // Claim, pick-up comment, done status, merged comment.
    let run = notion_pass(one_plan, vec![ok(), ok(), ok(), ok()]);
    assert!(
        matches!(run.outcome, IntakeOutcome::Merged { .. }),
        "{:?}",
        run.outcome
    );
    assert_eq!(
        writes(&run.server),
        [
            "PATCH Building",
            "POST factory picked this up as job 001",
            "PATCH Done",
            "POST merged as job 001\nno follow-ups",
        ]
    );
    assert!(run.tracker.calls().is_empty(), "{:?}", run.tracker.calls());
}

#[test]
fn follow_ups_become_backlog_cards() {
    // Claim, pick-up comment, follow-up card, done status, merged comment.
    let run = notion_pass(one_plan_with_follow_ups, vec![ok(), ok(), ok(), ok(), ok()]);
    assert_eq!(
        writes(&run.server)[2..4],
        ["POST SECRET-TITLE other work", "PATCH Done"]
    );
    let page = &run.server.seen()[6];
    assert_eq!(page.url, "/v1/pages");
    let properties = &page.body["properties"];
    assert_eq!(properties["App"], json!({"select": {"name": "rocket"}}));
    assert_eq!(properties["Status"], json!({"status": {"name": "Backlog"}}));
    assert_eq!(properties.get("Priority"), None);
    let body: String = page.body["children"][0]["paragraph"]["rich_text"]
        .as_array()
        .expect("rich text")
        .iter()
        .filter_map(|item| item["text"]["content"].as_str())
        .collect();
    assert!(
        body.contains("SECRET-TITLE other work. More detail."),
        "{body}"
    );
    let footer =
        format!("\n\nLeft over from https://www.notion.so/{PAGE}, filed by factory job 001.");
    assert!(body.ends_with(&footer), "{body}");
    let seen = run.server.seen();
    let last = comment_of(seen.last().expect("a comment"));
    assert!(last.ends_with("1 follow-up added as a new card"), "{last}");
    assert!(!last.contains("SECRET-TITLE"), "{last}");
}

#[test]
fn each_follow_up_becomes_its_own_card() {
    // Claim, pick-up comment, two follow-up cards, done status, merged comment.
    let run = notion_pass(
        one_plan_with_two_follow_ups,
        vec![ok(), ok(), ok(), ok(), ok(), ok()],
    );
    assert_eq!(
        writes(&run.server)[2..],
        [
            "POST SECRET-TITLE other work",
            "POST Second work",
            "PATCH Done",
            "POST merged as job 001\n2 follow-ups added as new cards",
        ]
    );
}

#[test]
fn a_failed_follow_up_still_sets_done() {
    // The first of two cards fails, so the second is not sent.
    let run = notion_pass(
        one_plan_with_two_follow_ups,
        vec![
            ok(),
            ok(),
            Reply::json(503, json!({"code": "service_unavailable"})),
            ok(),
            ok(),
        ],
    );
    assert_eq!(
        writes(&run.server)[2..],
        [
            "POST SECRET-TITLE other work",
            "PATCH Done",
            "POST merged as job 001\nfollow-ups not fully added, see the spec of job 001",
        ]
    );
    let job = run.driver.job("001").expect("job");
    let ledger =
        std::fs::read_to_string(run.driver.job_dir(&job).join("progress.md")).expect("ledger");
    assert!(
        ledger.contains("notion follow-ups for job 001 failed"),
        "{ledger}"
    );
}

#[test]
fn a_card_job_never_writes_to_github() {
    // The follow-up is what the ticket step would file for a job that is not a card.
    let run = notion_pass(one_plan_with_follow_ups, vec![ok(), ok(), ok(), ok(), ok()]);
    tickets_step(&run.driver, "001", false).expect("tickets");
    waiver_tickets_step(&run.driver, "001", false).expect("waiver tickets");
    minor_tickets_step(&run.driver, "001", false).expect("minor tickets");
    for method in ["create", "comment", "close", "edit_labels"] {
        assert_eq!(
            run.tracker.count(method),
            0,
            "{method}: {:?}",
            run.tracker.calls()
        );
    }
}

#[test]
fn a_card_commit_has_no_fixes_line() {
    let run = notion_pass(one_plan, vec![ok(), ok(), ok(), ok()]);
    let repo = git2::Repository::open(&run.main).expect("open");
    let mut walk = repo.revwalk().expect("revwalk");
    walk.push_ref("refs/heads/main").expect("main");
    let merge = walk
        .map(|id| repo.find_commit(id.expect("id")).expect("commit"))
        .find(|commit| commit.message().is_some_and(|m| m.contains("Factory-Job:")))
        .expect("a job commit");
    let message = merge.message().expect("message");
    assert!(message.contains("Factory-Job: 001"), "{message}");
    assert!(!message.contains("Fixes:"), "{message}");
    assert!(!message.contains("Relates to:"), "{message}");
}

#[test]
fn a_later_plan_of_a_card_series_keeps_the_marker() {
    let run = notion_pass(two_plans, vec![ok(), ok(), ok(), ok()]);
    let board = run.driver.store().load().expect("board");
    let cards: Vec<Option<&str>> = board
        .jobs
        .iter()
        .map(|job| job.intake_card.as_deref())
        .collect();
    assert_eq!(cards, [Some(PAGE), Some(PAGE)]);
    assert_eq!(
        writes(&run.server)[3],
        "POST merged as job 001, 002\nno follow-ups"
    );
}

#[test]
fn a_refused_card_starts_no_agent() {
    // Claim, failed status, reason comment.
    let run = try_pass(synced_block(), one_plan, vec![ok(), ok(), ok()]);
    assert!(
        matches!(run.outcome, Ok(IntakeOutcome::Failed { .. })),
        "{:?}",
        run.outcome
    );
    assert_eq!(
        writes(&run.server),
        [
            "PATCH Building",
            "PATCH Needs attention",
            "POST reason: card-unsupported-content\nThe card holds content that the factory does not read.\nDetails are on the factory machine: run factory status.",
        ]
    );
    assert!(run.script.drafter_specs.lock().expect("specs").is_empty());
}

/// Every file under `dir`.
fn files_under(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .expect("read dir")
        .map(|entry| entry.expect("entry").path())
        .flat_map(|path| {
            if path.is_dir() {
                files_under(&path)
            } else {
                vec![path]
            }
        })
        .collect()
}

#[test]
fn the_drafter_spec_holds_no_token() {
    let run = notion_pass(one_plan, vec![ok(), ok(), ok(), ok()]);
    let spec = format!("{:?}", run.script.drafter_specs.lock().expect("specs")[0]);
    assert!(!spec.contains("topsecret"), "{spec}");
    let files = files_under(&run.driver.layout().state_dir);
    assert!(!files.is_empty());
    for file in files {
        let bytes = std::fs::read(&file).expect("read");
        assert!(
            !String::from_utf8_lossy(&bytes).contains("topsecret"),
            "{}",
            file.display()
        );
    }
}

#[test]
fn a_failure_after_the_claim_leaves_the_card_building() {
    let run = try_pass(
        blocks_json("Please."),
        one_plan,
        vec![
            ok(),
            Reply::json(503, json!({"code": "service_unavailable"})),
        ],
    );
    let error = run.outcome.expect_err("the pick-up comment failed");
    assert!(
        error.to_string().contains("cannot comment on the card"),
        "{error}"
    );
    assert_eq!(
        writes(&run.server),
        ["PATCH Building", "POST factory picked this up as job 001",]
    );
}
