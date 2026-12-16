// SPDX-License-Identifier: GPL-3.0-or-later

//! Local AI coding-tool usage accounting.
//!
//! Reads the session logs Claude Code writes under `~/.claude/projects` (read-only,
//! nothing leaves the machine), de-duplicates API responses, and totals tokens and an
//! *estimated* cost at Anthropic's published per-token list prices.
//!
//! The scanner is incremental: each log file is remembered by byte offset, so a refresh
//! only parses lines appended since the previous pass.

use chrono::{DateTime, Duration as ChronoDuration, Local, NaiveDate, TimeZone};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Records older than this are dropped (the longest window shown is 30 days).
pub const RETENTION_DAYS: i64 = 32;
/// Days shown in the daily history chart.
pub const DAILY_HISTORY_DAYS: usize = 14;
/// Activity within this window marks the tool as "active now".
pub const ACTIVE_WINDOW_MS: i64 = 5 * 60 * 1000;
/// Web search server tool: $10 per 1,000 searches.
const WEB_SEARCH_USD: f64 = 0.01;

// ── Pricing ─────────────────────────────────────────────────────────────────

/// USD per million tokens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModelPrice {
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
}

/// Anthropic first-party list prices. Cache writes are derived: 1.25× input for the
/// 5-minute TTL and 2× input for the 1-hour TTL. Ordered so the most specific id wins.
const PRICES: &[(&str, ModelPrice)] = &[
    ("claude-fable-5-2", p(8.0, 40.0, 0.20)),
    ("claude-mythos-5-2", p(8.0, 40.0, 0.20)),
    ("claude-fable-5-1", p(10.0, 50.0, 0.25)),
    ("claude-mythos-5-1", p(10.0, 50.0, 0.25)),
    ("claude-fable-5", p(10.0, 50.0, 1.00)),
    ("claude-mythos-5", p(10.0, 50.0, 1.00)),
    ("claude-opus-5-5", p(4.0, 20.0, 0.20)),
    ("claude-opus-5", p(5.0, 25.0, 0.50)),
    ("claude-opus-4-8", p(5.0, 25.0, 0.50)),
    ("claude-opus-4-7", p(5.0, 25.0, 0.50)),
    ("claude-opus-4-6", p(5.0, 25.0, 0.50)),
    ("claude-opus-4-5", p(5.0, 25.0, 0.50)),
    ("claude-opus-4-1", p(15.0, 75.0, 1.50)),
    ("claude-opus-4", p(15.0, 75.0, 1.50)),
    ("claude-sonnet-5-5", p(2.0, 10.0, 0.10)),
    ("claude-sonnet-5", p(2.0, 10.0, 0.20)),
    ("claude-sonnet-4", p(3.0, 15.0, 0.30)),
    ("claude-3-7-sonnet", p(3.0, 15.0, 0.30)),
    ("claude-3-5-sonnet", p(3.0, 15.0, 0.30)),
    ("claude-haiku-5-5", p(0.10, 0.50, 0.01)),
    ("claude-haiku-4-5", p(1.0, 5.0, 0.10)),
    ("claude-3-5-haiku", p(0.80, 4.0, 0.08)),
    ("claude-3-haiku", p(0.25, 1.25, 0.03)),
];

const fn p(input: f64, output: f64, cache_read: f64) -> ModelPrice {
    ModelPrice {
        input,
        output,
        cache_read,
    }
}

/// Looks up list pricing for a model id such as `claude-opus-5-5`,
/// `claude-sonnet-4-5-20250929` or `claude-opus-4-6[1m]`.
pub fn price_for(model: &str) -> Option<ModelPrice> {
    let m = model.trim().to_ascii_lowercase();
    let m = m.strip_prefix("anthropic.").unwrap_or(&m);
    PRICES.iter().find_map(|(prefix, price)| {
        let rest = m.strip_prefix(prefix)?;
        match rest.chars().next() {
            None | Some('-') | Some('[') | Some('@') | Some(':') => Some(*price),
            _ => None,
        }
    })
}

/// Human name for a model id: `claude-opus-5-5` → `Opus 5.5`.
pub fn model_display_name(model: &str) -> String {
    let m = model.trim().to_ascii_lowercase();
    let m = m.split('[').next().unwrap_or(&m);
    let Some(rest) = m.strip_prefix("claude-") else {
        return model.to_string();
    };
    let mut family = String::new();
    let mut version: Vec<&str> = Vec::new();
    for part in rest.split('-') {
        let is_date = part.len() == 8 && part.chars().all(|c| c.is_ascii_digit());
        if is_date {
            break;
        }
        if part.chars().all(|c| c.is_ascii_digit()) {
            version.push(part);
        } else if family.is_empty() {
            let mut c = part.chars();
            if let Some(first) = c.next() {
                family = first.to_uppercase().chain(c).collect();
            }
        }
    }
    if family.is_empty() {
        return model.to_string();
    }
    if version.is_empty() {
        family
    } else {
        format!("{family} {}", version.join("."))
    }
}

