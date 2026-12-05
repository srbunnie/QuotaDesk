use serde::Serialize;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, Command},
    time::timeout,
};

const REFRESH_INTERVAL: Duration = Duration::from_secs(60);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(25);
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
    last_attempt: Mutex<Option<Instant>>,
}

impl CodexQuotaCache {
    fn snapshot_lock(&self) -> MutexGuard<'_, QuotaSnapshot> {
        self.snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn snapshot(&self) -> QuotaSnapshot {
        self.snapshot_lock().clone()
    }

    pub async fn refresh_if_due(&self, force: bool) {
        let due = self
            .last_attempt
            .lock()
            .map(|mut last| {
                if !force && last.is_some_and(|at| at.elapsed() < REFRESH_INTERVAL) {
                    false
                } else {
                    *last = Some(Instant::now());
                    true
                }
            })
            .unwrap_or(true);
        if !due {
            return;
        }

        let result = read_quota_snapshot_parts().await;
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
            }
            Ok(_) => {
                snapshot.last_attempt_at = Some(now);
                snapshot.stale = !snapshot.windows.is_empty();
                snapshot.error = Some("Nenhuma janela de cota disponível".into());
            }
            Err(message) => {
                snapshot.last_attempt_at = Some(now);
                snapshot.stale = !snapshot.windows.is_empty();
                snapshot.error = Some(message);
            }
        }
    }
}

pub async fn read_quota() -> Result<Vec<QuotaWindow>, String> {
    read_quota_snapshot_parts()
        .await
        .map(|(windows, _)| windows)
}

