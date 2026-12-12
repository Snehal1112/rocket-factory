# Notion intake 3: the Notion client

> **Spec:** docs/superpowers/specs/2026-12-12-notion-intake-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** The engine can read and update a Notion database through a small client that never leaks its token and never posts twice.

**Commit:** feat(notion): add the Notion client

**Architecture:** `notion/client.rs` owns the HTTP rules: address, headers, limits and retries. `notion/types.rs` turns Notion JSON into small structs. The tests talk to a local `tiny_http` server. This is the only plan that adds a dependency, so it can stop for approval on `Cargo.toml` and `Cargo.lock`.

**Tech Stack:** Rust, `ureq` 3 (blocking, rustls, json), `serde_json`, `tiny_http` 0.12 for tests.

## Global Constraints

- Run cargo from the repo root with `-j4` and `-p <crate>`; never `--workspace` or `--all`; never set `CARGO_TARGET_DIR`.
- No unwrap in production Rust. Tests use `.expect("...")` and `expect_err`.
- Code comments are short full sentences that end with a period. No emojis.
- Before finishing a task run `cargo fmt -p <crate>` and `cargo clippy -j4 -p <crate> --all-targets -- -D warnings` for each crate touched.
- The address is `https://api.notion.com`. No setting or variable changes it. Every request sends `Notion-Version: 2026-03-11`.
- Redirects off, 30 seconds in total per request, at most 10 MB per reply, at most 3 tries.
- A 429 is retried for every call after `Retry-After`: 1 second when absent, 60 at most. A 5xx or a connection error is retried only for reads and status updates, never for a comment or a new page.
- No error, log line or `Debug` output contains the token.
- The module is `pub`, so its items are not reported as unused before the source uses them.

## File Structure

| File | Responsibility |
|---|---|
| `Cargo.toml`, `Cargo.lock`, `crates/factory-engine/Cargo.toml`, `crates/factory-cli/Cargo.toml` | `ureq`, and `tiny_http` as a dev dependency of both crates |
| `crates/factory-engine/src/notion/mod.rs` (new) | module and re-exports |
| `crates/factory-engine/src/notion/client.rs` (new) | requests, retries, errors, calls |
| `crates/factory-engine/src/notion/types.rs` (new) | `Page`, `PageText`, `Schema`, parsing |
| `crates/factory-engine/tests/common/notion.rs` (new) | the fake server |
| `crates/factory-engine/tests/notion_client.rs` (new) | client tests |

## Review Focus

1. Notion saves a comment and then replies 503. A retry would post it twice. Pinned by `a_comment_is_not_retried_after_a_server_error`.
2. A server message that echoes the token must not reach a log. Pinned by `an_error_never_contains_the_token`.
3. `Retry-After: 86400` must not hang the factory for a day. Pinned by `a_long_retry_after_is_capped`.
4. A reply that repeats the same cursor must not loop forever. Pinned by `a_repeated_cursor_ends_the_query`.
5. A card with an empty select or a property of an unknown type must still parse. Pinned by `a_page_with_empty_and_unknown_properties_parses`.

---

### Task 1: Requests, retries and errors

**Files:**
- Modify: `Cargo.toml`, `Cargo.lock`, `crates/factory-engine/Cargo.toml`, `crates/factory-cli/Cargo.toml`, `crates/factory-engine/src/lib.rs`
- Create: `crates/factory-engine/src/notion/mod.rs`, `crates/factory-engine/src/notion/client.rs`
- Create: `crates/factory-engine/tests/common/notion.rs`, `crates/factory-engine/tests/notion_client.rs`

**Interfaces:**
- Consumes: `factory_agent::Secret` with `expose()`.
- Produces:

