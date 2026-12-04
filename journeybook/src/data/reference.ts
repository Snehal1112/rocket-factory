/**
 * The material a reader needs beside the steps: the setup to run once, the
 * pipeline to hold in mind, the words the factory uses, and the flags that do
 * less than they look. All transcribed from docs/guides/factory-user-guide.md.
 */

export const setupScript = `# 1. Build the programs from the rocket-factory repository root.
cargo build -j4 -p factory-cli -p factory-supervisor
cargo build -j4 --manifest-path dashboard/Cargo.toml

# 2. Put them on your PATH, then open a new terminal.
mkdir -p ~/.local/bin
ln -sf "$PWD/target/debug/factory"  ~/.local/bin/factory
ln -sf "$PWD/target/debug/factoryd" ~/.local/bin/factoryd
which factory factoryd

# 3. Install the /factory command, then register your project.
claude plugin marketplace add Snehal1112/rocket-factory   # or: factory install
claude plugin install factory@rocket-factory
factory project add ~/code/my-app --preset rust
factory project show my-app     # must end with: problems: none`

export const globalFlags =
  "--project <name>  --root <path>  --help  (--version at the top level)"

export interface GlossaryRow {
  term: string
  meaning: string
}

export const glossary: GlossaryRow[] = [
  {
    term: "job",
    meaning:
      "One unit of work the factory builds and merges. It has an id like `028`. `1`, `01` and `001` all mean job `001`.",
  },
  {
    term: "spec",
    meaning:
      "The approved design document. It needs a `## Goal` of at least 8 words and a `## Acceptance criteria` list.",
  },
  {
    term: "plan",
    meaning:
      "A markdown file with 1 to 3 tasks. A feature can chain up to 6 plans with a `Next plan:` last line.",
  },
  {
    term: "series",
    meaning:
      "The chain of jobs made from a multi-plan feature. Plan 2 starts only after plan 1 merges. Series ids look like `S1`.",
  },
  {
    term: "task",
    meaning:
      "One checkbox line in a plan, written `- [ ] Task N: ...`. The builder does one task at a time.",
  },
  {
    term: "worktree",
    meaning:
      "A second working copy of your repository on the job's own branch, so your own checkout stays clean while a job builds.",
  },
  {
    term: "stage",
    meaning:
      "Where a job is: `spec`, `build`, `review`, `approve`, `merged` or `needs-human`.",
  },
  {
    term: "needs-human",
    meaning:
      "The job stopped and wants you. The reason is printed with the commands you can run next. Also called parked.",
  },
  {
    term: "risky diff",
    meaning:
      "A change that touches a sensitive path such as `Cargo.toml`, authentication or secrets. It **always** needs your approval. A Cargo-only change that adds no outside crate is not risky.",
  },
  {
    term: "preset",
    meaning:
      "A starter rule set for a language: `rust`, `go`, `ruby`, `csharp`, `node` or `python`.",
  },
  {
    term: "project",
    meaning:
      "A repository, or a folder inside one, registered with the factory.",
  },
  {
    term: "factory home",
    meaning:
      "Where the factory keeps its data: `$FACTORY_HOME`, else `~/.factory`.",
  },
  {
    term: "board",
    meaning:
      "The list of jobs and their stages, kept in `board.json` and shown by the dashboard.",
  },
  {
    term: "ledger",
    meaning: "`progress.md` in the job folder: a log of what the driver did.",
  },
  {
    term: "lease",
    meaning:
      "A lock saying which process owns a project or job, so two drivers never work on the same project at once.",
  },
  {
    term: "weighted tokens",
    meaning:
      "The factory's cost unit. Cache reads count one tenth. Each job has a budget, 1,000,000 by default.",
  },
  {
    term: "draft",
    meaning: "A feature that is still being specified, before it has a job.",
  },
]

export interface PipelineStage {
  key: string
  n: number
  name: string
  scope: string
  /** The command or line that shows this stage, set in the terminal face. */
  signature: string
  detail: string
}

