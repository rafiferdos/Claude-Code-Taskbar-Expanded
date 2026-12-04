//! What the card shows: the pulse mod's live file, the widget's usage cache,
//! the session list the hooks keep, and the card's own window preferences.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::tasks::{TaskRecord, TaskStatus};

// ---------------------------------------------------------------------------
// pulse-live/live.json (v1 and v2)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Live {
    pub v: u32,
    pub session_id: String,
    pub project: String,
    pub is_working: bool,
    pub started_at: u64,
    pub ended_at: u64,
    pub updated_at: u64,
    pub tools: u32,
    pub tokens: u64,
    pub steps: Vec<Step>,
    pub counts: BTreeMap<String, u32>,
    pub files: Vec<String>,
    pub log: Vec<Act>,
    pub agents: Vec<Agent>,
    pub ctx: Ctx,
    pub sys: Sys,
    pub edits: BTreeMap<String, u32>,
    pub errors: u32,
    pub last_error: String,
    pub slowest: Slowest,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Step {
    pub text: String,
    pub status: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Act {
    pub cat: String,
    pub verb: String,
    pub target: String,
    pub at: u64,
    pub ms: u64,
    pub is_live: bool,
    pub is_error: bool,
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Agent {
    #[serde(rename = "type")]
    pub kind: String,
    pub desc: String,
    /// v1 files listed live agents only.
    #[serde(default = "yes")]
    pub is_live: bool,
    pub is_failed: bool,
    pub start_time: u64,
    pub ended_at: u64,
    pub tokens: u64,
    pub samples: Vec<f64>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Ctx {
    pub percent: f32,
    pub tokens: u64,
    pub window: u64,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Sys {
    pub is_live: bool,
    pub cpu: f32,
    pub used: f64,
    pub total: f64,
    pub cpu_hist: Vec<f32>,
    pub mem_hist: Vec<f32>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Slowest {
    pub verb: String,
    pub target: String,
    pub ms: u64,
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

pub fn live_path() -> PathBuf {
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
    home.join(".claude").join("pulse-live").join("live.json")
}

fn sessions_dir() -> PathBuf {
    live_path().with_file_name("sessions")
}

/// Per-session files written in the last 12 hours (the mod keeps one per session).
fn session_files() -> Vec<(PathBuf, SystemTime)> {
    let cutoff = SystemTime::now() - Duration::from_secs(12 * 3600);
    let mut out: Vec<(PathBuf, SystemTime)> = std::fs::read_dir(sessions_dir())
        .map(|entries| {
            entries
                .flatten()
                .filter_map(|e| Some((e.path(), e.metadata().ok()?.modified().ok()?)))
                .filter(|(_, modified)| *modified > cutoff)
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

/// Which session the card follows: the most recently started working one,
/// else the most recently active. Falls back to the shared file.
fn rank(live: &Live) -> (bool, u64) {
    (live.is_working, if live.is_working { live.started_at } else { live.updated_at.max(live.ended_at) })
}

/// For testing the card by hand: follow one file instead of the sessions.
fn fixture() -> Option<PathBuf> {
    std::env::var_os("PULSE_PIP_FIXTURE").map(PathBuf::from)
}

/// The files whose changes mean the card should re-read.
fn watched() -> Vec<(PathBuf, SystemTime)> {
    let mut files = match fixture() {
        Some(path) => vec![path],
        None => {
            let mut files: Vec<PathBuf> = session_files().into_iter().map(|(p, _)| p).collect();
            files.push(live_path());
            files
        }
    };
    files.retain(|p| p.exists());
    files.into_iter().filter_map(|p| Some((p.clone(), std::fs::metadata(&p).ok()?.modified().ok()?))).collect()
}

pub fn read_live() -> Option<Live> {
    if let Some(path) = fixture() {
        return parse_live(&path);
    }
    session_files()
        .iter()
        .filter_map(|(path, _)| parse_live(path))
        .max_by_key(rank)
        .or_else(|| parse_live(&live_path()))
}

fn parse_live(path: &std::path::Path) -> Option<Live> {
    let mut live: Live = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    live.project = base_name(&live.project);
    live.files = live.files.iter().map(|f| base_name(f)).collect();
    live.edits = live.edits.iter().map(|(f, n)| (base_name(f), *n)).collect();
    live.last_error = tidy(&live.last_error);
    live.slowest.target = tidy(&live.slowest.target);
    for act in &mut live.log {
        act.target = tidy(&act.target);
        // A stopped session has nothing running, whatever its last write said.
        act.is_live &= live.is_working;
        if !act.is_live {
            act.verb = past(&act.verb);
        }
    }
    live.slowest.verb = past(&live.slowest.verb);
    for step in &mut live.steps {
        step.text = tidy(&step.text);
    }
    Some(live)
}

/// An idle card older than this is not worth popping up.
const FRESH_MS: u64 = 30 * 60 * 1000;

pub fn worth_showing(live: &Live) -> bool {
    live.is_working || now_ms().saturating_sub(live.updated_at) < FRESH_MS
}

impl Live {
    pub fn done_count(&self) -> usize {
        self.steps.iter().filter(|s| s.status == "completed").count()
    }

    pub fn all_done(&self) -> bool {
        !self.steps.is_empty() && self.done_count() == self.steps.len()
    }

    pub fn current(&self) -> usize {
        self.steps.iter().position(|s| s.status == "in_progress").unwrap_or_else(|| self.done_count())
    }

    /// The live action, else the latest one.
    pub fn now_act(&self) -> Option<&Act> {
        self.log.iter().rev().find(|a| a.is_live).or(self.log.last())
    }

    /// Seconds of this turn so far, or its whole length once it ended.
    pub fn elapsed_secs(&self) -> Option<u64> {
        if self.started_at == 0 {
            return None;
        }
        let end = if self.is_working {
            now_ms()
        } else if self.ended_at > 0 {
            self.ended_at
        } else {
            self.updated_at
        };
        Some(end.saturating_sub(self.started_at) / 1000)
    }

    pub fn tools_per_minute(&self) -> f32 {
        let mins = self.elapsed_secs().unwrap_or(0) as f32 / 60.0;
        if mins < 0.05 { 0.0 } else { self.tools as f32 / mins }
    }

    pub fn average_ms(&self) -> Option<u64> {
        let done: Vec<u64> = self.log.iter().filter(|a| !a.is_live && a.ms > 0).map(|a| a.ms).collect();
        (!done.is_empty()).then(|| done.iter().sum::<u64>() / done.len() as u64)
    }

    /// Edits per changed file, newest first; v1 files carry no counts.
    pub fn changed(&self) -> Vec<(String, u32)> {
        let mut out: Vec<(String, u32)> = self
            .files
            .iter()
            .rev()
            .map(|f| (f.clone(), self.edits.get(f).copied().unwrap_or(1)))
            .collect();
        for (f, n) in &self.edits {
            if !self.files.contains(f) {
                out.push((f.clone(), *n));
            }
        }
        out
    }

    pub fn idle_for(&self) -> Duration {
        if self.is_working {
            return Duration::ZERO;
        }
        Duration::from_millis(now_ms().saturating_sub(self.updated_at.max(self.ended_at)))
    }
}

// ---------------------------------------------------------------------------
// Plan limits and sessions (the monitor's own data)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct Limit {
    pub label: &'static str,
    pub percent: f32,
    pub resets_in: Option<Duration>,
}

fn claude_limits() -> (Vec<Limit>, &'static str) {
    const NONE: &str = "No usage data yet";
    // Read as stored: the monitor's loader also re-checks credentials, which only it can do.
    let Ok(bytes) = std::fs::read(crate::app_settings::usage_cache_path()) else { return (Vec::new(), NONE) };
    let Ok(cache) = serde_json::from_slice::<crate::app_settings::UsageCache>(&bytes) else { return (Vec::new(), NONE) };
    let Some(usage) = cache.data.get(crate::providers::ProviderId::Claude) else {
        // The last poll failed (often rate limiting); the monitor retries by itself.
        let failed = serde_json::from_slice::<serde_json::Value>(&bytes).is_ok_and(|v| {
            v["data"]["accounts"].as_array().is_some_and(|a| a.iter().any(|x| x["provider"] == "claude" && !x["error"].is_null()))
        });
        return (Vec::new(), if failed { "Usage server busy, retrying" } else { NONE });
    };
    let left = |at: Option<SystemTime>| at.and_then(|t| t.duration_since(SystemTime::now()).ok());
    let mut out = Vec::new();
    if usage.session.available {
        out.push(Limit { label: "5h", percent: usage.session.percentage as f32, resets_in: left(usage.session.resets_at) });
    }
    if usage.weekly.available {
        out.push(Limit { label: "Week", percent: usage.weekly.percentage as f32, resets_in: left(usage.weekly.resets_at) });
    }
    (out, NONE)
}

#[derive(Clone, Debug)]
pub struct Session {
    pub project: String,
    pub status: TaskStatus,
    pub record: TaskRecord,
}

impl Session {
    pub fn needs_you(&self) -> bool {
        matches!(self.status, TaskStatus::Permission | TaskStatus::Waiting)
    }
}

fn sessions() -> Vec<Session> {
    crate::tasks::refresh();
    crate::tasks::snapshot()
        .groups
        .into_iter()
        .flat_map(|group| {
            let project = group.name.clone();
            group.tasks.into_iter().map(move |mut record| {
                record.task = tidy(&record.task);
                record.detail = tidy(&record.detail);
                Session { project: base_name(&project), status: record.status, record }
            })
        })
        .collect()
}

/// Everything the card draws, re-read on its own schedule.
pub struct Feed {
    pub live: Live,
    live_modified: Option<Vec<(PathBuf, SystemTime)>>,
    live_checked: Instant,
    pub limits: Vec<Limit>,
    /// Why `limits` is empty.
    pub limits_note: &'static str,
    limits_checked: Option<Instant>,
    pub sessions: Vec<Session>,
    sessions_checked: Option<Instant>,
}

impl Feed {
    pub fn new() -> Self {
        let mut feed = Self {
            live: Live::default(),
            live_modified: None,
            live_checked: Instant::now() - Duration::from_secs(5),
            limits: Vec::new(),
            limits_note: "No usage data yet",
            limits_checked: None,
            sessions: Vec::new(),
            sessions_checked: None,
        };
        feed.poll();
        feed
    }

    /// Returns true when the live file changed.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        if self.live_checked.elapsed() >= Duration::from_millis(250) {
            self.live_checked = Instant::now();
            let modified = Some(watched());
            if modified != self.live_modified {
                self.live_modified = modified;
                if let Some(live) = read_live() {
                    self.live = live;
                    changed = true;
                }
            }
        }
        if self.sessions_checked.is_none_or(|t| t.elapsed() >= Duration::from_millis(1500)) {
            self.sessions_checked = Some(Instant::now());
            self.sessions = sessions();
        }
        if self.limits_checked.is_none_or(|t| t.elapsed() >= Duration::from_secs(20)) {
            self.limits_checked = Some(Instant::now());
            (self.limits, self.limits_note) = claude_limits();
        }
        changed
    }

    pub fn attention(&self) -> Option<&Session> {
        self.sessions.iter().find(|s| s.needs_you())
    }
}

// ---------------------------------------------------------------------------
// The card's own preferences (pip-window.json)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Prefs {
    /// Physical-pixel window rect; empty until the card was first placed.
    pub rect: Option<[i32; 4]>,
    pub pinned: bool,
    /// Pop the card up when a session waits for permission or an answer.
    pub attention_popups: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self { rect: None, pinned: false, attention_popups: true }
    }
}

fn prefs_path() -> PathBuf {
    crate::app_settings::app_data_directory().join("pip-window.json")
}

pub fn load_prefs() -> Prefs {
    std::fs::read(prefs_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save_prefs(prefs: &Prefs) {
    if let Err(error) = crate::app_settings::write_json_atomic(&prefs_path(), prefs) {
        crate::diagnose::log_error("pip prefs save failed", error);
    }
}

// ---------------------------------------------------------------------------
// Text
// ---------------------------------------------------------------------------

pub fn clock(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m:02}:{s:02}") }
}

pub fn tokens(count: u64) -> String {
    match count {
        0..=999 => count.to_string(),
        1_000..=9_999 => format!("{:.1}k", count as f64 / 1e3),
        10_000..=999_999 => format!("{}k", count / 1000),
        _ => format!("{:.1}M", count as f64 / 1e6),
    }
}

pub fn duration(ms: u64) -> String {
    match ms {
        0..=999 => format!("{ms}ms"),
        1_000..=59_999 => format!("{:.1}s", ms as f64 / 1e3),
        60_000..=3_599_999 => format!("{}m {:02}s", ms / 60_000, ms / 1000 % 60),
        _ => format!("{}h {:02}m", ms / 3_600_000, ms / 60_000 % 60),
    }
}

pub fn span(d: Duration) -> String {
    let mins = d.as_secs() / 60;
    match mins {
        0 => "now".into(),
        1..=59 => format!("{mins}m"),
        60..=1439 => format!("{}h {:02}m", mins / 60, mins % 60),
        _ => format!("{}d {}h", mins / 1440, mins / 60 % 24),
    }
}

/// Paths never show: every path-like word becomes its last name (URLs stay).
pub fn tidy(s: &str) -> String {
    s.split(' ')
        .map(|word| {
            let core = word.trim_matches(|c| matches!(c, '"' | '\'' | '(' | ')' | ',' | ';'));
            let is_path = !core.contains("://")
                && (core.contains('\\') || (core.contains('/') && (core.contains(':') || core.starts_with(['/', '~', '.']))));
            if !is_path {
                return word.to_string();
            }
            let last = core.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or(core);
            word.replace(core, last)
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The mod names actions as they run ("Running"); a finished one reads "Ran".
pub fn past(verb: &str) -> String {
    let done = match verb {
        "Running" => "Ran",
        "Reading" => "Read",
        "Writing" => "Wrote",
        "Finding" => "Found",
        "Thinking" => "Thought",
        "Editing" => "Edited",
        "Searching" => "Searched",
        "Fetching" => "Fetched",
        "Delegating" => "Delegated",
        "Fixing" => "Fixed",
        "Updating" => "Updated",
        "Using" => "Used",
        "Loading" => "Loaded",
        "Inspecting" => "Inspected",
        "Asking" => "Asked",
        "Looking" => "Looked",
        "Watching" => "Watched",
        "Working" => "Worked",
        other => other,
    };
    done.to_string()
}

/// A project's folder name, whatever form the path came in.
pub fn base_name(path: &str) -> String {
    path.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or(path).to_string()
}

pub fn gb(bytes: f64) -> String {
    format!("{:.1}", bytes / 1_073_741_824.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_v1_and_v2_live_files() {
        let v1: Live = serde_json::from_str(
            r#"{"v":1,"isWorking":true,"startedAt":5,"tools":3,"tokens":143000,
                "steps":[{"text":"Scan","status":"completed"},{"text":"Edit","status":"in_progress"}],
                "counts":{"search":2},"files":["a.ts"],
                "log":[{"cat":"edit","verb":"Editing","target":"card.tsx","ms":0,"isLive":true,"isError":false}],
                "agents":[{"type":"Explore","desc":"look"}]}"#,
        )
        .unwrap();
        assert_eq!(v1.current(), 1);
        assert!(v1.agents[0].is_live, "v1 agents were live ones");
        assert_eq!(v1.changed(), vec![("a.ts".to_string(), 1)]);

        let v2: Live = serde_json::from_str(
            r#"{"v":2,"project":"pulse","ctx":{"percent":41.5,"tokens":82000,"window":200000},
                "sys":{"isLive":true,"cpu":12,"used":8589934592,"total":17179869184,"cpuHist":[1,2],"memHist":[50]},
                "edits":{"card.tsx":3},"files":["card.tsx"],"errors":1,"lastError":"Ran tests",
                "slowest":{"verb":"Ran","target":"tests","ms":5200},
                "agents":[{"type":"Explore","desc":"x","isLive":false,"tokens":900,"samples":[1,4]}]}"#,
        )
        .unwrap();
        assert_eq!(v2.ctx.window, 200_000);
        assert_eq!(gb(v2.sys.used), "8.0");
        assert_eq!(v2.changed(), vec![("card.tsx".to_string(), 3)]);
        assert!(!v2.agents[0].is_live);
        assert_eq!(v2.slowest.ms, 5200);
    }

    #[test]
    fn formats_numbers_and_times() {
        assert_eq!((clock(65), clock(3725)), ("01:05".into(), "1:02:05".into()));
        assert_eq!((tokens(950), tokens(1_500), tokens(143_000), tokens(2_300_000)), ("950".into(), "1.5k".into(), "143k".into(), "2.3M".into()));
        assert_eq!((duration(450), duration(3_800), duration(75_000)), ("450ms".into(), "3.8s".into(), "1m 15s".into()));
        assert_eq!(duration(11_518_000), "3h 11m");
        assert_eq!(span(Duration::from_secs(8_040)), "2h 14m");
    }

    #[test]
    fn finished_actions_read_in_past_tense() {
        assert_eq!(past("Running"), "Ran");
        assert_eq!(past("Editing"), "Edited");
        assert_eq!(past("Ran"), "Ran");
    }

    #[test]
    fn paths_become_names() {
        assert_eq!(tidy(r"Bash: ls D:\dev\personal\billbari"), "Bash: ls billbari");
        assert_eq!(tidy("Read \"C:/Users/x/AppData/card.tsx\""), "Read \"card.tsx\"");
        assert_eq!(tidy("open https://lucide.dev/icons now"), "open https://lucide.dev/icons now");
        assert_eq!(tidy("a/b is not a path"), "a/b is not a path");
        assert_eq!(base_name(r"D:\dev\personal\billbari"), "billbari");
        assert_eq!(base_name("pulse"), "pulse");
    }
}

