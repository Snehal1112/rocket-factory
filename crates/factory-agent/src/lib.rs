//! Headless agent runner for the software factory.

pub mod child;
pub mod claude;
pub mod codex;
pub mod events;
pub mod failure;
pub mod run;
pub mod runner;
pub mod spec;
pub mod stream;
pub mod usage;

pub use child::{AgentStream, Secret};
pub use claude::{
    check_key_file, installed_plugin_ids, read_secret_file, AgentError, ApiKeySource, ClaudeRunner,
    ALLOW_API_KEY_VAR,
};
pub use codex::{codex_args, CodexRunner, CodexStream};
pub use events::{AgentEvent, EventKind, EventSink};
pub use failure::{classify_failure, did_no_work, FailureClass, MachineCause};
pub use run::{AgentRun, StopReason};
pub use runner::{AgentRunner, FakeRunner};
pub use spec::{AgentSpec, Caps, SessionHook};
pub use stream::{StreamEvent, StreamState};
pub use usage::Usage;
