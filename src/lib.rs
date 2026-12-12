//! MyBatis Log for OpenIDEA.
//!
//! Watches the Run console, remembers the last `Preparing:` line and, when
//! the matching `Parameters:` line arrives, substitutes the `?` placeholders
//! into a whole, executable statement. OpenIDEA has no console filter API, so
//! the watcher is built on:
//!
//! * `run-output` events (API 1.21, `run.output`),
//! * a web tool window for the statement list and SQL pane,
//! * "insert at caret" instead of jumping to a console line.

use openidea_plugin::views::{Body, View, ViewEvent, Viewport, Views};
use openidea_plugin::{
    ConsoleLinkRule, Error, Event, EventKind, Invocation, NotificationLevel, Plugin, TextEdit, host, register_plugin,
};
use serde::{Deserialize, Serialize};

mod formatter;
mod sql;

use formatter::BasicFormatter;

const VIEW: &str = "mybatis-log";
const MAX_ENTRIES: usize = 500;
const STORE_ENTRIES: &str = "entries";
const STORE_RUNNING: &str = "running";
const STORE_PREFS: &str = "prefs";

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Entry {
    id: u64,
    /// The text before `Preparing:` on the original console line, e.g. the
    /// `==>  Preparing:` prefix or a timestamp.
    prefix: String,
    /// The whole, executable statement.
    sql: String,
    /// `insert` / `update` / `delete` / `select` / `unknown`.
    kind: String,
}

/// Display preferences the page edits live; persisted in plugin storage so
/// they survive restarts and follow the plugin, not the browser profile.
/// Missing keys fall back to `ui_prefs()`'s defaults.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Prefs {
    /// SQL pane font size in px (10..=20).
    font_size: Option<f64>,
    /// `pre` line-height (1.0..=2.5).
    line_height: Option<f64>,
    /// Per-statement-kind colours, `#rrggbb`; kind colours of the list badges.
    colors: std::collections::BTreeMap<String, String>,
    /// Copy the formatted SQL (`pretty`) or the raw one-liner (`raw`).
    copy_mode: Option<String>,
    /// `side` (list left of SQL) or `stack` (list above SQL).
    layout: Option<String>,
    /// List pane share of the main area, side-by-side layout (0.05..=0.95).
    split_side: Option<f64>,
    /// List pane share, stacked layout (0.05..=0.95).
    split_stack: Option<f64>,
    /// UI language of the tool window page and the plugin's notices.
    lang: Option<String>,
}

fn ui_prefs() -> Prefs {
    let json = host::storage::get(STORE_PREFS).ok().flatten().unwrap_or_default();
    serde_json::from_str(&json).unwrap_or_default()
}

/// Two-language helper for every string the plugin itself shows.
fn loc(lang: &str, en: &str, zh: &str) -> String {
    if lang == "zh" {
        zh.to_owned()
    } else {
        en.to_owned()
    }
}

impl Prefs {
    fn font_size(&self) -> f64 {
        self.font_size.unwrap_or(12.0).clamp(10.0, 20.0)
    }

    fn line_height(&self) -> f64 {
        self.line_height.unwrap_or(1.5).clamp(1.0, 2.5)
    }

    fn copy_mode(&self) -> &str {
        match self.copy_mode.as_deref() {
            Some("raw") => "raw",
            _ => "pretty",
        }
    }

    fn layout(&self) -> &str {
        match self.layout.as_deref() {
            Some("stack") => "stack",
            _ => "side",
        }
    }

    fn lang(&self) -> String {
        match self.lang.as_deref() {
            Some("zh") => "zh".to_owned(),
            _ => "en".to_owned(),
        }
    }

    fn split(&self, layout: &str) -> f64 {
        let stored = if layout == "stack" { self.split_stack } else { self.split_side };
        stored.map(|v| v.clamp(0.05, 0.95)).unwrap_or(0.4)
    }
}

/// Per-run parser state: which `Preparing:` line is waiting and what partial
/// line has been seen. Keyed by run id (and stream for chunk assembly), so
/// two concurrent runs never pair each other's lines.
#[derive(Default)]
struct RunState {
    pending: Option<String>,
    partial: String,
}

#[derive(Default)]
struct MyBatisLog {
    entries: Vec<Entry>,
    next_id: u64,
    runs: std::collections::HashMap<String, RunState>,
    running: bool,
}

