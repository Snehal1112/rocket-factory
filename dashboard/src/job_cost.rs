//! The estimated cost of one job, priced from the driver's `usage.jsonl`. The server never writes it.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use serde::Serialize;
use serde_json::{Map, Value};

use crate::events::LOG_WINDOW_BYTES;
use crate::gates::{parse_lines, read_tail, RawLine, GATES_FILE};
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

/// The role names of the three costs in a summary.
const BUILDER: &str = "builder";
const REVIEWER: &str = "reviewer";
const SECURITY: &str = "security-review";

/// The fewest peers a typical job needs, and the fewest of similar size to prefer them.
const MIN_PEERS: usize = 5;

/// Most setbacks one reply lists, and the most characters of one detail.
const MAX_SETBACKS: usize = 20;
const MAX_DETAIL_CHARS: usize = 300;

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
    /// The fields below are `None` when the log line lacks them.
    pub secs: Option<u64>,
    pub turns: Option<u64>,
    pub start_ctx: Option<u64>,
    pub end_ctx: Option<u64>,
    pub resumed: Option<bool>,
    /// Kept as written.
    pub stop: Option<String>,
}

/// The figures of one job. A value is `None` when nothing records it.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Summary {
    /// The last `diff-cap` figure.
    pub lines: Option<u64>,
    pub runs: u64,
    /// The highest round of a run.
    pub rounds: u64,
    pub turns: Option<u64>,
    pub secs: Option<u64>,
    pub builder_micro_usd: Option<u64>,
    pub reviewer_micro_usd: Option<u64>,
    pub security_micro_usd: Option<u64>,
    pub total_micro_usd: Option<u64>,
}

/// One failed gate line.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Setback {
    pub gate: String,
    pub round: u32,
    pub detail: String,
}

