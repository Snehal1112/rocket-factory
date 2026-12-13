mod common;

use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::notion::{no_sleep, FakeNotion, Reply, PAGE};
use factory_engine::notion::{NotionClient, NotionError};
use serde_json::json;

static SLEPT: Mutex<Vec<u64>> = Mutex::new(Vec::new());
/// Tests that read SLEPT hold this lock, because tests run side by side.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn note_sleep(d: Duration) {
    SLEPT.lock().expect("lock").push(d.as_secs());
}

fn client(server: &FakeNotion) -> NotionClient {
    NotionClient::with_base(&server.base(), server.secret(), no_sleep)
}

fn comment_status(err: NotionError) -> u16 {
    match err {
        NotionError::Status { status, .. } => status,
        other => panic!("not a status error: {other:?}"),
    }
}

/// Sends a comment past one `limited` reply and returns the waits.
fn waits_after(limited: Reply) -> Vec<u64> {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    SLEPT.lock().expect("lock").clear();
    let server = FakeNotion::start(vec![
        limited,
        Reply::json(200, json!({"object": "comment"})),
    ]);
    let client = NotionClient::with_base(&server.base(), server.secret(), note_sleep);
    client.add_comment(PAGE, "hello").expect("second try works");
    let slept = SLEPT.lock().expect("lock").clone();
    slept
}

/// A server that drops every connection. It returns the address and the number of connections.
fn hang_up_server() -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    let count = Arc::new(AtomicUsize::new(0));
    let counted = count.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            counted.fetch_add(1, Ordering::SeqCst);
            drop(stream);
        }
    });
    (base, count)
}

#[test]
fn a_rate_limited_call_waits_and_retries() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    SLEPT.lock().expect("lock").clear();
    let server = FakeNotion::start(vec![
        Reply::json(429, json!({"code": "rate_limited", "message": "slow"}))
            .header("Retry-After", "7"),
        Reply::json(200, json!({"object": "comment"})),
    ]);
    let client = NotionClient::with_base(&server.base(), server.secret(), note_sleep);
    client
        .add_comment(PAGE, "merged as job 001")
        .expect("second try works");
    assert_eq!(*SLEPT.lock().expect("lock"), [7]);
    let seen = server.seen();
    assert_eq!(seen.len(), 2);
    assert_eq!(
        (seen[0].method.as_str(), seen[0].url.as_str()),
        ("POST", "/v1/comments")
    );
    assert_eq!(
        seen[0].body,
        json!({
            "parent": {"page_id": PAGE},
            "rich_text": [{"text": {"content": "merged as job 001"}}]
        })
    );
    assert_eq!(seen[0].header("notion-version"), Some("2026-03-11"));
    assert_eq!(
        seen[0].header("authorization"),
        Some("Bearer ntn_topsecret")
    );
}

#[test]
fn a_long_retry_after_is_capped() {
    let limited = Reply::json(429, json!({})).header("Retry-After", "86400");
    assert_eq!(waits_after(limited), [60]);
}

#[test]
fn a_missing_retry_after_waits_one_second() {
    assert_eq!(waits_after(Reply::json(429, json!({}))), [1]);
}

#[test]
fn three_limited_replies_end_the_call() {
    let limited = || Reply::json(429, json!({"code": "rate_limited"}));
    let server = FakeNotion::start(vec![limited(), limited(), limited(), limited()]);
    let err = client(&server)
        .add_comment(PAGE, "hello")
        .expect_err("limited");
    assert_eq!(comment_status(err), 429);
    assert_eq!(server.seen().len(), 3);
}

#[test]
fn a_comment_is_not_retried_after_a_server_error() {
    let server = FakeNotion::start(vec![
        Reply::json(503, json!({"code": "service_unavailable"})),
        Reply::json(200, json!({})),
    ]);
    let err = client(&server)
        .add_comment(PAGE, "hello")
        .expect_err("no retry");
    assert_eq!(comment_status(err), 503);
    assert_eq!(server.seen().len(), 1);
}

