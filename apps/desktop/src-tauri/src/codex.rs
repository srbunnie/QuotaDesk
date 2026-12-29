use crate::codex_projection::refused_with_room;
use crate::codex_rpc::{QuotaReading, exchange};
use crate::quota_export::QuotaExport;
use serde::Serialize;
use serde_json::Value;
#[cfg(windows)]
use std::path::Path;
use std::{
    path::PathBuf,
    process::Stdio,
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{io::BufReader, process::Command, time::timeout};

const REFRESH_INTERVAL: Duration = Duration::from_secs(60);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(25);
/// One reading, with the second attempt when the login changes halfway.
pub const READING_LIMIT: Duration = Duration::from_secs(2 * REQUEST_TIMEOUT.as_secs());

#[derive(Clone, Debug, Default, Serialize)]
pub struct QuotaSnapshot {
    pub windows: Vec<QuotaWindow>,
    #[serde(skip)]
    pub remaining_usd: Option<f64>,
    #[serde(skip)]
    pub claude_source: Option<quotadesk_quota_reader::Source>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resets: Option<ResetCredits>,
    pub checked_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_attempt_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_updated_at: Option<i64>,
    pub stale: bool,
    pub error: Option<String>,
    /// Something the owner has to know whatever the state of the reading.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
    /// Why there is no current reading, when the owner can solve it on this computer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub setup: Option<crate::claude_usage::Setup>,
    /// Order in which answers left the caches; they may reach the page in another one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sequence: Option<u64>,
}

/// A share already used, as the services send it. Above 100 the window is just spent; below zero
/// it says nothing.
pub fn used_share(percent: f64) -> Option<f64> {
    (percent >= 0.0).then(|| percent.min(100.0))
}

/// Taken while the cache is locked, so that a higher number never carries an older reading.
pub fn next_sequence() -> Option<u64> {
    static LAST: AtomicU64 = AtomicU64::new(0);
    Some(LAST.fetch_add(1, Ordering::AcqRel) + 1)
}

impl QuotaSnapshot {
    /// For the history and the renewal notices: next to current windows, `error` is a notice
    /// for the owner and not a failed reading.
    pub fn without_notice(&self) -> Self {
        let current = !self.stale && !self.windows.is_empty();
        Self {
            error: self.error.clone().filter(|_| !current),
            ..self.clone()
        }
    }
}

/// What a card shows, and what each account of it says on its own: one that works must not
/// make another one look connected.
#[derive(Clone, Debug, Default, Serialize)]
pub struct QuotaByAccount {
    #[serde(flatten)]
    pub card: QuotaSnapshot,
    /// By connection id.
    pub accounts: std::collections::BTreeMap<String, QuotaSnapshot>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ResetCredits {
    pub available: u32,
    pub expirations: Vec<i64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct QuotaWindow {
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub amount: Option<String>,
    pub used_percent: f64,
    pub resets_at: Option<i64>,
}

#[derive(Default)]
pub struct CodexQuotaCache {
    snapshot: Mutex<QuotaSnapshot>,
    gate: crate::provider_core::RefreshGate,
    export: Option<std::sync::Arc<QuotaExport>>,
}

impl CodexQuotaCache {
    pub fn with_export(export: std::sync::Arc<QuotaExport>) -> Self {
        Self {
            export: Some(export),
            ..Self::default()
        }
    }

    fn snapshot_lock(&self) -> MutexGuard<'_, QuotaSnapshot> {
        self.snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn snapshot(&self) -> QuotaSnapshot {
        let snapshot = self.snapshot_lock();
        QuotaSnapshot {
            sequence: next_sequence(),
            ..snapshot.clone()
        }
    }

    /// The connection was turned on or off, or removed: the login may be another one by now.
    pub fn forget(&self) {
        let mut snapshot = self.snapshot_lock();
        self.gate.forget();
        *snapshot = QuotaSnapshot::default();
    }

    pub fn make_due(&self) {
        self.gate.make_due();
    }

    /// False when a reading is still running after its own time limit.
    pub async fn settled(&self) -> bool {
        self.gate
            .settled(READING_LIMIT + Duration::from_secs(5))
            .await
    }

    /// `enabled` is asked again right before publishing, because the owner may turn the
    /// connection off while the reading is in flight.
    pub async fn refresh_if_due(&self, force: bool, enabled: impl Fn() -> bool) {
        self.refresh_until_read(force, enabled, read_quota).await;
    }

    async fn refresh_until_read(
        &self,
        force: bool,
        enabled: impl Fn() -> bool,
        read: impl AsyncFn(
            Option<&quotadesk_quota_reader::CodexBinding>,
            &mut QuotaReading,
        ) -> Result<(), String>
        + Copy,
    ) {
        let nothing_yet = || self.snapshot_lock().last_attempt_at.is_none();
        for _ in 0..2 {
            self.refresh_with(force, &enabled, read).await;
            // Another caller is making the first reading: its result, not an empty card.
            if nothing_yet() {
                self.settled().await;
            }
            // Still nothing: that one was of the account before a change.
            if !nothing_yet() || !enabled() {
                return;
            }
        }
    }

    async fn refresh_with(
        &self,
        force: bool,
        enabled: impl Fn() -> bool,
        read: impl AsyncFn(
            Option<&quotadesk_quota_reader::CodexBinding>,
            &mut QuotaReading,
        ) -> Result<(), String>,
    ) {
        let Some(permit) = self.gate.try_acquire(REFRESH_INTERVAL, force) else {
            return;
        };

        let mut attempts = 0;
        let (reading, outcome) = loop {
            let request = self
                .export
                .as_ref()
                .and_then(|export| export.start(quotadesk_quota_reader::Provider::Codex));
            let binding = request
                .as_ref()
                .and_then(|request| request.binding.as_ref());
            let mut reading = QuotaReading::new(binding.is_some());
            let outcome = read(binding, &mut reading).await;
            if let (Some(export), Some(request)) = (&self.export, request)
                && enabled()
                && permit.is_current()
            {
                export.codex(request, &reading, time::OffsetDateTime::now_utc());
            }
            attempts += 1;
            if !reading.mixed {
                break (reading, outcome);
            }
            // The login changed halfway. Neither this balance nor the previous one can be said
            // to be of the current account; once more, now with the new one from the start.
            *self.snapshot_lock() = QuotaSnapshot::default();
            if attempts == 2 || !permit.is_current() {
                break (reading, outcome);
            }
        };
        let mut snapshot = self.snapshot_lock();
        if !permit.is_current() {
            return;
        }
        if settle(&mut snapshot, &reading, outcome, unix_now()) {
            permit.mark_success();
        } else {
            permit.mark_error();
        }
    }
}

const USAGE_REFUSED: &str = "O Codex não está liberando o uso do plano, mesmo com cota sobrando. Pode ser um limite do workspace. Os agentes não recebem estes números.";

/// Brings a reading to the panel. `false` when it had nothing to show.
fn settle(
    snapshot: &mut QuotaSnapshot,
    reading: &QuotaReading,
    outcome: Result<(), String>,
    now: i64,
) -> bool {
    let result = if reading.mixed {
        Err("A conta do Codex mudou durante a consulta. Pressione F5 para ler de novo".into())
    } else {
        // A complete reading stands even if the identity check after it failed.
        match &reading.value {
            Some(value) => parse_quota_and_resets(value, now),
            None => Err(outcome
                .err()
                .unwrap_or_else(|| "Não foi possível ler os limites do Codex".into())),
        }
    };
    let read = match result {
        Ok((windows, resets)) if !windows.is_empty() => {
            let refused = reading.value.as_ref().is_some_and(refused_with_room);
            snapshot.notice = refused.then(|| USAGE_REFUSED.to_owned());
            snapshot.windows = windows;
            snapshot.resets = resets;
            snapshot.checked_at = Some(now);
            snapshot.last_attempt_at = Some(now);
            snapshot.source_updated_at = Some(now);
            snapshot.stale = false;
            snapshot.error = None;
            true
        }
        Ok(_) => {
            snapshot.last_attempt_at = Some(now);
            snapshot.stale = !snapshot.windows.is_empty();
            snapshot.error = Some("Nenhuma janela de cota disponível".into());
            false
        }
        Err(message) => {
            snapshot.last_attempt_at = Some(now);
            snapshot.stale = !snapshot.windows.is_empty();
            snapshot.error = Some(message);
            false
        }
    };
    read
}

fn app_server() -> Result<tokio::process::Child, String> {
    let executable = resolve_executable().ok_or_else(|| "Codex CLI não encontrado".to_owned())?;
    let mut command = Command::new(executable);
    #[cfg(target_os = "macos")]
    if let Ok(path) = std::env::join_paths(codex_search_dirs()) {
        // npm-installed Codex may resolve node through /usr/bin/env.
        command.env("PATH", path);
    }
    command
        .args(["app-server", "--stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
        .spawn()
        .map_err(|_| "Não foi possível iniciar o Codex CLI".to_owned())
}

/// `None` without an answer; `Some(None)` when the login in use has no ChatGPT subscription.
pub(crate) async fn read_account<T>(using: impl FnOnce(&str) -> T) -> Option<Option<T>> {
    let mut child = app_server().ok()?;
    let (input, output) = (child.stdin.take()?, child.stdout.take()?);
    let answer = timeout(
        REQUEST_TIMEOUT,
        crate::codex_rpc::account(input, BufReader::new(output)),
    )
    .await
    .ok()
    .and_then(Result::ok);
    let _ = child.kill().await;
    let _ = child.wait().await;
    let answer = answer?;
    Some(crate::codex_projection::chatgpt_login(&answer).map(|(email, _)| using(email)))
}

async fn read_quota(
    binding: Option<&quotadesk_quota_reader::CodexBinding>,
    reading: &mut QuotaReading,
) -> Result<(), String> {
    let mut child = app_server()?;
    let matches_owner = |email: &str| binding.is_some_and(|binding| binding.matches_email(email));
    let verify = binding.map(|_| &matches_owner as &(dyn Fn(&str) -> bool + Sync));
    let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
        return Err("Não foi possível ler os limites do Codex".into());
    };
    let result = timeout(
        REQUEST_TIMEOUT,
        exchange(input, BufReader::new(output), verify, reading),
    )
    .await;
    let _ = child.kill().await;
    let _ = child.wait().await;
    match result {
        Err(_) => Err("Consulta dos limites do Codex excedeu 25 segundos".into()),
        Ok(Err(_)) => Err("Não foi possível ler os limites do Codex".into()),
        Ok(Ok(())) => Ok(()),
    }
}

#[cfg(test)]
fn parse_quota(response: &Value) -> Result<Vec<QuotaWindow>, String> {
    parse_quota_and_resets(response, unix_now()).map(|(windows, _)| windows)
}

fn parse_quota_and_resets(
    response: &Value,
    now: i64,
) -> Result<(Vec<QuotaWindow>, Option<ResetCredits>), String> {
    let result = response
        .get("result")
        .ok_or_else(|| "Resposta do Codex sem limites".to_owned())?;
    let mut windows = Vec::new();
    if let Some(buckets) = result.get("rateLimitsByLimitId").and_then(Value::as_object) {
        if let Some(general) = buckets.get("codex") {
            add_bucket(general, "codex", &mut windows, now);
        }
        for (id, bucket) in buckets {
            if id != "codex" {
                add_bucket(bucket, id, &mut windows, now);
            }
        }
    } else if let Some(single) = result.get("rateLimits").and_then(Value::as_object) {
        add_bucket(&Value::Object(single.clone()), "codex", &mut windows, now);
    }
    if windows.is_empty() {
        Err("Nenhuma janela de cota disponível no Codex".into())
    } else {
        Ok((windows, parse_resets(result, now)))
    }
}

fn parse_resets(result: &Value, now: i64) -> Option<ResetCredits> {
    let resets = result.get("rateLimitResetCredits")?.as_object()?;
    let mut expirations = Vec::new();
    let mut listed = 0u32;
    if let Some(credits) = resets.get("credits").and_then(Value::as_array) {
        for credit in credits {
            let Some(map) = credit.as_object() else {
                continue;
            };
            if let Some(status) = map.get("status").and_then(Value::as_str)
                && !status.eq_ignore_ascii_case("available")
            {
                continue;
            }
            listed += 1;
            if let Some(when) = map
                .iter()
                .filter(|(name, _)| {
                    let lower = name.to_ascii_lowercase();
                    lower.contains("expir") || lower.contains("valid")
                })
                .find_map(|(_, value)| parse_epoch(value))
                && when > now
            {
                expirations.push(when);
            }
        }
    }
    expirations.sort_unstable();
    let available = resets
        .get("availableCount")
        .and_then(Value::as_u64)
        .and_then(|value| u32::try_from(value).ok())
        .unwrap_or(listed);
    Some(ResetCredits {
        available,
        expirations,
    })
}

fn add_bucket(bucket: &Value, id: &str, windows: &mut Vec<QuotaWindow>, now: i64) {
    let general = id == "codex";
    let is_monthly_plan = bucket
        .get("planType")
        .and_then(Value::as_str)
        .is_some_and(|plan| matches!(plan, "free" | "go"));
    let name = bucket
        .get("limitName")
        .and_then(Value::as_str)
        .filter(|name| !name.trim().is_empty())
        .or_else(|| (!general).then_some(id));
    for key in ["primary", "secondary"] {
        let Some(window) = bucket.get(key) else {
            continue;
        };
        let used = window.get("usedPercent").and_then(Value::as_f64);
        let Some(used_percent) = used.and_then(used_share) else {
            continue;
        };
        let minutes = window
            .get("windowDurationMins")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let label = match minutes {
            43_200.. => "Mensal".to_owned(),
            10_080 => "Semanal".to_owned(),
            1_440 => "24 horas".to_owned(),
            300 => "5 horas".to_owned(),
            value if value > 0 => format!("{value} min"),
            _ if key == "primary" && is_monthly_plan => "Mensal".to_owned(),
            _ if key == "primary" => "5 horas".to_owned(),
            _ if key == "secondary" => "Semanal".to_owned(),
            _ => "Limite".to_owned(),
        };
        let label = name.map_or(label.clone(), |name| format!("{name} · {label}"));
        let resets_at = window
            .get("resetsAt")
            .or_else(|| window.get("resets_at"))
            .and_then(parse_epoch);
        if resets_at.is_none_or(|reset| reset > now) {
            windows.push(QuotaWindow {
                label,
                group: None,
                amount: None,
                used_percent,
                resets_at,
            });
        }
    }
}

fn parse_epoch(value: &Value) -> Option<i64> {
    if let Some(value) = value.as_i64() {
        return Some(if value > 100_000_000_000 {
            value / 1000
        } else {
            value
        });
    }
    let value = value.as_str()?;
    time::OffsetDateTime::parse(value, &time::format_description::well_known::Rfc3339)
        .ok()
        .map(|at| at.unix_timestamp())
}

pub fn is_installed() -> bool {
    resolve_executable().is_some()
}

fn resolve_executable() -> Option<PathBuf> {
    if let Some(configured) = std::env::var_os("AI_MONITOR_CODEX_EXE") {
        let path = PathBuf::from(configured);
        if path.is_file() {
            return Some(path);
        }
    }
    for directory in codex_search_dirs() {
        let candidate = directory.join(if cfg!(windows) { "codex.exe" } else { "codex" });
        if candidate.is_file() {
            return Some(candidate);
        }
        #[cfg(windows)]
        if let Some(installed) = npm_codex_executable(&directory) {
            return Some(installed);
        }
    }
    #[cfg(windows)]
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        return newest_codex_executable(&PathBuf::from(local).join("OpenAI/Codex/bin"), 4, "");
    }
    #[cfg(target_os = "macos")]
    {
        let bundled = PathBuf::from("/Applications/Codex.app/Contents/Resources/codex");
        if bundled.is_file() {
            return Some(bundled);
        }
    }
    None
}

fn codex_search_dirs() -> Vec<PathBuf> {
    let path = std::env::var_os("PATH");
    let directories = path.iter().flat_map(|path| std::env::split_paths(path));
    #[cfg(target_os = "macos")]
    let directories = directories
        .filter(|path| path.is_absolute())
        // Finder launches the app without paths from shell startup files.
        .chain(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from))
        .chain(std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/bin")));
    directories.collect()
}

/// `npm i -g @openai/codex` puts only a `codex.cmd` in `PATH`; the program is inside the package.
/// It is started directly, without the shell that a `.cmd` needs.
#[cfg(windows)]
fn npm_codex_executable(directory: &Path) -> Option<PathBuf> {
    if !directory.is_absolute() || !directory.join("codex.cmd").is_file() {
        return None;
    }
    // The package may bring one program per architecture.
    newest_codex_executable(
        &directory.join("node_modules/@openai/codex"),
        8,
        std::env::consts::ARCH,
    )
}

/// `folder_prefix` picks the programs that have a folder starting with it in their path.
#[cfg(windows)]
fn newest_codex_executable(root: &Path, max_depth: u8, folder_prefix: &str) -> Option<PathBuf> {
    let mut pending = vec![(root.to_path_buf(), 0u8)];
    let mut scanned = 0usize;
    let mut candidates = Vec::new();
    while let Some((directory, depth)) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(directory) else {
            continue;
        };
        for entry in entries.flatten() {
            scanned += 1;
            if scanned > 2_000 {
                break;
            }
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_file()
                && path
                    .file_name()
                    .is_some_and(|name| name.eq_ignore_ascii_case("codex.exe"))
                && path.strip_prefix(root).is_ok_and(|inside| {
                    inside
                        .iter()
                        .any(|part| part.to_string_lossy().starts_with(folder_prefix))
                })
            {
                let modified = path.metadata().and_then(|meta| meta.modified()).ok();
                candidates.push((modified, path));
            } else if kind.is_dir() && depth < max_depth {
                pending.push((path, depth + 1));
            }
        }
        if scanned > 2_000 {
            break;
        }
    }
    candidates.sort_by_key(|(modified, _)| *modified);
    candidates.pop().map(|(_, path)| path)
}

/// Several readings shown together are only as recent as the oldest of them.
pub fn older(a: Option<i64>, b: Option<i64>) -> Option<i64> {
    a.into_iter().chain(b).min()
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

/// Token totals per model, read from counters Codex keeps in its local state
/// database. Only model name, model provider, token counters and timestamps are
/// selected; titles, first messages, working folders and message content are
/// never part of any query.
#[derive(Clone, Debug, Serialize)]
pub struct CodexModelUsage {
    /// `None` when the thread has no model recorded; the UI says so instead of guessing.
    pub model: Option<String>,
    pub model_provider: Option<String>,
    pub tokens_used: i64,
    pub thread_count: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct CodexThreadUsage {
    pub model: Option<String>,
    pub model_provider: Option<String>,
    pub tokens_used: i64,
    pub updated_at: Option<i64>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct CodexTokenUsageReport {
    /// Lifetime tokens of the threads last updated inside the period (Codex keeps
    /// one running counter per thread, so this is not tokens spent inside it).
    pub total_tokens: i64,
    pub by_model: Vec<CodexModelUsage>,
    pub top_threads: Vec<CodexThreadUsage>,
    pub source_db: Option<String>,
}

const MAX_STATE_DB_BYTES: u64 = 1024 * 1024 * 1024;
const STATE_DB_BUSY_TIMEOUT: Duration = Duration::from_millis(1500);
const TOKEN_REPORT_ROWS: i64 = 20;

fn codex_state_db_path() -> Option<PathBuf> {
    let base = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)?
        .join(".codex");
    let mut candidates: Vec<(i64, PathBuf)> = Vec::new();
    let entries = std::fs::read_dir(&base).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("state_") || !name.ends_with(".sqlite") {
            continue;
        }
        let Some(meta) = entry.metadata().ok().filter(|m| m.is_file()) else {
            continue;
        };
        let modified = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        candidates.push((modified, entry.path()));
    }
    candidates.sort_by_key(|(m, _)| *m);
    candidates.pop().map(|(_, p)| p)
}

/// Reads the token counters from Codex's local state database. Read-only,
/// bounded in time and size, and never writes or sends anything.
pub fn read_token_usage_report(range_hours: u32) -> Result<CodexTokenUsageReport, String> {
    let Some(db_path) = codex_state_db_path() else {
        return Err("Banco local do Codex (state_*.sqlite) não encontrado".into());
    };
    if std::fs::metadata(&db_path).map_or(true, |m| m.len() > MAX_STATE_DB_BYTES) {
        return Err("Banco local do Codex ilegível ou grande demais para leitura".into());
    }
    let conn = rusqlite::Connection::open_with_flags(
        &db_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|_| {
        "Não foi possível abrir o banco local do Codex (em uso ou sem permissão)".to_owned()
    })?;
    conn.busy_timeout(STATE_DB_BUSY_TIMEOUT).ok();
    conn.pragma_update(None, "query_only", true).ok();

    let since = unix_now() - i64::from(range_hours.clamp(1, 24 * 365)) * 3600;
    let mut report = token_usage_from(&conn, since)?;
    report.source_db = db_path
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::to_owned);
    Ok(report)
}

fn token_usage_from(
    conn: &rusqlite::Connection,
    since: i64,
) -> Result<CodexTokenUsageReport, String> {
    // A failed query means Codex changed its private schema or the file is locked.
    // Say so; an empty report would look like "no usage".
    let unreadable = |_: rusqlite::Error| {
        "Não foi possível ler os totais do Codex: o formato do banco local mudou ou ele está bloqueado".to_owned()
    };
    let total_tokens: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(tokens_used), 0) FROM threads
             WHERE tokens_used IS NOT NULL AND COALESCE(updated_at, created_at, 0) >= ?1",
            rusqlite::params![since],
            |row| row.get(0),
        )
        .map_err(unreadable)?;

    let by_model = conn
        .prepare(
            "SELECT NULLIF(TRIM(model), '') AS m,
                    NULLIF(TRIM(model_provider), '') AS p,
                    SUM(tokens_used) AS tokens,
                    COUNT(*) AS threads
             FROM threads
             WHERE tokens_used IS NOT NULL AND COALESCE(updated_at, created_at, 0) >= ?1
             GROUP BY m, p
             ORDER BY tokens DESC
             LIMIT ?2",
        )
        .and_then(|mut stmt| {
            stmt.query_map(rusqlite::params![since, TOKEN_REPORT_ROWS], |row| {
                Ok(CodexModelUsage {
                    model: row.get(0)?,
                    model_provider: row.get(1)?,
                    tokens_used: row.get(2)?,
                    thread_count: row.get(3)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()
        })
        .map_err(unreadable)?;

    let top_threads = conn
        .prepare(
            "SELECT NULLIF(TRIM(model), ''),
                    NULLIF(TRIM(model_provider), ''),
                    tokens_used,
                    COALESCE(updated_at, created_at)
             FROM threads
             WHERE tokens_used > 0 AND COALESCE(updated_at, created_at, 0) >= ?1
             ORDER BY tokens_used DESC
             LIMIT ?2",
        )
        .and_then(|mut stmt| {
            stmt.query_map(rusqlite::params![since, TOKEN_REPORT_ROWS], |row| {
                Ok(CodexThreadUsage {
                    model: row.get(0)?,
                    model_provider: row.get(1)?,
                    tokens_used: row.get(2)?,
                    updated_at: row.get(3)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()
        })
        .map_err(unreadable)?;

    Ok(CodexTokenUsageReport {
        total_tokens,
        by_model,
        top_threads,
        source_db: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn finds_the_program_of_an_npm_install() {
        let temp = tempfile::tempdir().unwrap();
        let npm = temp.path();
        let vendor = npm.join("node_modules/@openai/codex/node_modules/@openai/codex-win32/vendor");
        let program = |triple: &str| vendor.join(triple).join("codex/codex.exe");
        let own = program(&format!("{}-pc-windows-msvc", std::env::consts::ARCH));
        for file in [&own, &program("other-pc-windows-msvc")] {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, b"").unwrap();
        }
        // Leftovers of a removed install are not used.
        assert_eq!(npm_codex_executable(npm), None);
        std::fs::write(npm.join("codex.cmd"), b"").unwrap();
        assert_eq!(
            npm_codex_executable(npm).map(|path| path.canonicalize().unwrap()),
            Some(own.canonicalize().unwrap())
        );
    }

    #[test]
    fn whoever_asks_during_the_first_reading_gets_its_result() {
        tauri::async_runtime::block_on(async {
            let cache = CodexQuotaCache::default();
            let first = cache.refresh_with(
                false,
                || true,
                async |_: Option<&quotadesk_quota_reader::CodexBinding>, _: &mut QuotaReading| {
                    tokio::time::sleep(Duration::from_millis(150)).await;
                    Err("sem resposta".to_owned())
                },
            );
            let second = async {
                cache.refresh_if_due(false, || true).await;
                cache.snapshot().error
            };
            let (_, seen) = tokio::join!(first, second);
            assert!(seen.is_some());
        });
    }

    /// The account is turned off, the login changes, and the account is turned on again, all
    /// within the refresh interval and even with a reading of the first account in flight.
    #[test]
    fn a_change_of_account_discards_the_cache_and_the_reading_in_flight() {
        let used = |cache: &CodexQuotaCache| {
            let snapshot = cache.snapshot();
            snapshot.windows.first().map(|window| window.used_percent)
        };
        let login = std::cell::Cell::new(80);
        let calls = std::cell::Cell::new(0);
        let read = async |_: Option<&quotadesk_quota_reader::CodexBinding>,
                          reading: &mut QuotaReading| {
            calls.set(calls.get() + 1);
            // The answer is of the login at the start of the reading.
            let used = login.get();
            tokio::time::sleep(Duration::from_millis(60)).await;
            reading.value = Some(serde_json::json!({"result": {"rateLimits": {"secondary": {
                "usedPercent": used, "windowDurationMins": 10080
            }}}}));
            Ok(())
        };
        tauri::async_runtime::block_on(async {
            let cache = CodexQuotaCache::default();
            cache.refresh_until_read(false, || true, &read).await;
            assert_eq!(used(&cache), Some(80.0));
            login.set(10);
            cache.refresh_until_read(true, || true, &read).await;
            assert_eq!((used(&cache), calls.get()), (Some(80.0), 1));
            cache.forget();
            assert_eq!(used(&cache), None);
            cache.refresh_until_read(false, || true, &read).await;
            assert_eq!((used(&cache), calls.get()), (Some(10.0), 2));

            // Now with the change in the middle of a reading, which had started before it.
            cache.forget();
            let change = async {
                tokio::time::sleep(Duration::from_millis(20)).await;
                login.set(33);
                cache.forget();
                cache.refresh_until_read(false, || true, &read).await;
                used(&cache)
            };
            let first = cache.refresh_until_read(false, || true, &read);
            let (_, shown) = tokio::join!(first, change);
            assert_eq!((shown, used(&cache)), (Some(33.0), Some(33.0)));

            // Turned off meanwhile: nothing is read again.
            cache.forget();
            let before = calls.get();
            let off = async {
                tokio::time::sleep(Duration::from_millis(20)).await;
                cache.forget();
            };
            let reading = cache.refresh_until_read(false, || false, &read);
            tokio::join!(reading, off);
            assert_eq!((used(&cache), calls.get()), (None, before + 1));
        });
    }

    #[test]
    fn a_login_that_changes_during_the_reading_leaves_no_balance_of_either_account() {
        let limits = |used: i64| {
            serde_json::json!({"result": {"rateLimits": {"secondary": {
                "usedPercent": used, "windowDurationMins": 10080
            }}}})
        };
        // Each case: what the readings bring, in order, and what the panel then shows.
        let answers = |script: Vec<(Option<i64>, bool)>, asked: usize| {
            let cache = CodexQuotaCache::default();
            let calls = std::cell::Cell::new(0);
            {
                let mut snapshot = cache.snapshot_lock();
                snapshot.windows = parse_quota(&limits(80)).unwrap();
                snapshot.checked_at = Some(1);
            }
            tauri::async_runtime::block_on(cache.refresh_with(
                true,
                || true,
                async |_: Option<&quotadesk_quota_reader::CodexBinding>,
                       reading: &mut QuotaReading| {
                    let (used, mixed) = script[calls.get()];
                    calls.set(calls.get() + 1);
                    reading.value = used.map(limits);
                    reading.mixed = mixed;
                    used.map(|_| ()).ok_or_else(|| "sem resposta".to_owned())
                },
            ));
            assert_eq!(calls.get(), asked);
            let shown = cache.snapshot();
            let used = shown.windows.first().map(|window| window.used_percent);
            (used, shown.stale, shown.error.is_some())
        };
        assert_eq!(
            answers(vec![(Some(10), false)], 1),
            (Some(10.0), false, false)
        );
        // An ordinary failure keeps the last balance, as old.
        assert_eq!(answers(vec![(None, false)], 1), (Some(80.0), true, true));
        let changed = (Some(55), true);
        let settled = vec![changed, (Some(10), false)];
        assert_eq!(answers(settled, 2), (Some(10.0), false, false));
        assert_eq!(answers(vec![changed, changed], 2), (None, false, true));
        assert_eq!(
            answers(vec![changed, (None, false)], 2),
            (None, false, true)
        );
    }

    #[test]
    fn the_card_says_when_the_plan_is_refused_with_room_left() {
        let notice = |allowed: bool, used: i64| {
            let cache = CodexQuotaCache::default();
            tauri::async_runtime::block_on(cache.refresh_with(
                true,
                || true,
                async |_: Option<&quotadesk_quota_reader::CodexBinding>,
                       reading: &mut QuotaReading| {
                    let secondary =
                        serde_json::json!({"usedPercent": used, "windowDurationMins": 10080});
                    reading.value = Some(serde_json::json!({"result": {
                        "ordinaryUsageAllowed": allowed, "rateLimits": {"secondary": secondary}
                    }}));
                    Ok(())
                },
            ));
            cache.snapshot().notice.is_some()
        };
        assert!(notice(false, 20));
        assert!(!notice(false, 100) && !notice(true, 20));
    }

    #[test]
    fn parses_general_and_model_limit_buckets_without_fabricating_windows() {
        let response = serde_json::json!({
            "result": {
                "rateLimitsByLimitId": {
                    "codex": {"primary": {"usedPercent": 25.4, "windowDurationMins": 300, "resetsAt": 1_800_000_000}},
                    "gpt-5": {"limitName": "GPT-5", "secondary": {"usedPercent": 70, "windowDurationMins": 10080}}
                }
            }
        });
        let windows = parse_quota(&response).unwrap();
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0].label, "5 horas");
        assert_eq!(windows[0].used_percent, 25.4);
        assert_eq!(windows[1].label, "GPT-5 · Semanal");
        assert_eq!(windows[1].resets_at, None);
    }

    #[test]
    fn rejects_limit_resets_that_have_already_passed_and_empty_payloads() {
        let response = serde_json::json!({
            "result": { "rateLimits": { "primary": { "usedPercent": 99, "windowDurationMins": 300, "resetsAt": 1 } } }
        });
        assert!(parse_quota(&response).is_err());
        assert!(parse_quota(&serde_json::json!({"result": {}})).is_err());
    }

    #[test]
    fn keeps_partial_windows_and_zero_usage_as_real_values() {
        let response = serde_json::json!({
            "result": { "rateLimits": {
                "primary": { "usedPercent": 0, "windowDurationMins": 300 },
                "secondary": { "usedPercent": "unknown", "windowDurationMins": 10080 }
            } }
        });

        let windows = parse_quota(&response).unwrap();
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0].used_percent, 0.0);
        assert_eq!(windows[0].resets_at, None);
    }

    #[test]
    fn parses_available_rate_limit_reset_credits_and_sorts_future_expiries() {
        let now = 1_796_000_000;
        let response = serde_json::json!({
            "result": {
                "rateLimits": {
                    "primary": { "usedPercent": 20, "windowDurationMins": 300, "resetsAt": now + 3600 }
                },
                "rateLimitResetCredits": {
                    "availableCount": 2,
                    "credits": [
                        { "status": "available", "expiresAt": now + 900_000 },
                        { "status": "used", "expiresAt": now + 100_000 },
                        { "status": "available", "expiresAt": now + 400_000 },
                        { "status": "available", "expiresAt": now - 10 }
                    ]
                }
            }
        });
        let (windows, resets) = parse_quota_and_resets(&response, now).unwrap();
        assert_eq!(windows.len(), 1);
        assert_eq!(
            resets,
            Some(ResetCredits {
                available: 2,
                expirations: vec![now + 400_000, now + 900_000],
            })
        );
    }

    fn token_fixture() -> rusqlite::Connection {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        // Mirrors the columns the report may touch, plus content columns that must stay unread.
        conn.execute_batch(
            "CREATE TABLE threads (id TEXT, title TEXT, first_user_message TEXT, cwd TEXT,
                model TEXT, model_provider TEXT, tokens_used INTEGER, created_at INTEGER, updated_at INTEGER);
             INSERT INTO threads VALUES
               ('a','SEGREDO-TITULO','SEGREDO-PROMPT','C:/segredo','gpt-x','openai',1000,100,5000),
               ('b','t','p','c','gpt-x','openai',500,100,6000),
               ('c','t','p','c','gpt-y','openai',300,100,6000),
               ('d','t','p','c',NULL,NULL,40,100,6000),
               ('e','t','p','c','gpt-x','openai',NULL,100,6000),
               ('f','t','p','c','gpt-x','openai',9999,10,20);",
        )
        .unwrap();
        conn
    }

    #[test]
    fn token_report_aggregates_by_model_inside_the_period_only() {
        let report = token_usage_from(&token_fixture(), 1000).unwrap();
        assert_eq!(report.total_tokens, 1840); // 'f' is outside the period, 'e' has no counter
        let gpt_x = report
            .by_model
            .iter()
            .find(|m| m.model.as_deref() == Some("gpt-x"))
            .unwrap();
        assert_eq!((gpt_x.tokens_used, gpt_x.thread_count), (1500, 2));
        let unknown = report.by_model.iter().find(|m| m.model.is_none()).unwrap();
        assert_eq!(
            (unknown.tokens_used, unknown.model_provider.clone()),
            (40, None)
        );
        assert_eq!(report.by_model[0].tokens_used, 1500); // ordered by tokens
        assert_eq!(report.top_threads.len(), 4); // tokens_used > 0 only
        assert_eq!(report.top_threads[0].tokens_used, 1000);
        assert_eq!(report.top_threads[0].updated_at, Some(5000));
    }

    #[test]
    fn token_report_exposes_no_titles_prompts_or_folders() {
        let report = token_usage_from(&token_fixture(), 0).unwrap();
        let json = serde_json::to_string(&report).unwrap();
        assert!(!json.contains("SEGREDO"), "{json}");
    }

    #[test]
    fn token_report_fails_loudly_when_the_schema_changes() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE threads (id TEXT, model TEXT);")
            .unwrap();
        assert!(token_usage_from(&conn, 0).is_err());
        let empty = rusqlite::Connection::open_in_memory().unwrap();
        assert!(token_usage_from(&empty, 0).is_err());
    }
}
