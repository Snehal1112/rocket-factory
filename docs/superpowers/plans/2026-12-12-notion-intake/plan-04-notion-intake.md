# Notion intake 4: the Notion source

> **Spec:** docs/superpowers/specs/2026-12-12-notion-intake-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** A Notion database works as a source of the shared intake pass: trusted ready cards are picked, built and updated, and leftover work becomes new cards.

**Commit:** feat(notion): build ready cards from Notion

**Architecture:** `notion/pick.rs` holds the pure rules: setup problems, order, trust and refusal codes. `notion/source.rs` implements `WorkSource` with those rules and the client. Nothing in this plan is reachable from the command line yet.

**Tech Stack:** Rust, the Notion client, the fake Notion server of the tests.

## Global Constraints

- Run cargo from the repo root with `-j4` and `-p <crate>`; never `--workspace` or `--all`; never set `CARGO_TARGET_DIR`.
- No unwrap in production Rust. Tests use `.expect("...")` and `expect_err`.
- Code comments are short full sentences that end with a period. No emojis.
- Before finishing a task run `cargo fmt -p <crate>` and `cargo clippy -j4 -p <crate> --all-targets -- -D warnings` for each crate touched.
- Comments hold fixed words, job ids, reason codes and counts. Never agent text, never a local path.
- Refusal codes: `card-synced-content`, `card-unreadable`, `card-too-long` (over 60,000 characters).
- The text that was checked is the text that is built.
- A card job never writes to GitHub.
- A follow-up failure never stops the move to the done status.

## File Structure

| File | Responsibility |
|---|---|
| `crates/factory-engine/src/notion/pick.rs` (new) | `setup_problems`, `order_ready`, `is_trusted`, `refusal_of` |
| `crates/factory-engine/src/notion/source.rs` (new) | `NotionSource` |
| `crates/factory-engine/src/notion/mod.rs`, `crates/factory-engine/src/lib.rs` | re-exports |
| `crates/factory-engine/tests/notion_source.rs` (new) | source and full pass tests |

## Review Focus

1. An untrusted person edits the card between the check and the read. The card must wait. Pinned by `a_card_edited_during_the_read_is_skipped`.
2. Notion's filter also matches a status group called Ready. Pinned by `a_status_group_match_is_not_ready`.
3. A synced block hides inside a long page, in either tag spelling. Pinned by `a_synced_reference_is_refused_with_its_code`.
4. The first trusted card changes during its read while a second one is fine. The pass takes the second. Pinned by `a_changed_card_does_not_block_the_next_one`.
5. A renamed status option in Notion must stop the pass before a card is claimed, not after the merge. Pinned by `a_missing_status_option_fails_before_the_claim`.

---

### Task 1: The picking rules

**Files:**
- Create: `crates/factory-engine/src/notion/pick.rs` (with its unit tests)
- Modify: `crates/factory-engine/src/notion/mod.rs`

**Interfaces:**
- Consumes: `Schema`, `Page`, `PageText`, `OptionKind`, the `notion_*` fields of `Config`, `normalize_notion_id`.
- Produces:
  - `pub fn setup_problems(schema: &Schema, cfg: &Config) -> Vec<String>`, empty when the database fits.
  - `pub fn order_ready(pages: Vec<Page>, cfg: &Config) -> Vec<Page>`: drops a page that is in the trash or whose status or app is not an exact match, then sorts by priority rank, `created_time`, `id`.
  - `pub fn is_trusted(editor: &str, cfg: &Config) -> bool`
  - `pub fn refusal_of(text: &PageText) -> Option<&'static str>`
- These are pure rules used behind the `WorkSource` port.

- [ ] **Step 1: Read** `pick_next` in `intake.rs`, `notion/types.rs`, and section 4 of the spec.

- [ ] **Step 2: Write the failing tests** in `pick.rs`, with a `page(id_end, created, priority)` helper that gives a ready `rocket` page and a `cfg()` helper with `notion_app = "rocket"` and one trusted id.

