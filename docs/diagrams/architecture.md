# System architecture

The operator approves the work. In supervised mode, `factoryd` schedules it, the Rust `factory` driver executes it, and `factory-server` assembles the state the dashboard displays.

```mermaid
flowchart LR
    operator["Operator and /factory"] -->|"Approve plans and create jobs"| driver["factory CLI and Rust engine"]
    operator -->|"Enqueue a run"| supervisor["factoryd supervisor"]
    supervisor -->|"Launch factory process"| driver
    supervisor -->|"Read registry and manage queue and results"| home["Factory home"]
    driver -->|"Start headless builders and reviewers"| agents["Claude Code or Codex"]
    driver -->|"Manage worktrees and merge"| git["Git repository"]
    driver -->|"Write board, events and job evidence"| state["Project state and job files"]
    browser["Dashboard v1"] -->|"Poll and submit actions"| server["factory-server"]
    server -->|"Read local files"| state
    server -->|"Read metadata and budget, forward actions"| supervisor
```

The operator uses `factory new` to create one job per approved plan, then queues a run or invokes `factory run` directly. The supervisor applies the parallelism limit and daily budget, starts at most one child per project, and respects project leases. The driver owns the Git operations, checks, state writes, and merge decisions. Agents build and review under the driver's control. The dashboard server reads the driver's files and uses the supervisor API in home mode.

| Responsibility | Source entry point |
|---|---|
| CLI dispatch and commands | [`factory-cli/src/main.rs`](../../crates/factory-cli/src/main.rs) and [`commands.rs`](../../crates/factory-cli/src/commands.rs) |
| Queue, scheduling, leases, and child processes | [`supervisor.rs`](../../crates/factory-supervisor/src/supervisor.rs), [`scheduler.rs`](../../crates/factory-supervisor/src/scheduler.rs), and [supervisor reference](../reference/projects-and-supervisor.md#factoryd) |
| Execution and merge decisions | [`runloop.rs`](../../crates/factory-engine/src/runloop.rs), [`decide.rs`](../../crates/factory-engine/src/decide.rs), and [`merge.rs`](../../crates/factory-engine/src/merge.rs) |
| Project layout and board contract | [`layout.rs`](../../crates/factory-core/src/layout.rs) and [`board.rs`](../../crates/factory-core/src/board.rs) |
| Agent execution, checks, and Git | [`factory-agent`](../../crates/factory-agent/), [`factory-checks`](../../crates/factory-checks/), and [`factory-git`](../../crates/factory-git/) |
| Dashboard API and frontend | [`server.rs`](../../dashboard/src/server.rs), [`home_mode.rs`](../../dashboard/src/home_mode.rs), and [`dashboardv1/src/api`](../../dashboardv1/src/api/) |

[Rendered architecture and lifecycle](../assets/rocket-factory-architecture.html) · [Diagram index](README.md)
