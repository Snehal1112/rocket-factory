//! A small client for the Notion API.

mod blocks;
mod check;
mod client;
mod pick;
mod source;
mod types;

pub use blocks::{card_text, CardText};
pub use check::{check_setup, missing_settings, CheckReport};
pub use client::{NotionClient, NotionError, Repeat};
pub use pick::{is_trusted, order_ready, setup_problems};
pub use source::NotionSource;
pub use types::{Choice, NewPage, OptionKind, Page, PropertyInfo, Schema};
