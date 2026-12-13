# Notion as a work source

## Goal

Let any registered project take its features and tasks from a shared Notion database, so people hand work to the factory where they already plan it. The factory drafts, builds, reviews and merges one ready card at a time and keeps the card up to date.

## Overview

Today unattended work can only come from labelled GitHub issues. A team that plans in Notion must copy every task into an issue or start each job from the terminal. This adds Notion as a second source for the existing issue queue (called intake in the code). The drafting, spec review, build, merge and budget rules stay the same for both sources.

## Current state

| Part | Today |
|---|---|
| Polling | `factoryd` queues one intake request per project every `intake_poll_minutes`, only for an idle project (`crates/factory-supervisor/src/supervisor.rs:675`) |
| Pass | `run_intake` picks, claims, drafts, builds and settles one issue (`crates/factory-engine/src/intake.rs:274`) |
| Trust | `pick_next` needs a trusted labeller and no edit at or after the label time (`crates/factory-engine/src/intake.rs:179`) |
| Drafter | Reads an export of the base branch, writes only the draft folder, has no shell and no network (`draft_spec`, `crates/factory-engine/src/intake.rs:107`) |
| Follow-ups | `file_follow_ups` creates GitHub issues through `Tracker` (`crates/factory-engine/src/tickets.rs`) |
| Job marker | `Job.intake_issue: Option<u32>` (`crates/factory-core/src/board.rs:173`) switches off the other GitHub steps (`tracker_for` in `compat.rs`, `minors.rs`, `tickets.rs`) |
| Result line | `classify` reads the last output line, such as `merged #7 ...` or `failed #7: ...` (`crates/factory-supervisor/src/supervisor.rs`) |
| Secrets | `read_key_file` accepts one line from a file that only its owner can read (`crates/factory-agent/src/claude.rs`) |

Gaps: every step names a `u32` issue number, `Tracker` is shaped like GitHub (labels, label events), the workspace has no HTTP client, and nothing can read or write Notion.

Notion facts this design rests on, from its API reference, version `2026-03-11`:

- A page has `last_edited_by` and `last_edited_time`. It has no history of who set a property.
- `GET /v1/blocks/{id}/children` returns a page's content as typed blocks, one level at a time. A block the API cannot describe has the type `unsupported`.
- A rich text item has a `type`. Only `text` items hold words typed on the page. The `plain_text` of a page mention is the title of another page.
- The Markdown endpoint puts mention labels into the text without escaping them, so a crafted page title can look like card text. This design does not use it.
- A status filter with `equals` also matches a status group of that name, so the value must be checked again on the result.
- A synced block reference shows content that lives on another page. The reference does not say that an edit there changes `last_edited_by` of the card.
- A 429 reply carries `Retry-After`.

## Non-goals

- The factory gives no agent the token or a way to call Notion, and the drafter has no shell and no network. This is not a wall around the builder. It runs as the same user, can read files outside the worktree and runs test code it wrote, so it could read the token file and use the network.
- This design does not confine the builder. The same gap exists today for `api_key_file`, and GitHub issue 93 tracks it. Section 9 says what a user does to limit the damage.
- GitHub intake does not change its behaviour.
- The factory does not push or deploy. `Done` means merged into the local base branch, as today.

## Design

```
factoryd (timer) -> factory --project p intake --once
   intake_source = "github" -> GithubSource --+
   intake_source = "notion" -> NotionSource --+-> pick -> claim -> draft -> build -> settle
                                                  (one shared pass)

card:  Ready -> Building -> Done
                        \-> Needs attention
leftover work: new card, status Backlog
```

### 1. The source port

New file `crates/factory-engine/src/work_source.rs`:

