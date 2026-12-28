# Rocket Factory diagrams

## Start here

Open the [illustrated beginner guide](rocket-factory-beginner.html) for six Blueprint diagrams you can read in order or open individually.

1. [Set up your first project](rocket-factory-beginner.html#setup)
2. [Turn an idea into jobs](rocket-factory-beginner.html#plan)
3. [Understand when the supervisor is involved](rocket-factory-beginner.html#supervisor)
4. [See where the code and progress go](rocket-factory-beginner.html#worktree)
5. [Choose an action for a parked job](rocket-factory-beginner.html#park)
6. [Pick a dashboard mode](rocket-factory-beginner.html#dashboard)

The guide also links to the project overview, architecture, and full job lifecycle.

## Text-readable diagrams

The Mermaid blocks and descriptions are readable as plain text. Each page links to the code that owns the behavior.

| Question | Read |
|---|---|
| What are the main components, and which one owns each responsibility? | [System architecture](architecture.md) |
| How does an approved plan become a merged or parked job? | [Job lifecycle](job-lifecycle.md) |
| How does the browser get state, and when does it need factoryd? | [Dashboard and factoryd](dashboard.md) |

## Rendered diagrams

- [Project overview](../assets/rocket-factory-overview.html) is the short introduction.
- [System architecture and job lifecycle](../assets/rocket-factory-architecture.html) is the detailed visual overview.
- [Original workflow and crate diagrams](../assets/factory-explained.html) cover planning, agent processes, supervisor internals, and crate layering.
- [Dashboard refresh rollout proposal](../assets/dashboard-v1-refresh-plan.html) illustrates shared refreshes and SSE. See [the dashboard map](dashboard.md) for current behavior.

When a component or handoff changes, update its diagram and check the linked source before relying on details such as endpoint behavior, gate order, or state paths.