impl MyBatisLog {
    fn preparing(&self) -> String {
        host::setting_string("preparing").filter(|s| !s.is_empty()).unwrap_or_else(|| "Preparing: ".into())
    }

    fn parameters(&self) -> String {
        host::setting_string("parameters").filter(|s| !s.is_empty()).unwrap_or_else(|| "Parameters: ".into())
    }

    fn keywords(&self) -> Vec<String> {
        host::setting_string("keywords")
            .unwrap_or_default()
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect()
    }

    fn max_entries(&self) -> usize {
        host::setting_number("maxEntries").map_or(MAX_ENTRIES, |n| n.clamp(1.0, 5000.0) as usize)
    }

    fn save(&self) {
        if let Ok(json) = serde_json::to_string(&self.entries) {
            let _ = host::storage::set(STORE_ENTRIES, &json);
        }
        let _ = host::storage::set(STORE_RUNNING, if self.running { "1" } else { "0" });
    }

    fn restore(&mut self) {
        if let Ok(Some(json)) = host::storage::get(STORE_ENTRIES) {
            if let Ok(entries) = serde_json::from_str::<Vec<Entry>>(&json) {
                self.next_id = entries.iter().map(|e| e.id).max().unwrap_or(0) + 1;
                self.entries = entries;
            }
        }
        if let Ok(Some(flag)) = host::storage::get(STORE_RUNNING) {
            self.running = flag == "1";
        }
    }

    fn push(&mut self, prefix: String, sql: String) {
        let entry = Entry { id: self.next_id, prefix, kind: kind_of(&sql).to_owned(), sql };
        self.next_id += 1;
        self.entries.push(entry);
        let max = self.max_entries();
        if self.entries.len() > max {
            let drop = self.entries.len() - max;
            self.entries.drain(..drop);
        }
        self.save();
        push_state(VIEW, self);
    }

    /// Feeds one complete console line through the filter, mirroring
    /// `MyBatisLogConsoleFilter.applyFilter`. `runs` is the per-run state this
    /// line belongs to; callers key it by run id so concurrent runs stay apart.
    fn feed_line(&mut self, line: &str, run: &mut RunState) {
        let preparing = self.preparing();
        let parameters = self.parameters();

        for keyword in self.keywords() {
            if line.contains(&keyword) {
                run.pending = None;
                return;
            }
        }

        if line.contains(&preparing) {
            run.pending = Some(line.to_owned());
            return;
        }

        let Some(pending) = run.pending.clone() else { return };

        if !line.contains(&parameters) {
            return;
        }

        let prefix = match pending.find(&preparing) {
            Some(at) => pending[..at].to_owned(),
            None => String::new(),
        };
        let template = match pending.find(&preparing) {
            Some(at) => pending[at + preparing.len()..].to_owned(),
            None => String::new(),
        };
        let param_text = match line.find(&parameters) {
            Some(at) => line[at + parameters.len()..].to_owned(),
            None => String::new(),
        };

        let params = sql::parse_params(&param_text);
        let dialect = sql::Dialect::from_setting(host::setting_string("dialect").as_deref());
        let whole = sql::parse_sql(&template, params, dialect);
        run.pending = None;
        self.push(prefix, whole.trim_end_matches(['\r', '\n']).to_owned());
    }

    fn feed_chunk(&mut self, text: &str, run_id: &str, stream: &str) {
        if !self.running {
            return;
        }
        // Chunk assembly is per (run, stream): a line split across events of
        // one stream is joined, but stdout and stderr never mix.
        let key = format!("{run_id}\u{1}{stream}");
        let run = self.runs.entry(key.clone()).or_default();
        run.partial.push_str(text);
        let mut lines: Vec<String> = Vec::new();
        while let Some(at) = run.partial.find('\n') {
            let line: String = run.partial.drain(..=at).collect();
            lines.push(line.trim_end_matches(['\r', '\n']).to_owned());
        }
        // A console that never ends the line (a progress line) must not grow forever.
        if run.partial.len() > 1 << 20 {
            run.partial.clear();
        }
        // `run` borrows the map entry; drop it before calling `feed_line`,
        // which needs `&mut self` for the settings and the entry list.
        drop(run);
        for line in lines {
            if let Some(run) = self.runs.get_mut(&key) {
                let mut state = std::mem::take(run);
                self.feed_line(&line, &mut state);
                *self.runs.get_mut(&key).unwrap() = state;
            }
        }
        // Drop runs that finished cleanly and hold nothing pending, so the map
        // cannot grow without bound across many short runs.
        self.runs.retain(|_, state| {
            state.pending.is_some() || !state.partial.is_empty()
        });
    }
}

