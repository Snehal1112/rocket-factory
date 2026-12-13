//! The text of a card. The trust check covers only what is stored on the card, so only typed
//! blocks and text items on a fixed list are read. `plain_text`, captions and page titles are
//! never read, because they can hold words from another page.

use serde_json::Value;

use super::types::{bool_field, text_field};
use super::{NotionClient, NotionError};

const UNSUPPORTED: &str = "card-unsupported-content";
const TOO_LONG: &str = "card-too-long";
const MAX_CHARS: usize = 60_000;
const MAX_BLOCKS: usize = 1_000;
const MAX_REQUESTS: usize = 100;
const MAX_LEVELS: usize = 10;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardText {
    Text(String),
    /// A reason code.
    Refused(&'static str),
}

/// The text of a page as Markdown, or the reason it cannot be built.
pub fn card_text(client: &NotionClient, page_id: &str) -> Result<CardText, NotionError> {
    let mut reader = Reader {
        client,
        requests_left: MAX_REQUESTS,
        blocks_left: MAX_BLOCKS,
    };
    match reader.children(page_id, 1) {
        Ok(text) if text.chars().count() > MAX_CHARS => Ok(CardText::Refused(TOO_LONG)),
        Ok(text) => Ok(CardText::Text(text)),
        Err(Stop::Refused(code)) => Ok(CardText::Refused(code)),
        Err(Stop::Failed(error)) => Err(error),
    }
}

/// The text of rich text items, or None when an item is not on the list.
pub(crate) fn rich_text(items: &Value) -> Option<String> {
    items.as_array()?.iter().map(item_text).collect()
}

/// The text of one rich text item, or `None` when it is not on the list.
pub(super) fn item_text(item: &Value) -> Option<String> {
    let kind = item.get("type")?.as_str()?;
    let body = item.get(kind)?;
    match kind {
        "text" => {
            let content = body.get("content")?.as_str()?;
            Some(match body.pointer("/link/url").and_then(Value::as_str) {
                Some(url) => format!("{content} ({url})"),
                None => content.to_string(),
            })
        }
        "equation" => Some(body.get("expression")?.as_str()?.to_string()),
        "mention" => mention_text(body),
        _ => None,
    }
}

fn mention_text(mention: &Value) -> Option<String> {
    let fixed = match mention.get("type")?.as_str()? {
        "date" => {
            let start = mention.pointer("/date/start")?.as_str()?;
            return Some(match mention.pointer("/date/end").and_then(Value::as_str) {
                Some(end) => format!("{start} to {end}"),
                None => start.to_string(),
            });
        }
        "user" => "[person]",
        "page" | "database" => "[linked page]",
        "link_preview" => "[link]",
        _ => return None,
    };
    Some(fixed.to_string())
}

/// Why the reading ended early.
enum Stop {
    Refused(&'static str),
    Failed(NotionError),
}

impl From<NotionError> for Stop {
    fn from(error: NotionError) -> Stop {
        Stop::Failed(error)
    }
}

/// What to do with the children of a block.
enum Children {
    Skip,
    Indented,
    /// For a block that only holds other blocks.
    Level,
}

/// Reads the blocks of one card and counts them against the limits.
struct Reader<'a> {
    client: &'a NotionClient,
    requests_left: usize,
    blocks_left: usize,
}

impl Reader<'_> {
    /// The text of the blocks under `id`, which are at `level`.
    fn children(&mut self, id: &str, level: usize) -> Result<String, Stop> {
        let blocks = self
            .client
            .children_within(id, self.blocks_left, &mut self.requests_left)?
            .ok_or(Stop::Refused(TOO_LONG))?;
        self.blocks_left = self
            .blocks_left
            .checked_sub(blocks.len())
            .ok_or(Stop::Refused(TOO_LONG))?;
        let mut parts = Vec::new();
        for block in &blocks {
            if block.get("in_trash").and_then(Value::as_bool) != Some(true) {
                self.block(block, level, &mut parts)?;
            }
        }
        Ok(parts.join("\n\n"))
    }

    /// Adds the text of one block and of its children to `parts`.
    fn block(&mut self, block: &Value, level: usize, parts: &mut Vec<String>) -> Result<(), Stop> {
        let (own, children) = own_text(block)?;
        if !own.is_empty() {
            parts.push(own);
        }
        if matches!(children, Children::Skip) || !bool_field(block, "has_children")? {
            return Ok(());
        }
        if level == MAX_LEVELS {
            return Err(Stop::Refused(TOO_LONG));
        }
        let inner = self.children(text_field(block, "id")?, level + 1)?;
        if !inner.is_empty() {
            parts.push(match children {
                Children::Indented => indent(&inner),
                Children::Level | Children::Skip => inner,
            });
        }
        Ok(())
    }
}

