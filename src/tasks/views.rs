//! Extra taskbar views over the same chip slots: Step (what each session is
//! doing now), Agents (running subagents) and Tokens (context and output
//! tokens). A click on any chip cycles Sessions → Step → Agents → Tokens.
//! Token counts come from the session transcripts, read incrementally here in
//! the widget's refresh path, never in the hook.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Mutex;
use std::time::SystemTime;

use serde_json::Value;

use super::{
    ago, chip_width, insert_chip, now_ms, task_lines, tool_summary, truncate, ChipLayout,
    ChipTarget, Snapshot, TaskRecord, TaskStatus, CACHE, CHIP_GAP, CHIP_HEIGHT, SLOTS,
};
use crate::theme_engine::DataContext;

const VIEW_NAMES: [&str; 4] = ["Sessions", "Step", "Agents", "Tokens"];
static VIEW: AtomicU8 = AtomicU8::new(0);
const LABEL_CHARS: usize = 52;
const TAIL_BYTES: u64 = 256 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct ViewItem {
    label: String,
    status: TaskStatus,
    icon: char,
    tooltip: String,
    /// Session a double-click focuses.
    session_id: String,
}

/// Mouse action `next_view()`.
pub fn next_view() {
    let _ = VIEW.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |view| {
        Some((view + 1) % VIEW_NAMES.len() as u8)
    });
    super::refresh();
}

fn view() -> u8 {
    VIEW.load(Ordering::Relaxed)
}

/// Chips for the current view, or `None` for the Sessions view.
pub(super) fn items(snapshot: &Snapshot) -> Option<Vec<ViewItem>> {
    let view = view();
    if view == 0 || snapshot.groups.is_empty() {
        return None;
    }
    let now = now_ms();
    let mut items = vec![ViewItem {
        label: VIEW_NAMES[view as usize].to_string(),
        status: TaskStatus::Idle,
        icon: '\u{E890}', // View
        tooltip: format!(
            "View: {}\nClick a chip to switch: {}",
            VIEW_NAMES[view as usize],
            VIEW_NAMES.join(" → ")
        ),
        session_id: String::new(),
    }];
    let tasks = snapshot
        .groups
        .iter()
        .flat_map(|group| group.tasks.iter().map(move |task| (group.name.as_str(), task)));
    for (project, task) in tasks {
        let mut tooltip = vec![project.to_string()];
        task_lines(task, now, &mut tooltip);
        match view {
            1 => {
                let step = if task.detail.is_empty() {
                    task.status.label().to_string()
                } else {
                    task.detail.clone()
                };
                items.push(item(
                    format!("{}: {step}", truncate(project, 16)),
                    task,
                    task.status,
                    tooltip,
                ));
            }
            2 => {
                for agent in &task.agents {
                    let path = agent_transcript(task, &agent.id);
                    let stats = transcript_stats(&path);
                    let kind = if agent.kind.is_empty() {
                        "agent"
                    } else {
                        &agent.kind
                    };
                    let doing = stats.last_tool.as_deref().unwrap_or("starting");
                    let mut tooltip = tooltip.clone();
                    tooltip.push(String::new());
                    tooltip.push(format!(
                        "{kind} ({}) · started {}",
                        agent.id,
                        ago(agent.started_ms, now)
                    ));
                    tooltip.push(format!(
                        "    {} context · {} output",
                        tokens(stats.context),
                        tokens(stats.output)
                    ));
                    items.push(item(
                        format!("{kind} {} · {doing}", tokens(stats.context)),
                        task,
                        TaskStatus::Working,
                        tooltip,
                    ));
                }
            }
            _ => {
                let main = transcript_stats(Path::new(&task.transcript_path));
                let mut output = main.output;
                tooltip.push(String::new());
                tooltip.push(format!(
                    "Main: {} context · {} output",
                    tokens(main.context),
                    tokens(main.output)
                ));
                for agent in &task.agents {
                    let stats = transcript_stats(&agent_transcript(task, &agent.id));
                    output += stats.output;
                    tooltip.push(format!(
                        "{}: {} context · {} output",
                        agent.kind,
                        tokens(stats.context),
                        tokens(stats.output)
                    ));
                }
                items.push(item(
                    format!(
                        "{} {} ctx · {} out",
                        truncate(project, 16),
                        tokens(main.context),
                        tokens(output)
                    ),
                    task,
                    task.status,
                    tooltip,
                ));
            }
        }
    }
    if items.len() == 1 {
        items.push(ViewItem {
            label: "No subagents running".into(),
            status: TaskStatus::Idle,
            icon: '\u{E769}',
            tooltip: "Subagents appear here while they run.".into(),
            session_id: String::new(),
        });
    }
    items.truncate(SLOTS);
    Some(items)
}

