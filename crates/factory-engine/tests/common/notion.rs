//! A fake Notion server. `factory-cli` tests load this file too, so it uses no engine code.
// Each test binary uses a part of it.
#![allow(dead_code)]

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use factory_agent::{read_secret_file, Secret};
use serde_json::{json, Value};
use tiny_http::{Header, Response, Server};

pub const PAGE: &str = "d9824bdc84454327be8b5b47500af6ce";
pub const OTHER: &str = "e9824bdc84454327be8b5b47500af6cf";
pub const SOURCE: &str = "a9824bdc84454327be8b5b47500af6c0";
pub const EDITOR: &str = "6794760a1f1545cd9c650dfe42f5135a";
pub const STRANGER: &str = "7794760a1f1545cd9c650dfe42f5135b";

/// One answer of the server.
pub struct Reply {
    status: u16,
    body: String,
    headers: Vec<(String, String)>,
}

impl Reply {
    pub fn json(status: u16, value: Value) -> Reply {
        Reply::text(status, &value.to_string())
    }

    pub fn text(status: u16, body: &str) -> Reply {
        Reply {
            status,
            body: body.to_string(),
            headers: Vec::new(),
        }
    }

    pub fn header(mut self, name: &str, value: &str) -> Reply {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }
}

/// One request the server got. A request with no JSON body has a null `body`.
#[derive(Debug, Clone)]
pub struct Seen {
    pub method: String,
    pub url: String,
    pub body: Value,
    pub headers: Vec<(String, String)>,
}

impl Seen {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

pub struct FakeNotion {
    server: Arc<Server>,
    seen: Arc<Mutex<Vec<Seen>>>,
    thread: Option<JoinHandle<()>>,
}

impl FakeNotion {
    /// Answers the requests with `replies` in order.
    pub fn start(replies: Vec<Reply>) -> FakeNotion {
        let server = Arc::new(Server::http("127.0.0.1:0").expect("bind"));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let thread = {
            let (server, seen) = (server.clone(), seen.clone());
            std::thread::spawn(move || answer(&server, &seen, replies.into()))
        };
        FakeNotion {
            server,
            seen,
            thread: Some(thread),
        }
    }

    pub fn base(&self) -> String {
        format!("http://{}", self.server.server_addr())
    }

    pub fn seen(&self) -> Vec<Seen> {
        self.seen.lock().expect("lock").clone()
    }

    pub fn secret(&self) -> Secret {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("notion.key");
        std::fs::write(&file, "ntn_topsecret\n").expect("write");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).expect("chmod");
        }
        read_secret_file(&file, "notion_token_file").expect("reads")
    }
}

impl Drop for FakeNotion {
    fn drop(&mut self) {
        self.server.unblock();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub fn no_sleep(_: Duration) {}

/// A full page object, as a query or a page read gives it.
pub fn page_json(id: &str, title: &str, status: &str, app: &str, editor: &str) -> Value {
    json!({
        "object": "page",
        "id": id,
        "url": format!("https://www.notion.so/{id}"),
        "created_time": "2026-12-01T10:00:00.000Z",
        "last_edited_time": "2026-12-01T10:00:00.000Z",
        "last_edited_by": {"object": "user", "id": editor},
        "in_trash": false,
        "properties": {
            "Name": {"type": "title", "title": [{"type": "text", "text": {"content": title}}]},
            "Status": {"type": "status", "status": {"name": status}},
            "App": {"type": "select", "select": {"name": app}},
            "Priority": {"type": "select", "select": null}
        }
    })
}

/// A data source with the fields the factory needs.
pub fn schema_json() -> Value {
    let options =
        |names: &[&str]| -> Vec<Value> { names.iter().map(|name| json!({"name": name})).collect() };
    json!({
        "object": "data_source",
        "id": SOURCE,
        "properties": {
            "Name": {"type": "title", "title": {}},
            "Status": {"type": "status", "status": {"options":
                options(&["Backlog", "Ready", "Building", "Done", "Needs attention"])}},
            "App": {"type": "select", "select": {"options": options(&["rocket", "rocketvault"])}},
            "Priority": {"type": "select", "select": {"options": options(&["P0", "P1", "P2"])}}
        }
    })
}

/// A children reply with one paragraph.
pub fn blocks_json(text: &str) -> Value {
    json!({
        "object": "list",
        "results": [{
            "object": "block",
            "id": OTHER,
            "type": "paragraph",
            "has_children": false,
            "paragraph": {"rich_text": [{"type": "text", "text": {"content": text}}]}
        }],
        "has_more": false,
        "next_cursor": null
    })
}

fn answer(server: &Server, seen: &Mutex<Vec<Seen>>, mut replies: VecDeque<Reply>) {
    for mut request in server.incoming_requests() {
        let mut text = String::new();
        let _ = request.as_reader().read_to_string(&mut text);
        seen.lock().expect("lock").push(Seen {
            method: request.method().to_string(),
            url: request.url().to_string(),
            body: serde_json::from_str(&text).unwrap_or(Value::Null),
            headers: request
                .headers()
                .iter()
                .map(|h| (h.field.to_string(), h.value.to_string()))
                .collect(),
        });
        let reply = replies
            .pop_front()
            .unwrap_or_else(|| Reply::json(500, json!({"code": "no_reply_left"})));
        let mut response = Response::from_string(reply.body).with_status_code(reply.status);
        for (name, value) in &reply.headers {
            response
                .add_header(Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("header"));
        }
        let _ = request.respond(response);
    }
}