fn kind_of(sql: &str) -> &'static str {
    let s = sql.trim_start();
    let lower = s.get(..6).unwrap_or("").to_ascii_lowercase();
    if lower.starts_with("insert") {
        "insert"
    } else if lower.starts_with("delete") {
        "delete"
    } else if lower.starts_with("update") {
        "update"
    } else if lower.starts_with("select") {
        "select"
    } else {
        "unknown"
    }
}

fn pretty(sql: &str) -> String {
    if !host::setting_bool("format").unwrap_or(true) {
        return sql.to_owned();
    }
    BasicFormatter::default().format(sql)
}

/// [`pretty`] without the settings lookup; also used by the unit tests.
pub fn format_sql(sql: &str) -> String {
    BasicFormatter::default().format(sql)
}

// ---------------------------------------------------------------------------
// View <-> page protocol
// ---------------------------------------------------------------------------

fn push_state(view: &str, plugin: &MyBatisLog) {
    let prefs = ui_prefs();
    let entries: Vec<_> = plugin
        .entries
        .iter()
        .map(|e| {
            serde_json::json!({
                "id": e.id,
                "kind": e.kind,
                "prefix": e.prefix,
                "sql": e.sql,
                "pretty": pretty(&e.sql),
                "preview": first_line(&e.sql),
            })
        })
        .collect();
    let message = serde_json::json!({
        "op": "state",
        "running": plugin.running,
        "entries": entries,
        "pending": plugin.runs.values().any(|r| r.pending.is_some()),
        "prefs": {
            "fontSize": prefs.font_size(),
            "lineHeight": prefs.line_height(),
            "colors": prefs.colors,
            "copyMode": prefs.copy_mode(),
            "layout": prefs.layout(),
            "splitSide": prefs.split("side"),
            "splitStack": prefs.split("stack"),
            "lang": prefs.lang(),
        },
    });
    let _ = host::post_view_message(view, &message.to_string());
}

fn first_line(sql: &str) -> String {
    let line = sql.lines().next().unwrap_or("").trim();
    if line.chars().count() > 120 {
        let cut: String = line.chars().take(117).collect();
        format!("{cut}…")
    } else {
        line.to_owned()
    }
}

fn reply(view: &str, message: serde_json::Value) {
    let _ = host::post_view_message(view, &message.to_string());
}

/// Translate by the saved language; used for notices the plugin pushes.
fn tr(_view: &str, en: &str, zh: &str) -> String {
    match ui_prefs().lang().as_str() {
        "zh" => zh.to_owned(),
        _ => en.to_owned(),
    }
}

/// `#rgb` / `#rrggbb`, nothing else — the page puts these straight into CSS.
fn is_hex_color(s: &str) -> bool {
    let body = s.strip_prefix('#').unwrap_or("");
    (body.len() == 3 || body.len() == 6) && body.chars().all(|c| c.is_ascii_hexdigit())
}

// ---------------------------------------------------------------------------
// Plugin
// ---------------------------------------------------------------------------

impl MyBatisLog {
    fn restore_from_text(&mut self, text: &str) {
        let mut lines = 0usize;
        let before = self.entries.len();
        // Pasted text is one logical run: its pending/partial state lives in a
        // scratch entry, not in any real run's slot.
        let mut run = RunState::default();
        for line in text.lines() {
            self.feed_line(line.trim_end_matches('\r'), &mut run);
            lines += 1;
        }
        let added = self.entries.len().saturating_sub(before);
        let _ = (lines, added);
    }

