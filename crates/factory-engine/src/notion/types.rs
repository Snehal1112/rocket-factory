//! Notion JSON as small structs. A missing field is an error, never a default.

use std::collections::BTreeMap;

use factory_core::ids::normalize_notion_id;
use serde_json::{Map, Value};

use super::NotionError;

/// The property types that hold one option of a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionKind {
    Select,
    Status,
}

impl OptionKind {
    /// The name of the type in Notion JSON.
    pub fn as_str(self) -> &'static str {
        match self {
            OptionKind::Select => "select",
            OptionKind::Status => "status",
        }
    }

    fn from_type(name: &str) -> Option<OptionKind> {
        [OptionKind::Select, OptionKind::Status]
            .into_iter()
            .find(|kind| kind.as_str() == name)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PropertyInfo {
    /// `None` for every other type.
    pub kind: Option<OptionKind>,
    pub options: Vec<String>,
}

/// The fields of a data source.
#[derive(Debug, Clone, PartialEq)]
pub struct Schema {
    pub title_property: String,
    pub properties: BTreeMap<String, PropertyInfo>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    /// Normalized, like every id from Notion.
    pub id: String,
    pub url: String,
    pub title: String,
    pub created_time: String,
    pub last_edited_time: String,
    /// A user id.
    pub last_edited_by: String,
    pub in_trash: bool,
    /// Property name to chosen option, for select and status properties only.
    pub choices: BTreeMap<String, String>,
}

/// One option of one property.
#[derive(Debug, Clone, Copy)]
pub struct Choice<'a> {
    pub property: &'a str,
    pub kind: OptionKind,
    pub value: &'a str,
}

/// A page to add to a data source.
#[derive(Debug, Clone, Copy)]
pub struct NewPage<'a> {
    pub title_property: &'a str,
    pub title: &'a str,
    pub choices: &'a [Choice<'a>],
    pub body: &'a str,
}

impl Schema {
    pub(crate) fn parse(source: &Value) -> Result<Schema, NotionError> {
        let mut title_property = None;
        let mut properties = BTreeMap::new();
        for (name, property) in properties_of(source)? {
            let type_name = text_field(property, "type")?;
            if type_name == "title" {
                title_property = Some(name.clone());
            }
            let kind = OptionKind::from_type(type_name);
            let options = match kind {
                Some(kind) => options_of(property, kind)?,
                None => Vec::new(),
            };
            properties.insert(name.clone(), PropertyInfo { kind, options });
        }
        Ok(Schema {
            title_property: title_property.ok_or(NotionError::Reply("title"))?,
            properties,
        })
    }
}

impl Page {
    pub(crate) fn parse(page: &Value) -> Result<Page, NotionError> {
        let editor = page
            .pointer("/last_edited_by/id")
            .and_then(Value::as_str)
            .ok_or(NotionError::Reply("last_edited_by"))?;
        let mut title = None;
        let mut choices = BTreeMap::new();
        for (name, property) in properties_of(page)? {
            let type_name = text_field(property, "type")?;
            if type_name == "title" {
                title = property.get("title").and_then(Value::as_array);
            } else if let Some(kind) = OptionKind::from_type(type_name) {
                // An empty choice is null, so it has no name.
                let chosen = property.get(kind.as_str()).and_then(|v| v.get("name"));
                if let Some(chosen) = chosen.and_then(Value::as_str) {
                    choices.insert(name.clone(), chosen.to_string());
                }
            }
        }
        Ok(Page {
            id: id(text_field(page, "id")?)?,
            url: text_field(page, "url")?.to_string(),
            title: title_text(title.ok_or(NotionError::Reply("title"))?),
            created_time: text_field(page, "created_time")?.to_string(),
            last_edited_time: text_field(page, "last_edited_time")?.to_string(),
            last_edited_by: id(editor)?,
            in_trash: bool_field(page, "in_trash")?,
            choices,
        })
    }
}

/// An id that is safe to put in a path.
pub(crate) fn id(raw: &str) -> Result<String, NotionError> {
    normalize_notion_id(raw).ok_or(NotionError::Reply("id"))
}

pub(crate) fn bool_field(value: &Value, name: &'static str) -> Result<bool, NotionError> {
    value
        .get(name)
        .and_then(Value::as_bool)
        .ok_or(NotionError::Reply(name))
}

pub(crate) fn text_field<'a>(value: &'a Value, name: &'static str) -> Result<&'a str, NotionError> {
    value
        .get(name)
        .and_then(Value::as_str)
        .ok_or(NotionError::Reply(name))
}

fn properties_of(value: &Value) -> Result<&Map<String, Value>, NotionError> {
    value
        .get("properties")
        .and_then(Value::as_object)
        .ok_or(NotionError::Reply("properties"))
}

fn options_of(property: &Value, kind: OptionKind) -> Result<Vec<String>, NotionError> {
    property
        .get(kind.as_str())
        .and_then(|v| v.get("options"))
        .and_then(Value::as_array)
        .ok_or(NotionError::Reply("options"))?
        .iter()
        .map(|option| text_field(option, "name").map(str::to_string))
        .collect()
}

/// The title of a page. One odd item must not stop a whole query, so it becomes fixed words.
fn title_text(items: &[Value]) -> String {
    items
        .iter()
        .map(|item| item_text(item).unwrap_or_else(|| "[unsupported]".to_string()))
        .collect()
}

/// The text of one rich text item, or `None` when it is not on the list. `plain_text` is never
/// read, because for a mention it holds the title of the linked page.
fn item_text(item: &Value) -> Option<String> {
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