fn item(label: String, task: &TaskRecord, status: TaskStatus, tooltip: Vec<String>) -> ViewItem {
    ViewItem {
        label: truncate(&label, LABEL_CHARS),
        status,
        icon: status.icon(),
        tooltip: tooltip.join("\n"),
        session_id: task.session_id.clone(),
    }
}

/// Theme bindings with the same keys as the Sessions view; chips go on the
/// shorter of two rows like [`super::lay_out`].
pub(super) fn bindings(items: &[ViewItem]) -> DataContext {
    let two_rows = items.len() > 2;
    let mut cursor = [0.0f64; 2];
    let chips = items
        .iter()
        .map(|item| {
            let width = chip_width(&item.label, true);
            let row = usize::from(two_rows && cursor[1] < cursor[0]);
            let chip = ChipLayout {
                label: item.label.clone(),
                level: item.status.level(),
                icon: item.icon,
                x: cursor[row],
                y: if two_rows {
                    4.0 + row as f64 * (CHIP_HEIGHT + 4.0)
                } else {
                    14.0
                },
                width,
            };
            cursor[row] += width + CHIP_GAP;
            chip
        })
        .collect::<Vec<_>>();
    let mut context = DataContext::default();
    context.insert("tasks.count", 1.0);
    context.insert("tasks.sessions", items.len() as f64);
    context.insert(
        "tasks.width",
        cursor[0].max(cursor[1]) - CHIP_GAP + super::BLOCK_TRAILING_GAP,
    );
    for slot in 0..SLOTS {
        insert_chip(&mut context, &format!("tasks.slot{slot}"), chips.get(slot));
    }
    for prefix in ["tasks.more", "tasks.working", "tasks.done"] {
        insert_chip(&mut context, prefix, None);
    }
    context
}