/// The median of the peer jobs. Each figure is over the peers that have it.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Typical {
    /// The peers used.
    pub jobs: u64,
    /// The changed-line range of the peers, `None` when all peers are used.
    pub min_lines: Option<u64>,
    pub max_lines: Option<u64>,
    #[serde(flatten)]
    pub summary: Summary,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct CostView {
    pub runs: Vec<RunView>,
    pub summary: Summary,
    /// `None` with too few peers.
    pub typical: Option<Typical>,
    /// Failed gates, oldest first.
    pub setbacks: Vec<Setback>,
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

/// A figure field: `None` when absent, null or not a non-negative integer.
fn figure(object: &Map<String, Value>, key: &str) -> Option<u64> {
    object.get(key).and_then(Value::as_u64)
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
        secs: figure(&object, "secs"),
        turns: figure(&object, "turns"),
        start_ctx: figure(&object, "start_ctx"),
        end_ctx: figure(&object, "end_ctx"),
        resumed: object.get("resumed").and_then(Value::as_bool),
        stop: object
            .get("stop")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}

/// The sum of the figures that exist, or `None` when no run has one.
fn sum_of(runs: &[RunView], field: impl Fn(&RunView) -> Option<u64>) -> Option<u64> {
    runs.iter().filter_map(field).reduce(u64::saturating_add)
}

/// What one role cost: 0 when it never ran, `None` when it ran only without a price.
fn role_cost(runs: &[RunView], role: &str) -> Option<u64> {
    let mut of_role = runs.iter().filter(|r| r.role == role).peekable();
    if of_role.peek().is_none() {
        return Some(0);
    }
    of_role
        .filter_map(|r| r.micro_usd.as_ref().map(Split::total))
        .reduce(u64::saturating_add)
}

/// The summary of a job's runs. `lines` is left for the gate log.
fn summarize(runs: &[RunView], total: u64, unpriced: u32) -> Summary {
    Summary {
        lines: None,
        runs: runs.len() as u64,
        rounds: runs.iter().map(|r| r.round).max().unwrap_or(0),
        turns: sum_of(runs, |r| r.turns),
        secs: sum_of(runs, |r| r.secs),
        builder_micro_usd: role_cost(runs, BUILDER),
        reviewer_micro_usd: role_cost(runs, REVIEWER),
        security_micro_usd: role_cost(runs, SECURITY),
        total_micro_usd: (runs.len() > unpriced as usize).then_some(total),
    }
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
    view.summary = summarize(&view.runs, view.total_micro_usd, view.unpriced);
    view
}

/// The gate lines of a job, or none when it has no readable `gates.jsonl`.
fn gate_lines(paths: &Paths, board: &Board, id: &str) -> Vec<RawLine> {
    match job_file(paths, board, id, GATES_FILE) {
        JobFile::Found(path) => read_tail(&path)
            .map(|t| parse_lines(&t))
            .unwrap_or_default(),
        JobFile::Unknown | JobFile::Missing => Vec::new(),
    }
}

/// The leading number of the last `diff-cap` detail, such as `953` of `953 / 4000 lines`.
fn last_diff_cap_lines(lines: &[RawLine]) -> Option<u64> {
    let line = lines.iter().rfind(|l| l.gate == "diff-cap")?;
    let digits: String = line
        .detail
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// The failed gates, oldest first, with the details cut.
fn setbacks(lines: &[RawLine]) -> Vec<Setback> {
    lines
        .iter()
        .filter(|l| l.result == "fail")
        .take(MAX_SETBACKS)
        .map(|l| Setback {
            gate: l.gate.clone(),
            round: l.round,
            detail: l.detail.chars().take(MAX_DETAIL_CHARS).collect(),
        })
        .collect()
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
    /// Boxed because a view is much larger than the other variants.
    Found(Box<CostView>),
    /// The log exists but could not be read.
    Unreadable,
}

/// The middle value, or the middle mean (rounded down) of an even count. `None` when empty.
fn median(mut values: Vec<u64>) -> Option<u64> {
    values.sort_unstable();
    let low = *values.get(values.len().checked_sub(1)? / 2)?;
    let high = *values.get(values.len() / 2)?;
    Some(low + (high - low) / 2)
}

/// The median of one figure over the summaries that have it.
fn median_of(peers: &[&Summary], field: impl Fn(&Summary) -> Option<u64>) -> Option<u64> {
    median(peers.iter().filter_map(|s| field(s)).collect())
}

/// The typical job over `peers`, or `None` with fewer than `MIN_PEERS`. A job with changed
/// lines is compared with the peers of half to double its size when enough of them exist.
fn typical_of(peers: &[Summary], lines: Option<u64>) -> Option<Typical> {
    if peers.len() < MIN_PEERS {
        return None;
    }
    let range = lines
        .filter(|&l| l > 0)
        .map(|l| (l.div_ceil(2), l.saturating_mul(2)));
    let similar: Vec<&Summary> = range.map_or_else(Vec::new, |(min, max)| {
        peers
            .iter()
            .filter(|p| p.lines.is_some_and(|l| (min..=max).contains(&l)))
            .collect()
    });
    let (used, range) = if similar.len() >= MIN_PEERS {
        (similar, range)
    } else {
        (peers.iter().collect(), None)
    };
    let of = |field: fn(&Summary) -> Option<u64>| median_of(&used, field);
    Some(Typical {
        jobs: used.len() as u64,
        min_lines: range.map(|(min, _)| min),
        max_lines: range.map(|(_, max)| max),
        summary: Summary {
            lines: of(|s| s.lines),
            runs: of(|s| Some(s.runs)).unwrap_or_default(),
            rounds: of(|s| Some(s.rounds)).unwrap_or_default(),
            turns: of(|s| s.turns),
            secs: of(|s| s.secs),
            builder_micro_usd: of(|s| s.builder_micro_usd),
            reviewer_micro_usd: of(|s| s.reviewer_micro_usd),
            security_micro_usd: of(|s| s.security_micro_usd),
            total_micro_usd: of(|s| s.total_micro_usd),
        },
    })
}

/// The summaries of the other merged jobs whose log is read, has runs and has no unpriced run.
fn peer_summaries(paths: &Paths, board: &Board, id: &str) -> Vec<Summary> {
    board
        .jobs
        .iter()
        .filter(|j| j.id != id && j.stage == "merged")
        .filter_map(|j| match load_job(paths, board, &j.id, false) {
            CostLoad::Found(view) if view.summary.runs > 0 && view.unpriced == 0 => {
                Some(view.summary)
            }
            _ => None,
        })
        .collect()
}

/// The cost of one job, with the typical job over its peers.
pub fn load_cost(paths: &Paths, board: &Board, id: &str) -> CostLoad {
    match load_job(paths, board, id, true) {
        CostLoad::Found(mut view) => {
            view.typical = typical_of(&peer_summaries(paths, board, id), view.summary.lines);
            CostLoad::Found(view)
        }
        other => other,
    }
}

/// The runs and summary of one job, and its setbacks when `with_setbacks`. A peer needs none.
fn load_job(paths: &Paths, board: &Board, id: &str, with_setbacks: bool) -> CostLoad {
    let mut view = match job_file(paths, board, id, USAGE_FILE) {
        JobFile::Unknown => return CostLoad::Unknown,
        JobFile::Missing => cost_view(""),
        JobFile::Found(path) => match read_log(&path, LOG_WINDOW_BYTES) {
            Ok(text) => cost_view(&text),
            Err(_) => return CostLoad::Unreadable,
        },
    };
    let lines = gate_lines(paths, board, id);
    view.summary.lines = last_diff_cap_lines(&lines);
    if with_setbacks {
        view.setbacks = setbacks(&lines);
    }
    CostLoad::Found(Box::new(view))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gates::GATES_FILE;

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
    fn run_fields_are_read_and_absent_ones_are_null() {
        let full = one(
            r#""secs":132,"turns":21,"start_ctx":64399,"end_ctx":84853,"resumed":true,"stop":"done""#,
        );
        assert_eq!((full.secs, full.turns), (Some(132), Some(21)));
        assert_eq!((full.start_ctx, full.end_ctx), (Some(64399), Some(84853)));
        assert_eq!(
            (full.resumed, full.stop.as_deref()),
            (Some(true), Some("done"))
        );
        let bare = one(r#""output":1"#);
        assert_eq!(
            (bare.secs, bare.turns, bare.resumed, bare.stop),
            (None, None, None, None)
        );
    }

    fn run_line(role: &str, round: u64, fields: &str) -> String {
        format!(
            r#"{{"role":"{role}","round":{round},"model":"claude-sonnet-5-5","usage_v":4,"output":1000,{fields}}}"#
        )
    }

    #[test]
    fn the_summary_sums_runs_and_rounds() {
        let log = [
            run_line("builder", 1, r#""secs":10,"turns":3"#),
            run_line("builder", 2, r#""secs":20,"turns":4"#),
            run_line("reviewer", 1, r#""input":5"#),
        ]
        .join("\n");
        let view = cost_view(&log);
        let cost = |role: &str| -> u64 {
            view.runs
                .iter()
                .filter(|r| r.role == role)
                .map(|r| r.micro_usd.expect("priced").total())
                .sum()
        };
        let summary = &view.summary;
        assert_eq!((summary.runs, summary.rounds), (3, 2));
        assert_eq!((summary.secs, summary.turns), (Some(30), Some(7)));
        assert_eq!(summary.builder_micro_usd, Some(cost("builder")));
        assert_eq!(summary.reviewer_micro_usd, Some(cost("reviewer")));
        assert_eq!(summary.total_micro_usd, Some(view.total_micro_usd));
        assert_eq!(summary.lines, None);
    }

    #[test]
    fn a_sum_with_no_figures_is_null() {
        let view = cost_view(&run_line("builder", 1, r#""input":1"#));
        assert_eq!((view.summary.secs, view.summary.turns), (None, None));
    }

    #[test]
    fn a_role_that_never_ran_costs_zero() {
        let view = cost_view(&run_line("builder", 1, r#""input":1"#));
        assert_eq!(view.summary.security_micro_usd, Some(0));
        assert_eq!(view.summary.reviewer_micro_usd, Some(0));
    }

    #[test]
    fn a_role_that_ran_only_without_a_price_has_no_cost() {
        let log = r#"{"role":"security-review","model":"gpt-x","output":7,"usage_v":4}"#;
        let view = cost_view(log);
        assert_eq!(view.summary.security_micro_usd, None);
        assert_eq!(view.summary.total_micro_usd, None);
    }

    /// A temporary state folder with the job folder `d` of job 148.
    struct Fx {
        _dir: tempfile::TempDir,
        paths: Paths,
    }

    impl Fx {
        fn new() -> Fx {
            let dir = tempfile::tempdir().expect("tempdir");
            let jobs = dir.path().join("jobs");
            std::fs::create_dir_all(jobs.join("d")).expect("job folder");
            let paths = Paths::from_project(&dir.path().join("state"), &jobs);
            Fx { _dir: dir, paths }
        }

        fn write(&self, name: &str, text: &str) {
            std::fs::write(self.paths.sdd.join("d").join(name), text).expect("write");
        }

        fn cost(&self) -> CostView {
            let board: Board = serde_json::from_str(
                r#"{"jobs":[{"id":"148","dir":"d","slug":"s","created":"2026-12-29","feature":"f","branch":"factory/x","stage":"merged","round":0,"stage_since":1.0,"reviews":{}}]}"#,
            )
            .expect("board");
            match load_cost(&self.paths, &board, "148") {
                CostLoad::Found(view) => *view,
                other => panic!("expected a cost, got {other:?}"),
            }
        }
    }

    fn gate_line(gate: &str, result: &str, round: u32, detail: &str) -> String {
        format!(
            r#"{{"v":1,"gate":"{gate}","result":"{result}","round":{round},"at":1,"detail":"{detail}"}}"#
        )
    }

    #[test]
    fn lines_come_from_the_last_diff_cap() {
        let fx = Fx::new();
        assert_eq!(fx.cost().summary.lines, None);
        fx.write(
            GATES_FILE,
            &[
                gate_line("diff-cap", "pass", 1, "953 / 4000 lines"),
                gate_line("diff-cap", "pass", 2, "1073 / 4000 lines"),
            ]
            .join("\n"),
        );
        assert_eq!(fx.cost().summary.lines, Some(1073));
    }

    #[test]
    fn a_diff_cap_without_a_figure_gives_no_lines() {
        let fx = Fx::new();
        fx.write(GATES_FILE, &gate_line("diff-cap", "pass", 1, "skipped"));
        assert_eq!(fx.cost().summary.lines, None);
    }

    #[test]
    fn failed_gates_are_setbacks_in_order() {
        let fx = Fx::new();
        let long = "é".repeat(400);
        let mut lines = vec![gate_line("checks", "fail", 1, &long)];
        lines.push(gate_line("checks", "pass", 2, "ok"));
        lines.extend((2..=25).map(|n| gate_line("review", "fail", n, &format!("finding {n}"))));
        fx.write(GATES_FILE, &lines.join("\n"));
        let setbacks = fx.cost().setbacks;
        assert_eq!(setbacks.len(), 20);
        assert_eq!(setbacks[0].gate, "checks");
        assert_eq!(setbacks[0].round, 1);
        assert_eq!(setbacks[0].detail.chars().count(), 300);
        assert_eq!(setbacks[1].detail, "finding 2");
        assert_eq!(setbacks[19].detail, "finding 20");
    }

    #[test]
    fn a_job_without_gates_has_no_setbacks() {
        assert!(Fx::new().cost().setbacks.is_empty());
    }

    /// A temporary state folder whose board grows with each job added.
    struct CostFx {
        dir: tempfile::TempDir,
        paths: Paths,
        jobs: std::cell::RefCell<Vec<(String, String)>>,
    }

    impl CostFx {
        fn new() -> CostFx {
            let dir = tempfile::tempdir().expect("tempdir");
            let jobs = dir.path().join("jobs");
            std::fs::create_dir_all(&jobs).expect("jobs folder");
            let paths = Paths::from_project(&dir.path().join("state"), &jobs);
            CostFx {
                dir,
                paths,
                jobs: Default::default(),
            }
        }

        /// A job id is at least three digits, so `1` becomes `001`.
        fn full_id(id: &str) -> String {
            format!("{id:0>3}")
        }

        fn folder(&self, id: &str) -> std::path::PathBuf {
            self.paths.sdd.join(format!("d{}", Self::full_id(id)))
        }

        /// A job with one builder run of `output` tokens and a `diff-cap` line when `lines` is given.
        fn job(&self, id: &str, stage: &str, lines: Option<u64>, output: u64) {
            let log = run_line("builder", 1, &format!(r#""secs":5,"output":{output}"#));
            self.job_with_log(id, stage, lines, Some(&log));
        }

        fn job_with_log(&self, id: &str, stage: &str, lines: Option<u64>, log: Option<&str>) {
            let folder = self.folder(id);
            std::fs::create_dir_all(&folder).expect("job folder");
            if let Some(log) = log {
                std::fs::write(folder.join(USAGE_FILE), log).expect("log");
            }
            if let Some(lines) = lines {
                let gate = gate_line("diff-cap", "pass", 1, &format!("{lines} / 4000 lines"));
                std::fs::write(folder.join(GATES_FILE), gate).expect("gates");
            }
            self.jobs
                .borrow_mut()
                .push((Self::full_id(id), stage.into()));
        }

        fn load(&self, id: &str) -> CostView {
            let jobs: Vec<String> = self
                .jobs
                .borrow()
                .iter()
                .map(|(id, stage)| {
                    format!(
                        r#"{{"id":"{id}","dir":"d{id}","slug":"s","created":"2026-12-29","feature":"f","branch":"factory/x","stage":"{stage}","round":0,"stage_since":1.0,"reviews":{{}}}}"#
                    )
                })
                .collect();
            let board: Board = serde_json::from_str(&format!(r#"{{"jobs":[{}]}}"#, jobs.join(",")))
                .expect("board");
            match load_cost(&self.paths, &board, &Self::full_id(id)) {
                CostLoad::Found(view) => *view,
                other => panic!("expected a cost, got {other:?}"),
            }
        }
    }

    #[test]
    fn peers_of_similar_size_are_preferred() {
        let fx = CostFx::new();
        fx.job("1", "review", Some(1000), 100);
        for (id, lines) in [
            ("2", 500),
            ("3", 900),
            ("4", 1000),
            ("5", 1100),
            ("6", 2000),
        ] {
            fx.job(id, "merged", Some(lines), 10);
        }
        fx.job("7", "merged", Some(9000), 999);
        let typical = fx.load("1").typical.expect("typical");
        assert_eq!(
            (typical.jobs, typical.min_lines, typical.max_lines),
            (5, Some(500), Some(2000))
        );
        assert_eq!(typical.summary.lines, Some(1000));
        assert_eq!(typical.summary.runs, 1);
        assert_eq!(typical.summary.secs, Some(5));
    }

    #[test]
    fn too_few_of_similar_size_uses_all_peers() {
        let fx = CostFx::new();
        fx.job("1", "review", Some(1000), 100);
        for id in ["2", "3", "4", "5"] {
            fx.job(id, "merged", Some(1000), 10);
        }
        for id in ["6", "7", "8"] {
            fx.job(id, "merged", Some(9000), 10);
        }
        let typical = fx.load("1").typical.expect("typical");
        assert_eq!(
            (typical.jobs, typical.min_lines, typical.max_lines),
            (7, None, None)
        );
    }

    #[test]
    fn fewer_than_five_peers_is_no_typical() {
        let fx = CostFx::new();
        fx.job("1", "review", Some(1000), 100);
        for id in ["2", "3", "4", "5"] {
            fx.job(id, "merged", Some(1000), 10);
        }
        assert_eq!(fx.load("1").typical, None);
    }

    #[test]
    fn unmerged_unpriced_and_logless_jobs_are_no_peers() {
        let fx = CostFx::new();
        fx.job("1", "review", Some(1000), 100);
        for id in ["2", "3", "4", "5", "6"] {
            fx.job(id, "merged", Some(1000), 10);
        }
        fx.job("7", "build", Some(1000), 10);
        fx.job_with_log(
            "8",
            "merged",
            Some(1000),
            Some(r#"{"role":"builder","model":"gpt-x","output":7,"usage_v":4}"#),
        );
        fx.job_with_log("9", "merged", Some(1000), None);
        assert_eq!(fx.load("1").typical.expect("typical").jobs, 5);
    }

    #[test]
    fn a_job_with_no_changed_lines_uses_all_peers() {
        let fx = CostFx::new();
        fx.job("1", "review", Some(0), 100);
        for id in ["2", "3", "4"] {
            fx.job(id, "merged", Some(100), 10);
        }
        for id in ["5", "6", "7"] {
            fx.job(id, "merged", Some(5000), 10);
        }
        let typical = fx.load("1").typical.expect("typical");
        assert_eq!(
            (typical.jobs, typical.min_lines, typical.max_lines),
            (6, None, None)
        );
    }

    #[test]
    fn a_job_without_a_diff_cap_uses_all_peers() {
        let fx = CostFx::new();
        fx.job("1", "review", None, 100);
        for (id, lines) in [("2", 100), ("3", 200), ("4", 300), ("5", 5000), ("6", 9000)] {
            fx.job(id, "merged", Some(lines), 10);
        }
        let view = fx.load("1");
        assert_eq!(view.summary.lines, None);
        let typical = view.typical.expect("typical");
        assert_eq!(
            (typical.jobs, typical.min_lines, typical.max_lines),
            (5, None, None)
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_log_is_no_peer() {
        let fx = CostFx::new();
        fx.job("1", "review", Some(1000), 100);
        for id in ["2", "3", "4", "5", "6"] {
            fx.job(id, "merged", Some(1000), 10);
        }
        let outside = fx.dir.path().join("outside.jsonl");
        std::fs::copy(fx.folder("6").join(USAGE_FILE), &outside).expect("copy");
        std::fs::remove_file(fx.folder("6").join(USAGE_FILE)).expect("remove");
        std::os::unix::fs::symlink(&outside, fx.folder("6").join(USAGE_FILE)).expect("link");
        assert_eq!(fx.load("1").typical, None);
    }

    #[test]
    fn the_median_of_an_even_count_is_the_middle_mean() {
        assert_eq!(median(vec![1, 4, 10, 100]), Some(7));
        assert_eq!(median(vec![9, 1, 5]), Some(5));
        assert_eq!(median(Vec::new()), None);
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