```rust
#[derive(Debug, thiserror::Error)]
pub enum NotionError {
    #[error("Notion replied {status} {code}: {message}")]
    Status { status: u16, code: String, message: String },
    #[error("cannot reach Notion: {0}")]
    Transport(String),
    #[error("unexpected reply from Notion: {0}")]
    Reply(String),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repeat { Safe, OnlyWhenLimited }
#[derive(Clone)]
pub struct NotionClient { /* agent, base, token, sleep */ }
impl NotionClient {
    pub fn new(token: Secret) -> NotionClient;
    /// Tests only: another address and a fake sleep.
    #[doc(hidden)]
    pub fn with_base(base: &str, token: Secret, sleep: fn(Duration)) -> NotionClient;
    pub(crate) fn get(&self, path: &str) -> Result<Value, NotionError>;
    pub(crate) fn send(&self, method: Method, path: &str, body: &Value, repeat: Repeat) -> Result<Value, NotionError>;
}
```

  `Method` is a private-to-crate enum `Post | Patch`. `NotionClient` gets a hand-written `Debug` that prints only the address. A public call is needed to drive it from tests, so this task also adds `pub fn add_comment(&self, page_id: &str, text: &str) -> Result<(), NotionError>` (`OnlyWhenLimited`) and `pub fn user_name(&self, user_id: &str) -> Result<Option<String>, NotionError>` (`GET /v1/users/<id>`).
- The port for this logic is `WorkSource`; the client is its concrete transport, as `gh` is for `Tracker`.

- [ ] **Step 1: Read** `crates/factory-engine/src/tracker.rs` (`GhTracker`) for the error style, `crates/factory-supervisor/Cargo.toml` for the `tiny_http` entry, and the `ureq` 3 docs for `Config::builder`, `http_status_as_error(false)`, `max_redirects(0)`, `timeout_global`, `https_only` and `Body::with_config().limit()`.

- [ ] **Step 2: Add the dependencies.** Workspace: `ureq = { version = "3", features = ["json"] }`. Engine: `ureq.workspace = true`, and `tiny_http.workspace = true` under `[dev-dependencies]` of the engine and of `factory-cli`, whose later command tests load the same fake server. Run `cargo check -j4 -p factory-engine` and `cargo check -j4 -p factory-cli` and expect success. If the registry cannot be reached, report the task as blocked and change nothing else.

- [ ] **Step 3: Write the fake server** in `tests/common/notion.rs`, declared as `pub mod notion;` in `tests/common/mod.rs`, with `#![allow(dead_code)]` at its top because each test binary uses a part of it: `FakeNotion::start(replies: Vec<Reply>)` listens on `127.0.0.1:0`, answers the requests in order, records `Seen { method, url, body: Value, headers: Vec<(String, String)> }`, replies 500 with code `no_reply_left` when the list is empty, and stops on drop. `Reply::json(status, value)` and `.header(name, value)`. Helpers: `base()`, `seen()`, `secret()`, which writes `ntn_topsecret` to a mode 600 file and reads it with `read_secret_file`, and `no_sleep(_: Duration)`. Public constants: `PAGE = "d9824bdc84454327be8b5b47500af6ce"`, `OTHER = "e9824bdc84454327be8b5b47500af6cf"`, `SOURCE = "a9824bdc84454327be8b5b47500af6c0"`, `EDITOR = "6794760a1f1545cd9c650dfe42f5135a"`, `STRANGER = "7794760a1f1545cd9c650dfe42f5135b"`.

- [ ] **Step 4: Write the failing tests** in `tests/notion_client.rs`:

```rust
static SLEPT: Mutex<Vec<u64>> = Mutex::new(Vec::new());
/// Tests that read SLEPT hold this lock, because tests run side by side.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
fn note_sleep(d: Duration) {
    SLEPT.lock().expect("lock").push(d.as_secs());
}

#[test]
fn a_rate_limited_call_waits_and_retries() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    SLEPT.lock().expect("lock").clear();
    let server = FakeNotion::start(vec![
        Reply::json(429, json!({"code": "rate_limited", "message": "slow"})).header("Retry-After", "7"),
        Reply::json(200, json!({"object": "comment"})),
    ]);
    let client = NotionClient::with_base(&server.base(), server.secret(), note_sleep);
    client.add_comment(PAGE, "merged as job 001").expect("second try works");
    assert_eq!(*SLEPT.lock().expect("lock"), [7]);
    let seen = server.seen();
    assert_eq!(seen.len(), 2);
    assert_eq!((seen[0].method.as_str(), seen[0].url.as_str()), ("POST", "/v1/comments"));
    assert_eq!(seen[0].body, json!({
        "parent": {"page_id": PAGE},
        "rich_text": [{"text": {"content": "merged as job 001"}}]
    }));
    assert_eq!(seen[0].header("notion-version"), Some("2026-03-11"));
    assert_eq!(seen[0].header("authorization"), Some("Bearer ntn_topsecret"));
}
```