```rust
pub enum WorkKey { Issue(u32), Card(String) }   // Card holds the page id, 32 lowercase hex characters.
pub struct WorkItem {
    pub key: WorkKey,
    pub title: String,
    pub body: String,
    pub refusal: Option<&'static str>,          // A reason code: claim the item, then fail it without drafting.
}
pub trait WorkSource {
    fn pick(&self) -> Result<Option<WorkItem>, EngineError>;
    fn claim(&self, item: &WorkItem) -> Result<(), EngineError>;
    fn picked_up(&self, item: &WorkItem, jobs: &[String]) -> Result<(), EngineError>;
    fn merged(&self, driver: &Driver, item: &WorkItem, jobs: &[String]) -> Result<(), EngineError>;
    fn failed(&self, item: &WorkItem, code: &str, job: Option<&str>, draft: &Path) -> Result<(), EngineError>;
}
```

| `WorkKey` | `slug()` | `dir_name()` | `label()` |
|---|---|---|---|
| `Issue(7)` | `issue-7` | `7` | `#7` |
| `Card(id)` | `card-<last 12 hex>` | `card-<32 hex>` | `card <last 12 hex>` |

`run_intake(driver, source: &dyn WorkSource, dry_run)` holds the shared pass. The GitHub label, comment, follow-up and close calls move unchanged into `GithubSource`, in `intake.rs`, the only file besides `compat.rs` that may use the raw tracker. `IntakeOutcome` carries `item: WorkKey` in place of `issue: u32`.

The drafter prompt says `GitHub issue #7` or `Notion card <last 12 hex>`. For a card it adds that the card takes the place of the issue in the agent rules. The quoting, the random marker and the "untrusted data" text apply to both. The preset agent files do not change, so no project needs a preset refresh.

### 2. Settings

New keys in `project.toml`. The repo override file cannot set them, because it may only set `risk_paths` and `checks` (`crates/factory-core/src/resolve.rs`).

| Key | Default | Meaning |
|---|---|---|
| `intake_source` | `"github"` | `"github"` or `"notion"`. A project uses one, never both. |
| `notion_token_file` | unset | File with the Notion token: one line, mode 600, absolute or `~/`. |
| `notion_data_source` | unset | Id of the database's data source, with or without dashes. |
| `notion_app` | unset | The App value this project answers to. |
| `notion_trusted` | `[]` | Notion user ids whose last edit makes a ready card eligible. |
| `notion_app_property` | `"App"` | Name of a select property. |
| `notion_status_property` | `"Status"` | Name of a status or select property. |
| `notion_priority_property` | `"Priority"` | Name of a select property. Empty turns priorities off. |
| `notion_priorities` | `["P0", "P1", "P2"]` | Highest first. A card with another value or none is last. |
| `notion_status_ready` | `"Ready"` | The factory may take the card. |
| `notion_status_running` | `"Building"` | The factory is working on it. |
| `notion_status_done` | `"Done"` | Merged. |
| `notion_status_failed` | `"Needs attention"` | The factory gave up. |
| `notion_status_backlog` | `"Backlog"` | Status of a new leftover card. |

With `intake = true` and `intake_source = "notion"`, the token file, data source, app and a non-empty trusted list are required. A missing one is a config error. Ids must be 32 hex characters after the dashes are removed. Names must not be blank, and the five statuses must differ, ignoring case. `intake`, `intake_poll_minutes`, `intake_model` and `intake_budget_weighted` apply to both sources. `intake_label`, `priority_labels` and `intake_trusted` apply to GitHub only.

```toml
intake = true
intake_source = "notion"
notion_token_file = "~/.factory/keys/notion.key"
notion_data_source = "d9824bdc-8445-4327-be8b-5b47500af6ce"
notion_app = "rocket"
notion_trusted = ["6794760a-1f15-45cd-9c65-0dfe42f5135a"]
```

### 3. The Notion client

New folder `crates/factory-engine/src/notion/`, with `client.rs` using `ureq` 3 (blocking, rustls).

