# Building Notion cards with the factory

This guide connects one project to a Notion database and ends with a first built card. Follow the parts in order.

It assumes that the factory is installed and the project is registered. If not, start with `getting-started.md`.

## 1. What it does

`factoryd` looks at the database every `intake_poll_minutes` (15 by default) while the project is idle. It takes one ready card for your app, drafts a spec and up to three plans from it, builds them and merges the result. This is called intake, the same queue that builds labelled GitHub issues. A project uses one source, GitHub or Notion, never both.

The card flow:

```
card:  Ready -> Building -> Done
                        \-> Needs attention
leftover work: new card, status Backlog
```

A card is taken only when all of these are true:

- Its status is exactly the ready status.
- Its app is exactly the app of the project.
- The person who edited it last is on the trusted list.

Cards are taken by priority, then age.

## 2. Create the Notion connection

1. Open https://www.notion.so/profile/integrations and create a new internal connection (Notion also calls it an integration) in your workspace. Use it for the factory alone.
2. Give it these capabilities and no more: read content, update content, insert content, insert comments, and read user information without email addresses.
3. Copy its token.
4. Open the task database, open the `...` menu, choose `Connections` and add your new connection. Do this on that one database only: share only the task database with the connection.

Notion moves these menus from time to time. The capabilities and the sharing are what matter.

## 3. Prepare the database fields

Add these properties to the database. The title property can have any name.

| Property | Type | Options it needs |
|---|---|---|
| `App` | select | One option for each project, such as `rocket`. |
| `Status` | status or select | `Backlog`, `Ready`, `Building`, `Done`, `Needs attention` |
| `Priority` | select | `P0`, `P1`, `P2` (highest first). A card with another value or none is taken last. |

You can use other names and options. Set the matching `notion_*` keys in that case (see `../reference/project-toml-reference.md`). Set `notion_priority_property = ""` to work without priorities.

## 4. Save the token

Put the token in a file of its own, one line, readable only by you:

```bash
mkdir -p ~/.factory/keys
(umask 077; cat > ~/.factory/keys/notion.key)   # paste the token, press Enter, then Ctrl-D
chmod 600 ~/.factory/keys/notion.key
```

The factory refuses a token file that group or others can read.

## 5. Write the settings

Copy the data source id: in the database settings, open `Manage data sources`, then the `...` menu of the source, then `Copy data source ID`.

Add these keys to `~/.factory/projects/<name>/project.toml`. This is how they look when the setup is finished:

```toml
intake = true
intake_source = "notion"
notion_token_file = "~/.factory/keys/notion.key"
notion_data_source = "d9824bdc-8445-4327-be8b-5b47500af6ce"
notion_app = "rocket"
notion_trusted = ["6794760a-1f15-45cd-9c65-0dfe42f5135a"]
```

You do not know your user id yet. Start with `intake = false` and leave the `notion_trusted` line out, because `intake = true` with an empty trusted list is a config error.

## 6. Check the setup and find your user id

`factory intake --check` reports the setup problems, the ready cards and their last editors. Make one card: set its app, write one line of text and set it to `Ready`. Then run it for your project:

```bash
factory --project <name> intake --check
```

It only reads. No card, board or file changes. You should see something like this:

```
setup: ok
ready cards for rocket: 1
- "Fix the typo in the README": last edited by "Your Name" (6794760a1f1545cd9c650dfe42f5135a), last editor is not trusted
```

When something needs fixing, the command exits non-zero and prints one `problem:` line for each thing instead. The first line carries the `factory:` prefix of every error:

```
factory: problem: property "Status" has no option "Building"
problem: property "Status" has no option "Done"
```

A problem can be a setting, the token file, a token that Notion refuses, a property or an option. If Notion gives no name for a user, only the id is printed.

Copy your id into `notion_trusted` and add the ids of other people you trust. Leave `intake = false` for now. Run `--check` again. Your card should now end with `would be taken`.

Intake needs `agent_cli = "claude"`, which is the default. It does not run under Codex.

## 7. Test with one small card

Do the first three steps while `intake = false`, so that nothing takes a card before the trust check is proven.

1. Keep your small card at `Ready`.
2. Make a second ready card for the same app. Then ask a person who is not in `notion_trusted` to edit its text.
3. Run `factory --project <name> intake --check`. It must show that person as the last editor of the second card, with `last editor is not trusted`. If it shows you instead, leave `intake = false` and do not use the queue: the trust check does not protect this database.
4. Set `intake = true`.
5. Run `factory --project <name> intake --dry-run`. It prints `would pick card <12 hex>: ...` for your card and changes nothing.
6. Run `factory --project <name> intake --once`. Watch the card go to `Building`, then `Done` or `Needs attention`.
7. When that works, run `factoryd run` to have cards built on a timer.

## 8. What happens between Ready and Done