```rust
#[test]
fn pick_orders_by_priority_then_age() {
    let pages = vec![
        page("01", "2026-12-01T00:00:00.000Z", None),
        page("02", "2026-12-03T00:00:00.000Z", Some("P1")),
        page("03", "2026-12-02T00:00:00.000Z", Some("P1")),
        page("04", "2026-12-04T00:00:00.000Z", Some("P0")),
        page("05", "2026-11-01T00:00:00.000Z", Some("Later")),
    ];
    let ends: Vec<String> = order_ready(pages, &cfg())
        .iter()
        .map(|p| p.id[30..].to_string())
        .collect();
    assert_eq!(ends, ["04", "03", "02", "05", "01"]);
}

#[test]
fn a_synced_reference_is_refused_with_its_code() {
    for tag in ["<synced_block_reference url=\"u\">", "<synced-block-reference url=\"u\">", "<SYNCED_BLOCK_REFERENCE url=\"u\">"] {
        let text = PageText { markdown: format!("Intro\n\n\t{tag}\nhidden"), complete: true };
        assert_eq!(refusal_of(&text), Some("card-synced-content"), "{tag}");
    }
    let own = PageText { markdown: "<synced_block url=\"u\">mine</synced_block>".to_string(), complete: true };
    assert_eq!(refusal_of(&own), None);
}
```

| Test | Assertions |
|---|---|
| `a_status_group_match_is_not_ready` | a page with status `Ready for review` and one with app `Rocket` are dropped |
| `a_trashed_card_is_skipped` | `in_trash = true` is dropped |
| `an_empty_priority_property_turns_priorities_off` | with `notion_priority_property = ""` the order is by age only |
| `trust_ignores_dashes_and_case` | a trusted id written with dashes and capitals matches the plain id; another id does not; an empty list matches nobody |
| `an_unreadable_card_is_refused_with_its_code` | `complete = false` gives `card-unreadable` |
| `a_long_card_is_refused_with_its_code` | 60,000 characters of `é` give `None`, 60,001 give `card-too-long` |
| `setup_problems_name_what_is_missing` | one line each, naming the property or option, for: no `App` property, `Status` of kind `None`, no `Backlog` option, no `rocket` option, no `Priority` property; a complete schema gives an empty list, with `Status` as a select or a status |

- [ ] **Step 3: Run them to see them fail**

Run: `cargo test -j4 -p factory-engine --lib notion::pick`
Expected: FAIL to compile, `cannot find function 'order_ready' in this scope`.

- [ ] **Step 4: Implement** the four functions. `refusal_of` checks synced content first, then `complete`, then the length in characters. `App` must be a select; `Priority` must be a select when its name is not empty, and its options are not checked.

- [ ] **Step 5: Run them to see them pass**

Run: `cargo test -j4 -p factory-engine --lib notion::pick`
Expected: PASS, 9 passed.

---

### Task 2: Picking and updating cards

**Files:**
- Create: `crates/factory-engine/src/notion/source.rs`, `crates/factory-engine/tests/notion_source.rs`
- Modify: `crates/factory-engine/src/notion/mod.rs`, `crates/factory-engine/src/lib.rs`

**Interfaces:**
- Consumes: `WorkSource`, `WorkItem`, `WorkKey::card`, the picking rules, every `NotionClient` call, `follow_ups`, `Driver::{job, job_dir, ledger}`, `fit_body` in `tickets.rs`.
- Produces: `pub struct NotionSource<'a> { cfg: &'a Config, client: &'a NotionClient }` with `pub fn new(cfg: &'a Config, client: &'a NotionClient) -> NotionSource<'a>`, implementing the `WorkSource` port.

- [ ] **Step 1: Read** `GithubSource` in `intake.rs`, `followups.rs`, `fit_body` in `tickets.rs`, and section 5 and 6 of the spec.

- [ ] **Step 2: Write the failing tests** in `tests/notion_source.rs`. Use `schema_json`, `text_json`, `page_json` and the constants of `tests/common/notion.rs`. The helper `cfg()` gives a config with `intake = true`, the Notion source, `SOURCE`, `rocket` and `EDITOR` as the trusted id.

