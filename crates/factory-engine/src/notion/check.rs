//! The report of `intake --check`: setup problems, ready cards and their last editors. It only
//! reads.

use std::collections::BTreeMap;

use factory_core::config::Config;

use super::{is_trusted, setup_problems, NotionClient, NotionSource};
use crate::ports::one_line;

/// The most characters of a card title or a user name in the report.
const TEXT_LIMIT: usize = 80;

/// The lines to print. `ok` is false when a line names a problem.
pub struct CheckReport {
    pub lines: Vec<String>,
    pub ok: bool,
}

/// The report for the settings no call can be made without, or `None` when they are all set.
pub fn missing_settings(cfg: &Config) -> Option<CheckReport> {
    let missing: Vec<String> = [
        ("notion_token_file", &cfg.notion_token_file),
        ("notion_data_source", &cfg.notion_data_source),
        ("notion_app", &cfg.notion_app),
    ]
    .iter()
    .filter(|(_, value)| value.is_none())
    .map(|(key, _)| format!("{key} is not set"))
    .collect();
    (!missing.is_empty()).then(|| problem_report(missing))
}

/// Checks the database against the settings and lists the ready cards. It needs no trusted id,
/// because this is how a user finds them. The caller first makes sure that `missing_settings`
/// reports nothing.
pub fn check_setup(cfg: &Config, client: &NotionClient) -> CheckReport {
    match ready_lines(cfg, client) {
        Ok(lines) => CheckReport { lines, ok: true },
        Err(problems) => problem_report(problems),
    }
}

fn problem_report(problems: Vec<String>) -> CheckReport {
    CheckReport {
        lines: problems.iter().map(|p| format!("problem: {p}")).collect(),
        ok: false,
    }
}

/// The lines of a database that fits the settings, else its problems.
fn ready_lines(cfg: &Config, client: &NotionClient) -> Result<Vec<String>, Vec<String>> {
    let data_source = cfg.notion_data_source.as_deref().unwrap_or_default();
    let schema = client
        .schema(data_source)
        .map_err(|e| vec![e.to_string()])?;
    let problems = setup_problems(&schema, cfg);
    if !problems.is_empty() {
        return Err(problems);
    }
    let cards = NotionSource::new(cfg, client)
        .ready_cards(schema)
        .map_err(|e| vec![e.to_string()])?;
    let app = cfg.notion_app.as_deref().unwrap_or_default();
    let mut lines = vec![
        "setup: ok".to_string(),
        format!("ready cards for {app}: {}", cards.len()),
    ];
    let mut editors = BTreeMap::new();
    for card in &cards {
        let id = card.last_edited_by.as_str();
        let editor = editors.entry(id).or_insert_with(|| editor(client, id));
        let title = clean(&card.title);
        let verdict = if is_trusted(id, cfg) {
            "would be taken"
        } else {
            "last editor is not trusted"
        };
        lines.push(format!("- \"{title}\": last edited by {editor}, {verdict}"));
    }
    Ok(lines)
}

/// `"name" (id)`, or the id alone when Notion gives this token no name.
fn editor(client: &NotionClient, id: &str) -> String {
    let name = client.user_name(id).ok().flatten();
    match name
        .map(|name| clean(&name))
        .filter(|name| !name.is_empty())
    {
        Some(name) => format!("\"{name}\" ({id})"),
        None => id.to_string(),
    }
}

/// Text from Notion as one short line that cannot change a terminal or imitate the report. It has
/// no control or hidden format characters and no double quote, so it cannot close its quotes.
fn clean(text: &str) -> String {
    let shown = text
        .replace(|c: char| c.is_control() || is_hidden_format(c), " ")
        .replace('"', "'");
    one_line(&shown).chars().take(TEXT_LIMIT).collect()
}

/// The characters with no width of their own that reorder, join or break the text around them.
fn is_hidden_format(c: char) -> bool {
    matches!(
        c,
        '\u{061c}'
            | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{2069}'
            | '\u{feff}'
    )
}