- The address is fixed to `https://api.notion.com`. No setting or environment variable changes it, because the token goes there. Tests use a separate constructor that takes an address.
- Redirects are off, the total timeout is 30 seconds per request, and a reply over 10 MB is an error.
- Calls: read the data source, query it (following `next_cursor`), read a page, read its blocks, update a status, add a comment, create a page.
- Retries: at most 3 tries. A 429 is retried for every call, after `Retry-After` (1 second when absent, 60 at most). A 5xx or connection error is retried only for reads and status updates, never for a comment or a new page, so nothing is posted twice.
- Errors hold no text from the server. A `Status` error has the HTTP status and a `code` that is one of the documented Notion codes, or `unknown_code` for any other value. The reply's `message` is dropped. The other errors use fixed texts and the names of expected fields.
- The token type has no readable `Debug` output. The driver puts the token in no error, log line, event or comment. `read_key_file` becomes a shared function that takes the setting's name for its messages.

### 4. Picking a card

1. Read the data source. Check that the configured properties exist with the right type and that each configured status and the app exist as options. The title property is found by its type, so it needs no setting. Any problem ends the pass with an error before a card changes.
2. Query for status `notion_status_ready` and the project's app, then check both values again for an exact match.
3. Sort by priority, then `created_time`, then id.
4. Take the first card whose `last_edited_by` is in `notion_trusted`. Skipped cards are logged as `intake.skip` with the editor's id.
5. Read its text (section 4a), then read the page again. If the title, status, app, editor or `last_edited_time` changed, skip the card for this pass and try the next one.

The text read in step 5 is the text that gets built. A later edit has no effect on the running job.

A card can also get a refusal code, so a person sees why on the card. The factory claims it and fails it at once, without an agent run:

| Code | When |
|---|---|
| `card-unsupported-content` | The page holds a block or a text item that is not on the list in section 4a. |
| `card-too-long` | More than 60,000 characters, 1,000 blocks, 100 requests or 10 levels. |

### 4a. The text of a card

The trust check covers only what is stored on the card. So the factory reads typed blocks and accepts a fixed list. Every other type, now or in the future, refuses the card.

| Block types | Result |
|---|---|
| `paragraph`, `heading_1` to `heading_4`, `bulleted_list_item`, `numbered_list_item`, `to_do`, `quote`, `callout`, `toggle`, `code`, `equation`, `table_row` | Their text, as Markdown |
| `column_list`, `column`, `table` | Their children |
| `divider`, `table_of_contents`, `breadcrumb` | `---` for a divider, nothing for the others |
| `image`, `file`, `pdf`, `video`, `audio`, `embed` | `[attachment]`, without a caption or address |
| `bookmark`, `link_preview` | `[link]` |
| `child_page`, `link_to_page` | `[linked page]`. The page is not opened |
| Anything else, such as `synced_block` (original or copy), `child_database`, `template`, `transcription`, `custom_block`, `unsupported` | Refused |

Within a text, a `text` item gives its `content`, followed by its link address in brackets when it has one. An `equation` gives its expression. A mention never gives its label: a date gives the date, a person `[person]`, a page or database `[linked page]`, a link preview `[link]`. Any other item refuses the card. `plain_text` is never used. The card's title follows the same rules, except that an unknown item gives `[unsupported]`, so one odd title cannot stop the whole query.

### 5. Updating the card

| Moment | Status | Comment |
|---|---|---|
| Claim | `notion_status_running` | none |
| Jobs created | unchanged | `factory picked this up as job 151` |
| Merged | `notion_status_done` | `merged as job 151` and the leftover line |
| Gave up | `notion_status_failed` | `reason: <code>` and `job: 151` when a job exists |

Comments hold fixed words, job ids, reason codes and counts. They never hold agent text or a local path. The leftover line is `no follow-ups`, `2 follow-ups added as new cards` or `follow-ups not fully added, see the spec of job 151`.

### 6. Leftover work