// ── Records ────────────────────────────────────────────────────────────────

/// One billed API response.
#[derive(Debug, Clone, PartialEq)]
pub struct UsageRecord {
    pub ts_ms: i64,
    pub model: String,
    pub session_id: String,
    pub project: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_write_5m_tokens: u64,
    pub cache_write_1h_tokens: u64,
    pub cache_read_tokens: u64,
    pub web_searches: u64,
    pub fast: bool,
    pub cost_usd: f64,
    pub priced: bool,
}

impl UsageRecord {
    pub fn total_tokens(&self) -> u64 {
        self.input_tokens
            + self.output_tokens
            + self.cache_write_5m_tokens
            + self.cache_write_1h_tokens
            + self.cache_read_tokens
    }

    fn compute_cost(&mut self) {
        let Some(pr) = price_for(&self.model) else {
            self.priced = false;
            self.cost_usd = self.web_searches as f64 * WEB_SEARCH_USD;
            return;
        };
        let per = |tokens: u64, usd_per_m: f64| tokens as f64 * usd_per_m / 1_000_000.0;
        let mut tokens_cost = per(self.input_tokens, pr.input)
            + per(self.output_tokens, pr.output)
            + per(self.cache_write_5m_tokens, pr.input * 1.25)
            + per(self.cache_write_1h_tokens, pr.input * 2.0)
            + per(self.cache_read_tokens, pr.cache_read);
        if self.fast {
            // Fast mode is billed at 2× the standard rates on every model that offers it.
            tokens_cost *= 2.0;
        }
        self.priced = true;
        self.cost_usd = tokens_cost + self.web_searches as f64 * WEB_SEARCH_USD;
    }
}

#[derive(Deserialize)]
struct RawLine {
    #[serde(default)]
    timestamp: Option<String>,
    #[serde(rename = "sessionId", default)]
    session_id: Option<String>,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(rename = "requestId", default)]
    request_id: Option<String>,
    #[serde(default)]
    message: Option<RawMessage>,
    #[serde(default)]
    attachment: Option<RawAttachment>,
}

#[derive(Deserialize)]
struct RawMessage {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    usage: Option<RawUsage>,
}

#[derive(Deserialize)]
struct RawAttachment {
    #[serde(default)]
    sent: Option<RawSent>,
    #[serde(default)]
    came: Option<RawCame>,
}

#[derive(Deserialize)]
struct RawSent {
    #[serde(default)]
    model: Option<String>,
}

#[derive(Deserialize)]
struct RawCame {
    #[serde(rename = "requestId", default)]
    request_id: Option<String>,
    #[serde(default)]
    usage: Option<RawUsage>,
}

#[derive(Deserialize, Default)]
struct RawUsage {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
    #[serde(default)]
    cache_creation_input_tokens: u64,
    #[serde(default)]
    cache_read_input_tokens: u64,
    #[serde(default)]
    cache_creation: Option<RawCacheCreation>,
    #[serde(default)]
    server_tool_use: Option<RawServerTools>,
    #[serde(default)]
    speed: Option<String>,
}

#[derive(Deserialize, Default)]
struct RawCacheCreation {
    #[serde(default)]
    ephemeral_5m_input_tokens: u64,
    #[serde(default)]
    ephemeral_1h_input_tokens: u64,
}

#[derive(Deserialize, Default)]
struct RawServerTools {
    #[serde(default)]
    web_search_requests: u64,
}

/// Per-file parse context: model ids announced by a request line that the matching
/// response line (in sub-agent / compaction logs) does not repeat.
#[derive(Debug, Default, Clone)]
pub struct LineContext {
    pending_model: Option<String>,
}

