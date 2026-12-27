use crate::codex_export::CodexExport;
use crate::codex_rpc::{QuotaReading, exchange};
use serde::Serialize;
use serde_json::Value;
#[cfg(windows)]
use std::path::Path;
use std::{
    path::PathBuf,
    process::Stdio,
    sync::{Mutex, MutexGuard},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{io::BufReader, process::Command, time::timeout};

const REFRESH_INTERVAL: Duration = Duration::from_secs(60);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(25);
/// Cadence of the background reading while the export is on.
pub const EXPORT_POLL_INTERVAL: Duration = Duration::from_secs(60);
// A tick can fall inside the refresh interval and be skipped; the next one must still
// replace the exported reading before it expires.
const _: () = assert!(
    EXPORT_POLL_INTERVAL.as_secs() + REFRESH_INTERVAL.as_secs() + REQUEST_TIMEOUT.as_secs()
        < quotadesk_quota_reader::CODEX_TTL_SECONDS as u64
);

#[derive(Clone, Debug, Default, Serialize)]
pub struct QuotaSnapshot {
    pub windows: Vec<QuotaWindow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resets: Option<ResetCredits>,
    pub checked_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_attempt_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_updated_at: Option<i64>,
    pub stale: bool,
    pub error: Option<String>,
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
    export: Option<CodexExport>,
}

impl CodexQuotaCache {
    pub fn with_export(directory: PathBuf) -> Self {
        Self {
            export: Some(CodexExport::new(directory)),
            ..Self::default()
        }
    }

    /// True while the owner keeps a valid opt-in for the local quota file.
    pub fn export_enabled(&self) -> bool {
        self.export
            .as_ref()
            .is_some_and(|export| export.binding().is_some())
    }

    /// Drops the exported balance, for instance when the connection is turned off.
    pub async fn withdraw_export(&self) {
        if let Some(export) = &self.export {
            export.withdraw().await;
        }
    }

    fn snapshot_lock(&self) -> MutexGuard<'_, QuotaSnapshot> {
        self.snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn snapshot(&self) -> QuotaSnapshot {
        self.snapshot_lock().clone()
    }

    /// `enabled` is asked again right before publishing, because the owner may turn the
    /// connection off while the reading is in flight.
    pub async fn refresh_if_due(&self, force: bool, enabled: impl Fn() -> bool) {
        let Some(permit) = self.gate.try_acquire(REFRESH_INTERVAL, force) else {
            return;
        };

        let binding = self.export.as_ref().and_then(CodexExport::binding);
        let mut reading = QuotaReading::new(binding.is_some());
        let outcome = read_quota(binding.as_ref(), &mut reading).await;
        if let (Some(export), Some(binding)) = (&self.export, binding) {
            export.publish(binding, &reading, enabled).await;
        }
        // A complete reading stands even if the identity check after it failed.
        let result = match &reading.value {
            Some(value) => parse_quota_and_resets(value, unix_now()),
            None => Err(outcome
                .err()
                .unwrap_or_else(|| "Não foi possível ler os limites do Codex".into())),
        };
        let now = unix_now();
        let mut snapshot = self.snapshot_lock();
        match result {
            Ok((windows, resets)) if !windows.is_empty() => {
                snapshot.windows = windows;
                snapshot.resets = resets;
                snapshot.checked_at = Some(now);
                snapshot.last_attempt_at = Some(now);
                snapshot.source_updated_at = Some(now);
                snapshot.stale = false;
                snapshot.error = None;
                permit.mark_success();
            }
            Ok(_) => {
                snapshot.last_attempt_at = Some(now);
                snapshot.stale = !snapshot.windows.is_empty();
                snapshot.error = Some("Nenhuma janela de cota disponível".into());
                permit.mark_error();
            }
            Err(message) => {
                snapshot.last_attempt_at = Some(now);
                snapshot.stale = !snapshot.windows.is_empty();
                snapshot.error = Some(message);
                permit.mark_error();
            }
        }
    }
}

async fn read_quota(
    binding: Option<&quotadesk_quota_reader::CodexBinding>,
    reading: &mut QuotaReading,
) -> Result<(), String> {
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
    let mut child = command
        .spawn()
        .map_err(|_| "Não foi possível iniciar o Codex CLI".to_owned())?;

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
        let Some(percent) = window.get("usedPercent").and_then(Value::as_f64) else {
            continue;
        };
        if !percent.is_finite() {
            continue;
        }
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
                used_percent: percent.clamp(0.0, 100.0),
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
    }
    #[cfg(windows)]
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        return newest_codex_executable(&PathBuf::from(local).join("OpenAI/Codex/bin"));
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

#[cfg(windows)]
fn newest_codex_executable(root: &Path) -> Option<PathBuf> {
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
            {
                let modified = path.metadata().and_then(|meta| meta.modified()).ok();
                candidates.push((modified, path));
            } else if kind.is_dir() && depth < 4 {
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

    /// Uses the installed Codex and its current login. The opt-in is synthetic, so the panel
    /// must read normally while no balance reaches the file.
    #[test]
    #[ignore = "requires an installed and signed-in Codex CLI"]
    fn installed_codex_feeds_the_panel_but_not_a_foreign_opt_in() {
        let temp = tempfile::tempdir().unwrap();
        let directory = temp.path().canonicalize().unwrap();
        std::fs::write(
            directory.join("access.json"),
            serde_json::json!({
                "v": 1, "domain_id": "test", "environment_id": "test",
                "allowed_routes": ["codex:main"],
                "codex_personal": {"route": "codex:main", "salt": "0".repeat(32),
                    "email_sha256": "0".repeat(64)}
            })
            .to_string(),
        )
        .unwrap();
        let cache = CodexQuotaCache::with_export(directory.clone());
        assert!(cache.export_enabled());
        tauri::async_runtime::block_on(cache.refresh_if_due(true, || true));
        let snapshot = cache.snapshot();
        assert_eq!(snapshot.error, None);
        assert!(!snapshot.stale && !snapshot.windows.is_empty());
        let file: Value =
            serde_json::from_slice(&std::fs::read(directory.join("snapshot.json")).unwrap())
                .unwrap();
        let limits = file["routes"][0]["limits"].as_array().unwrap();
        assert_eq!(limits.len(), 2);
        for limit in limits {
            assert_eq!(limit["state"], "unavailable");
            assert!(limit["remaining"].is_null());
        }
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