After the last plan merges, each bullet of the spec's `## Follow-ups` becomes one card: title and body from `follow_ups`, the same app, status `notion_status_backlog`, no priority, and a last line with the original card's link and the job id. The body is sent as plain text blocks, so nothing in it becomes a mention or an embed. A failure stops the rest, is logged and written to the job ledger, and never stops the move to Done.

### 7. Job marker and draft card

`Job` gets `intake_card: Option<String>`, absent in older boards, and `Job::is_intake()`, true for either marker. Every check of `intake_issue.is_some()` uses it, so the ticket, waiver and minor-finding steps never touch GitHub for a card job. `issues` stays empty, so commits get no `Fixes` line. The draft card on the board uses the existing `drafting-from-issue` and `draft-failed` stages, with `issue` unset.

### 8. Commands

- `factory intake --once` and `--dry-run` work for both sources. Output for a card: `would pick card <12 hex>: ...`, `merged card <12 hex> as job 151`, `failed card <12 hex>: <code>`, and `no card` when nothing is eligible. `classify` learns these.
- `factory intake --check` is new and only reads. It prints the problems of step 1 of section 4, then each ready card for this app with its title, its last editor's name and id, and `would be taken` or `last editor is not trusted`. This is how a user finds the ids for `notion_trusted`. It runs with `intake = false` too, and with an empty trusted list. A missing token file, data source or app is printed as a problem. It exits non-zero when there is a problem. For a GitHub project it prints `intake --check needs intake_source = "notion"` and exits non-zero.
- `factory project show` lists an unusable `notion_token_file` under `problems`, as it does for `api_key_file`.

### 9. The setup guide

`docs/guides/notion-intake.md` covers the Notion connection and its capabilities, the database fields, the settings, `--check`, a manual test that also edits a card's text as an untrusted person and sees `--check` report it, and what happens between a card and its merge: the drafter writes the spec and plans without an interview, and nobody approves them before the build.

The guide has a section `What the token can reach`. It says that the drafter cannot read the token, that the builder runs as your user and could read the token file, and that the trusted list is the main protection. It tells the user to share only the one task database with the connection, to give the connection only the listed capabilities, to use a connection made for the factory alone, to leave the connection's own id out of `notion_trusted`, and to replace the token in Notion when a build looks wrong.

It also holds this card template:

```
What: the change, in one or two sentences.
Why: who needs it and what it solves.
Done when: one checkable result per line.
Leave out: what this card does not cover.
```

The template is advice. The factory does not check for these lines.

## Error handling and edge cases

| Case | Behaviour |
|---|---|
| Notion is down or the token is refused before the claim | The pass fails, no card changes, the next poll tries again |
| Notion fails after the claim | The pass ends with an error and the card stays at Building until a person moves it, as a GitHub issue keeps `factory: running` |
| Notion fails after the merge | The merge stands. The status update is retried as in section 3, then the pass ends with an error |
| Card with no App value or an unknown one | Never picked |
| Person sets a failed card to Ready again | It is a new trusted edit, so the card is eligible again |
| Notion automation or the factory made the last edit | The editor is a bot id, so the card waits unless that id is trusted |
| Trusted person makes a small edit to a card others wrote | The card is eligible. That person vouches for all of it |
| A misled build reads the token file | Not prevented. The token reaches only what is shared with the connection, and a card it edits has a bot as its last editor, so it is not built |
| Empty body | Allowed. The drafter works from the title or refuses |
| Empty title | The job's feature text is `untitled card` |
| `#12` in a title | The `#` is removed, as for issues today |
| A linked page has a misleading title | The title is never read, only `[linked page]` |
| Notion adds a new block type | The card is refused until the list is extended |
| Card moved to the trash | Not returned by the query, or caught by the second read |
| `agent_cli = "codex"` | Refused before any call, as today |

## Testing

`factory-core`: `notion_settings_have_the_documented_defaults`, `notion_source_needs_token_data_source_app_and_trusted`, `bad_notion_settings_are_config_errors`, `notion_settings_may_be_incomplete_while_intake_is_off`, `job_intake_card_is_optional_and_absent_from_old_boards`, `is_intake_is_true_for_either_marker`.

