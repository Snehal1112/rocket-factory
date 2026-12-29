//! The estimated cost of one job, priced from the driver's `usage.jsonl`. The server never writes it.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use serde::Serialize;
use serde_json::{Map, Value};

use crate::events::LOG_WINDOW_BYTES;
use crate::model::Board;
use crate::park::{job_file, JobFile};
use crate::paths::Paths;

/// The log the driver appends one line to for each agent run.
pub const USAGE_FILE: &str = "usage.jsonl";

/// Micro-dollars per million tokens of one model.
struct Price {
    input: u64,
    cache_write_5m: u64,
    cache_write_1h: u64,
    cache_read: u64,
    output: u64,
}

const SONNET: Price = Price {
    input: 2_000_000,
    cache_write_5m: 2_500_000,
    cache_write_1h: 4_000_000,
    cache_read: 100_000,
    output: 10_000_000,
};

const OPUS: Price = Price {
    input: 4_000_000,
    cache_write_5m: 5_000_000,
    cache_write_1h: 8_000_000,
    cache_read: 200_000,
    output: 20_000_000,
};

/// The price list: Anthropic pricing page, 2026-12-28. Update it when prices or models change.
const PRICES: [(&[&str], &Price); 2] = [
    (
        &["claude-sonnet-5-5", "claude-sonnet-5-6", "sonnet"],
        &SONNET,
    ),
    (&["claude-opus-5-5", "claude-opus-5-6"], &OPUS),
];

/// Stands for the cut first line of a log read from its tail, which `cost_view` counts as skipped.
const CUT_LINE: &str = "{";

/// The alias whose real model the log does not name, so its figure is approximate.
const ALIAS: &str = "sonnet";

/// Tokens or micro-dollars by token type.
#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq)]
pub struct Split {
    pub input: u64,
    pub cache_write: u64,
    pub cache_read: u64,
    pub output: u64,
}