A drafter agent writes the spec and the plans from the card without an interview, and nobody approves the spec or the plans before the build. Setting a card to `Ready` is your approval. The automatic checks and reviews still run, and a risky change still stops before the merge.

| Moment | Card status | Comment |
|---|---|---|
| The factory claims the card | `Building` | none |
| The jobs are created | unchanged | `factory picked this up as job 001` |
| Merged | `Done` | `merged as job 001` and a line about follow-ups |
| It gave up | `Needs attention` | `reason: <code>`, and `job: 001` when a job exists |

The text read at the claim is the text that gets built. Comments hold fixed words, job ids, reason codes and counts, never agent text or a local path.

After a merge, each item under `## Follow-ups` in the spec becomes a new card with the same app, status `Backlog`, no priority and a link to the original. A trusted person must set it to `Ready` before the factory takes it. The merged comment says `no follow-ups`, `2 follow-ups added as new cards` or `follow-ups not fully added, see the spec of job 001`.

A skipped card is named in the output of `factory intake`, before the last line (`no card`), and in `factory status` under `intake skipped:`. The two lines are `skipped card <id>: not last edited by a trusted user.` and `skipped card <id>: it changed while it was read. The next pass tries again.` A card is never commented on for a skip. The causes are also in the log: `factory --project <name> log --event intake.skip`.

## What the token can reach

The token is the factory's access to your Notion workspace. Know who can read it:

- The drafter cannot read the token. It has no shell and no network, and it reads only an export of your base branch.
- The builder is different: the builder runs as your user and could read the token file. It runs code that it wrote, so it could also use the network. The factory gives no agent the token, but this is not a wall around the builder.
- The trusted list is the main protection. It decides whose text ever reaches an agent.

To limit the damage:

- Share only the task database with the connection. The token reaches what is shared with it, and nothing else.
- Give the connection only the capabilities listed in part 2.
- Use a connection made for the factory alone.
- Leave the connection's own id out of `notion_trusted`. Then a card that was changed with the token has a bot as its last editor, and it is not built.
- Replace the token in Notion, and in the token file, when a build looks wrong.

A trusted person who makes a small edit to a card that others wrote vouches for all of it.

## 9. A card template

```
What: the change, in one or two sentences.
Why: who needs it and what it solves.
Done when: one checkable result per line.
Leave out: what this card does not cover.
```

The template is advice. The factory does not check for these lines, but a clear card gives a better spec. When the card states a choice, write it in one clear sentence on one line, such as `Use JSON for the export.` The drafter can quote it as the source of that decision. On a change to a risky path a quote alone is not enough, so the project docs must answer it too.

## 10. Reason codes

A card at `Needs attention` has one of these codes in its comment. Fix the cause, cancel the job when the comment names one, then set the card to `Ready` again.

| Code | Meaning | What to do |
|---|---|---|
| `card-unsupported-content` | The page holds a block or a text item that the factory does not read, such as a synced block or a database. No agent ran. | Replace it with plain text on the card itself. |
| `card-too-long` | More than 60,000 characters or 1,000 blocks, more than 100 requests to read it, or more than 10 levels of nesting. No agent ran. | Split the card. |
| `already-built` | The drafter found this work on the base branch, at a file and line it named. | Check the code, then move the card to `Done`. |
| `too-big` | The card is too big for one unattended run. | Split the card. |
| `unclear` | The card does not say clearly enough what to build. | Say what to build and what "done" looks like. |
| `needs-decision` | The card leaves a choice open that a person must make. | Write the choice on the card, then set it to `Ready` again. |
| `draft-refused` | The drafter would not build it unattended, and gave no usable code. | Say what to change and what "done" looks like. Run `factory --project <name> status` for the reason. |
| `draft-invalid` | No usable draft, or the drafter used all its turns. | Make the card smaller and clearer. |
| `drafter-failed` | The drafter could not run. | Read the log and run `factory presets refresh`. |
| `spec-review` | The drafted spec was refused twice, for example because a decision had no source in the repository. | Write the decision on the card in one clear sentence, or in the project docs. The drafter can quote the card for it. |
| `over-budget` | The drafter hit `intake_budget_weighted`. | Make the card smaller, or raise the budget. |
| `build-failed` | A job parked or failed. | Run `factory --project <name> status` and look at the job. |

If you approve a parked job instead of cancelling it, the merge does not move the card. Set the card to `Done` yourself.

## 11. Limits

- An edit after the claim has no effect on the running job.
- Images, files and embeds reach the drafter only as `[attachment]`, bookmarks as `[link]`. Linked pages and page mentions become `[linked page]` and are not opened.
- Card comments are not read.
- `Done` means merged into your local base branch. The factory does not push or deploy.
- If Notion fails after the claim, the card stays at `Building` until the next pass on this machine settles it: it moves the card to the failed status with the reason `interrupted`, unless you moved it first. The job stays on the board and `factory run <id>` continues it.
- Two machines that serve the same app from one database can both claim one card.