`factory-engine`, GitHub: the label, comment and job assertions of `tests/intake.rs` stay as they are. Only the type of the outcome's item changes.

`factory-engine`, Notion, against a local `tiny_http` server: `a_rate_limited_call_waits_and_retries`, `a_comment_is_not_retried_after_a_server_error`, `a_redirect_is_not_followed`, `an_error_never_contains_the_token`, `an_error_has_no_text_from_the_server`, `a_query_follows_the_cursor`, `a_status_group_match_is_not_ready`, `pick_orders_by_priority_then_age`, `an_untrusted_last_editor_is_skipped`, `a_card_edited_during_the_read_is_skipped`, `every_own_content_block_is_read`, `a_block_off_the_list_refuses_the_card`, `a_linked_title_never_reaches_the_text`, `an_unknown_text_item_refuses_the_card`, `a_mention_in_a_title_never_gives_its_label`, `a_long_card_is_refused_with_its_code`, `a_missing_status_option_fails_before_the_claim`, `a_merged_card_is_done_with_fixed_comments`, `a_failed_card_comment_has_no_path_or_agent_text`, `follow_ups_become_backlog_cards`, `a_failed_follow_up_still_sets_done`, `a_card_job_never_writes_to_github`, `a_later_plan_of_a_card_series_keeps_the_marker`, `the_drafter_spec_holds_no_token`, `the_card_prompt_quotes_the_card`, `a_refused_card_starts_no_agent`, `an_empty_title_becomes_untitled_card`, `a_trashed_card_is_skipped`.

`factory-supervisor`: `card_result_lines_are_classified`. `factory-cli`: `intake_check_lists_ready_cards_and_editors`, `intake_check_refuses_a_github_project`, `intake_check_names_missing_settings_and_changes_nothing`, `project_show_reports_a_bad_notion_token_file`.

```bash
cargo test -j4 -p factory-core
cargo test -j4 -p factory-engine
cargo test -j4 -p factory-supervisor
cargo test -j4 -p factory-cli
```

A run against a real Notion workspace is a manual step in the guide, since tests have no token.

## Files changed

- `Cargo.toml`, `Cargo.lock`, `crates/factory-engine/Cargo.toml`: `ureq`, and `tiny_http` for tests
- `crates/factory-core/src/`: `config.rs`, `settings_block.rs`, `board.rs`
- `crates/factory-agent/src/claude.rs`: the shared key file reader
- `crates/factory-engine/src/`: `work_source.rs` and `notion/` (new), `intake.rs`, `drafts.rs`, `runloop.rs`, `tickets.rs`, `minors.rs`, `compat.rs`, `lib.rs`
- `crates/factory-supervisor/src/supervisor.rs`: result lines
- `crates/factory-cli/src/`: `cli.rs`, `commands.rs`, `intake.rs`, `project.rs`
- `docs/guides/notion-intake.md` (new), `docs/README.md`, `docs/superpowers/README.md`, `docs/reference/software-factory.md`, `docs/reference/project-toml-reference.md`, `docs/reference/factory-admin-manual.md`

## Constraints

- Board fields are optional, so older boards load and the dashboard keeps working.
- Only the driver writes the board, the ledger and Notion. No agent is asked to or given a tool for it.
- `Cargo.toml` and `Cargo.lock` are risky paths, so the plan that adds `ureq` can stop for a person's approval. Keep the dependency in one plan.
- The Notion connection needs these capabilities and no more: read, update and insert content, insert comments, and read user information without email.

## Acceptance criteria