    fn entry(&self, id: u64) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    fn insert_at_caret(&mut self, ctx: &Invocation, id: u64) -> Result<(), Error> {
        let entry = self.entry(id).ok_or_else(|| Error::NotFound(format!("statement {id}")))?;
        let text = pretty(&entry.sql);
        let editor = ctx.editor().ok_or_else(|| Error::Invalid("no editor is open".into()))?;
        let document = editor.document()?;
        let selections = editor.selections()?;
        if selections.is_empty() {
            return Err(Error::Invalid("no caret in the editor".into()));
        }
        let edits: Vec<TextEdit> = selections
            .iter()
            .map(|range| TextEdit { range: *range, text: format!("{text}\n") })
            .collect();
        editor.apply_edits(document.version, &edits)?;
        Ok(())
    }
}

impl Plugin for MyBatisLog {
    fn activate(&mut self, _ctx: &openidea_plugin::Context) -> Result<(), Error> {
        self.restore();

        // A `Preparing:` line in the Run console becomes a link that opens this window.
        // No inline flags: the shared regex dialect rejects `(?i)`, so `ignore_case` is used.
        let _ = host::set_console_links(&[ConsoleLinkRule::new("preparing:", "open")
            .ignore_case()
            .tooltip("Open MyBatis Log")
            .foreground("cyan")]);

        if self.running {
            let _ = host::subscribe(EventKind::RunOutput);
        }
        Ok(())
    }

    fn run_command(&mut self, id: &str, ctx: &Invocation, arg: Option<&str>) -> Result<Option<String>, Error> {
        match id {
            "open" => host::reveal_view(VIEW).map(|()| None),
            "toggle" => {
                self.running = !self.running;
                if self.running {
                    host::subscribe(EventKind::RunOutput)
                        .map_err(|_| Error::Denied("run.output".into()))?;
                } else {
                    host::unsubscribe(EventKind::RunOutput);
                }
                self.save();
                push_state(VIEW, self);
                Ok(Some(if self.running { "Capture started" } else { "Capture stopped" }.into()))
            }
            "clear" => {
                self.entries.clear();
                self.runs.clear();
                self.save();
                push_state(VIEW, self);
                Ok(Some("Cleared".into()))
            }
            "restore" => {
                let content = match host::read_clipboard() {
                    Ok(content) => content,
                    Err(_) => {
                        return Err(Error::Denied(
                            "clipboard.read: allow it in Settings › Plugins, or paste the log into the tool window".into(),
                        ));
                    }
                };
                let Some(text) = content.text else {
                    return Err(Error::Invalid("the clipboard holds no text".into()));
                };
                let before = self.entries.len();
                self.restore_from_text(&text);
                let added = self.entries.len() - before;
                let lang = ui_prefs().lang();
                let (en, zh) = (
                    format!("Restored {added} statement(s)"),
                    format!("已还原 {added} 条语句"),
                );
                host::notify(NotificationLevel::Info, "MyBatis Log", &loc(&lang, &en, &zh));
                let (en1, zh1) = (format!("{added} statement(s)"), format!("{added} 条语句"));
                Ok(Some(loc(&lang, &en1, &zh1).to_owned()))
            }
            "insert" => {
                let id: u64 = arg
                    .and_then(|a| a.trim().parse().ok())
                    .ok_or_else(|| Error::Invalid("no statement id".into()))?;
                self.insert_at_caret(ctx, id).map(|()| None)
            }
            "jump" => {
                // A console link fires this with the clicked line as the argument.
                let _ = host::reveal_view(VIEW);
                push_state(VIEW, self);
                Ok(arg.map(str::to_owned))
            }
            other => Err(Error::NotFound(format!("command {other}"))),
        }
    }

