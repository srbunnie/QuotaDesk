use crate::codex::{QuotaSnapshot, QuotaWindow};
use crate::provider_core::{QuotaFetch, RefreshGate, parse_retry_after};
use rusqlite::{Connection, OpenFlags};
use serde::Deserialize;
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use zeroize::Zeroizing;

const OPENCODE_GO_USAGE_URL: &str = "https://opencode.ai/zen/go/v1/usage";
const REFRESH_INTERVAL: Duration = Duration::from_secs(180);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;

#[derive(Default)]
pub struct OpenCodeQuotaCache {
    snapshot: Mutex<QuotaSnapshot>,
    gate: RefreshGate,
}

impl OpenCodeQuotaCache {
    fn snapshot_lock(&self) -> MutexGuard<'_, QuotaSnapshot> {
        self.snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn snapshot(&self) -> QuotaSnapshot {
        self.snapshot_lock().clone()
    }

    pub async fn refresh_if_due(&self, force: bool) {
        let Some(permit) = self.gate.try_acquire(REFRESH_INTERVAL, force) else {
            return;
        };

        let result = fetch_quota().await;
        let now = unix_now();
        let mut snapshot = self.snapshot_lock();
        match result {
            QuotaFetch::Windows(windows) => {
                *snapshot = QuotaSnapshot {
                    windows,
                    resets: None,
                    checked_at: Some(now),
                    last_attempt_at: Some(now),
                    source_updated_at: Some(now),
                    stale: false,
                    error: None,
                };
                permit.mark_success();
            }
            QuotaFetch::RateLimited {
                message,
                retry_after,
            } => {
                snapshot.last_attempt_at = Some(now);
                snapshot.stale = !snapshot.windows.is_empty();
                snapshot.error = Some(message);
                permit.mark_rate_limited(retry_after);
            }
            QuotaFetch::Error(message) => {
                snapshot.last_attempt_at = Some(now);
                snapshot.stale = !snapshot.windows.is_empty();
                snapshot.error = Some(message);
                permit.mark_error();
            }
        }
    }
}

fn opencode_data_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        dirs.push(PathBuf::from(xdg).join("opencode"));
    }
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        dirs.push(
            PathBuf::from(&home)
                .join(".local")
                .join("share")
                .join("opencode"),
        );
    }
    #[cfg(windows)]
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(PathBuf::from(local).join("opencode"));
    }
    dirs
}

#[derive(Deserialize)]
struct StoredKeyJson {
    #[serde(rename = "type")]
    kind: Option<String>,
    key: Option<String>,
}

pub(crate) fn extract_opencode_auth_keys(raw: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let mut keys = Vec::new();
    for section in ["opencode-go", "opencode"] {
        if let Some(entry) = value.get(section)
            && entry.get("type").and_then(Value::as_str) == Some("api")
            && let Some(key) = entry.get("key").and_then(Value::as_str)
        {
            let trimmed = key.trim();
            if !trimmed.is_empty() && !keys.iter().any(|k| k == trimmed) {
                keys.push(trimmed.to_owned());
            }
        }
    }
    keys
}

fn read_db_key(db_path: &Path, integration: &str) -> Option<Zeroizing<String>> {
    if !db_path.is_file() {
        return None;
    }
    let conn = Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    let _ = conn.busy_timeout(Duration::from_millis(100));
    let raw: String = conn
        .query_row(
            "SELECT value FROM credential
             WHERE integration_id = ?1 AND active IS NOT 0
             ORDER BY active DESC, time_created DESC, id DESC LIMIT 1",
            [integration],
            |row| row.get(0),
        )
        .ok()?;
    let raw = Zeroizing::new(raw);
    let parsed: StoredKeyJson = serde_json::from_str(&raw).ok()?;
    if parsed.kind.as_deref() == Some("key") {
        let key = parsed.key?.trim().to_owned();
        if !key.is_empty() {
            return Some(Zeroizing::new(key));
        }
    }
    None
}

fn read_local_keys() -> Vec<Zeroizing<String>> {
    let mut keys: Vec<Zeroizing<String>> = Vec::new();
    let mut push_unique = |candidate: Zeroizing<String>| {
        if !candidate.is_empty() && !keys.iter().any(|k| k.as_str() == candidate.as_str()) {
            keys.push(candidate);
        }
    };

    for dir in opencode_data_dirs() {
        let db_name = std::env::var("OPENCODE_DB").unwrap_or_else(|_| "opencode.db".into());
        if db_name != ":memory:" {
            let db_path = dir.join(&db_name);
            for integration in ["opencode", "opencode-go"] {
                if let Some(key) = read_db_key(&db_path, integration) {
                    push_unique(key);
                }
            }
        }
        let auth_path = dir.join("auth.json");
        if let Ok(raw) = std::fs::read_to_string(&auth_path) {
            let raw = Zeroizing::new(raw);
            for key in extract_opencode_auth_keys(&raw) {
                push_unique(Zeroizing::new(key));
            }
        }
    }

    if let Ok(env_key) = std::env::var("OPENCODE_API_KEY") {
        let trimmed = env_key.trim().to_owned();
        if !trimmed.is_empty() {
            push_unique(Zeroizing::new(trimmed));
        }
    }
    keys
}