/// Parses one Claude Code log line. Returns the de-duplication key and the record.
pub fn parse_claude_line(line: &str, ctx: &mut LineContext) -> Option<(String, UsageRecord)> {
    // Cheap pre-filter: almost every line carries no usage and must not be JSON-parsed.
    let has_usage = line.contains("\"usage\"");
    if !has_usage && !line.contains("\"model_call\"") {
        return None;
    }
    let raw: RawLine = serde_json::from_str(line).ok()?;

    let (key, model, usage) = if let Some(msg) = raw.message.filter(|m| m.usage.is_some()) {
        let key = msg.id.or(raw.request_id)?;
        (key, msg.model.unwrap_or_default(), msg.usage?)
    } else {
        let att = raw.attachment?;
        if let Some(model) = att.sent.and_then(|s| s.model) {
            ctx.pending_model = Some(model);
        }
        let came = att.came?;
        let usage = came.usage?;
        let key = came.request_id.or(raw.request_id)?;
        (key, ctx.pending_model.take().unwrap_or_default(), usage)
    };

    if model.is_empty() || model.starts_with('<') {
        // "<synthetic>" entries are local placeholders, not API calls.
        return None;
    }
    let ts_ms = raw
        .timestamp
        .as_deref()
        .and_then(|t| DateTime::parse_from_rfc3339(t).ok())
        .map(|d| d.timestamp_millis())?;

    let (w5, w1) = match usage.cache_creation {
        Some(cc) if cc.ephemeral_5m_input_tokens + cc.ephemeral_1h_input_tokens > 0 => {
            (cc.ephemeral_5m_input_tokens, cc.ephemeral_1h_input_tokens)
        }
        _ => (usage.cache_creation_input_tokens, 0),
    };
    let mut rec = UsageRecord {
        ts_ms,
        model,
        session_id: raw.session_id.unwrap_or_default(),
        project: raw
            .cwd
            .as_deref()
            .and_then(|c| Path::new(c).file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        input_tokens: usage.input_tokens,
        output_tokens: usage.output_tokens,
        cache_write_5m_tokens: w5,
        cache_write_1h_tokens: w1,
        cache_read_tokens: usage.cache_read_input_tokens,
        web_searches: usage.server_tool_use.map_or(0, |s| s.web_search_requests),
        fast: usage.speed.as_deref() == Some("fast"),
        cost_usd: 0.0,
        priced: false,
    };
    if rec.total_tokens() == 0 && rec.web_searches == 0 {
        return None;
    }
    rec.compute_cost();
    Some((key, rec))
}

// ── Summary types (sent over D-Bus as JSON) ────────────────────────────────

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AiUsageTotals {
    pub requests: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_write_tokens: u64,
    pub cache_read_tokens: u64,
    pub cost_usd: f64,
}

impl AiUsageTotals {
    pub fn total_tokens(&self) -> u64 {
        self.input_tokens + self.output_tokens + self.cache_write_tokens + self.cache_read_tokens
    }

    fn add(&mut self, r: &UsageRecord) {
        self.requests += 1;
        self.input_tokens += r.input_tokens;
        self.output_tokens += r.output_tokens;
        self.cache_write_tokens += r.cache_write_5m_tokens + r.cache_write_1h_tokens;
        self.cache_read_tokens += r.cache_read_tokens;
        self.cost_usd += r.cost_usd;
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AiModelUsage {
    pub model: String,
    pub display_name: String,
    pub totals: AiUsageTotals,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AiDayUsage {
    /// Local calendar date, `YYYY-MM-DD`.
    pub date: String,
    pub totals: AiUsageTotals,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AiSessionUsage {
    pub session_id: String,
    pub project: String,
    pub model: String,
    pub first_ms: i64,
    pub last_ms: i64,
    pub totals: AiUsageTotals,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AiUsageSummary {
    pub generated_ms: i64,
    pub tool: String,
    /// Log directories that exist and were read.
    pub sources: Vec<String>,
    pub files_tracked: usize,
    pub today: AiUsageTotals,
    pub last_7_days: AiUsageTotals,
    pub last_30_days: AiUsageTotals,
    pub last_hour: AiUsageTotals,
    /// Sorted by cost, highest first (last 30 days).
    pub models: Vec<AiModelUsage>,
    /// Oldest → newest, one entry per day including empty days.
    pub daily: Vec<AiDayUsage>,
    /// Most recently active first.
    pub sessions: Vec<AiSessionUsage>,
    pub last_activity_ms: Option<i64>,
    /// Model ids seen without a known price (their tokens are counted, cost is not).
    pub unpriced_models: Vec<String>,
    /// Plan usage limits, when the Claude desktop app has recorded them.
    #[serde(default)]
    pub plan_limits: Option<AiPlanLimits>,
}

/// The small slice of [`AiUsageSummary`] carried in every telemetry snapshot.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AiUsageBrief {
    pub today_cost_usd: f64,
    pub today_tokens: u64,
    pub today_requests: u64,
    pub last_7_days_cost_usd: f64,
    pub active: bool,
    pub last_activity_ms: Option<i64>,
    pub has_data: bool,
    /// Share of the rolling 5-hour plan limit used, 0–100 (None if unknown or stale).
    #[serde(default)]
    pub five_hour_pct: Option<f64>,
    /// Share of the weekly plan limit used, 0–100 (None if unknown or stale).
    #[serde(default)]
    pub seven_day_pct: Option<f64>,
}

impl AiUsageSummary {
    pub fn brief(&self, now_ms: i64) -> AiUsageBrief {
        AiUsageBrief {
            today_cost_usd: self.today.cost_usd,
            today_tokens: self.today.total_tokens(),
            today_requests: self.today.requests,
            last_7_days_cost_usd: self.last_7_days.cost_usd,
            active: self
                .last_activity_ms
                .is_some_and(|t| now_ms - t <= ACTIVE_WINDOW_MS),
            last_activity_ms: self.last_activity_ms,
            has_data: self.last_30_days.requests > 0,
            five_hour_pct: self
                .plan_limits
                .as_ref()
                .and_then(|p| p.five_hour_now(now_ms)),
            seven_day_pct: self
                .plan_limits
                .as_ref()
                .and_then(|p| p.seven_day_now(now_ms)),
        }
    }
}

// ── Plan limits (Claude desktop app) ────────────────────────────────────────

const FIVE_HOURS_MS: i64 = 5 * 3_600_000;
const SEVEN_DAYS_MS: i64 = 7 * 86_400_000;

/// One reading of the subscription limits, as percentages used.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AiPlanLimitSample {
    pub ts_ms: i64,
    pub five_hour_pct: Option<f64>,
    pub seven_day_pct: Option<f64>,
}

/// Claude plan usage limits, read from the history the Claude desktop app keeps
/// (`~/.config/Claude/plan-usage-history.json`, refreshed about every 15 minutes while
/// the app runs). Kairo never contacts Anthropic itself.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AiPlanLimits {
    /// The most recent reading.
    pub latest: AiPlanLimitSample,
    /// Readings from the last 7 days for the same account, oldest → newest.
    pub history: Vec<AiPlanLimitSample>,
    pub source: String,
}

impl AiPlanLimits {
    /// The 5-hour figure, or None once its window must have rolled over since the reading.
    pub fn five_hour_now(&self, now_ms: i64) -> Option<f64> {
        (now_ms - self.latest.ts_ms < FIVE_HOURS_MS)
            .then_some(self.latest.five_hour_pct)
            .flatten()
    }

    /// The weekly figure, or None once a week has passed since the reading.
    pub fn seven_day_now(&self, now_ms: i64) -> Option<f64> {
        (now_ms - self.latest.ts_ms < SEVEN_DAYS_MS)
            .then_some(self.latest.seven_day_pct)
            .flatten()
    }
}

/// Where the Claude desktop app keeps its plan usage history.
pub fn default_plan_limits_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("Claude").join("plan-usage-history.json"))
}

#[derive(Deserialize)]
struct RawPlanHistory {
    #[serde(default)]
    samples: Vec<RawPlanSample>,
}

#[derive(Deserialize)]
struct RawPlanSample {
    t: i64,
    #[serde(default)]
    org: Option<String>,
    #[serde(default)]
    u: RawPlanUsage,
}

#[derive(Deserialize, Default)]
struct RawPlanUsage {
    fh: Option<f64>,
    sd: Option<f64>,
}

/// Parses the desktop app's history. Returns None when there is no usable reading
/// from the last 7 days.
pub fn parse_plan_limits(json: &str, now_ms: i64, source: &str) -> Option<AiPlanLimits> {
    let raw: RawPlanHistory = serde_json::from_str(json).ok()?;
    let clamp = |v: Option<f64>| v.filter(|x| x.is_finite()).map(|x| x.clamp(0.0, 100.0));
    let newest = raw
        .samples
        .iter()
        .filter(|s| s.t <= now_ms + 60_000 && (s.u.fh.is_some() || s.u.sd.is_some()))
        .max_by_key(|s| s.t)?;
    if now_ms - newest.t >= SEVEN_DAYS_MS {
        return None;
    }
    let org = newest.org.clone();
    let mut history: Vec<AiPlanLimitSample> = raw
        .samples
        .iter()
        .filter(|s| s.org == org && now_ms - s.t < SEVEN_DAYS_MS && s.t <= newest.t)
        .map(|s| AiPlanLimitSample {
            ts_ms: s.t,
            five_hour_pct: clamp(s.u.fh),
            seven_day_pct: clamp(s.u.sd),
        })
        .collect();
    history.sort_by_key(|s| s.ts_ms);
    Some(AiPlanLimits {
        latest: AiPlanLimitSample {
            ts_ms: newest.t,
            five_hour_pct: clamp(newest.u.fh),
            seven_day_pct: clamp(newest.u.sd),
        },
        history,
        source: source.to_string(),
    })
}

/// Re-reads the desktop app's history only when the file changes.
#[derive(Debug, Default)]
pub struct PlanLimitsReader {
    path: Option<PathBuf>,
    modified: Option<SystemTime>,
    raw: Option<String>,
}

impl PlanLimitsReader {
    pub fn new(path: Option<PathBuf>) -> Self {
        Self {
            path,
            ..Default::default()
        }
    }

    pub fn read(&mut self, now_ms: i64) -> Option<AiPlanLimits> {
        let path = self.path.as_ref()?;
        let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        if modified.is_none() {
            self.raw = None;
            self.modified = None;
            return None;
        }
        if modified != self.modified {
            // A small file (a few KiB); cap it so a corrupt one cannot balloon memory.
            self.raw = std::fs::read_to_string(path)
                .ok()
                .filter(|s| s.len() <= 1024 * 1024);
            self.modified = modified;
        }
        let source = display_home_relative(path);
        parse_plan_limits(self.raw.as_deref()?, now_ms, &source)
    }
}

fn display_home_relative(path: &Path) -> String {
    match dirs::home_dir().and_then(|h| path.strip_prefix(h).ok().map(Path::to_path_buf)) {
        Some(rel) => format!("~/{}", rel.display()),
        None => path.display().to_string(),
    }
}

/// `$0.42`, `$12.30`, `$184`, `$1.2k`.
pub fn format_usd(v: f64) -> String {
    let v = v.max(0.0);
    if v < 100.0 {
        format!("${v:.2}")
    } else if v < 1000.0 {
        format!("${v:.0}")
    } else if v < 1_000_000.0 {
        format!("${:.1}k", v / 1000.0)
    } else {
        format!("${:.1}M", v / 1_000_000.0)
    }
}

/// `5h 42% · Wk 18%`; either part is left out when unknown. None if both are.
pub fn format_plan_limits(five_hour: Option<f64>, seven_day: Option<f64>) -> Option<String> {
    match (five_hour, seven_day) {
        (Some(f), Some(w)) => Some(format!("5h {f:.0}% · Wk {w:.0}%")),
        (Some(f), None) => Some(format!("5h {f:.0}%")),
        (None, Some(w)) => Some(format!("Wk {w:.0}%")),
        (None, None) => None,
    }
}

/// `950`, `12.4K`, `3.21M`, `1.05B`.
pub fn format_tokens(n: u64) -> String {
    let f = n as f64;
    if n < 1000 {
        n.to_string()
    } else if n < 1_000_000 {
        format!("{:.1}K", f / 1e3)
    } else if n < 1_000_000_000 {
        format!("{:.2}M", f / 1e6)
    } else {
        format!("{:.2}B", f / 1e9)
    }
}

// ── Incremental scanner ─────────────────────────────────────────────────────

#[derive(Debug, Default)]
struct FileCursor {
    offset: u64,
    ctx: LineContext,
}

/// Incrementally tails every Claude Code log under the configured roots.
pub struct ClaudeCodeScanner {
    roots: Vec<PathBuf>,
    files: HashMap<PathBuf, FileCursor>,
    /// De-duplication key → record timestamp (Claude Code logs one line per content
    /// block, each repeating the same response usage).
    seen: HashMap<String, i64>,
    records: Vec<UsageRecord>,
}

/// Claude Code's log roots: every `$CLAUDE_CONFIG_DIR` entry, else `~/.claude` and
/// `~/.config/claude`, each with `/projects` appended.
pub fn default_claude_roots() -> Vec<PathBuf> {
    let mut bases: Vec<PathBuf> = Vec::new();
    if let Ok(v) = std::env::var("CLAUDE_CONFIG_DIR") {
        bases.extend(
            v.split([',', ':'])
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from),
        );
    }
    if bases.is_empty()
        && let Some(home) = dirs::home_dir()
    {
        bases.push(home.join(".claude"));
        bases.push(home.join(".config/claude"));
    }
    bases.into_iter().map(|b| b.join("projects")).collect()
}

