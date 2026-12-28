# Dashboard and factoryd

## Current home-mode board read

The browser polls `factory-server` for JSON. For a home-mode board request, the dashboard server resolves the project through `factoryd`, then builds the board from local files.

```mermaid
sequenceDiagram
    participant UI as Dashboard v1
    participant Server as factory-server
    participant Daemon as factoryd
    participant Files as Local project state

    UI->>Server: GET /api/projects/{project}/state
    Server->>Daemon: GET /projects with server-side token
    Daemon-->>Server: Project metadata and file paths
    Server->>Files: Read board and job data, use agent log tailer state
    Files-->>Server: Local project state
    Server-->>UI: Board snapshot as JSON
```

| Request or mode | Behavior |
|---|---|
| Project list | `GET /api/projects` calls `factoryd` for all project metadata and returns the dashboard view of that list. |
| Budget | `GET /api/usage` forwards to `factoryd` usage. The daily budget is global across projects. |
| Job actions | The browser makes a same-origin POST to `factory-server`, which checks the request and forwards approved requests to `factoryd`. |
| `--home` | Uses `factoryd` for project metadata, budget, and job actions. The token stays on the server. |
| `--root` | Knows the checkout path and serves the single-project `GET /api/state` directly. The dashboard is read-only in this mode and can run without `factoryd`. |

The v1 frontend polls selected board state, projects, and usage once per second when those queries are enabled. Project and usage queries run only in home mode. Frontend version checks use a separate interval.

## Proposed refresh changes

1. Share project and budget reads across tabs in `factory-server`. Use the shared project lookup for both the project list and board state.
2. Push local board-change notifications from `factory-server` over SSE. The browser refetches board JSON on a matching notification and falls back to polling during a disconnect.

`factoryd` remains the home-mode supervisor in both steps. See the [two-step proposal](../assets/dashboard-v1-refresh-plan.html) for the proposed timing and reconnect behavior.

## Source

- [Dashboard v1 query hooks](../../dashboardv1/src/api/hooks.ts)
- [Home-mode HTTP routes](../../dashboard/src/home_mode.rs)
- [Dashboard server and local event tailer](../../dashboard/src/server.rs)
- [factoryd HTTP API reference](../reference/factoryd-api.md)

[Current and proposed dashboard diagram](../assets/dashboard-v1-data-flow.html) · [Diagram index](README.md)