- A project with `intake_source = "notion"` takes a ready card for its app, builds it and moves it to Done.
- A card whose last editor is not trusted, or whose app does not match, is never claimed.
- A card edited while it is being read is not built in that pass.
- A card with any block or text item off the fixed list, or over a size limit, moves to Needs attention with its reason code and starts no agent.
- A card that cannot be drafted or built moves to Needs attention with a reason code.
- Each follow-up of a merged card job is a Backlog card with the same app and a link to the original.
- Comments hold no agent text and no local path.
- A card job writes nothing to GitHub and its commits have no `Fixes` line.
- The driver puts the token in no log, event, error, comment, prompt or agent environment variable, and no error holds text from Notion's reply.
- The guide says that the builder could read the token file and how to limit what the token reaches.
- GitHub intake keeps its labels, comments and order.
- `factory intake --check` names setup problems, ready cards and their last editors, and changes nothing.
- A setup guide covers the connection, the database fields, the settings, a card template and a manual test.

## Out of scope

- Two machines serving the same app from the same database. Both could claim one card, as with GitHub today.
- Notion webhooks, OAuth sign-in, and reading images, files or linked pages.

## Follow-ups

- Show the Notion card link on the dashboard's job and draft cards.
- Confine what the builder and the checks can read and reach, so a build cannot read key files. Related to GitHub issue 93.

## Decisions

- What should Notion do for a project? Options: show job progress, supply the work, supply background pages. Chosen: supply the work, so the factory takes features and tasks from Notion, as a facility any registered project can use. Decided by: user
- Whose cards may the factory build? Options: cards last edited by a trusted person, anyone who can edit the database, anyone but with approval of each draft. Chosen: a ready card counts only when its last editor is on the project's trusted list. Decided by: user
- How does the factory know which app a card belongs to? Options: one shared database with an App field, one database per app, support both. Chosen: one shared database, each project names the database and its App value, and a card with no matching App value is never picked up. Decided by: user
- Where does leftover work go? Options: new cards in the same database, a list in a comment, GitHub issues. Chosen: new cards with the same App value, status Backlog and a link to the original card; a trusted person must set them to Ready. Decided by: user
- Card flow: Backlog, Ready, Building, then Done or Needs attention, with short fixed comments and no agent text in comments. Shown to the user, no objection. Decided by: call
- A project takes work from GitHub issues or from Notion, never both. Decided by: call
- Status and field names are settings. Decided by: call
- How is it built? Options: a source port inside the driver next to the GitHub queue, a separate connector program, a sync from Notion to GitHub issues. Chosen: the source port inside the driver, with a small HTTP client library as a new dependency. Decided by: user
- What happens to a card with a synced block from another page? Options: refuse the card, build it without the synced part, allow it. Chosen: refuse the card, because the API reference does not show that the trust check covers the other page. Decided by: user
- Which card content is trusted? Options: a fixed list of content stored on the card with everything else refused, the same list but refusing linked pages and mentions too, only refuse known synced block tags. Chosen: the fixed list, with linked pages and mentions replaced by fixed words so their titles never reach the drafter. Decided by: user
- How is the fixed list enforced? Typed blocks instead of the Markdown endpoint, because that endpoint does not escape mention labels. Decided by: call
- Trusted people are listed by Notion user id, because names can be changed and emails need an extra permission. The id of an automation counts only when the user lists it. Confirmed by the user. Decided by: user
- The Notion address is fixed in the code, so a setting can never send the token elsewhere. Confirmed by the user. Decided by: user
- The card comments leave out the local draft path that GitHub comments include, because a Notion workspace is often shared more widely. Confirmed by the user. Decided by: user
- Does a person approve the drafted spec and plans of a card before the build? Options: build without a stop, an optional Waiting for approval step per project. Chosen: build without a stop, so setting a card to Ready is the approval, and risky changes still stop before the merge. Decided by: user
- The builder runs as the user and could read the token file. What to do? Options: correct the claim, limit what the token reaches and confine the builder in separate work; confine the builder first and then build Notion; have a person approve each card's plans before the build. Chosen: correct the claim, say the risk in the guide, limit the token to the one database, and confine the builder separately. Decided by: user
- Errors hold only the HTTP status and a known Notion code, never text from the server. Decided by: call
