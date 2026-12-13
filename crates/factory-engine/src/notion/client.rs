//! The HTTP rules of the Notion API: address, headers, limits and retries.
//! No error holds the token or text from the server.

use std::time::Duration;

use factory_agent::Secret;
use serde_json::{json, Value};
use ureq::http::Response;
use ureq::{Agent, Body, RequestBuilder};

/// The token goes to this address, so no setting or variable changes it.
const BASE: &str = "https://api.notion.com";
const VERSION: &str = "2026-03-11";
const TIMEOUT: Duration = Duration::from_secs(30);
const REPLY_LIMIT: u64 = 10 * 1024 * 1024;
const TRIES: u32 = 3;
/// The wait after a server or connection error, and after a 429 with no `Retry-After`.
const PAUSE: Duration = Duration::from_secs(1);
const MAX_PAUSE: Duration = Duration::from_secs(60);
/// The documented error codes. An error shows one of these texts and never the server's.
const CODES: &[&str] = &[
    "invalid_json",
    "invalid_request_url",
    "invalid_request",
    "invalid_grant",
    "validation_error",
    "missing_version",
    "invalid_beta",
    "unauthorized",
    "restricted_resource",
    "object_not_found",
    "conflict_error",
    "rate_limited",
    "internal_server_error",
    "bad_gateway",
    "service_unavailable",
    "database_connection_unavailable",
    "gateway_timeout",
    "service_overload",
];

#[derive(Debug, thiserror::Error)]
pub enum NotionError {
    #[error("Notion replied {status} {code}")]
    Status { status: u16, code: &'static str },
    #[error("cannot reach Notion: {0}")]
    Transport(&'static str),
    #[error("unexpected reply from Notion: {0}")]
    Reply(&'static str),
}

/// Whether a call may run again when the first try could have changed something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repeat {
    /// Running it twice changes nothing, so it is retried after any passing failure.
    Safe,
    /// It is retried only after a 429, so nothing is posted twice.
    OnlyWhenLimited,
}

/// The methods that send a body.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Method {
    Post,
    // Status updates use it, and no call of the client makes one yet.
    #[allow(dead_code)]
    Patch,
}

/// A failed try, with the wait before the next one when a retry is allowed.
struct Failure {
    error: NotionError,
    retry_after: Option<Duration>,
}

#[derive(Clone)]
pub struct NotionClient {
    agent: Agent,
    base: String,
    token: Secret,
    sleep: fn(Duration),
}

impl std::fmt::Debug for NotionClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NotionClient")
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}

impl NotionClient {
    pub fn new(token: Secret) -> NotionClient {
        let agent = config().https_only(true).build().new_agent();
        NotionClient {
            agent,
            base: BASE.to_string(),
            token,
            sleep: std::thread::sleep,
        }
    }

    /// Tests only: another address and a fake sleep.
    #[doc(hidden)]
    pub fn with_base(base: &str, token: Secret, sleep: fn(Duration)) -> NotionClient {
        // A proxy from the environment must not see the plain requests of a test.
        let agent = config().proxy(None).build().new_agent();
        NotionClient {
            agent,
            base: base.to_string(),
            token,
            sleep,
        }
    }

    /// Adds a plain text comment to a page.
    pub fn add_comment(&self, page_id: &str, text: &str) -> Result<(), NotionError> {
        let body = json!({
            "parent": {"page_id": page_id},
            "rich_text": [{"text": {"content": text}}],
        });
        self.send(Method::Post, "/v1/comments", &body, Repeat::OnlyWhenLimited)?;
        Ok(())
    }

    /// The name of a user, when Notion gives one.
    pub fn user_name(&self, user_id: &str) -> Result<Option<String>, NotionError> {
        let user = self.get(&format!("/v1/users/{user_id}"))?;
        Ok(user.get("name").and_then(Value::as_str).map(str::to_string))
    }

    pub(crate) fn get(&self, path: &str) -> Result<Value, NotionError> {
        self.request(None, path, Repeat::Safe)
    }

    pub(crate) fn send(
        &self,
        method: Method,
        path: &str,
        body: &Value,
        repeat: Repeat,
    ) -> Result<Value, NotionError> {
        self.request(Some((method, body)), path, repeat)
    }

    fn request(
        &self,
        write: Option<(Method, &Value)>,
        path: &str,
        repeat: Repeat,
    ) -> Result<Value, NotionError> {
        let url = format!("{}{path}", self.base);
        let mut tries = 1;
        loop {
            match self.try_once(write, &url, repeat) {
                Err(Failure {
                    retry_after: Some(wait),
                    ..
                }) if tries < TRIES => (self.sleep)(wait),
                done => return done.map_err(|f| f.error),
            }
            tries += 1;
        }
    }

    fn try_once(
        &self,
        write: Option<(Method, &Value)>,
        url: &str,
        repeat: Repeat,
    ) -> Result<Value, Failure> {
        let again = (repeat == Repeat::Safe).then_some(PAUSE);
        let sent = match write {
            None => self.headers(self.agent.get(url)).call(),
            Some((Method::Post, body)) => self.headers(self.agent.post(url)).send_json(body),
            Some((Method::Patch, body)) => self.headers(self.agent.patch(url)).send_json(body),
        };
        let lost = |e: ureq::Error| Failure {
            error: transport(&e),
            retry_after: again,
        };
        let mut response = sent.map_err(lost)?;
        let status = response.status();
        if status.is_success() {
            let bytes = read_body(&mut response).map_err(|e| match e {
                ureq::Error::BodyExceedsLimit(_) => Failure {
                    error: NotionError::Reply("the reply is over 10 MB"),
                    retry_after: None,
                },
                e => lost(e),
            })?;
            return serde_json::from_slice(&bytes).map_err(|_| Failure {
                error: NotionError::Reply("the reply is not JSON"),
                retry_after: None,
            });
        }
        let retry_after = match status.as_u16() {
            429 => Some(limit_pause(&response)),
            500..=599 => again,
            _ => None,
        };
        Err(Failure {
            error: NotionError::Status {
                status: status.as_u16(),
                code: error_code(&mut response),
            },
            retry_after,
        })
    }

    fn headers<B>(&self, request: RequestBuilder<B>) -> RequestBuilder<B> {
        request
            .header("Authorization", format!("Bearer {}", self.token.expose()))
            .header("Notion-Version", VERSION)
    }
}

/// The settings both constructors share. A reply with an error status is read like any other.
fn config() -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .timeout_global(Some(TIMEOUT))
}

fn read_body(response: &mut Response<Body>) -> Result<Vec<u8>, ureq::Error> {
    response
        .body_mut()
        .with_config()
        .limit(REPLY_LIMIT)
        .read_to_vec()
}

fn transport(error: &ureq::Error) -> NotionError {
    NotionError::Transport(match error {
        ureq::Error::Timeout(_) => "timed out",
        _ => "connection failed",
    })
}

/// The wait a 429 asks for, at most `MAX_PAUSE`.
fn limit_pause(response: &Response<Body>) -> Duration {
    response
        .headers()
        .get("retry-after")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse().ok())
        .map_or(PAUSE, Duration::from_secs)
        .min(MAX_PAUSE)
}

/// The listed code of an error reply, or `unknown_code`. The message is never read.
fn error_code(response: &mut Response<Body>) -> &'static str {
    let reply: Option<Value> = read_body(response)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok());
    let code = reply.as_ref().and_then(|v| v.get("code")?.as_str());
    CODES
        .iter()
        .find(|known| Some(**known) == code)
        .copied()
        .unwrap_or("unknown_code")
}