```rust
#[test]
fn a_trusted_ready_card_is_picked_with_its_text() {
    let card = page_json(PAGE, "Add a button", "Ready", "rocket", EDITOR);
    let server = FakeNotion::start(vec![
        Reply::json(200, schema_json()),
        Reply::json(200, json!({"results": [card], "has_more": false, "next_cursor": null})),
        Reply::json(200, text_json("Please.")),
        Reply::json(200, card.clone()),
    ]);
    let client = NotionClient::with_base(&server.base(), server.secret(), no_sleep);
    let cfg = cfg();
    let item = NotionSource::new(&cfg, &client).pick().expect("pick").expect("a card");
    assert_eq!(item.key, WorkKey::card(PAGE).expect("id"));
    assert_eq!((item.title.as_str(), item.body.as_str()), ("Add a button", "Please."));
    assert_eq!(item.refusal, None);
    assert!(server.seen().iter().all(|s| s.method != "PATCH"), "a pick changes nothing");
}
```

| Test | Assertions |
|---|---|
| `an_untrusted_last_editor_is_skipped` | editor is another id: `None`, and no markdown was read |
| `a_card_edited_during_the_read_is_skipped` | the second page read differs; one case each for title, status, app, editor and `last_edited_time`; each gives `None` |
| `a_changed_card_does_not_block_the_next_one` | two cards, the first changes during its read: the second is picked |
| `a_missing_status_option_fails_before_the_claim` | the schema has no `Done`: an error that names `Done`, 1 request |
| `a_refused_card_carries_its_code` | markdown with a synced reference: `refusal == Some("card-synced-content")` and an empty `body` |
| `claim_sets_the_running_status` | one `PATCH` with `{"properties": {"Status": {"status": {"name": "Building"}}}}` |
| `a_select_status_is_written_as_a_select` | the schema has `Status` as a select: the body uses `select` |
| `picked_up_comments_the_job_ids` | comment `factory picked this up as job 001, 002` |
| `a_failed_card_comment_has_no_path_or_agent_text` | `failed(item, "build-failed", Some("002"), Path::new("/home/x/draft"))`: status `Needs attention` and comment `reason: build-failed\njob: 002`; without a job the comment is `reason: draft-refused` |

- [ ] **Step 3: Run them to see them fail**

Run: `cargo test -j4 -p factory-engine --test notion_source`
Expected: FAIL to compile, `cannot find type 'NotionSource'`.

- [ ] **Step 4: Implement.** `pick` reads the schema, stops on any setup problem with `intake: the Notion database does not fit the settings: <problems joined by "; ">`, queries, orders, and for each trusted card reads the text and then the page again. A skipped card logs `intake.skip` with `item` and `actor`. `claim` needs the status kind, so read it from the schema kept by `pick` in a `RefCell<Option<Schema>>`, and read the schema again when it is empty. `merged` does this in order: create the follow-up cards, set the done status, comment. The follow-ups come from the `spec.md` in the folder of the last job. Each new card has the app, the backlog status and the body `fit_body(&item.body, "\n\nLeft over from <card url>, filed by factory job <id>.")`, where the url is `https://www.notion.so/<32 hex>`. Stop at the first failure, log `step.error` with step `notion_follow_ups` and write a ledger ruling. The comment is `merged as job <ids>\n` and `no follow-ups`, `1 follow-up added as a new card`, `<n> follow-ups added as new cards` or `follow-ups not fully added, see the spec of job <last>`. Map a client error to `EngineError::Msg("intake: <what>: <error>")`.

- [ ] **Step 5: Run them to see them pass**

Run: `cargo test -j4 -p factory-engine --test notion_source`
Expected: PASS, 10 passed.

---

### Task 3: A full pass from card to merge

**Files:**
- Modify: `crates/factory-engine/tests/common/mod.rs` (move `Script`, `IntakeRunner` and the draft writers there from `tests/intake.rs`, unchanged)
- Modify: `crates/factory-engine/tests/intake.rs`, `crates/factory-engine/tests/notion_source.rs`
- Modify: `crates/factory-engine/src/notion/source.rs` where a test shows a gap

