# Job lifecycle

This diagram follows an approved plan through execution. It shows operations and decisions. The persisted board stages are defined separately in [`stage.rs`](../../crates/factory-core/src/stage.rs).

```mermaid
flowchart TD
    approved["Operator approves spec and plans"] --> create["factory new validates inputs and creates jobs"]
    create --> run["Start a run directly or through factoryd"]
    run --> build["Build tasks in an isolated Git worktree"]
    build --> checks["Driver runs checks"]
    checks -->|"Pass"| review["Agents review the diff"]
    checks -->|"Fail"| fix{"Fix round available?"}
    review -->|"Changes requested"| fix
    fix -->|"Yes"| build
    fix -->|"No"| park["Park as needs-human"]
    review -->|"Approve"| gates{"Automatic merge gates pass?"}
    gates -->|"Yes"| merge["Merge into the base branch"]
    gates -->|"Human decision required"| park
    merge -->|"Series run has more work"| build
```

- Spec validation can refuse job creation. A series creates one job per plan, and a later plan waits for the preceding plan to merge.
- Failed checks can send work back to the builder before review. Code review and any required security review feed the merge decision. Operational failures and policy gates can also park a job at other points in the run.
- A parked job records evidence and the reason it stopped. Available actions depend on that reason and may include retry, approve, rework, or cancel. Approval covers the reviewed commit, and base-branch changes can require another round of checks and review.

| Question | Read |
|---|---|
| How are specs validated and jobs created? | [Spec check reference](../reference/software-factory.md#spec-check) and [`spec_check.rs`](../../crates/factory-engine/src/spec_check.rs) |
| Which stages run and in what order? | [`runloop.rs`](../../crates/factory-engine/src/runloop.rs), [`tasks.rs`](../../crates/factory-engine/src/tasks.rs), and [`series.rs`](../../crates/factory-engine/src/series.rs) |
| What can merge or resume? | [Merge rules](../reference/software-factory.md#merge-rules), [Retry](../reference/software-factory.md#retry), and [`decide.rs`](../../crates/factory-engine/src/decide.rs) |

[Rendered lifecycle](../assets/rocket-factory-architecture.html#job) · [Diagram index](README.md)