    fn handle_events(&mut self, events: &[Event], _ctx: &Invocation) {
        for event in events {
            match event {
                Event::Other { kind, data } if kind == "run-output" => {
                    if let Ok(value) = serde_json::from_str::<serde_json::Value>(data) {
                        if let Some(text) = value.get("text").and_then(|t| t.as_str()) {
                            // Key the parser state by run and stream: two
                            // concurrent runs must never pair each other's
                            // Preparing:/Parameters: lines. Events without an
                            // id share one bucket, which keeps single-run
                            // behaviour unchanged.
                            let run_id = value.get("runId").and_then(|v| v.as_str()).unwrap_or("");
                            let stream = value.get("stream").and_then(|v| v.as_str()).unwrap_or("");
                            self.feed_chunk(text, run_id, stream);
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

impl Views for MyBatisLog {
    fn render(&mut self, _view: &str, _viewport: Option<Viewport>, _ctx: &Invocation) -> Result<View, Error> {
        // The page draws the window; this body is only a fallback.
        Ok(View::new(Body::Message("MyBatis Log".into())))
    }

    fn handle(&mut self, view: &str, event: ViewEvent, ctx: &Invocation) -> Result<(), Error> {
        let ViewEvent::Message(raw) = event else { return Ok(()) };
        let Ok(message) = serde_json::from_str::<serde_json::Value>(&raw) else { return Ok(()) };
        let op = message.get("op").and_then(|o| o.as_str()).unwrap_or_default();
        let id = message.get("id").and_then(|i| i.as_u64());

        match op {
            "refresh" => push_state(view, self),
            "toggle" => {
                self.running = !self.running;
                if self.running {
                    match host::subscribe(EventKind::RunOutput) {
                        Ok(()) => {}
                        Err(_) => {
                            self.running = false;
                            reply(
                                view,
                                serde_json::json!({
                                    "op": "error",
                                    "message": "Allow the run.output permission in Settings › Plugins to capture the console.",
                                }),
                            );
                        }
                    }
                } else {
                    host::unsubscribe(EventKind::RunOutput);
                }
                self.save();
                push_state(view, self);
            }
            "clear" => {
                self.entries.clear();
                self.runs.clear();
                self.save();
                push_state(view, self);
            }
            "restore-text" => {
                if let Some(text) = message.get("text").and_then(|t| t.as_str()) {
                    let before = self.entries.len();
                    self.restore_from_text(text);
                    let added = self.entries.len() - before;
                    reply(
                        view,
                        serde_json::json!({
                            "op": "notice",
                            "message": tr(view, &format!("Restored {added} statement(s)"), &format!("已还原 {added} 条语句")),
                        }),
                        );
                    push_state(view, self);
                }
            }
            "insert" => {
                if let Some(id) = id {
                    match self.insert_at_caret(ctx, id) {
                        Ok(()) => reply(
                            view,
                            serde_json::json!({ "op": "notice", "message": tr(view, "Inserted at the caret", "已插入到光标处") }),
                            ),
                        Err(e) => reply(view, serde_json::json!({ "op": "error", "message": e.to_string() })),
                    }
                }
            }
            "copy" => {
                if let Some(entry) = id.and_then(|id| self.entry(id).cloned()) {
                    // "raw" copies the executable one-liner, "pretty" (default)
                    // copies the formatted layout shown in the SQL pane.
                    let text = match ui_prefs().copy_mode() {
                        "raw" => entry.sql.clone(),
                        _ => pretty(&entry.sql),
                    };
                    match host::copy_to_clipboard(&text) {
                        Ok(()) => reply(
                            view,
                            serde_json::json!({ "op": "notice", "message": tr(view, "Copied", "已复制") }),
                            ),
                        Err(_) => reply(
                            view,
                            serde_json::json!({
                                "op": "error",
                                "message": tr(
                                    view,
                                    "Allow the clipboard permission in Settings › Plugins to copy.",
                                    "请在 设置 › 插件 中允许 clipboard 权限后再复制。",
                                ),
                            }),
                            ),
                    }
                }
            }
            "save-prefs" => {
                // The page sends only the keys it wants to change; unknown or
                // malformed values keep the previous setting. `obj` borrows the
                // message because `op` above still borrows it too.
                let mut prefs = ui_prefs();
                let obj = &message;
                match obj.get("fontSize").and_then(|v| v.as_f64()) {
                    Some(n) if (10.0..=20.0).contains(&n) => prefs.font_size = Some(n),
                    _ => {}
                }
                match obj.get("lineHeight").and_then(|v| v.as_f64()) {
                    Some(n) if (1.0..=2.5).contains(&n) => prefs.line_height = Some(n),
                    _ => {}
                }
                if let Some(colors) = obj.get("colors").and_then(|v| v.as_object()) {
                    for (kind, value) in colors {
                        if let Some(hex) = value.as_str().filter(|s| is_hex_color(s)) {
                            prefs.colors.insert(kind.clone(), hex.to_owned());
                        }
                    }
                }
                if let Some(mode) = obj.get("copyMode").and_then(|v| v.as_str()) {
                    if mode == "pretty" || mode == "raw" {
                        prefs.copy_mode = Some(mode.to_owned());
                    }
                }
                if let Some(layout) = obj.get("layout").and_then(|v| v.as_str()) {
                    if layout == "side" || layout == "stack" {
                        prefs.layout = Some(layout.to_owned());
                    }
                }
                if let Some(lang) = obj.get("lang").and_then(|v| v.as_str()) {
                    if lang == "en" || lang == "zh" {
                        prefs.lang = Some(lang.to_owned());
                    }
                }
                // Split ratios arrive separately: the splitter posts its own
                // `save-prefs` with only these keys on every drag end.
                if let Some(v) = obj.get("splitSide").and_then(|v| v.as_f64()) {
                    if (0.05..=0.95).contains(&v) {
                        prefs.split_side = Some(v);
                    }
                }
                if let Some(v) = obj.get("splitStack").and_then(|v| v.as_f64()) {
                    if (0.05..=0.95).contains(&v) {
                        prefs.split_stack = Some(v);
                    }
                }
                if let Ok(json) = serde_json::to_string(&prefs) {
                    let _ = host::storage::set(STORE_PREFS, &json);
                }
                push_state(view, self);
            }
            "reset-prefs" => {
                let _ = host::storage::set(STORE_PREFS, "{}");
                push_state(view, self);
            }
            "settings" => {
                let _ = host::open_settings(Some("parsing"));
            }
            _ => {}
        }
        Ok(())
    }
}

register_plugin!(MyBatisLog, views);

#[cfg(test)]
mod tests {
    use super::*;

    /// Feeds whole lines through one run's state, like a console would.
    /// `push_state` needs a host (settings lookup), so each test installs the
    /// SDK's mock host first.
    fn feed(plugin: &mut MyBatisLog, run: &mut RunState, lines: &[&str]) {
        for line in lines {
            plugin.feed_line(line, run);
        }
    }

    #[test]
    fn concurrent_runs_pair_their_own_lines() {
        // l0ng-ai review P2 #2: run A's Preparing must not take run B's
        // Parameters. Two interleaved runs each yield their own statement.
        let _mock = openidea_plugin::mock::MockHost::install();
        let mut plugin = MyBatisLog::default();
        let mut a = RunState::default();
        let mut b = RunState::default();
        feed(&mut plugin, &mut a, &["run-a: Preparing: select * from a where id=?"]);
        feed(&mut plugin, &mut b, &["run-b: Preparing: select * from b where id=?"]);
        feed(&mut plugin, &mut a, &["run-a: Parameters: 1(Long)"]);
        feed(&mut plugin, &mut b, &["run-b: Parameters: 2(Long)"]);
        let sqls: Vec<&str> = plugin.entries.iter().map(|e| e.sql.as_str()).collect();
        assert_eq!(sqls, ["select * from a where id=1", "select * from b where id=2"]);
    }

    #[test]
    fn question_mark_in_a_value_is_not_resubstituted_through_the_pipeline() {
        // l0ng-ai review P2 #1 end-to-end: a `?` inside a parameter value
        // survives, and the second marker still gets the second parameter.
        let _mock = openidea_plugin::mock::MockHost::install();
        let mut plugin = MyBatisLog::default();
        let mut run = RunState::default();
        feed(
            &mut plugin,
            &mut run,
            &[
                "Preparing: select * from t where note=? and id=?",
                "Parameters: why?(String), 7(Long)",
            ],
        );
        assert_eq!(plugin.entries[0].sql, "select * from t where note='why?' and id=7");
    }

    #[test]
    fn a_run_without_its_own_id_shares_the_default_bucket() {
        // Events without runId land in one bucket and still pair correctly
        // when their lines do not interleave with another run's.
        let _mock = openidea_plugin::mock::MockHost::install();
        let mut plugin = MyBatisLog { running: true, ..MyBatisLog::default() };
        plugin.feed_chunk("Preparing: select * from x where id=?\n", "", "");
        plugin.feed_chunk("Parameters: 9(Long)\n", "", "");
        assert_eq!(plugin.entries.len(), 1);
        assert_eq!(plugin.entries[0].sql, "select * from x where id=9");
        // The scratch bucket is cleaned up once the pair completed.
        assert!(!plugin.runs.values().any(|r| r.pending.is_some() || !r.partial.is_empty()));
    }
}
