# Gate follow-ups 2: an approve covers one commit

> **Spec:** docs/superpowers/specs/2026-12-13-gate-follow-ups-design.md
> **Executor:** the factory driver runs this plan with one fresh factory-builder implementer per task and no per-task review. The driver keeps the ledger, makes the commits and runs the final review.

**Goal:** A queued approve merges only the commit the owner saw.

**Commit:** fix(approve): merge only the commit you saw

**Architecture:** The CLI gets `--head` and compares it with the job. The API and the queued request carry the same value, and `factoryd` passes it on. Only part 2 of the spec is in scope; the page starts sending the value in the next plan.

**Tech Stack:** Rust, clap, serde.

## Global Constraints

- Run cargo from the repo root with `-j4` and `-p <crate>`; never `--workspace` or `--all`; never set `CARGO_TARGET_DIR`.
- No unwrap in production Rust. Tests use `.expect("...")`.
- Code comments are short full sentences that end with a period. No emojis.
- Before finishing a task run `cargo fmt -p <crate>` and `cargo clippy -j4 -p <crate> --all-targets -- -D warnings` for each crate touched.
- No `Cargo.toml` changes and no new files in `crates/`.
- The new request and body fields are optional. Old request files still parse.
- A head is 40 hexadecimal characters everywhere. Request files are not trusted.

## File Structure

| File | Responsibility |
|---|---|
| `crates/factory-core/src/board.rs`, `lib.rs` | the head format and the refusal text |
| `crates/factory-cli/src/cli.rs`, `commands.rs` | the flag and the two comparisons |
| `crates/factory-supervisor/src/request.rs`, `admit.rs`, `spawn.rs`, `api/write.rs`, `bin/factoryd.rs` | the body field, the stored value and the argument |

## Review Focus

1. The job moves while the approve waits for the project lease. It must still be refused. Pinned by `a_head_that_moves_before_the_lease_is_refused`.
2. A request file edited by hand holds `--force` or a path as its head. It must be refused before it reaches a command line. Pinned by `a_bad_head_in_a_request_file_is_refused`.
3. A refused approve must leave no waiver behind and leave the job in its stage. Pinned by `a_refused_head_changes_nothing`.
4. A head in capital letters is the same commit. Pinned by `a_head_compares_without_case`.

---

### Task 1: The flag

**Files:**
- Modify: `crates/factory-core/src/board.rs`, `crates/factory-core/src/lib.rs`
- Modify: `crates/factory-cli/src/cli.rs`, `crates/factory-cli/src/commands.rs`
- Modify: `docs/reference/software-factory.md` (the approve rules), `docs/guides/factory-user-guide.md`
- Test: the tests modules of `board.rs` and `cli.rs`, `crates/factory-cli/tests/new_to_merged.rs`

**Interfaces:**
- Produces: `pub fn is_full_sha(text: &str) -> bool` and `pub fn moved_refusal(&self, seen: &str) -> Option<String>` on `Job`, both in `board.rs` and exported from `factory-core`. The second gives `None` when the heads match without case, and when the job has no head.
- Produces: the CLI field `head: Option<String>` of `Approve`, as `--head <SHA>`. No port is needed.

- [ ] **Step 1: Read** `approve` in `commands.rs` and `approve_over_failed_checks_needs_the_override` in `new_to_merged.rs`.

- [ ] **Step 2: Write the failing tests.** `A` is forty times `a`, `B` is forty times `b`.

| Test | Assertions |
|---|---|
| `is_full_sha_takes_forty_hex_characters` (`board.rs`) | `A` and its capitals pass; 39 and 41 characters, a `g`, an empty text and `--force` fail |
| `moved_refusal_names_both_commits` (`board.rs`) | job 012 with head `B` and `seen` `A`: `job 012 moved from aaaaaaa to bbbbbbb since you approved it, look at it again`, the first 7 characters of each, as `short_sha` in `factory-engine` cuts them |
| `a_head_compares_without_case` (`board.rs`) | the same head in capitals gives `None`, and so does a job with no head |
| `approve_with_the_right_head_merges` (`new_to_merged.rs`) | a parked risky job merges with `--head` and its head |
| `a_refused_head_changes_nothing` (`new_to_merged.rs`) | with `--head` `A` the command fails with `moved from`; the stage, the ledger, `gates.jsonl` and `waivers.json` are unchanged, also with `--waive` |
| `a_bad_head_is_refused` (`new_to_merged.rs`) | `--head abc` fails with `head must be 40 hexadecimal characters` |
| `a_head_that_moves_before_the_lease_is_refused` (tests module of `commands.rs`) | a job loaded with head `A`, then stored with head `B`: the check that runs under the lease refuses |