export const pipeline: PipelineStage[] = [
  {
    key: "spec",
    n: 1,
    name: "Spec and plans",
    scope: "You and Claude agree what to build, and it is written down.",
    signature: `factory spec start login-fix "Fix the login redirect"`,
    detail:
      "The spec needs a **Goal** and **Acceptance criteria**, and no `TBD`, `TODO`, `FIXME` or `???` outside code blocks. Each plan header has a `**Commit:**` line. Commit the spec and the plans.",
  },
  {
    key: "new",
    n: 2,
    name: "Create the job",
    scope: "The factory checks the spec and plans before anything exists.",
    signature: `factory new login-fix "Fix the login redirect" --spec <spec> --plans <folder>`,
    detail:
      "One job per plan, or one job for the whole chain with `--one-job`. A bad plan is refused here, before any job is created.",
  },
  {
    key: "build",
    n: 3,
    name: "Build",
    scope: "A builder agent works one task at a time in its own worktree.",
    signature: "factory run 028 --series",
    detail:
      "The builder never commits. Your checkout is not touched, and nothing is pushed.",
  },
  {
    key: "review",
    n: 4,
    name: "Checks and review",
    scope:
      "The checks for the changed files run, then a reviewer reads the change. A project can add a security reviewer.",
    signature: "reviewer verdict: APPROVE or CHANGES",
    detail:
      "A failed format or lint command counts as a failed check. If the checks fail or the reviewer asks for changes, the builder gets up to **2 fix rounds**.",
  },
  {
    key: "decide",
    n: 5,
    name: "Decide",
    scope: "The factory merges only when every condition holds.",
    signature: "approved, small, no risky path, in budget",
    detail:
      "Approved by the reviewer, under the line cap, no sensitive path touched and inside the token budget. Anything else stops for you.",
  },
  {
    key: "end",
    n: 6,
    name: "Merged, or waiting for you",
    scope: "The last line tells you which.",
    signature: "merged | needs-human: <reason>",
    detail:
      "A merge goes into your **local** base branch only. For a stopped job, run `factory status`, then follow its `next:` commands: `retry`, `approve`, `rework` or `cancel`.",
  },
]

export interface MessageRow {
  message: string
  action: string
}

export const messageTable: MessageRow[] = [
  {
    message: "risky diff: risky paths (K): ...",
    action:
      "A sensitive file changed. Read the diff, then `approve`, or `rework` with a note.",
  },
  {
    message: "checks failed after N fix rounds",
    action: "The tests still fail. `rework` with a hint.",
  },
  {
    message: "final checks failed after N fix rounds",
    action: "The tests still fail. `rework` with a hint.",
  },
  {
    message: "final checks failed after sync",
    action: "The tests still fail. `rework` with a hint.",
  },
  {
    message: "review failed: a reviewer run did not finish",
    action:
      "There is no verdict. Fix the cause, then `retry`, or `cancel`. The same park can read `factory-security-reviewer.md not found`: run `factory presets refresh` first.",
  },
  {
    message: "changes remain after N fix rounds",
    action:
      '`rework` with a note, or `approve --waive "<reason>"` if you disagree with the reviewer. A plain `approve` is refused.',
  },
  {
    message: "sync review passed, run factory approve <id>",
    action:
      "A `factory sync` review passed on a job that was waiting for you. `approve`.",
  },
  {
    message: "diff has N changed lines, the cap is C",
    action:
      "Too big to auto-merge. `approve` after reading it, or `rework` to split it up.",
  },
  {
    message: "budget is stopped",
    action:
      "The job used its token budget. `approve` or `cancel`. Raise `budget_weighted` if the job is legitimately large.",
  },
  {
    message: "builder stopped: ...",
    action:
      "`Failed: <error>` means the builder failed twice: `retry`. Else `rework`.",
  },
  {
    message: "builder blocked: <why> | builder needs context: <why>",
    action:
      "The builder needs information. `rework` and give it in the note. For a task run, ` in task N` comes before the colon.",
  },
  {
    message: "builder made no changes",
    action:
      "Nothing was produced. `rework`, or `cancel`. The same goes for `task N changed nothing`.",
  },
  {
    message: "builder committed on its own ...",
    action: "The builder broke the no-commits rule. `rework`.",
  },
  {
    message: "builder changed <file>",
    action: "A protected file was touched. `rework`, or `cancel`.",
  },
  {
    message: "<detail>, waited 25 min",
    action:
      "Disk short, network down or bad API key. Fix the machine, then `retry`. `rework` with a note also works.",
  },
  {
    message: "setup failed: <command>: <summary>",
    action:
      "No agent ran. Fix the cause, then `retry`. Or `rework` so the builder fixes it, or `cancel`.",
  },
  {
    message: "no check covers N changed code paths: <paths>",
    action:
      "Map the paths to a check, then `retry`. Or `approve` if you accept that, or `rework --force`.",
  },
  {
    message: "no test was added in N changed code paths: <paths>",
    action: "`require_tests` is on. `approve` or `rework`.",
  },
  {
    message: "plan N (job M) is not merged yet",
    action:
      "Merge the earlier plan, then `retry`. `run --series` continues it by itself.",
  },
  {
    message: "plan N (job M) was cancelled; ...",
    action:
      "`cancel` this plan, or replace plan N with `factory new --replaces M`.",
  },
  {
    message: "<base> busy: the main checkout has tracked changes",
    action:
      "Your own checkout has uncommitted edits to tracked files. Commit or stash them, then `retry` (or `approve` again). Untracked files are fine.",
  },
  {
    message: "<base> busy: the main checkout is not on <base>",
    action:
      "Switch your checkout to the base branch, then `retry` (or `approve`).",
  },
  {
    message:
      "another project is merging into this repository, run factory retry <id>",
    action: "Two projects share one repository. Run `factory retry <id>`.",
  },
  {
    message: "<base> moved again after 2 syncs",
    action: "Run `retry`. It allows one more automatic sync.",
  },
  {
    message: "merge conflict in <paths>",
    action:
      "The base branch moved and the change conflicts. Look at the job's worktree, or `rework` with a note. The same goes for `sync conflict in <paths>`.",
  },
  {
    message: "the job changed files outside <subfolder>",
    action: "Monorepo only. `rework`, so the builder removes those changes.",
  },
  {
    message: "no plan.md in the job folder",
    action: "Put `plan.md` in the job folder, then `run` again.",
  },
  {
    message: "run loop did not settle, see the ledger",
    action: "Read `progress.md` in the job folder, then `rework` or `cancel`.",
  },
  {
    message: "project is busy: job N is running ...",
    action:
      "Another run holds the project (exit code 75). Wait. If that process is gone, `factory cancel N --force`.",
  },
  {
    message: "project is blocked: <reason>",
    action:
      "The settings are broken. Run `factory project show <name>` and read the `problems:` block.",
  },
  {
    message: "this home was last used by factory X, this binary is Y",
    action:
      "Install a newer binary, or delete the `VERSION` file in the factory home to ignore the check.",
  },
]