#[test]
fn a_read_is_retried_after_a_server_error() {
    let server = FakeNotion::start(vec![
        Reply::json(503, json!({})),
        Reply::json(200, json!({"name": "Alice"})),
    ]);
    let name = client(&server).user_name("u1").expect("second try works");
    assert_eq!(name.as_deref(), Some("Alice"));
    let seen = server.seen();
    assert_eq!(seen.len(), 2);
    assert_eq!(
        (seen[1].method.as_str(), seen[1].url.as_str()),
        ("GET", "/v1/users/u1")
    );
}

#[test]
fn a_user_without_a_name_has_none() {
    let server = FakeNotion::start(vec![Reply::json(200, json!({"name": null}))]);
    assert_eq!(client(&server).user_name("u1").expect("reads"), None);
}

#[test]
fn a_dropped_connection_is_retried_for_a_read_only() {
    let server = FakeNotion::start(vec![]);
    let (base, count) = hang_up_server();
    let client = NotionClient::with_base(&base, server.secret(), no_sleep);
    let err = client.user_name("u1").expect_err("no reply");
    assert_eq!(err.to_string(), "cannot reach Notion: connection failed");
    assert_eq!(count.swap(0, Ordering::SeqCst), 3);
    client.add_comment(PAGE, "hello").expect_err("no reply");
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[test]
fn a_redirect_is_not_followed() {
    let second = FakeNotion::start(vec![]);
    let server =
        FakeNotion::start(vec![Reply::json(302, json!({}))
            .header("Location", &format!("{}/v1/comments", second.base()))]);
    let err = client(&server)
        .add_comment(PAGE, "hello")
        .expect_err("redirect");
    assert_eq!(comment_status(err), 302);
    assert!(second.seen().is_empty());
}

#[test]
fn an_error_never_contains_the_token() {
    let long = format!("{}ntn_topsecret", "x".repeat(195));
    for body in [
        json!({"code": "validation_error", "message": "bad token ntn_topsecret"}),
        json!({"code": "validation_error", "message": long}),
        json!({"code": "ntn_topsecret"}),
    ] {
        let server = FakeNotion::start(vec![Reply::json(400, body)]);
        let client = client(&server);
        let err = client.add_comment(PAGE, "hello").expect_err("refused");
        for shown in [format!("{err}"), format!("{err:?}"), format!("{client:?}")] {
            assert!(!shown.contains("ntn_"), "{shown}");
            assert!(!shown.contains("topsecret"), "{shown}");
        }
    }
}

#[test]
fn an_error_has_no_text_from_the_server() {
    for (code, expected) in [
        ("validation_error", "Notion replied 400 validation_error"),
        ("made_up", "Notion replied 400 unknown_code"),
    ] {
        let body = json!({"code": code, "message": "free words"});
        let server = FakeNotion::start(vec![Reply::json(400, body)]);
        let err = client(&server)
            .add_comment(PAGE, "hello")
            .expect_err("refused");
        assert_eq!(err.to_string(), expected);
    }
}

#[test]
fn a_reply_that_is_not_json_is_an_error() {
    let server = FakeNotion::start(vec![Reply::text(200, "<html>")]);
    let err = client(&server).user_name("u1").expect_err("not json");
    assert!(matches!(err, NotionError::Reply(_)), "{err:?}");
    assert_eq!(server.seen().len(), 1);
}

#[test]
fn a_reply_over_the_limit_is_an_error() {
    let big = format!("\"{}\"", "x".repeat(10 * 1024 * 1024));
    let server = FakeNotion::start(vec![Reply::text(200, &big)]);
    let err = client(&server).user_name("u1").expect_err("too long");
    assert_eq!(
        err.to_string(),
        "unexpected reply from Notion: the reply is over 10 MB"
    );
}