impl ClaudeCodeScanner {
    pub fn new(roots: Vec<PathBuf>) -> Self {
        Self {
            roots,
            files: HashMap::new(),
            seen: HashMap::new(),
            records: Vec::new(),
        }
    }

    pub fn records(&self) -> &[UsageRecord] {
        &self.records
    }

    /// Reads whatever was appended since the last call. Returns new record count.
    pub fn refresh(&mut self, now_ms: i64) -> usize {
        let cutoff_ms = now_ms - RETENTION_DAYS * 86_400_000;
        let cutoff_time =
            SystemTime::UNIX_EPOCH + std::time::Duration::from_millis(cutoff_ms.max(0) as u64);

        let mut found: Vec<(PathBuf, u64)> = Vec::new();
        for root in &self.roots {
            collect_logs(root, 0, cutoff_time, &mut found);
        }

        let mut added = 0;
        let mut live = std::collections::HashSet::with_capacity(found.len());
        for (path, len) in found {
            live.insert(path.clone());
            let cursor = self.files.entry(path.clone()).or_default();
            if len < cursor.offset {
                // Truncated or replaced: re-read; de-duplication drops repeats.
                *cursor = FileCursor::default();
            }
            if len == cursor.offset {
                continue;
            }
            let Ok(file) = File::open(&path) else {
                continue;
            };
            let mut reader = BufReader::with_capacity(64 * 1024, file);
            if reader.seek(SeekFrom::Start(cursor.offset)).is_err() {
                continue;
            }
            let mut buf = Vec::with_capacity(8 * 1024);
            loop {
                buf.clear();
                let Ok(n) = reader.read_until(b'\n', &mut buf) else {
                    break;
                };
                if n == 0 || buf.last() != Some(&b'\n') {
                    // EOF, or a line still being written: pick it up next time.
                    break;
                }
                cursor.offset += n as u64;
                let Ok(line) = std::str::from_utf8(&buf) else {
                    continue;
                };
                let Some((key, rec)) = parse_claude_line(line, &mut cursor.ctx) else {
                    continue;
                };
                if rec.ts_ms < cutoff_ms || self.seen.contains_key(&key) {
                    continue;
                }
                self.seen.insert(key, rec.ts_ms);
                self.records.push(rec);
                added += 1;
            }
        }
        // Forget files that disappeared or aged out so the map cannot grow forever.
        self.files.retain(|p, _| live.contains(p));

        self.records.retain(|r| r.ts_ms >= cutoff_ms);
        self.seen.retain(|_, ts| *ts >= cutoff_ms);
        added
    }