export interface ProgramRow {
  want: string
  factory: string
  factoryd: string
}

export const programMatrix: ProgramRow[] = [
  {
    want: "Build one feature now",
    factory: "factory run <id>",
    factoryd: "factoryd enqueue --project my-app --job <id>",
  },
  {
    want: "Keep a run going after you close the terminal",
    factory: "none (use nohup or tmux)",
    factoryd: "factoryd enqueue ...",
  },
  {
    want: "See what is happening",
    factory: "factory status",
    factoryd: "factoryd status",
  },
  {
    want: "Approve a stopped job",
    factory: "factory approve <id>",
    factoryd: "factoryd enqueue ... --approve",
  },
  {
    want: "Continue a parked job",
    factory: "factory retry <id>",
    factoryd: "factoryd enqueue ... --retry",
  },
  {
    want: "Rework or cancel a job",
    factory: "factory rework / factory cancel",
    factoryd:
      "none on the command line (the --home dashboard can rework and cancel)",
  },
  {
    want: "Run several projects at once",
    factory: "none",
    factoryd: "factoryd run",
  },
  {
    want: "Set a daily token limit",
    factory: "none",
    factoryd: "daily_budget_weighted in ~/.factory/config.toml",
  },
  {
    want: "Check that it is running",
    factory: "factory status (first line)",
    factoryd: "factoryd is-running",
  },
  {
    want: "Stop it",
    factory: "factory cancel <id>",
    factoryd: "factoryd stop (running jobs keep running)",
  },
]

export interface CommandGroup {
  group: string
  subcommands: string
}

export const commandGroups: CommandGroup[] = [
  {
    group: "factory new",
    subcommands:
      "<slug> <feature> --plans --spec --model --one-job --accept-spec --accept-over-budget --replaces",
  },
  { group: "factory run", subcommands: "<id> --series" },
  { group: "factory status | show", subcommands: "status  |  show <id>" },
  {
    group: "factory approve",
    subcommands: "<id> --without-review | --waive <reason>",
  },
  { group: "factory retry", subcommands: "<id>" },
  { group: "factory rework", subcommands: "<id> <note> --force" },
  { group: "factory sync", subcommands: "<id>" },
  {
    group: "factory cancel",
    subcommands: "<id|draft> --reason --force --only",
  },
  { group: "factory cleanup", subcommands: "<id> --discard-commits" },
  { group: "factory spec", subcommands: "start | stage | resume" },
  {
    group: "factory tokens | costs",
    subcommands: "tokens <id> | --cache --days  |  costs --trend",
  },
  { group: "factory log", subcommands: "--job --level --event --tail" },
  { group: "factory tickets", subcommands: "<id> --dry-run" },
  { group: "factory intake", subcommands: "--once --dry-run" },
  { group: "factory kb-refresh", subcommands: "--job <id>" },
  {
    group: "factory project",
    subcommands: "add | list | which | show | defaults | remove",
  },
  { group: "factory presets", subcommands: "refresh --force" },
  {
    group: "factory install | upgrade",
    subcommands: "install --dir --force  |  upgrade --dry-run",
  },
  { group: "factory probe", subcommands: "--role --harness --json --delivery" },
  { group: "factory plugin sync", subcommands: "--check --repo" },
  {
    group: "factoryd",
    subcommands:
      "run | status | stop | is-running | enqueue --series | --approve | --retry",
  },
]