- [ ] **Step 3: Run them to see them fail**

Run: `cargo test -j4 -p factory-core sha` and `cargo test -j4 -p factory-cli --test new_to_merged head`
Expected: FAIL, `cannot find function 'is_full_sha' in this scope` and an unknown argument `--head`.

- [ ] **Step 4: Implement.** Compare once before any other refusal about the review, and once on a freshly loaded job after the project lease and the job lease are held, before the waiver is written. Both comparisons use `moved_refusal`.

- [ ] **Step 5: Update the docs.** An approve from the dashboard covers one commit; a plain `factory approve <id>` takes the job as it is.

- [ ] **Step 6: Run the tests**

Run: `cargo test -j4 -p factory-core` and `cargo test -j4 -p factory-cli`
Expected: PASS, 0 failed.

---

### Task 2: The API field and the queued request

**Files:**
- Modify: `crates/factory-supervisor/src/request.rs`, `admit.rs`, `spawn.rs`, `api/write.rs`, `bin/factoryd.rs`
- Modify: `docs/reference/factoryd-api.md`
- Test: the tests modules of those files

**Interfaces:**
- Consumes: `is_full_sha`, `Job::moved_refusal`, the `--head` flag.
- Produces: `Request.head: Option<String>`, left out of the file when empty; `pub fn at_head(self, head: &str) -> Result<Request, RequestError>`; `RequestError::HeadNotAllowed` and `RequestError::Head`; the body field `head` of the approve call; `queue_approve` takes `head: Option<&str>` after `override_reason`. The `Spawner` port stays as it is.

- [ ] **Step 1: Read** how `override_reason` goes through these five files, and its tests.

- [ ] **Step 2: Write the failing tests.**

| Test | Assertions |
|---|---|
| `old_request_without_a_head_parses` (`request.rs`) | a file without `head` gives `None`, and `None` writes no key |
| `a_head_is_only_for_an_approve` (`request.rs`) | `at_head` on a run, a retry and an intake request gives `HeadNotAllowed` |
| `a_bad_head_in_a_request_file_is_refused` (`request.rs`) | a parsed approve with the head `--force`, or with 39 characters, fails the validation the queue runs |
| `approve_args_carry_the_head` (`spawn.rs`) | the args hold `--head=<sha>` as one argument; without a head no argument starts with `--head` |
| `queue_approve_stores_the_head` (`admit.rs`) | a given head is stored; with none, the board's head is stored; a job with no head stores none |
| `an_outdated_head_is_a_conflict` (`api/write.rs`) | status 409, the text holds `moved from`, and the queue is empty |
| `a_bad_head_is_a_bad_request` (`api/write.rs`) | `{"head":"abc"}` gives 400 |
| `a_head_goes_with_a_reason` (`api/write.rs`) | `{"head":"<sha>","override_reason":"x"}` on a `checks-failed` job gives 202, and the request holds both |

- [ ] **Step 3: Run them to see them fail**

Run: `cargo test -j4 -p factory-supervisor head`
Expected: FAIL, `no method named 'at_head' found for struct 'Request'`.

- [ ] **Step 4: Implement.** `queue_approve` compares the head after the stage check and before `approve_refusal`, then stores it. `factoryd enqueue` passes `None`.

- [ ] **Step 5: Update `factoryd-api.md`** with the field, the 400 and the 409.

- [ ] **Step 6: Run the tests**

Run: `cargo test -j4 -p factory-supervisor` and `cargo test -j4 -p factory-cli`
Expected: PASS, 0 failed.

Next plan: docs/superpowers/plans/2026-12-13-gate-follow-ups/plan-03-gate-follow-ups.md
