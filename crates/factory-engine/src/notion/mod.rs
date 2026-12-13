//! A small client for the Notion API.

mod blocks;
mod client;
mod types;

pub use blocks::{card_text, CardText};
pub use client::{NotionClient, NotionError, Repeat};
pub use types::{Choice, NewPage, OptionKind, Page, PropertyInfo, Schema};