async fn read_quota_snapshot_parts() -> Result<(Vec<QuotaWindow>, Option<ResetCredits>), String> {
    let executable = resolve_executable().ok_or_else(|| "Codex CLI não encontrado".to_owned())?;
    let mut child = Command::new(executable)
        .args(["app-server", "--stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| "Não foi possível iniciar o Codex CLI".to_owned())?;

    let result = timeout(REQUEST_TIMEOUT, exchange(&mut child)).await;
    let _ = child.kill().await;
    let _ = child.wait().await;
    match result {
        Err(_) => Err("Consulta dos limites do Codex excedeu 25 segundos".into()),
        Ok(Err(_)) => Err("Não foi possível ler os limites do Codex".into()),
        Ok(Ok(response)) => parse_quota_and_resets(&response, unix_now()),
    }
}

async fn exchange(child: &mut Child) -> Result<Value, String> {
    let mut input = child
        .stdin
        .take()
        .ok_or_else(|| "Entrada do Codex app-server indisponível".to_owned())?;
    let output = child
        .stdout
        .take()
        .ok_or_else(|| "Saída do Codex app-server indisponível".to_owned())?;
    let mut reader = BufReader::new(output);

    send(&mut input, json!({
        "method": "initialize",
        "id": 1,
        "params": { "clientInfo": { "name": "quotadesk", "title": "QuotaDesk", "version": "0.1.0" } }
    }))
    .await?;
    read_result(&mut reader, 1).await?;
    send(&mut input, json!({ "method": "initialized" })).await?;
    send(
        &mut input,
        json!({ "method": "account/rateLimits/read", "id": 2 }),
    )
    .await?;
    read_result(&mut reader, 2).await
}

async fn send(input: &mut tokio::process::ChildStdin, message: Value) -> Result<(), String> {
    let mut line =
        serde_json::to_vec(&message).map_err(|_| "Codex app-server request failed".to_owned())?;
    line.push(b'\n');
    input
        .write_all(&line)
        .await
        .map_err(|_| "Codex app-server closed its input".to_owned())?;
    input
        .flush()
        .await
        .map_err(|_| "Codex app-server input flush failed".to_owned())
}

async fn read_result(
    reader: &mut BufReader<tokio::process::ChildStdout>,
    wanted_id: i64,
) -> Result<Value, String> {
    let mut line = String::new();
    loop {
        line.clear();
        let count = reader
            .read_line(&mut line)
            .await
            .map_err(|_| "Codex app-server response failed".to_owned())?;
        if count == 0 {
            return Err("Codex app-server closed its output".into());
        }
        if line.len() > 1_000_000 {
            return Err("Codex app-server response exceeded the local limit".into());
        }
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if message.get("id").and_then(Value::as_i64) != Some(wanted_id) {
            continue;
        }
        if message.get("error").is_some() {
            return Err("Codex app-server returned an error".into());
        }
        return Ok(message);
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
    if let Some(path) = std::env::var_os("PATH") {
        for directory in std::env::split_paths(&path) {
            let candidate = directory.join(if cfg!(windows) { "codex.exe" } else { "codex" });
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    #[cfg(windows)]
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        return newest_codex_executable(&PathBuf::from(local).join("OpenAI/Codex/bin"));
    }
    None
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

#[cfg(not(windows))]
fn newest_codex_executable(_root: &Path) -> Option<PathBuf> {
    None
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

#[derive(Clone, Debug, Serialize)]
pub struct CodexModelUsage {
    pub model: String,
    pub model_provider: Option<String>,
    pub tokens_used: i64,
    pub thread_count: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct CodexThreadUsage {
    pub model: Option<String>,
    pub model_provider: Option<String>,
    pub tokens_used: i64,
    pub created_at: Option<i64>,
    pub updated_at: Option<i64>,
    pub source: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct CodexTokenUsageReport {
    pub total_tokens: i64,
    pub by_model: Vec<CodexModelUsage>,
    pub top_threads: Vec<CodexThreadUsage>,
    pub source_db: Option<String>,
}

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
        let meta = entry.metadata().ok();
        let modified = meta
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        candidates.push((modified, entry.path()));
    }
    candidates.sort_by_key(|(m, _)| *m);
    candidates.pop().map(|(_, p)| p)
}

pub fn read_token_usage_report(range_hours: u32) -> Result<CodexTokenUsageReport, String> {
    let Some(db_path) = codex_state_db_path() else {
        return Err("Banco local do Codex (state_*.sqlite) não encontrado".into());
    };
    let conn = rusqlite::Connection::open_with_flags(
        &db_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .map_err(|e| format!("Não foi possível abrir o banco local do Codex: {e}"))?;
    conn.busy_timeout(Duration::from_millis(1500)).ok();

    let now = unix_now();
    let since = now - (range_hours.clamp(1, 24 * 365) as i64) * 3600;
    let source_db = db_path
        .file_name()
        .and_then(|n| n.to_str())
        .map(|s| s.to_owned());

    let total_tokens: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(COALESCE(tokens_used,0)),0) FROM threads WHERE COALESCE(updated_at, created_at, 0) >= ?1",
            rusqlite::params![since],
            |row| row.get(0),
        )
        .unwrap_or(0);

    let mut by_model = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT COALESCE(NULLIF(TRIM(model),''), '(desconhecido)') as model,
                NULLIF(TRIM(model_provider),'') as model_provider,
                COALESCE(SUM(COALESCE(tokens_used,0)),0) as tokens,
                COUNT(*) as threads
         FROM threads
         WHERE COALESCE(updated_at, created_at, 0) >= ?1
         GROUP BY model, model_provider
         ORDER BY tokens DESC
         LIMIT 20",
    ) {
        if let Ok(rows) = stmt.query_map(rusqlite::params![since], |row| {
            Ok(CodexModelUsage {
                model: row.get(0)?,
                model_provider: row.get(1)?,
                tokens_used: row.get(2)?,
                thread_count: row.get(3)?,
            })
        }) {
            for r in rows.flatten() {
                by_model.push(r);
            }
        }
    }

    let mut top_threads = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT NULLIF(TRIM(model),'') as model,
                NULLIF(TRIM(model_provider),'') as model_provider,
                COALESCE(tokens_used,0) as tokens_used,
                created_at,
                updated_at,
                NULLIF(TRIM(source),'') as source
         FROM threads
         WHERE COALESCE(updated_at, created_at, 0) >= ?1
           AND COALESCE(tokens_used,0) > 0
         ORDER BY tokens_used DESC
         LIMIT 20",
    ) {
        if let Ok(rows) = stmt.query_map(rusqlite::params![since], |row| {
            Ok(CodexThreadUsage {
                model: row.get(0)?,
                model_provider: row.get(1)?,
                tokens_used: row.get(2)?,
                created_at: row.get(3)?,
                updated_at: row.get(4)?,
                source: row.get(5)?,
            })
        }) {
            for r in rows.flatten() {
                top_threads.push(r);
            }
        }
    }

    Ok(CodexTokenUsageReport {
        total_tokens,
        by_model,
        top_threads,
        source_db,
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
}