/// Theme bindings for compact themes, present in every view:
/// `cc.active`, `cc.sessions`, `cc.working`, `cc.waiting`, `cc.agents`,
/// `cc.summary`, and `cc.focus.{project,step,status,icon,model,ctx,ctx_tokens,
/// out,agents,agent}` for the most urgent, then most recent, session.
pub(super) fn summary(snapshot: &Snapshot) -> DataContext {
    let mut context = DataContext::default();
    let tasks = snapshot
        .groups
        .iter()
        .flat_map(|group| group.tasks.iter().map(move |task| (group.name.as_str(), task)))
        .collect::<Vec<_>>();
    let count = |level: u8| tasks.iter().filter(|(_, t)| t.status.level() == level).count();
    let (working, waiting) = (count(2), count(3) + count(4));
    let agents = tasks.iter().map(|(_, t)| t.agents.len()).sum::<usize>();
    context.insert("cc.active", f64::from(u8::from(!tasks.is_empty())));
    context.insert("cc.sessions", tasks.len() as f64);
    context.insert("cc.working", working as f64);
    context.insert("cc.waiting", waiting as f64);
    context.insert("cc.agents", agents as f64);
    let mut parts = Vec::new();
    if waiting > 0 {
        parts.push(format!("{waiting} need you"));
    }
    if working > 0 {
        parts.push(format!("{working} working"));
    }
    if agents > 0 {
        parts.push(format!("{agents} agent{}", if agents == 1 { "" } else { "s" }));
    }
    if parts.is_empty() {
        parts.push(if tasks.is_empty() {
            "No sessions".to_string()
        } else {
            format!("{} idle", tasks.len())
        });
    }
    context.insert_string("cc.summary", parts.join(" · "));

    let focus = tasks.first();
    let stats = focus
        .map(|(_, task)| transcript_stats(Path::new(&task.transcript_path)))
        .unwrap_or_default();
    let (project, task) = match focus {
        Some((project, task)) => (project.to_string(), Some(*task)),
        None => ("Claude Code".to_string(), None),
    };
    let step = task.map_or_else(
        || "No active session".to_string(),
        |task| {
            if task.detail.is_empty() {
                task.status.label().to_string()
            } else {
                task.detail.clone()
            }
        },
    );
    let status = task.map_or(TaskStatus::Idle, |task| task.status);
    let agent = task
        .and_then(|task| task.agents.last().map(|agent| (task, agent)))
        .map(|(task, agent)| {
            let doing = transcript_stats(&agent_transcript(task, &agent.id))
                .last_tool
                .unwrap_or_else(|| "starting".into());
            format!("{}: {doing}", if agent.kind.is_empty() { "agent" } else { &agent.kind })
        })
        .unwrap_or_default();
    context.insert_string("cc.focus.project", project);
    context.insert_string("cc.focus.step", step);
    context.insert("cc.focus.status", f64::from(status.level()));
    context.insert_string("cc.focus.icon", status.icon().to_string());
    context.insert_string(
        "cc.focus.model",
        task.map(|task| super::model_display_name(&task.model))
            .unwrap_or_default(),
    );
    context.insert("cc.focus.ctx_tokens", stats.context as f64);
    context.insert_string("cc.focus.ctx", tokens(stats.context));
    context.insert_string("cc.focus.out", tokens(stats.output));
    context.insert("cc.focus.agents", task.map_or(0, |task| task.agents.len()) as f64);
    context.insert_string("cc.focus.agent", agent);
    context
}

fn with_item<T>(target: ChipTarget, read: impl FnOnce(&ViewItem) -> T) -> Option<T> {
    let ChipTarget::Slot(slot) = target else {
        return None;
    };
    let cache = CACHE.lock().ok()?;
    cache.items.get(slot).map(read)
}

pub(super) fn tooltip(target: ChipTarget) -> Option<String> {
    if view() == 0 {
        return None;
    }
    with_item(target, |item| {
        format!(
            "{}\n\nDouble-click to open · click to switch view",
            item.tooltip
        )
    })
}

/// The session behind a chip in the Step, Agents or Tokens view.
pub(super) fn session(target: ChipTarget) -> Option<TaskRecord> {
    if view() == 0 {
        return None;
    }
    let id = with_item(target, |item| item.session_id.clone())?;
    super::snapshot()
        .groups
        .into_iter()
        .flat_map(|group| group.tasks)
        .find(|task| task.session_id == id)
}

/// `…\<session>.jsonl` → `…\<session>\subagents\agent-<id>.jsonl`.
fn agent_transcript(task: &TaskRecord, agent_id: &str) -> PathBuf {
    Path::new(&task.transcript_path)
        .with_extension("")
        .join("subagents")
        .join(format!("agent-{agent_id}.jsonl"))
}

fn tokens(count: u64) -> String {
    match count {
        0..=999 => count.to_string(),
        1_000..=999_999 => format!("{}k", count / 1_000),
        _ => format!("{:.1}M", count as f64 / 1_000_000.0),
    }
}

#[derive(Clone, Debug, Default)]
struct Stats {
    /// Prompt size of the latest response: input + cache read + cache write.
    context: u64,
    /// Output tokens over the whole transcript.
    output: u64,
    last_tool: Option<String>,
}

#[derive(Default)]
struct Tally {
    length: u64,
    modified: Option<SystemTime>,
    offset: u64,
    last_message: String,
    stats: Stats,
}

static TALLIES: Mutex<Option<HashMap<PathBuf, Tally>>> = Mutex::new(None);