| Test | Replies | Assertions |
|---|---|---|
| `a_long_retry_after_is_capped` | 429 with `Retry-After: 86400`, then 200 | slept `[60]` |
| `a_missing_retry_after_waits_one_second` | 429, then 200 | slept `[1]` |
| `three_limited_replies_end_the_call` | four 429 | `NotionError::Status` with 429, 3 requests |
| `a_comment_is_not_retried_after_a_server_error` | 503, 200 | error with 503, 1 request |
| `a_read_is_retried_after_a_server_error` | 503, then 200 `{"name": "Alice"}` to `user_name` | `Some("Alice")`, 2 requests |
| `a_redirect_is_not_followed` | 302 with `Location` to a second server | error with 302, the second server saw nothing |
| `an_error_never_contains_the_token` | 400 with message `bad token ntn_topsecret` | neither `{err}`, `{err:?}` nor `{client:?}` contains `topsecret` |
| `a_reply_that_is_not_json_is_an_error` | 200 with body `<html>` | `NotionError::Reply` |

- [ ] **Step 5: Run them to see them fail**

Run: `cargo test -j4 -p factory-engine --test notion_client`
Expected: FAIL to compile, `could not find 'notion' in 'factory_engine'`.

- [ ] **Step 6: Implement.** `new` turns `https_only` on, `with_base` does not. An error message is cut to 200 characters and any copy of the token in it becomes `[redacted]`. `Transport` uses the error's text without the request. Wait 1 second between tries after a 5xx or a connection error. Read the body with a 10 MB limit, and treat a longer one as `Reply`.

- [ ] **Step 7: Run them to see them pass**

Run: `cargo test -j4 -p factory-engine --test notion_client`
Expected: PASS, 9 passed.

---

### Task 2: The Notion calls

**Files:**
- Create: `crates/factory-engine/src/notion/types.rs`
- Modify: `crates/factory-engine/src/notion/mod.rs`, `crates/factory-engine/src/notion/client.rs`
- Test: `crates/factory-engine/tests/notion_client.rs`