export interface FlagTrap {
  command: string
  gotcha: string
}

export const flagTraps: FlagTrap[] = [
  {
    command: "factory new --model <name>",
    gotcha:
      "Every agent of the job runs on it. It replaces `builder_model`, `reviewer_model` and the other role models from `project.toml` for this job only. Refused when blank, a Fable model, or a Claude model on a Codex project.",
  },
  {
    command: "factory cleanup --discard-commits",
    gotcha:
      "Deletes real work for good. Use it only on a job you are throwing away.",
  },
  {
    command: "factory project remove --force",
    gotcha:
      "Overrides open jobs and a broken project file. It does **not** override a held project lease.",
  },
  {
    command: "factory presets refresh --force",
    gotcha: "Overwrites files you edited by hand.",
  },
  {
    command: "factory cancel <id> --force",
    gotcha:
      "Use it when the owning process is gone. It also clears the project lease held for that job. A driver that is still running is not stopped: it ends at its next stage move.",
  },
  {
    command: "factory cancel <id>",
    gotcha:
      "On a series plan it also cancels every later plan that is not merged or cancelled. `--only` turns this off.",
  },
  {
    command: "factory rework <id> <note>",
    gotcha:
      "Refused for a park that `retry` can resume, unless you add `--force`. `machine-waiting`, `builder-stopped`, `checks-failed` and `setup-failed` parks need no `--force`.",
  },
  {
    command: "factory log --job 28",
    gotcha: "Use the full `028`, not `28`.",
  },
  {
    command: "factory --root <path> project ...",
    gotcha:
      "`project`, `presets`, `install` and `upgrade` use only the factory home, so `--root` changes nothing for them.",
  },
  {
    command: "factoryd enqueue --approve --series",
    gotcha:
      "Refused by the argument parser: `error: the argument '--series' cannot be used with '--approve'`. There is also no `--without-review` flag on `enqueue`.",
  },
  {
    command: "factoryd stop",
    gotcha:
      "Ends the supervisor after its current pass. Running jobs keep running, and the next `factoryd` adopts them.",
  },
  {
    command: "factory-server --root <repo>",
    gotcha:
      "Reads the old in-repo `.superpowers/` folder, so a registered project looks empty. Use `--home ~/.factory`.",
  },
]

export interface Correction {
  n: number
  claimed: string
  actual: string
}

export const corrections: Correction[] = [
  {
    n: 1,
    claimed:
      "Build with `cargo build -j4 --manifest-path tools/factory/Cargo.toml -p factory-cli`. The binary is `tools/factory/target/debug/factory`.",
    actual:
      "`cargo build -j4 -p factory-cli`. The binary is `target/debug/factory`.",
  },
  {
    n: 2,
    claimed:
      "Run the dashboard with `--manifest-path tools/factory-server/Cargo.toml`.",
    actual:
      "The dashboard lives in `dashboard/`: `--manifest-path dashboard/Cargo.toml`.",
  },
  {
    n: 3,
    claimed: "The board is in the old in-repository `.superpowers/` folder.",
    actual:
      "For a registered project it is at `~/.factory/projects/<name>/state/board.json`.",
  },
  {
    n: 4,
    claimed: "`factory install` writes only `~/.claude/commands/factory.md`.",
    actual:
      "It also installs a Codex skill at `~/.agents/skills/factory/SKILL.md`, unless you pass `--dir`.",
  },
  {
    n: 5,
    claimed:
      "`factory cleanup` removes the worktree and branch after a merge or a cancel.",
    actual:
      "It removes the branch only if its commits are in the base branch, unless you pass `--discard-commits`. A cancelled job's card can stay on the board.",
  },
  {
    n: 6,
    claimed: "Only the builder, reviewer and committer spend tokens.",
    actual:
      "The driver writes commits and merge messages with no agent. The spec reviewer and the knowledge-base refresher spend tokens too.",
  },
  {
    n: 7,
    claimed: "`factory-server --root <repo>` shows a registered project.",
    actual:
      "`--root` reads the old layout. Use `--home ~/.factory` with `factoryd` running.",
  },
  {
    n: 8,
    claimed: "`factory new --model` is only recorded on the job card.",
    actual:
      "Every agent of the job runs on that model, replacing the role models from `project.toml` for this job. The review ledger line reads `review model: <name> (job model)`.",
  },
  {
    n: 9,
    claimed: "`factory log` takes `--job`, `--level` and `--tail`.",
    actual:
      "It also takes `--event`, which matches a name or a dotted prefix such as `task`.",
  },
]