pub async fn read_quota() -> Result<Vec<QuotaWindow>, String> {
    match fetch_quota().await {
        QuotaFetch::Windows(windows) => Ok(windows),
        QuotaFetch::RateLimited { message, .. } | QuotaFetch::Error(message) => Err(message),
    }
}

async fn fetch_quota() -> QuotaFetch {
    let keys = read_local_keys();
    if keys.is_empty() {
        return QuotaFetch::Error(
            "Sessão local do OpenCode não encontrada (auth.json / opencode.db)".into(),
        );
    }

    let client = match reqwest::Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
    {
        Ok(c) => c,
        Err(_) => {
            return QuotaFetch::Error(
                "Não foi possível preparar a consulta ao OpenCode".to_owned(),
            );
        }
    };

    let mut last_error =
        QuotaFetch::Error("OpenCode não retornou janelas de cota reconhecidas".to_owned());
    for key in keys {
        match fetch_go_usage(&client, &key).await {
            QuotaFetch::Windows(windows) if !windows.is_empty() => {
                return QuotaFetch::Windows(windows);
            }
            QuotaFetch::Windows(_) => {}
            rate @ QuotaFetch::RateLimited { .. } => return rate,
            err @ QuotaFetch::Error(_) => last_error = err,
        }
    }
    last_error
}

async fn fetch_go_usage(client: &reqwest::Client, key: &str) -> QuotaFetch {
    let response = match client
        .get(OPENCODE_GO_USAGE_URL)
        .bearer_auth(key)
        .header("Accept", "application/json")
        .send()
        .await
    {
        Ok(r) => r,
        Err(_) => return QuotaFetch::Error("Falha ao consultar a cota do OpenCode".to_owned()),
    };

    let status = response.status().as_u16();
    if status == 401 || status == 403 {
        return QuotaFetch::Error("Sessão local do OpenCode expirada ou não autorizada".into());
    }
    if status == 429 || status >= 500 {
        let retry_after = parse_retry_after(response.headers());
        return QuotaFetch::RateLimited {
            message: if status == 429 {
                "OpenCode limitou temporariamente as consultas; aguardando".into()
            } else {
                format!("OpenCode retornou HTTP {status}")
            },
            retry_after,
        };
    }
    if !response.status().is_success() {
        return QuotaFetch::Error(format!("OpenCode retornou HTTP {status}"));
    }
    let bytes = match response.bytes().await {
        Ok(b) => b,
        Err(_) => return QuotaFetch::Error("Resposta do OpenCode interrompida".to_owned()),
    };
    if bytes.len() > MAX_RESPONSE_BYTES {
        return QuotaFetch::Error("Resposta do OpenCode excedeu o limite seguro".into());
    }
    let payload: Value = match serde_json::from_slice(&bytes) {
        Ok(v) => v,
        Err(_) => return QuotaFetch::Error("Resposta JSON do OpenCode inválida".to_owned()),
    };
    QuotaFetch::Windows(parse_opencode_usage(&payload))
}

pub(crate) fn parse_opencode_usage(value: &Value) -> Vec<QuotaWindow> {
    let Some(usage) = value.get("usage").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut windows = Vec::new();
    for (field, label) in [
        ("rolling", "5 horas"),
        ("weekly", "Semanal"),
        ("monthly", "Mensal"),
    ] {
        let Some(entry) = usage.get(field) else {
            continue;
        };
        let Some(percent) = entry.get("percent").and_then(Value::as_f64) else {
            continue;
        };
        if !percent.is_finite() {
            continue;
        }
        let resets_at = entry
            .get("resetsAt")
            .and_then(Value::as_str)
            .and_then(parse_rfc3339);
        windows.push(QuotaWindow {
            label: label.to_owned(),
            group: None,
            amount: None,
            used_percent: percent.clamp(0.0, 100.0),
            resets_at,
        });
    }
    windows
}

fn parse_rfc3339(raw: &str) -> Option<i64> {
    time::OffsetDateTime::parse(raw, &time::format_description::well_known::Rfc3339)
        .ok()
        .map(|dt| dt.unix_timestamp())
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn extracts_keys_and_parses_opencode_go_usage() {
        let auth = json!({
            "opencode-go": { "type": "api", "key": "oc-fixture-go" }, // leak-scan:allow
            "opencode": { "type": "api", "key": "oc-fixture-std" } // leak-scan:allow
        })
        .to_string();
        assert_eq!(
            extract_opencode_auth_keys(&auth),
            vec!["oc-fixture-go", "oc-fixture-std"] // leak-scan:allow
        );

        let payload = json!({
            "usage": {
                "rolling": { "percent": 12.5, "resetsAt": "2026-11-30T14:00:00Z" },
                "weekly": { "percent": 44.0, "resetsAt": "2026-12-06T00:00:00Z" },
                "monthly": { "percent": 19.0, "resetsAt": null }
            }
        });
        let windows = parse_opencode_usage(&payload);
        assert_eq!(windows.len(), 3);
        assert_eq!(windows[0].label, "5 horas");
        assert_eq!(windows[0].used_percent, 12.5);
        assert_eq!(windows[1].label, "Semanal");
        assert_eq!(windows[1].used_percent, 44.0);
        assert_eq!(windows[2].label, "Mensal");
        assert_eq!(windows[2].used_percent, 19.0);
    }
}