**Interfaces:**
- Consumes: `run_intake(driver, &dyn WorkSource, dry_run)`, `NotionSource`, `SeriesFixture`, `FakeTracker`.
- Produces: `common::intake::{Script, IntakeRunner, one_plan, two_plans, one_plan_with_follow_ups, two_plans_with_follow_ups}` for tests. The logic under test sits behind the `WorkSource` port.

- [ ] **Step 1: Read** `setup_inner` in `tests/intake.rs` and `SeriesFixture::build`.

- [ ] **Step 2: Write the tests** in `tests/notion_source.rs`. `notion_pass(draft, extra_replies)` builds the driver with a `FakeTracker`, queues the four picking replies and then `extra_replies`, and runs one pass. It returns the outcome, the server, the tracker, the driver and the script.

```rust
#[test]
fn a_merged_card_is_done_with_fixed_comments() {
    let ok = || Reply::json(200, json!({"object": "page"}));
    // Claim, pick-up comment, done status, merged comment.
    let run = notion_pass(one_plan, vec![ok(), ok(), ok(), ok()]);
    assert!(matches!(run.outcome, IntakeOutcome::Merged { .. }), "{:?}", run.outcome);
    let writes: Vec<String> = run.server.seen()[4..]
        .iter()
        .map(|s| format!("{} {}", s.method, short_body(s)))
        .collect();
    assert_eq!(writes, [
        "PATCH Building",
        "POST factory picked this up as job 001",
        "PATCH Done",
        "POST merged as job 001\nno follow-ups",
    ]);
    assert!(run.tracker.calls().is_empty(), "{:?}", run.tracker.calls());
}
```

`short_body` returns the status name of a `PATCH` and the comment text or card title of a `POST`.

| Test | Assertions |
|---|---|
| `follow_ups_become_backlog_cards` | `one_plan_with_follow_ups`: one `POST /v1/pages` before `PATCH Done`, with app `rocket`, status `Backlog`, no `Priority`, title `SECRET-TITLE other work` and a markdown body that ends with `filed by factory job 001.`; the last comment ends with `1 follow-up added as a new card` and has no `SECRET-TITLE` |
| `a_failed_follow_up_still_sets_done` | the page reply is 503: `PATCH Done` is sent, the comment ends with `follow-ups not fully added, see the spec of job 001`, and the job's ledger names the failure |
| `a_card_job_never_writes_to_github` | after the pass, `tickets_step`, `waiver_tickets_step` and `minor_tickets_step` leave `tracker.calls()` without `create`, `comment`, `close` or `edit_labels` |
| `a_card_commit_has_no_fixes_line` | the merge commit message on `main` has `Factory-Job: 001` and neither `Fixes:` nor `Relates to:` |
| `a_later_plan_of_a_card_series_keeps_the_marker` | `two_plans`: both jobs have `intake_card`, and the comment names `001, 002` |
| `a_refused_card_starts_no_agent` | synced content: `PATCH Building`, `PATCH Needs attention`, comment `reason: card-synced-content`, no drafter run |
| `the_drafter_spec_holds_no_token` | `format!("{:?}", drafter_specs[0])` has no `topsecret`, and no file under the state folder contains it |
| `a_failure_after_the_claim_leaves_the_card_building` | the pick-up comment gets 503: the pass is an error and no later `PATCH` was sent |

- [ ] **Step 3: Run them**

Run: `cargo test -j4 -p factory-engine --test notion_source`
Expected: FAIL to compile first, `cannot find function 'notion_pass' in this scope`. Add the helper. A test that then fails shows a gap in `source.rs`. Fix the source, not the assertion.

- [ ] **Step 4: Run the whole crate**

Run: `cargo test -j4 -p factory-engine`
Expected: PASS, 0 failed, with no changed assertion in `tests/intake.rs`.

Next plan: docs/superpowers/plans/2026-12-12-notion-intake/plan-05-notion-intake.md