    pub fn summary(&self, now_ms: i64) -> AiUsageSummary {
        summarize(
            &self.records,
            now_ms,
            self.roots
                .iter()
                .filter(|r| r.is_dir())
                .map(|r| r.display().to_string())
                .collect(),
            self.files.len(),
        )
    }
}

fn collect_logs(dir: &Path, depth: u8, cutoff: SystemTime, out: &mut Vec<(PathBuf, u64)>) {
    if depth > 5 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else { continue };
        let path = entry.path();
        if ft.is_dir() {
            // Skip bulky non-log folders Claude Code keeps next to transcripts.
            let name = entry.file_name();
            if name == "tool-results" || name == "memory" {
                continue;
            }
            collect_logs(&path, depth + 1, cutoff, out);
        } else if ft.is_file() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !(name.ends_with(".jsonl") || name.ends_with(".jsonl.record")) {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if meta.modified().is_ok_and(|m| m < cutoff) {
                continue;
            }
            out.push((path, meta.len()));
        }
    }
}

fn local_date(ts_ms: i64) -> Option<NaiveDate> {
    Local
        .timestamp_millis_opt(ts_ms)
        .single()
        .map(|d| d.date_naive())
}

/// Aggregates records into the windows shown by the panel (local calendar days).
pub fn summarize(
    records: &[UsageRecord],
    now_ms: i64,
    sources: Vec<String>,
    files_tracked: usize,
) -> AiUsageSummary {
    let today = local_date(now_ms).unwrap_or_default();
    let week_start = today - ChronoDuration::days(6);
    let month_start = today - ChronoDuration::days(29);
    let daily_start = today - ChronoDuration::days(DAILY_HISTORY_DAYS as i64 - 1);

    let mut s = AiUsageSummary {
        generated_ms: now_ms,
        tool: "Claude Code".to_string(),
        sources,
        files_tracked,
        ..Default::default()
    };
    let mut models: BTreeMap<String, AiUsageTotals> = BTreeMap::new();
    let mut days: BTreeMap<NaiveDate, AiUsageTotals> = BTreeMap::new();
    let mut sessions: HashMap<String, AiSessionUsage> = HashMap::new();
    let mut unpriced: std::collections::BTreeSet<String> = Default::default();

    for r in records {
        let Some(day) = local_date(r.ts_ms) else {
            continue;
        };
        if day < month_start || day > today {
            continue;
        }
        s.last_activity_ms = Some(s.last_activity_ms.map_or(r.ts_ms, |t| t.max(r.ts_ms)));
        s.last_30_days.add(r);
        if day >= week_start {
            s.last_7_days.add(r);
        }
        if day == today {
            s.today.add(r);
        }
        if now_ms - r.ts_ms <= 3_600_000 {
            s.last_hour.add(r);
        }
        if day >= daily_start {
            days.entry(day).or_default().add(r);
        }
        models.entry(r.model.clone()).or_default().add(r);
        if !r.priced {
            unpriced.insert(r.model.clone());
        }

        let key = if r.session_id.is_empty() {
            format!("{}:{}", r.project, day)
        } else {
            r.session_id.clone()
        };
        let sess = sessions.entry(key).or_insert_with(|| AiSessionUsage {
            session_id: r.session_id.clone(),
            project: r.project.clone(),
            model: r.model.clone(),
            first_ms: r.ts_ms,
            last_ms: r.ts_ms,
            totals: AiUsageTotals::default(),
        });
        sess.first_ms = sess.first_ms.min(r.ts_ms);
        if r.ts_ms >= sess.last_ms {
            sess.last_ms = r.ts_ms;
            sess.model = r.model.clone();
            if !r.project.is_empty() {
                sess.project = r.project.clone();
            }
        }
        sess.totals.add(r);
    }

    s.models = models
        .into_iter()
        .map(|(model, totals)| AiModelUsage {
            display_name: model_display_name(&model),
            model,
            totals,
        })
        .collect();
    s.models.sort_by(|a, b| {
        b.totals
            .cost_usd
            .total_cmp(&a.totals.cost_usd)
            .then(b.totals.total_tokens().cmp(&a.totals.total_tokens()))
    });

    s.daily = (0..DAILY_HISTORY_DAYS as i64)
        .map(|i| {
            let d = daily_start + ChronoDuration::days(i);
            AiDayUsage {
                date: d.format("%Y-%m-%d").to_string(),
                totals: days.remove(&d).unwrap_or_default(),
            }
        })
        .collect();

    let mut sess: Vec<AiSessionUsage> = sessions.into_values().collect();
    sess.sort_by_key(|s| std::cmp::Reverse(s.last_ms));
    sess.truncate(12);
    s.sessions = sess;
    s.unpriced_models = unpriced.into_iter().collect();
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn assistant_line(id: &str, ts: &str, model: &str, usage: &str) -> String {
        format!(
            r#"{{"type":"assistant","timestamp":"{ts}","sessionId":"s1","cwd":"/home/u/code/kairo","requestId":"req_{id}","message":{{"id":"{id}","model":"{model}","role":"assistant","content":[{{"type":"text","text":"usage is fine"}}],"usage":{usage}}}}}"#
        )
    }

    #[test]
    fn prices_match_most_specific_model_id() {
        assert_eq!(price_for("claude-opus-5-5").unwrap().input, 4.0);
        assert_eq!(price_for("claude-opus-5").unwrap().input, 5.0);
        assert_eq!(price_for("claude-opus-4-1-20250805").unwrap().output, 75.0);
        assert_eq!(price_for("claude-sonnet-4-5-20250929").unwrap().input, 3.0);
        assert_eq!(price_for("claude-opus-4-6[1m]").unwrap().input, 5.0);
        assert_eq!(price_for("claude-fable-5").unwrap().cache_read, 1.0);
        assert_eq!(price_for("claude-fable-5-2").unwrap().cache_read, 0.20);
        assert!(price_for("claude-opus-55").is_none());
        assert!(price_for("gpt-5").is_none());
        assert_eq!(model_display_name("claude-opus-5-5"), "Opus 5.5");
        assert_eq!(
            model_display_name("claude-sonnet-4-5-20250929"),
            "Sonnet 4.5"
        );
        assert_eq!(model_display_name("claude-fable-5"), "Fable 5");
    }

    #[test]
    fn computes_cost_with_cache_ttls_and_fast_mode() {
        let usage = r#"{"input_tokens":1000,"output_tokens":2000,"cache_creation_input_tokens":3000,"cache_read_input_tokens":4000,"cache_creation":{"ephemeral_5m_input_tokens":1000,"ephemeral_1h_input_tokens":2000}}"#;
        let line = assistant_line(
            "msg_1",
            "2026-12-16T10:00:00.000Z",
            "claude-opus-5-5",
            usage,
        );
        let (key, rec) = parse_claude_line(&line, &mut LineContext::default()).unwrap();
        assert_eq!(key, "msg_1");
        assert_eq!(rec.project, "kairo");
        assert_eq!(rec.total_tokens(), 10_000);
        // 1000*4 + 2000*20 + 1000*5 + 2000*8 + 4000*0.2 = 65,800 µ$ = $0.0658
        assert!((rec.cost_usd - 0.0658).abs() < 1e-9, "{}", rec.cost_usd);

        let fast = format!(r#"{},"speed":"fast"}}"#, &usage[..usage.len() - 1]);
        let line = assistant_line("msg_2", "2026-12-16T10:00:00Z", "claude-opus-5-5", &fast);
        let (_, rec) = parse_claude_line(&line, &mut LineContext::default()).unwrap();
        assert!(rec.fast);
        assert!((rec.cost_usd - 0.1316).abs() < 1e-9, "{}", rec.cost_usd);
    }

    #[test]
    fn reads_subagent_attachment_usage_and_skips_noise() {
        let mut ctx = LineContext::default();
        let sent = r#"{"type":"attachment","timestamp":"2026-12-16T10:00:00Z","sessionId":"s1","attachment":{"type":"model_call","source":"compact","sent":{"model":"claude-sonnet-5-5","max_tokens":1}}}"#;
        assert!(parse_claude_line(sent, &mut ctx).is_none());
        let came = r#"{"type":"attachment","timestamp":"2026-12-16T10:00:05Z","sessionId":"s1","attachment":{"type":"model_call","source":"compact","came":{"requestId":"req_9","usage":{"input_tokens":100,"output_tokens":10}}}}"#;
        let (key, rec) = parse_claude_line(came, &mut ctx).unwrap();
        assert_eq!(key, "req_9");
        assert_eq!(rec.model, "claude-sonnet-5-5");
        assert_eq!(rec.total_tokens(), 110);

        assert!(parse_claude_line(r#"{"type":"user","message":"hi"}"#, &mut ctx).is_none());
        let synthetic = assistant_line(
            "x",
            "2026-12-16T10:00:00Z",
            "<synthetic>",
            r#"{"input_tokens":0,"output_tokens":0}"#,
        );
        assert!(parse_claude_line(&synthetic, &mut ctx).is_none());
    }

    #[test]
    fn scanner_dedupes_blocks_and_reads_appended_lines_only() {
        let dir = std::env::temp_dir().join(format!("kairo-ai-test-{}", std::process::id()));
        let proj = dir.join("projects/-home-u-code-kairo");
        std::fs::create_dir_all(&proj).unwrap();
        let path = proj.join("s1.jsonl");
        let now = chrono::Utc::now();
        let ts = now.to_rfc3339();
        let usage = r#"{"input_tokens":10,"output_tokens":20}"#;
        {
            let mut f = File::create(&path).unwrap();
            // One response logged as three content blocks + an unrelated line.
            for _ in 0..3 {
                writeln!(f, "{}", assistant_line("m1", &ts, "claude-opus-5-5", usage)).unwrap();
            }
            writeln!(
                f,
                r#"{{"type":"user","message":{{"role":"user","content":"x"}}}}"#
            )
            .unwrap();
            // Partial line still being written.
            write!(f, "{{\"type\":\"assistant\"").unwrap();
        }
        let mut sc = ClaudeCodeScanner::new(vec![dir.join("projects")]);
        let now_ms = now.timestamp_millis();
        assert_eq!(sc.refresh(now_ms), 1);
        assert_eq!(sc.refresh(now_ms), 0);
        {
            let mut f = std::fs::OpenOptions::new()
                .append(true)
                .open(&path)
                .unwrap();
            // Finish the partial line (garbage) and append a second response.
            writeln!(f, "}}").unwrap();
            writeln!(f, "{}", assistant_line("m2", &ts, "claude-opus-5-5", usage)).unwrap();
        }
        assert_eq!(sc.refresh(now_ms), 1);
        let s = sc.summary(now_ms);
        assert_eq!(s.today.requests, 2);
        assert_eq!(s.today.total_tokens(), 60);
        assert_eq!(s.models.len(), 1);
        assert_eq!(s.sessions.len(), 1);
        assert_eq!(s.sessions[0].project, "kairo");
        assert_eq!(s.daily.len(), DAILY_HISTORY_DAYS);
        assert!(s.brief(now_ms).active);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn formats_money_and_tokens() {
        assert_eq!(format_usd(0.4219), "$0.42");
        assert_eq!(format_usd(184.4), "$184");
        assert_eq!(format_usd(1234.0), "$1.2k");
        assert_eq!(format_tokens(950), "950");
        assert_eq!(format_tokens(12_400), "12.4K");
        assert_eq!(format_tokens(3_210_000), "3.21M");
    }

    #[test]
    fn plan_limits_use_newest_sample_for_its_account() {
        let now = 1_800_000_000_000_i64;
        let h = 3_600_000;
        let json = format!(
            r#"{{"version":2,"samples":[
                {{"t":{},"org":"a","u":{{"fh":10,"sd":20}}}},
                {{"t":{},"org":"b","u":{{"fh":99,"sd":99}}}},
                {{"t":{},"org":"a","u":{{"fh":42,"sd":18}}}},
                {{"t":{},"org":"a","u":{{"fh":5,"sd":1}}}}
            ]}}"#,
            now - 3 * h,
            now - 2 * h,
            now - h,
            now - 8 * 86_400_000
        );
        let p = parse_plan_limits(&json, now, "test").unwrap();
        assert_eq!(p.latest.five_hour_pct, Some(42.0));
        assert_eq!(p.latest.seven_day_pct, Some(18.0));
        // Other accounts and readings older than a week are left out of the history.
        assert_eq!(p.history.len(), 2);
        assert_eq!(p.five_hour_now(now), Some(42.0));
        // Once five hours pass the 5-hour reading no longer says anything.
        assert_eq!(p.five_hour_now(now + 5 * h), None);
        assert_eq!(p.seven_day_now(now + 5 * h), Some(18.0));

        assert!(parse_plan_limits("not json", now, "x").is_none());
        assert!(parse_plan_limits(r#"{"samples":[]}"#, now, "x").is_none());
    }
}
