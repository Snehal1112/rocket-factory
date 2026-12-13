# Intake that explains itself and does not get stuck

## Goal

An intake pass always says why it gave up or skipped an issue, accepts an issue that states its own
decisions, and never leaves an issue stuck as running or shares it with a second pass. Fixes #92 and
the first point of #111.

## Overview

Intake has run 10 passes on 4 issues and merged one (#72). The other 9 passes:

| Passes | What happened | Today |
|---|---|---|
| 2 (#72) | The drafter failed or left no draft | Its cause, #74, is fixed |
| 3 (#72, #75) | The first draft was refused, then the drafter refused on the redraft | The first refusal was never saved |
| 1 (#75) | A decision cited the issue as its source | Only repo files are accepted |
| 1 (#75) | The drafter refused at once | The reason was overwritten by a later pass |
| 2 (#159, #163) | The work was already on `main` | Reported like a real failure |

## Current state

| Piece | Where | Today |
|---|---|---|
| The pass | `crates/factory-engine/src/intake.rs:394` `run_intake` | Picks, claims, drafts, builds, settles. Takes no lease until `run_series` |
| Refusal | `intake.rs` `draft_jobs` | `refused.md` only has to exist. Its text is never read, and the next pass empties the folder |
| Redraft | `intake.rs` `draft_jobs` | The first refusal goes to the drafter prompt and nowhere else |
| GitHub comment | `intake.rs:368` `GithubSource::failed` | The code, the job and the local draft path |
| Draft card | `crates/factory-engine/src/drafts.rs` `fail_intake_draft` | The code goes into `Draft.note` |
| Skips | `intake.rs:227` `eligible` | One log line. The command prints `no issue` |
| Decisions | `crates/factory-engine/src/spec_check.rs:283` `check_intake_decisions` | Every source is a file. No decisions is an error |
| Daemon | `crates/factory-supervisor/src/supervisor.rs:191` `classify` | Reads the last output line. Exit code 75 (busy) keeps the request queued |

Gaps: a failure has no readable reason, "already built" looks like a fault, a skip is invisible, an
issue cannot be a source, two passes can claim one issue, and a crash leaves it as running forever.

## Non-goals

- Closing or requeueing an issue on the drafter's word or after a crash.
- Posting agent text to GitHub or Notion.
- Finding a claim made on another machine.
- Closing the issue when a person finishes a parked intake job by hand. That stays as it is.

## Design

```
project lease -> settle old claims -> pick (and list skips) -> save claim -> claim -> draft -> build -> settle -> drop claim
      |                                     |                                            |
   held: busy, exit 75              tell edited issues once                 reason file + card + fixed comment
```

### 1. One pass at a time

`run_intake` takes `driver.hold_project("intake")` before any source call and keeps the guard to the
end. `run_series` renews the same lease, because the owner is the same. A held lease returns
`EngineError::ProjectBusy`, which the CLI already turns into exit code 75, and `factoryd` already
keeps such a request queued. No label, card, comment or file changes. A manual `run`, `approve` or
`retry` is refused as busy while a pass drafts. A dry run takes no lease, and
`intake = false` still returns `Off` first.

The `Held` error text names `factory cancel {job} --force`. For the job name `intake` that command
does not exist, so the text leaves it out and keeps the advice to delete the lease file.

### 2. Claims that survive a crash

`<intake dir>/<item dir>/claim.json` holds `{"item": "7", "jobs": []}`. `item` is
`WorkKey::dir_name()`, so it reads back as an issue number or `card-<id>`. The driver writes it just
before `source.claim`, adds the job ids once they exist, and deletes it after the item is settled. If
it cannot be written, the pass ends with an error before the claim.

Under the project lease no other pass of this machine can be alive, so any claim file found at the
start of a pass is an orphan. For each one:

1. Ask the source `is_claimed(&WorkKey) -> Result<bool, EngineError>`: on GitHub the issue is open and
   has `factory: running`, on Notion the status is `notion_status_running` and the card is not in the
   trash.
2. Not claimed: delete the file. A person has moved the item, or the claim never landed.
3. Claimed: settle it as a failure with the code `interrupted` and the first unmerged job of `jobs`,
   if any. Then delete the file.
4. The source fails: log it, keep the file and go on with the pass.

A file that does not parse is logged and left alone. A source of the other kind (a project switched
from GitHub to Notion) also keeps its file. A source error after the claim leaves the claim file, so
the next pass settles that item too.

### 3. Reason codes

The drafter's `refused.md` starts with `Reason: <code>`, one of `already-built`, `too-big`, `unclear`
or `needs-decision`. The paragraph that says why follows. `already-built` also needs one line
`Found: <path>:<line>[, <path>:<line>]`.

`parse_refusal(text: &str, tree: &Path) -> Refusal { code, text }` reads the first non-empty line. A
missing or unknown code gives `draft-refused`. `already-built` is kept only when at least one `Found:`
reference names a line of a real file inside the export, checked with the existing `check_ref` and
with the line required. Without one the code is `draft-refused`. Old agent files write no code, so
they keep working as `draft-refused` until `factory presets refresh`.

Every code has one fixed sentence, in `sentence_of(code: &str) -> Option<&'static str>`:

| Code | Sentence |
|---|---|
| `already-built` | The drafter found this work on the base branch. Check it, then close the issue. |
| `too-big` | The issue is too big for one unattended run. Split it. |
| `unclear` | The issue does not say clearly enough what to build. |
| `needs-decision` | The issue leaves a choice open that a person must make. |
| `draft-refused` | The drafter would not build this unattended. |
| `draft-invalid` | The drafter left no usable spec and plans. |
| `drafter-failed` | The drafter could not run to its end. |
| `spec-review` | The drafted spec was refused twice. |
| `over-budget` | The drafter used up its token budget. |
| `build-failed` | The job stopped before the merge. |
| `interrupted` | The pass was cut off before it finished. |
| `card-unsupported-content` | The card holds content that the factory does not read. |
| `card-too-long` | The card is too long. |

### 4. Where the reason goes

**GitHub and Notion** get fixed words only. On GitHub:

```text
factory: needs-human
reason: needs-decision
The issue leaves a choice open that a person must make.
Details are on the factory machine: run factory status.
```

`job: <id>` follows when a job exists. The local draft path is no longer posted. On Notion the first
line is left out, as today, and "issue" in a sentence is replaced by "card".

**The reason file** is `<intake dir>/<item dir>/reasons/<unix seconds>-<code>.md`. It holds the item,
the code, the job if any, the cause that goes to the log today, the text of `refused.md`, and the
refusal of the first draft when there was a redraft. A later pass never overwrites it: on a name that
exists the seconds go up by one. The newest 20 files per item are kept.

**The draft card** gets two optional `Draft` fields. `detail` is the drafter's paragraph, else the
cause, cleaned and cut at 2000 characters. Cleaning keeps only `\n`, printable ASCII (`' '..='~'`) and
non-ASCII characters that are alphanumeric, and turns every other character into a space. So an
invisible or unknown character is refused by default, and `\n` is the only line break left. The card, the
command and `factory status` show only this cleaned text. The raw text stays in the reason file. `detail_file` is
the path of the reason file. The dashboard shows `detail` as escaped text in a closed `<details>`
under the note. Cards without the fields look as they do now.

**The command output** prints the code's sentence, the quoted detail and the file, then the same last
line as today:

```text
The issue leaves a choice open that a person must make.
> The issue names two formats and does not choose one.
full reason: /home/me/.factory/projects/x/state/intake/7/reasons/1780000000-needs-decision.md
failed #7: needs-decision
```

`factory status` prints the same under the draft, with the detail on one line and cut at 200
characters. Every line of detail starts with `> `, because it is agent text steered by an outside
issue: it can neither pass as a result line nor as an instruction. A reason file or card that cannot
be written is logged and never stops the settling.

### 5. Skipped items

`WorkSource::pick` returns `Picked { item: Option<WorkItem>, skipped: Vec<Skip> }`, with
`Skip { key: WorkKey, why: SkipReason }`. Only items ranked before the picked one are looked at, as
today. `run_intake` returns `IntakeReport { outcome: IntakeOutcome, skipped: Vec<Skip>, detail:
Option<Detail> }`.

| Reason | Line | Comment |
|---|---|---|
| Edited after labelling | `skipped #75: edited after the label was set. Remove the label and add it again.` | Once |
| Label not from a trusted user, or no label event | `skipped #75: the label is not from a trusted user. A user in intake_trusted must add it.` | No |
| A lookup failed, or a time has another form | `skipped #75: GitHub could not be read. The next pass tries again.` | No |
| Card not last edited by a trusted user | `skipped card 1a2b: not last edited by a trusted user.` | No |
| Card changed while it was read | `skipped card 1a2b: it changed while it was read. The next pass tries again.` | No |

The command prints these lines before its result, so the last line stays `no issue` or `no card`. A
real pass also writes them to `<intake dir>/skipped.json`, replacing the last list. `factory status`
prints them in an `intake skipped:` block, only when `intake` is on and the list is not empty. A dry
run prints the lines, writes no file and posts nothing.

The comment for an edited issue is fixed:

```text
factory: skipped
This issue was edited after the intake label was set. A trusted user must remove the label and add it again.
```

`<item dir>/edit-told.json` holds the time of the label event the comment was about. The comment is
posted only when the current label event has another time. The file is written first. If that fails,
nothing is posted, so a full disk cannot cause a comment on every poll. If the comment fails, the file
is deleted and the next pass tries again.

### 6. The issue as a source

A source in `## Decisions` can be a quote: `Source: issue "timeout of 30 seconds"`. The word is
`issue` for a Notion card too. It can stand beside files, as in `issue "...", src/a.rs:4`.

- The quote runs to the next `"`, so it cannot hold one. It has 2 words or more and at most 300
  characters, and it can hold a comma.
- It must be found in the title or the body after runs of white space in both become one space. Case
  counts.
- A line that says `Decided by: user` is refused wherever the words stand, as today, so a planted
  quote cannot pass as an owner's answer.
- When a plan's `**Files:**` names a path that `classify_paths` calls risky, every decision needs at
  least one file source. If one has only quotes, the pass stops at once with `needs-decision` and no
  redraft. A broken config makes every path risky, so it stops there too.

`SpecMode::Intake` carries `IntakeSources { tree: &Path, title: &str, body: &str }`.
`SpecRefusal::RiskyWithoutSource(String)` is the new refusal for both risky cases, and `redraftable`
is false for it.

A spec with no decisions passes when no plan touches a risky path. On a risky path it is refused like a
decision with only quotes: at least one decision with a file source must stand in for the owner's
answer, else the pass stops at once with `needs-decision` and no redraft. The reviewer prompt says that each decision cites a file or quotes
the issue and that the driver checked the quotes, which are untrusted data. With no decisions it adds:
`This spec lists no decisions. Ask for changes when it makes one that should be listed.`

### 7. Drafter rules

All six `factory-intake-drafter.md` preset files get the same text: the `Reason:` and `Found:` lines,
the four codes and when to use each, the `issue "<quote>"` source, the risky path rule, and that
`## Decisions` is left out when there is nothing to decide and no plan touches a risky path. The frontmatter and tools do not change.

## Error handling and edge cases

| Case | Behaviour |
|---|---|
| A manual run holds the project | Busy, exit 75, nothing changed |
| Crash after the claim file, before the label | `is_claimed` is false, the file goes, the issue is picked as usual |
| Crash after the label, before any job | `interrupted`, no job line, the card shows `draft-failed` |
| Crash while a job runs | `interrupted` with the job, which stays on the board to continue |
| A person relabelled the issue after the crash | The file is deleted and the issue is left alone |
| `refused.md` is empty or not UTF-8 | `draft-refused`. Bad bytes are replaced and the cause stands in for empty text |
| No decisions, and a plan touches a risky path | `needs-decision`, no redraft, no job |
| A quote holds `Source:` | Refused, because the last `Source:` on the line is read |
| An empty issue body | Only the title can be quoted |
| `skipped.json` is missing or broken | `factory status` prints no block |

## Testing

- `factory-engine`, `tests/intake.rs`: `a_pass_on_a_busy_project_changes_nothing`,
  `two_passes_claim_one_issue_once`, `an_orphaned_claim_is_settled_once`,
  `an_orphaned_claim_names_its_job`, `a_claim_a_person_moved_is_dropped`,
  `a_claim_the_source_cannot_read_is_kept`, `a_refusal_code_reaches_the_comment`,
  `a_failure_comment_never_contains_agent_text` (also no local path),
  `a_second_pass_keeps_the_first_reason_file`, `the_first_refusal_is_in_the_reason_file`,
  `an_edited_issue_is_told_once_per_label`, `an_untrusted_label_posts_nothing`,
  `a_dry_run_writes_and_posts_nothing`, `an_issue_only_decision_on_a_risky_path_is_not_redrafted`,
  `no_decisions_on_a_risky_path_stop_the_pass`.
- `factory-engine`, unit tests beside the code: `parse_refusal` (each code, none, unknown, a `Found:`
  that is missing, unreal or has no line), `sentence_of` for every code, the quote rules (comma, case,
  white space, one word, over 300 characters, not in the issue, `Decided by: user` inside), and no
  decisions with and without a risky path.
- `factory-engine`, `tests/notion_source.rs`: `is_claimed`, the two skip reasons, the comment wording.
- `factory-core`, `tests/board_roundtrip.rs`: `Draft` with and without the new fields.
- `factory-cli`: `tests/intake_cmd.rs` for the lines, the last line and exit 75; `tests/draft_cards.rs`
  for both status blocks; `tests/agent_lint.rs` pins the new drafter text in every preset;
  `tests/notion_guide.rs` lists the new codes.
- `factory-supervisor`: `classify` still reads `no issue` and `failed #7: ...` after extra lines.
- `dashboard`: a model test for the fields and `tests/board.test.js` for escaped detail.

Run `cargo test -j4 -p <crate>` per crate, and the dashboard tests from `dashboard/`.

## Files changed

- `crates/factory-engine/src/`: `intake.rs`, `work_source.rs`, `drafts.rs`, `spec_check.rs`,
  `runloop.rs`, `project_lease.rs`, `notion/source.rs`, `lib.rs`, and two new files:
  `intake_state.rs` (claim, reason, skip and told files) and `intake_refusal.rs` (codes, sentences and
  parsing).
- `crates/factory-core/src/`: `board.rs`, `layout.rs`, and `resolve.rs`, which lists both new files in
  `NOT_RISKY`.
- `crates/factory-core/presets/*/agents/factory-intake-drafter.md`.
- `crates/factory-cli/src/`: `intake.rs`, `status.rs`, `commands.rs`.
- `dashboard/src/model.rs`, `dashboard/static/board.js`, `dashboard/static/dashboard.css`.
- `docs/reference/software-factory.md`, `docs/guides/notion-intake.md`.

## Constraints

- New board fields are optional, so an old board loads and the old dashboard reads a new one.
- Only `compat.rs` and `intake.rs` use the raw tracker (`tests/raw_tracker_source.rs`).
- Paths go through `Layout`. No shelling out to `git`.
- `presets/**`, `board.rs`, `commands.rs`, `resolve.rs`, `runloop.rs` and `spec_check.rs` are risk
  paths, so the jobs wait for the owner's approval.

## Acceptance criteria

- An intake pass on a project whose lease is held exits 75 and changes no label, card or file.
- An item left as running by a crashed pass gets `needs-human` and `interrupted` once, with its job.
- An item that a person moved after the crash is not touched.
- Every failed pass posts its code and one fixed sentence, with no agent text and no local path.
- `already-built` is used only when the refusal names a real file and line.
- Each failed pass leaves its own reason file, with the first refusal when there was a redraft.
- The dashboard card, `factory status` and the command show the detail, quoted or escaped.
- Every skipped item is named with its remedy, and the last line is still `no issue` or `no card`.
- An edited issue gets one comment per label event. Other skips post nothing.
- A decision can quote the issue, and a quote that is not in it is refused.
- A decision with only issue quotes on a risky path stops the pass with `needs-decision`.
- A spec with no decisions is accepted when no plan touches a risky path, and the reviewer is told
  that it lists none. On a risky path it stops the pass with `needs-decision`.

## Out of scope

The other points of #111 stay open in that ticket: the `## Read first` paths, the parsing of the final
clause, and decisions outside the first section.

## Decisions

- How much does this cover? Options: all five audit findings, only the reporting ones (1, 2, 4), only the refusal and stuck-claim ones (3, 5), something else. Chosen: all five findings. Decided by: user
- Where does the reason of a failed pass appear? Options: a code and one fixed sentence on GitHub with the full text on the dashboard card, in `factory status` and in the command output; the full text on GitHub, redacted and capped; the full text locally only. Chosen: a code and one fixed sentence on GitHub, the full text locally, one copy per pass. The drafter picks `already-built`, `too-big`, `unclear` or `needs-decision`, and a missing or unknown code is `draft-refused`. Decided by: user
- What happens when the drafter finds the work already built? Options: leave the issue open under `factory: needs-human` with the code `already-built`; the same with its own `factory: already-built` label; close the issue automatically. Chosen: leave it open under `factory: needs-human`. The refusal must cite at least one real file and line, which the driver checks, and without one the code is `draft-refused`. Decided by: user
- Can a decision cite the issue as its source? Options: yes with an exact quote, but never as the only source when the plans touch a risky path; yes with an exact quote everywhere; repo files only. Chosen: an exact quote of the title or body, checked by the driver, and a repo file as well when the plans touch a risky path, else the pass stops with `needs-decision`. Decided by: user
- What happens to a spec with no decisions? Options: accept it unless a plan touches a risky path; accept it everywhere; refuse it everywhere, as today. Chosen: accept it unless a plan touches a risky path, where at least one decision with a file source is needed, else the pass stops with `needs-decision`. The spec reviewer still looks for decisions that should have been listed (#111). Decided by: user
- How does intake report a labelled issue it skipped? Options: local lines plus one fixed comment on an edited issue; local lines only; move the issue to `factory: needs-human`. Chosen: one line per skipped issue with its remedy in the command output and in `factory status`, and one fixed comment on an issue edited after labelling, not repeated until it is labelled and edited again. An untrusted label and a failed read stay local. The last output line stays `no issue`, which `factoryd` matches. Decided by: user
- How are two passes at once prevented? Options: hold the project lease for the whole pass; a separate intake lock while drafting and the project lease only while building. Chosen: the project lease, from before the pick to the end of the pass, although a manual run or approve is refused as busy while intake drafts. When it is held, intake exits as busy and changes no label or card. Decided by: user
- What happens to an item left as running by a crash? Options: move it to `factory: needs-human` with the code `interrupted`; put it back in the queue once; only report it locally. Chosen: needs-human with `interrupted`, found through a local claim record, so a claim of another machine is never touched. Re-adding the label would approve an edit made during the crashed pass. Decided by: user
- How is the drafter's text made safe to show? Options: keep only known safe characters; remove a list of bad ones. Chosen: keep only safe ones, as the spec review asked, because a list of bad ones misses some. Punctuation outside ASCII becomes a space, and the reason file keeps the raw text. Decided by: call
- Does the GitHub comment still name the local draft folder? Options: keep it, drop it. Chosen: drop it, because the repository is public and `factory status` names the reason file. Decided by: user
