//! The HTTP rules of the Notion API: address, headers, limits and retries.
//! No error holds the token or text from the server.
//! `ureq` does not redact its trace logs, so keep the `tracing-log` bridge off or filter `ureq`.

use std::collections::HashSet;
use std::time::Duration;

use factory_agent::Secret;
use serde_json::{json, Map, Value};
use ureq::http::Response;
use ureq::{Agent, Body, RequestBuilder};

use super::types::{bool_field, id, text_field, Choice, NewPage, Page, Schema};

/// The token goes to this address, so no setting or variable changes it.
const BASE: &str = "https://api.notion.com";
const VERSION: &str = "2026-03-11";
const TIMEOUT: Duration = Duration::from_secs(30);
const REPLY_LIMIT: u64 = 10 * 1024 * 1024;
const TRIES: u32 = 3;
/// The wait after a server or connection error, and after a 429 with no `Retry-After`.
const PAUSE: Duration = Duration::from_secs(1);
const MAX_PAUSE: Duration = Duration::from_secs(60);
/// The most characters Notion takes in one text item.
const TEXT_LIMIT: usize = 2000;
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

    /// The fields of a data source.
    pub fn schema(&self, data_source: &str) -> Result<Schema, NotionError> {
        let path = format!("/v1/data_sources/{}", id(data_source)?);
        Schema::parse(&self.get(&path)?)
    }

    /// The pages of a data source that have every one of the choices.
    pub fn query(
        &self,
        data_source: &str,
        all_of: &[Choice<'_>],
    ) -> Result<Vec<Page>, NotionError> {
        let path = format!("/v1/data_sources/{}/query", id(data_source)?);
        let mut body = json!({"page_size": 100});
        if !all_of.is_empty() {
            let filters: Vec<Value> = all_of
                .iter()
                .map(|c| json!({"property": c.property, (c.kind.as_str()): {"equals": c.value}}))
                .collect();
            body["filter"] = json!({"and": filters});
        }
        let pages = self.list(usize::MAX, |cursor| {
            if let Some(cursor) = cursor {
                body["start_cursor"] = json!(cursor);
            }
            // A query only reads, so it is safe to repeat.
            self.send(Method::Post, &path, &body, Repeat::Safe)
        })?;
        pages.iter().map(Page::parse).collect()
    }

    pub fn page(&self, page_id: &str) -> Result<Page, NotionError> {
        Page::parse(&self.get(&format!("/v1/pages/{}", id(page_id)?))?)
    }

    /// The direct children of a page or block, at most `limit` of them and one more.
    pub fn children(&self, block_id: &str, limit: usize) -> Result<Vec<Value>, NotionError> {
        let mut any = usize::MAX;
        self.children_within(block_id, limit, &mut any)?
            .ok_or(NotionError::Reply("next_cursor"))
    }

    /// Like `children`, but takes one from `requests_left` for each request. `None` means the
    /// list needs more requests than are left.
    pub(crate) fn children_within(
        &self,
        block_id: &str,
        limit: usize,
        requests_left: &mut usize,
    ) -> Result<Option<Vec<Value>>, NotionError> {
        let path = format!("/v1/blocks/{}/children?page_size=100", id(block_id)?);
        let mut spent = false;
        let found = self.list(limit, |cursor| {
            let Some(left) = requests_left.checked_sub(1) else {
                spent = true;
                return Err(NotionError::Reply("next_cursor"));
            };
            *requests_left = left;
            match cursor {
                Some(cursor) => self.get(&format!("{path}&start_cursor={}", encode(cursor))),
                None => self.get(&path),
            }
        });
        if spent {
            return Ok(None);
        }
        found.map(Some)
    }

    /// Sets one select or status property of a page.
    pub fn set_choice(&self, page: &str, choice: &Choice<'_>) -> Result<(), NotionError> {
        let path = format!("/v1/pages/{}", id(page)?);
        let body = json!({"properties": {(choice.property): option_value(choice)}});
        self.send(Method::Patch, &path, &body, Repeat::Safe)?;
        Ok(())
    }

    /// Adds a page with a plain text body, so nothing in it becomes a mention or an embed.
    pub fn create_page(&self, data_source: &str, page: &NewPage<'_>) -> Result<(), NotionError> {
        let mut properties = Map::new();
        properties.insert(
            page.title_property.to_string(),
            json!({"title": text_items(page.title)}),
        );
        for choice in page.choices {
            properties.insert(choice.property.to_string(), option_value(choice));
        }
        let body = json!({
            "parent": {"type": "data_source_id", "data_source_id": id(data_source)?},
            "properties": properties,
            "children": [{"type": "paragraph", "paragraph": {"rich_text": text_items(page.body)}}],
        });
        self.send(Method::Post, "/v1/pages", &body, Repeat::OnlyWhenLimited)?;
        Ok(())
    }

    /// Adds a plain text comment to a page.
    pub fn add_comment(&self, page_id: &str, text: &str) -> Result<(), NotionError> {
        let body = json!({
            "parent": {"page_id": id(page_id)?},
            "rich_text": [{"text": {"content": text}}],
        });
        self.send(Method::Post, "/v1/comments", &body, Repeat::OnlyWhenLimited)?;
        Ok(())
    }

    /// The name of a user, when Notion gives one.
    pub fn user_name(&self, user_id: &str) -> Result<Option<String>, NotionError> {
        let user = self.get(&format!("/v1/users/{}", id(user_id)?))?;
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

    /// Reads a list reply by reply until it ends or holds more than `limit` items.
    fn list(
        &self,
        limit: usize,
        mut read: impl FnMut(Option<&str>) -> Result<Value, NotionError>,
    ) -> Result<Vec<Value>, NotionError> {
        let mut items = Vec::new();
        let mut cursors = HashSet::new();
        let mut cursor: Option<String> = None;
        loop {
            let mut reply = read(cursor.as_deref())?;
            match reply.get_mut("results").map(Value::take) {
                Some(Value::Array(more)) => items.extend(more),
                _ => return Err(NotionError::Reply("results")),
            }
            if items.len() > limit {
                items.truncate(limit.saturating_add(1));
                return Ok(items);
            }
            if !bool_field(&reply, "has_more")? {
                return Ok(items);
            }
            let next = text_field(&reply, "next_cursor")?.to_string();
            // A cursor that comes back would loop forever.
            if !cursors.insert(next.clone()) {
                return Err(NotionError::Reply("next_cursor"));
            }
            cursor = Some(next);
        }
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

/// The value of a select or status property.
fn option_value(choice: &Choice<'_>) -> Value {
    json!({(choice.kind.as_str()): {"name": choice.value}})
}

/// Plain text items, cut at the length Notion takes in one item.
fn text_items(text: &str) -> Vec<Value> {
    let chars: Vec<char> = text.chars().collect();
    chars
        .chunks(TEXT_LIMIT)
        .map(|part| json!({"text": {"content": part.iter().collect::<String>()}}))
        .collect()
}

/// A query value with every byte encoded that could end it.
fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(b).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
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

#[cfg(test)]
mod tests {
    use super::*;

    // A real timeout takes `TIMEOUT`, so the error is built by hand.
    #[test]
    fn a_timeout_is_named() {
        let error = transport(&ureq::Error::Timeout(ureq::Timeout::Global));
        assert_eq!(error.to_string(), "cannot reach Notion: timed out");
    }
}