**Interfaces:**
- Consumes: `NotionClient::{get, send}`, `Repeat`, `FakeNotion`, `normalize_notion_id`.
- Produces:

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionKind { Select, Status }                       // as_str(): "select", "status"
#[derive(Debug, Clone, PartialEq)]
pub struct PropertyInfo { pub kind: Option<OptionKind>, pub options: Vec<String> } // None for every other type
#[derive(Debug, Clone, PartialEq)]
pub struct Schema { pub title_property: String, pub properties: BTreeMap<String, PropertyInfo> }
#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    pub id: String,                                          // normalized
    pub url: String,
    pub title: String,
    pub created_time: String,
    pub last_edited_time: String,
    pub last_edited_by: String,                              // normalized user id
    pub in_trash: bool,
    pub choices: BTreeMap<String, String>,                   // property name to chosen option, select and status only
}
#[derive(Debug, Clone, PartialEq)]
pub struct PageText { pub markdown: String, pub complete: bool }
pub struct Choice<'a> { pub property: &'a str, pub kind: OptionKind, pub value: &'a str }
pub struct NewPage<'a> { pub title_property: &'a str, pub title: &'a str, pub choices: &'a [Choice<'a>], pub markdown: &'a str }
impl NotionClient {
    pub fn schema(&self, data_source: &str) -> Result<Schema, NotionError>;
    pub fn query(&self, data_source: &str, all_of: &[Choice<'_>]) -> Result<Vec<Page>, NotionError>;
    pub fn page(&self, id: &str) -> Result<Page, NotionError>;
    pub fn page_text(&self, id: &str) -> Result<PageText, NotionError>;
    pub fn set_choice(&self, page: &str, choice: &Choice<'_>) -> Result<(), NotionError>;
    pub fn create_page(&self, data_source: &str, page: &NewPage<'_>) -> Result<(), NotionError>;
}
```

- [ ] **Step 1: Read** `client.rs` and `tests/common/notion.rs`.

- [ ] **Step 2: Write the failing tests.** Add `page_json(id, title, status, app, editor)` to `tests/common/notion.rs`. It returns a full page object with the properties `Name` (title), `Status` (status), `App` (select) and `Priority` (select, null), `created_time` and `last_edited_time` `2026-12-01T10:00:00.000Z`, and `url` `https://www.notion.so/<id>`. Add `schema_json()`: a data source with `Name` (title), `Status` (status: Backlog, Ready, Building, Done, Needs attention), `App` (select: rocket, rocketvault) and `Priority` (select: P0, P1, P2). Add `text_json(markdown)`: a complete `page_markdown` reply.

```rust
#[test]
fn a_query_follows_the_cursor() {
    let one = page_json(PAGE, "One", "Ready", "rocket", EDITOR);
    let two = page_json(OTHER, "Two", "Ready", "rocket", EDITOR);
    let server = FakeNotion::start(vec![
        Reply::json(200, json!({"results": [one], "has_more": true, "next_cursor": "c1"})),
        Reply::json(200, json!({"results": [two], "has_more": false, "next_cursor": null})),
    ]);
    let client = NotionClient::with_base(&server.base(), server.secret(), no_sleep);
    let ready = Choice { property: "Status", kind: OptionKind::Status, value: "Ready" };
    let app = Choice { property: "App", kind: OptionKind::Select, value: "rocket" };
    let pages = client.query(SOURCE, &[ready, app]).expect("query");
    assert_eq!(pages.iter().map(|p| p.title.as_str()).collect::<Vec<_>>(), ["One", "Two"]);
    assert_eq!(pages[0].choices.get("App").map(String::as_str), Some("rocket"));
    let seen = server.seen();
    assert_eq!(seen[0].url, format!("/v1/data_sources/{SOURCE}/query"));
    assert_eq!(seen[0].body["filter"], json!({"and": [
        {"property": "Status", "status": {"equals": "Ready"}},
        {"property": "App", "select": {"equals": "rocket"}}
    ]}));
    assert_eq!(seen[0].body["page_size"], json!(100));
    assert_eq!(seen[1].body["start_cursor"], json!("c1"));
}
```

| Test | Assertions |
|---|---|
| `a_repeated_cursor_ends_the_query` | two replies with the same `next_cursor` give `NotionError::Reply`, 2 requests |
| `a_page_with_empty_and_unknown_properties_parses` | `Priority` null and a `rollup` property are left out of `choices` |
| `a_page_without_an_editor_is_an_error` | no `last_edited_by` gives `NotionError::Reply` |
| `the_schema_names_the_title_and_the_options` | `title_property == "Name"`, `Status` has kind `Status` and its options in order, a `people` property has kind `None` |
| `page_text_asks_for_version_2` | url `/v1/pages/<id>/markdown?markdown_version=v2`; `complete` is true |
| `a_truncated_page_is_not_complete` | `complete` is false for `truncated: true`, and for a non-empty `unknown_block_ids` |
| `set_choice_patches_one_property` | `PATCH /v1/pages/<id>` with `{"properties": {"Status": {"status": {"name": "Done"}}}}`; a 503 first is retried |
| `create_page_sends_parent_choices_and_markdown` | body has `parent == {"type": "data_source_id", "data_source_id": SOURCE}`, the title, the choices, `markdown`, `markdown_version == "v2"`; a 503 is not retried |
| `an_id_that_is_not_an_id_is_never_sent` | `page("../users/me")` gives `NotionError::Reply` and the server saw nothing |

- [ ] **Step 3: Run them to see them fail**

Run: `cargo test -j4 -p factory-engine --test notion_client`
Expected: FAIL to compile, `cannot find type 'Choice'`.

- [ ] **Step 4: Implement.** Every id goes through `normalize_notion_id` before it is put in a path. The title joins the `plain_text` of its parts. Missing fields that the structs need give `NotionError::Reply` with the field's name, never a default.

- [ ] **Step 5: Run them to see them pass**

Run: `cargo test -j4 -p factory-engine`
Expected: PASS, 0 failed.

Next plan: docs/superpowers/plans/2026-12-12-notion-intake/plan-04-notion-intake.md