/// The Markdown of one block without its children. A type that is not listed refuses the card.
fn own_text(block: &Value) -> Result<(String, Children), Stop> {
    let kind = text_field(block, "type")?;
    let body = || block.get(kind).ok_or(NotionError::Reply("block"));
    let words = || -> Result<String, Stop> { field_text(body()?, "rich_text") };
    Ok(match kind {
        "paragraph" | "toggle" => (words()?, Children::Indented),
        "heading_1" => (prefixed("# ", one_line(&words()?)), Children::Indented),
        "heading_2" => (prefixed("## ", one_line(&words()?)), Children::Indented),
        "heading_3" => (prefixed("### ", one_line(&words()?)), Children::Indented),
        "heading_4" => (prefixed("#### ", one_line(&words()?)), Children::Indented),
        "bulleted_list_item" => (list_item("- ", words()?), Children::Indented),
        "numbered_list_item" => (list_item("1. ", words()?), Children::Indented),
        "to_do" => {
            let mark = if bool_field(body()?, "checked")? {
                "- [x] "
            } else {
                "- [ ] "
            };
            (list_item(mark, words()?), Children::Indented)
        }
        "quote" | "callout" => (quoted(&words()?), Children::Indented),
        "code" => {
            let language = text_field(body()?, "language")?;
            (fenced(language, &words()?), Children::Indented)
        }
        "equation" => {
            let expression = text_field(body()?, "expression")?;
            (format!("$${expression}$$"), Children::Skip)
        }
        "table_row" => (row(body()?)?, Children::Skip),
        "column_list" | "column" | "table" => (String::new(), Children::Level),
        "divider" => ("---".to_string(), Children::Skip),
        "table_of_contents" | "breadcrumb" => (String::new(), Children::Skip),
        "image" | "file" | "pdf" | "video" | "audio" | "embed" => {
            ("[attachment]".to_string(), Children::Skip)
        }
        "bookmark" | "link_preview" => ("[link]".to_string(), Children::Skip),
        "child_page" | "link_to_page" => ("[linked page]".to_string(), Children::Skip),
        _ => return Err(Stop::Refused(UNSUPPORTED)),
    })
}

/// The text of the rich text list in `body[name]`.
fn field_text(body: &Value, name: &'static str) -> Result<String, Stop> {
    let items = body
        .get(name)
        .filter(|items| items.is_array())
        .ok_or(NotionError::Reply(name))?;
    rich_text(items).ok_or(Stop::Refused(UNSUPPORTED))
}

fn row(body: &Value) -> Result<String, Stop> {
    let cells = body
        .get("cells")
        .and_then(Value::as_array)
        .ok_or(NotionError::Reply("cells"))?;
    // A pipe or a line break would make one cell look like two.
    let texts: Option<Vec<String>> = cells
        .iter()
        .map(|cell| rich_text(cell).map(|text| one_line(&text).replace('|', "\\|")))
        .collect();
    let texts = texts.ok_or(Stop::Refused(UNSUPPORTED))?;
    Ok(format!("| {} |", texts.join(" | ")))
}

/// An empty block gives nothing, not a lone marker.
fn prefixed(mark: &str, text: String) -> String {
    if text.is_empty() {
        text
    } else {
        format!("{mark}{text}")
    }
}

/// Like `prefixed`, with the later lines indented so they stay in the item.
fn list_item(mark: &str, text: String) -> String {
    match text.split_once('\n') {
        Some((first, rest)) => format!("{mark}{first}\n{}", indent(rest)),
        None => prefixed(mark, text),
    }
}

fn one_line(text: &str) -> String {
    text.lines().collect::<Vec<_>>().join(" ")
}

fn quoted(text: &str) -> String {
    let lines: Vec<String> = text.lines().map(|line| format!("> {line}")).collect();
    lines.join("\n")
}

/// A code block with a fence longer than any run of backticks in it, so it cannot close early.
fn fenced(language: &str, code: &str) -> String {
    if code.is_empty() {
        return String::new();
    }
    let longest = code.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat((longest + 1).max(3));
    format!("{fence}{language}\n{code}\n{fence}")
}

fn indent(text: &str) -> String {
    let lines: Vec<String> = text
        .lines()
        .map(|line| {
            if line.is_empty() {
                String::new()
            } else {
                format!("  {line}")
            }
        })
        .collect();
    lines.join("\n")
}