fn transcript_stats(path: &Path) -> Stats {
    let Ok(meta) = std::fs::metadata(path) else {
        return Stats::default();
    };
    let mut guard = TALLIES.lock().unwrap_or_else(|poison| poison.into_inner());
    let tallies = guard.get_or_insert_with(HashMap::new);
    // Sessions come and go; drop the table rather than track each one.
    if tallies.len() > 256 {
        tallies.clear();
    }
    let tally = tallies.entry(path.to_path_buf()).or_default();
    let modified = meta.modified().ok();
    if tally.length == meta.len() && tally.modified == modified {
        return tally.stats.clone();
    }
    if meta.len() < tally.offset {
        *tally = Tally::default();
    }
    tally.length = meta.len();
    tally.modified = modified;
    let _ = update_tally(path, tally);
    tally.stats.clone()
}

/// Read complete lines appended since the last call. A partial last line is
/// left for the next call, since Claude Code may still be writing it.
fn update_tally(path: &Path, tally: &mut Tally) -> std::io::Result<()> {
    let mut file = std::fs::File::open(path)?;
    // Only the tail matters for context and the last tool; output totals of a
    // transcript first seen mid-way are counted from where reading starts.
    let start = if tally.offset == 0 {
        0
    } else {
        tally.offset.max(tally.length.saturating_sub(64 * TAIL_BYTES))
    };
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    let Some(end) = bytes.iter().rposition(|byte| *byte == b'\n') else {
        return Ok(());
    };
    apply_lines(&bytes[..=end], tally);
    tally.offset = start + end as u64 + 1;
    Ok(())
}

fn apply_lines(bytes: &[u8], tally: &mut Tally) {
    for line in bytes.split(|byte| *byte == b'\n') {
        // Skip lines without usage or tool calls before parsing JSON.
        let has_usage = contains(line, b"\"usage\"");
        if !has_usage && !contains(line, b"\"tool_use\"") {
            continue;
        }
        let Ok(entry) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        let Some(message) = entry.get("message") else {
            continue;
        };
        if let Some(usage) = message.get("usage") {
            let field = |key: &str| usage.get(key).and_then(Value::as_u64).unwrap_or(0);
            tally.stats.context = field("input_tokens")
                + field("cache_read_input_tokens")
                + field("cache_creation_input_tokens");
            // Each content block of one response repeats the same usage.
            let id = message.get("id").and_then(Value::as_str).unwrap_or("");
            if id.is_empty() || id != tally.last_message {
                tally.stats.output += field("output_tokens");
                tally.last_message = id.to_string();
            }
        }
        let tools = message
            .get("content")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|block| block.get("type").and_then(Value::as_str) == Some("tool_use"));
        for block in tools {
            let name = block.get("name").and_then(Value::as_str).unwrap_or("");
            let input = serde_json::json!({ "tool_input": block.get("input") });
            tally.stats.last_tool = Some(tool_summary(name, &input));
        }
    }
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|window| window == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transcript_tokens_dedupe_blocks_and_wait_for_complete_lines() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.jsonl");
        let usage = r#""usage":{"input_tokens":2,"cache_read_input_tokens":100,"cache_creation_input_tokens":10,"output_tokens":7}"#;
        let tool = r#"{"message":{"id":"m1","content":[{"type":"tool_use","name":"Bash","input":{"command":"cargo test"}}],USAGE}}"#
            .replace("USAGE", usage);
        // Same response twice (two content blocks), then a partial line.
        std::fs::write(&path, format!("{tool}\n{tool}\n{{\"message\":{{\"id\":\"m2\",")).unwrap();
        let stats = transcript_stats(&path);
        assert_eq!(stats.context, 112);
        assert_eq!(stats.output, 7);
        assert_eq!(stats.last_tool.as_deref(), Some("Bash: cargo test"));

        let next = format!(r#"{{"message":{{"id":"m2",{usage}}}}}"#);
        std::fs::write(&path, format!("{tool}\n{tool}\n{next}\n")).unwrap();
        assert_eq!(transcript_stats(&path).output, 14);
    }

    #[test]
    fn token_counts_are_short() {
        assert_eq!(tokens(950), "950");
        assert_eq!(tokens(128_400), "128k");
        assert_eq!(tokens(1_260_000), "1.3M");
    }
}
