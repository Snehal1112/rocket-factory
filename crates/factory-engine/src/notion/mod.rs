//! A small client for the Notion API.

mod client;
mod types;

pub use client::{NotionClient, NotionError, Repeat};
pub use types::{Choice, NewPage, OptionKind, Page, PropertyInfo, Schema};