impl Split {
    /// The sum of the four types, saturated.
    fn total(&self) -> u64 {
        [self.input, self.cache_write, self.cache_read, self.output]
            .into_iter()
            .fold(0, u64::saturating_add)
    }
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct RunView {
    pub role: String,
    pub round: u64,
    pub provider: String,
    pub model: String,
    pub tokens: Split,
    /// `None` without a known price.
    pub micro_usd: Option<Split>,
    pub approximate: bool,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct CostView {
    pub runs: Vec<RunView>,
    /// Sum over the priced runs.
    pub total_micro_usd: u64,
    /// Runs with no known price.
    pub unpriced: u32,
    /// Priced runs whose figure is approximate.
    pub approximate: u32,
    /// Unreadable lines.
    pub skipped: u32,
}

/// `tokens * price` per million tokens, rounded to whole micro-dollars and saturated.
fn amount(tokens: u64, price: u64) -> u64 {
    let micro = (u128::from(tokens) * u128::from(price) + 500_000) / 1_000_000;
    u64::try_from(micro).unwrap_or(u64::MAX)
}

fn price_of(model: &str) -> Option<&'static Price> {
    PRICES
        .iter()
        .find(|(models, _)| models.contains(&model))
        .map(|(_, price)| *price)
}

/// A count field: 0 when absent or null, `None` when present and not a non-negative integer.
fn count(object: &Map<String, Value>, key: &str) -> Option<u64> {
    match object.get(key) {
        None | Some(Value::Null) => Some(0),
        Some(value) => value.as_u64(),
    }
}

fn text_field(object: &Map<String, Value>, key: &str) -> String {
    object
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn price_run(tokens: &Split, one_hour: u64, price: &Price) -> Split {
    let five_minutes = tokens.cache_write - one_hour;
    Split {
        input: amount(tokens.input, price.input),
        cache_write: amount(five_minutes, price.cache_write_5m)
            .saturating_add(amount(one_hour, price.cache_write_1h)),
        cache_read: amount(tokens.cache_read, price.cache_read),
        output: amount(tokens.output, price.output),
    }
}

/// One log line as a run, or `None` when the line is unreadable.
fn parse_run(line: &str) -> Option<RunView> {
    let Value::Object(object) = serde_json::from_str(line).ok()? else {
        return None;
    };
    let tokens = Split {
        input: count(&object, "input")?,
        cache_write: count(&object, "cache_creation")?,
        cache_read: count(&object, "cache_read")?,
        output: count(&object, "output")?,
    };
    let one_hour = count(&object, "cache_creation_1h")?.min(tokens.cache_write);
    let usage_v = match object.get("usage_v") {
        None | Some(Value::Null) => None,
        Some(value) => Some(value.as_u64()?),
    };
    let round = count(&object, "round")?.max(1);
    let provider = object
        .get("provider")
        .and_then(Value::as_str)
        .unwrap_or("claude")
        .to_string();
    let model = text_field(&object, "model");
    let price = if provider == "claude" {
        price_of(&model)
    } else {
        None
    };
    let approximate = price.is_some() && (model == ALIAS || usage_v.is_none_or(|v| v < 2));
    Some(RunView {
        role: text_field(&object, "role"),
        round,
        provider,
        model,
        micro_usd: price.map(|price| price_run(&tokens, one_hour, price)),
        tokens,
        approximate,
    })
}

/// Prices every run of a `usage.jsonl` text. An unreadable line is skipped and counted.
pub fn cost_view(text: &str) -> CostView {
    let mut view = CostView::default();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let Some(run) = parse_run(line) else {
            view.skipped += 1;
            continue;
        };
        match run.micro_usd {
            Some(micro) => {
                view.total_micro_usd = view.total_micro_usd.saturating_add(micro.total());
                view.approximate += u32::from(run.approximate);
            }
            None => view.unpriced += 1,
        }
        view.runs.push(run);
    }
    view
}

/// The text of the last `window` bytes of a regular file. A log longer than the window starts
/// at a cut line, which is dropped and left as one unreadable line for the count.
pub fn read_log(path: &Path, window: u64) -> std::io::Result<String> {
    // The check comes before the open, because opening a FIFO would block.
    if !std::fs::metadata(path)?.is_file() {
        return Err(std::io::Error::other("not a regular file"));
    }
    let mut file = std::fs::File::open(path)?;
    let start = file.metadata()?.len().saturating_sub(window);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.take(window).read_to_end(&mut bytes)?;
    // A cut multi-byte character costs one line, not the whole log.
    let text = String::from_utf8_lossy(&bytes);
    if start == 0 {
        return Ok(text.into_owned());
    }
    let whole_lines = text.split_once('\n').map_or("", |(_, rest)| rest);
    Ok(format!("{CUT_LINE}\n{whole_lines}"))
}

/// What the cost lookup of one job found.
#[derive(Debug)]
pub enum CostLoad {
    /// A job the board does not know, or whose log leaves the jobs folder.
    Unknown,
    Found(CostView),
    /// The log exists but could not be read.
    Unreadable,
}

/// The cost of one job.
pub fn load_cost(paths: &Paths, board: &Board, id: &str) -> CostLoad {
    match job_file(paths, board, id, USAGE_FILE) {
        JobFile::Unknown => CostLoad::Unknown,
        JobFile::Missing => CostLoad::Found(CostView::default()),
        JobFile::Found(path) => match read_log(&path, LOG_WINDOW_BYTES) {
            Ok(text) => CostLoad::Found(cost_view(&text)),
            Err(_) => CostLoad::Unreadable,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (role, round, model, input, cache_creation, cache_read, output), and the cost in micro-dollars.
    type Row = (&'static str, u64, &'static str, u64, u64, u64, u64, u64);

    const JOB_144: [Row; 8] = [
        (
            "builder",
            1,
            "claude-sonnet-5-5",
            52,
            77_989,
            1_621_813,
            21_760,
            574_858,
        ),
        (
            "builder",
            1,
            "claude-sonnet-5-5",
            76,
            57_521,
            4_275_573,
            20_977,
            781_282,
        ),
        (
            "builder",
            1,
            "claude-sonnet-5-5",
            34,
            53_531,
            793_646,
            13_809,
            351_351,
        ),
        (
            "reviewer",
            1,
            "claude-opus-5-5",
            20,
            63_900,
            439_086,
            6_636,
            540_117,
        ),
        (
            "security-review",
            1,
            "claude-opus-5-5",
            8,
            49_906,
            106_262,
            4_480,
            360_414,
        ),
        (
            "builder",
            2,
            "claude-sonnet-5-5",
            22,
            20_139,
            733_313,
            5_855,
            182_273,
        ),
        (
            "reviewer",
            2,
            "claude-sonnet-5-5",
            4,
            23_165,
            14_161,
            1_022,
            69_557,
        ),
        (
            "security-review",
            2,
            "claude-sonnet-5-5",
            4,
            22_855,
            13_851,
            825,
            66_781,
        ),
    ];

    fn line(fields: &str) -> String {
        format!(
            r#"{{"role":"builder","round":1,"model":"claude-sonnet-5-5","usage_v":4,{fields}}}"#
        )
    }

    fn one(fields: &str) -> RunView {
        let view = cost_view(&line(fields));
        assert_eq!(view.runs.len(), 1, "{view:?}");
        view.runs[0].clone()
    }

    #[test]
    fn job_144_costs_what_the_price_list_says() {
        let log: String = JOB_144
            .iter()
            .map(|(role, round, model, input, cc, cr, output, _)| {
                format!(
                    "{{\"role\":\"{role}\",\"round\":{round},\"provider\":\"claude\",\"model\":\"{model}\",\"usage_v\":4,\"input\":{input},\"cache_creation\":{cc},\"cache_read\":{cr},\"output\":{output}}}\n"
                )
            })
            .collect();
        let view = cost_view(&log);
        assert_eq!(view.runs.len(), 8);
        for (run, row) in view.runs.iter().zip(JOB_144) {
            let split = run.micro_usd.expect("priced");
            assert_eq!(split.total(), row.7, "{} round {}", row.0, row.1);
            assert_eq!(
                (run.role.as_str(), run.round, run.model.as_str()),
                (row.0, row.1, row.2)
            );
        }
        assert_eq!(view.total_micro_usd, 2_926_633);
        assert_eq!((view.unpriced, view.approximate, view.skipped), (0, 0, 0));
    }

    #[test]
    fn one_hour_cache_writes_use_their_own_price() {
        let run = one(r#""cache_creation":1000000,"cache_creation_1h":400000"#);
        assert_eq!(run.micro_usd.expect("priced").cache_write, 3_100_000);
        assert_eq!(run.tokens.cache_write, 1_000_000);
    }

    #[test]
    fn more_one_hour_tokens_than_writes_are_clamped() {
        let run = one(r#""cache_creation":10,"cache_creation_1h":1000000"#);
        assert_eq!(run.micro_usd.expect("priced").cache_write, 40);
    }

    #[test]
    fn a_run_without_a_known_price_has_no_cost() {
        let log = format!(
            "{}\n{}\n",
            r#"{"role":"builder","model":"gpt-x","input":5,"output":7,"usage_v":4}"#,
            r#"{"role":"builder","provider":"codex","model":"claude-opus-5-5","input":3,"usage_v":4}"#,
        );
        let view = cost_view(&log);
        assert_eq!(view.runs.len(), 2);
        assert!(view.runs.iter().all(|r| r.micro_usd.is_none()));
        assert_eq!(
            (view.unpriced, view.total_micro_usd, view.approximate),
            (2, 0, 0)
        );
        assert_eq!(
            (view.runs[0].tokens.input, view.runs[0].tokens.output),
            (5, 7)
        );
        assert_eq!(view.runs[1].tokens.input, 3);
        assert!(!view.runs[0].approximate);
    }

    #[test]
    fn the_sonnet_alias_and_old_output_counts_are_approximate() {
        let log = format!(
            "{}\n{}\n",
            r#"{"role":"builder","model":"sonnet","usage_v":4,"output":1}"#,
            r#"{"role":"builder","model":"claude-sonnet-5-5","usage_v":1,"output":1}"#,
        );
        let view = cost_view(&log);
        assert_eq!(view.approximate, 2);
        assert_eq!(view.unpriced, 0);
        assert!(view
            .runs
            .iter()
            .all(|r| r.micro_usd.is_some() && r.approximate));
    }

    #[test]
    fn a_missing_usage_version_is_approximate_and_defaults_apply() {
        let view = cost_view(r#"{"model":"claude-opus-5-5","output":1}"#);
        let run = &view.runs[0];
        assert!(run.approximate);
        assert_eq!(
            (run.role.as_str(), run.round, run.provider.as_str()),
            ("", 1, "claude")
        );
    }

    #[test]
    fn a_cut_last_line_is_skipped_and_counted() {
        let log = format!("{}\n{{\"role\":\"buil", line(r#""output":5"#));
        let view = cost_view(&log);
        assert_eq!(view.runs.len(), 1);
        assert_eq!(view.skipped, 1);
    }

    #[test]
    fn a_log_past_the_window_is_read_from_its_end_and_the_cut_line_is_skipped(
    ) -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join(USAGE_FILE);
        let first = line(r#""output":1"#);
        let rest = format!("{}\n{}\n", line(r#""output":2"#), line(r#""output":3"#));
        std::fs::write(&path, format!("{first}\n{rest}"))?;
        // The window holds the last two lines and the end of the first.
        let window = rest.len() as u64 + 10;
        let view = cost_view(&read_log(&path, window)?);
        assert_eq!(view.runs.len(), 2);
        assert_eq!(view.skipped, 1);
        assert_eq!(view.runs[0].tokens.output, 2);
        Ok(())
    }

    #[test]
    fn a_log_within_the_window_is_read_whole() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join(USAGE_FILE);
        std::fs::write(&path, format!("{}\n", line(r#""output":1"#)))?;
        let view = cost_view(&read_log(&path, 1 << 20)?);
        assert_eq!((view.runs.len(), view.skipped), (1, 0));
        Ok(())
    }

    #[test]
    fn a_log_that_is_not_a_file_cannot_be_read() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join(USAGE_FILE);
        std::fs::create_dir(&path)?;
        assert!(read_log(&path, 1 << 20).is_err());
        Ok(())
    }

    #[test]
    fn a_line_with_a_bad_count_is_skipped() {
        let log = format!("{}\n{}\n", line(r#""output":"12""#), line(r#""input":-1"#));
        let view = cost_view(&log);
        assert!(view.runs.is_empty());
        assert_eq!(view.skipped, 2);
    }

    #[test]
    fn lines_that_are_not_objects_are_skipped_and_blank_lines_are_not() {
        let view = cost_view("\n[1]\n\"x\"\n   \n");
        assert!(view.runs.is_empty());
        assert_eq!(view.skipped, 2);
    }

    #[test]
    fn a_null_count_counts_as_absent() {
        let run = one(r#""input":null,"output":2"#);
        assert_eq!((run.tokens.input, run.tokens.output), (0, 2));
    }

    #[test]
    fn huge_counts_do_not_overflow() {
        let max = u64::MAX;
        let log = format!(
            "{}\n{}\n",
            line(&format!(
                r#""input":{max},"cache_creation":{max},"cache_creation_1h":{max},"cache_read":{max},"output":{max}"#
            )),
            line(&format!(r#""cache_creation":{max},"output":{max}"#)),
        );
        let view = cost_view(&log);
        let split = view.runs[0].micro_usd.expect("priced");
        assert_eq!(
            (
                split.input,
                split.cache_write,
                split.cache_read,
                split.output
            ),
            // Cache reads cost a tenth of a dollar per million, so that amount does not saturate.
            (max, max, 1_844_674_407_370_955_162, max)
        );
        assert_eq!(view.total_micro_usd, max);
    }
}
