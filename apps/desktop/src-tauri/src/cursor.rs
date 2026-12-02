use crate::codex::{QuotaSnapshot, QuotaWindow};
use crate::provider_core::{RefreshGate, parse_retry_after};
use serde::Deserialize;
use serde_json::Value;
use std::{
    path::PathBuf,
    sync::{Mutex, MutexGuard},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use zeroize::Zeroizing;

const CURSOR_API_ENDPOINT: &str = "https://api2.cursor.sh";
const CURRENT_PERIOD_USAGE_PATH: &str = "/aiserver.v1.DashboardService/GetCurrentPeriodUsage";
const PLAN_INFO_PATH: &str = "/aiserver.v1.DashboardService/GetPlanInfo";
const REFRESH_INTERVAL: Duration = Duration::from_secs(180);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;

#[derive(Default)]
pub struct CursorQuotaCache {
    snapshot: Mutex<QuotaSnapshot>,
    gate: RefreshGate,
    cached_is_merged: Mutex<Option<bool>>,
}

impl CursorQuotaCache {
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

        let cached_merged = self.cached_is_merged.lock().ok().and_then(|guard| *guard);
        let outcome = fetch_quota(cached_merged).await;
        let now = unix_now();
        let mut snapshot = self.snapshot_lock();
        match outcome {
            Ok((windows, merged)) => {
                if let Ok(mut guard) = self.cached_is_merged.lock() {
                    *guard = Some(merged);
                }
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
            Err(CursorFetchError::RateLimited {
                message,
                retry_after,
            }) => {
                snapshot.last_attempt_at = Some(now);
                snapshot.stale = !snapshot.windows.is_empty();
                snapshot.error = Some(message);
                permit.mark_rate_limited(retry_after);
            }
            Err(CursorFetchError::Other(message)) => {
                snapshot.last_attempt_at = Some(now);
                snapshot.stale = !snapshot.windows.is_empty();
                snapshot.error = Some(message);
                permit.mark_error();
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CursorAuthFile {
    access_token: Option<String>,
    stored_in: Option<String>,
}

fn cursor_auth_file() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA").map(|dir| PathBuf::from(dir).join("Cursor").join("auth.json"))
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME").map(|dir| PathBuf::from(dir).join(".cursor").join("auth.json"))
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|dir| PathBuf::from(dir).join(".config")))
            .map(|dir| dir.join("cursor").join("auth.json"))
    }
}

fn read_local_access_token() -> Result<Zeroizing<String>, String> {
    #[cfg(target_os = "macos")]
    {
        use std::process::{Command, Stdio};
        if let Ok(output) = Command::new("/usr/bin/security")
            .args([
                "find-generic-password",
                "-a",
                "cursor-user",
                "-s",
                "cursor-access-token",
                "-w",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
            && output.status.success()
        {
            let token = Zeroizing::new(String::from_utf8_lossy(&output.stdout).trim().to_owned());
            if !token.is_empty() {
                return Ok(token);
            }
        }
    }

    let path = cursor_auth_file()
        .ok_or_else(|| "Diretório de autenticação do Cursor não localizado".to_owned())?;
    let raw = Zeroizing::new(
        std::fs::read_to_string(&path)
            .map_err(|_| "Sessão local do Cursor não encontrada (auth.json)".to_owned())?,
    );
    let parsed: CursorAuthFile = serde_json::from_str(&raw)
        .map_err(|_| "Arquivo de autenticação local do Cursor inválido".to_owned())?;
    if let Some(token) = parsed.access_token.filter(|v| !v.trim().is_empty()) {
        return Ok(Zeroizing::new(token));
    }
    if parsed.stored_in.as_deref() == Some("os-secret-store") {
        return Err("Sessão do Cursor protegida pelo cofre do SO não pôde ser lida".into());
    }
    Err("Cursor sem token local ativo".into())
}

enum CursorFetchError {
    RateLimited {
        message: String,
        retry_after: Option<Duration>,
    },
    Other(String),
}

pub async fn read_quota() -> Result<Vec<QuotaWindow>, String> {
    match fetch_quota(None).await {
        Ok((windows, _)) => Ok(windows),
        Err(CursorFetchError::RateLimited { message, .. } | CursorFetchError::Other(message)) => {
            Err(message)
        }
    }
}

async fn fetch_quota(
    cached_merged: Option<bool>,
) -> Result<(Vec<QuotaWindow>, bool), CursorFetchError> {
    let token = read_local_access_token().map_err(CursorFetchError::Other)?;
    let client = reqwest::Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| {
            CursorFetchError::Other("Não foi possível preparar a consulta ao Cursor".to_owned())
        })?;

    let endpoint = std::env::var("CURSOR_API_ENDPOINT")
        .ok()
        .map(|v| v.trim().trim_end_matches('/').to_owned())
        .filter(|v| v.starts_with("https://"))
        .unwrap_or_else(|| CURSOR_API_ENDPOINT.to_owned());

    let usage = post_dashboard(&client, &endpoint, CURRENT_PERIOD_USAGE_PATH, &token).await?;
    let merged = match cached_merged {
        Some(value) => value,
        None => post_dashboard(&client, &endpoint, PLAN_INFO_PATH, &token)
            .await
            .ok()
            .and_then(|value| value.get("isMerged").and_then(Value::as_bool))
            .unwrap_or(false),
    };

    let windows = parse_cursor_usage(&usage, merged);
    if windows.is_empty() {
        return Err(CursorFetchError::Other(
            "Cursor não retornou janelas de cota reconhecidas".into(),
        ));
    }
    Ok((windows, merged))
}

async fn post_dashboard(
    client: &reqwest::Client,
    endpoint: &str,
    path: &str,
    token: &str,
) -> Result<Value, CursorFetchError> {
    let response = client
        .post(format!("{endpoint}{path}"))
        .bearer_auth(token)
        .header("Content-Type", "application/json")
        .body("{}")
        .send()
        .await
        .map_err(|_| CursorFetchError::Other("Falha ao consultar a cota do Cursor".to_owned()))?;

    let status = response.status().as_u16();
    if status == 401 || status == 403 {
        return Err(CursorFetchError::Other(
            "Sessão local do Cursor expirada ou não autorizada".into(),
        ));
    }
    if status == 429 || status >= 500 {
        let retry_after = parse_retry_after(response.headers());
        return Err(CursorFetchError::RateLimited {
            message: if status == 429 {
                "Cursor limitou temporariamente as consultas; aguardando".into()
            } else {
                format!("Cursor retornou HTTP {status}")
            },
            retry_after,
        });
    }
    if !response.status().is_success() {
        return Err(CursorFetchError::Other(format!(
            "Cursor retornou HTTP {status}"
        )));
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|_| CursorFetchError::Other("Resposta do Cursor interrompida".to_owned()))?;
    if bytes.len() > MAX_RESPONSE_BYTES {
        return Err(CursorFetchError::Other(
            "Resposta do Cursor excedeu o limite seguro".into(),
        ));
    }
    serde_json::from_slice(&bytes)
        .map_err(|_| CursorFetchError::Other("Resposta JSON do Cursor inválida".to_owned()))
}

pub(crate) fn parse_cursor_usage(value: &Value, merged: bool) -> Vec<QuotaWindow> {
    let resets_at = value
        .get("billingCycleEnd")
        .and_then(parse_epoch_millis_or_secs);
    let Some(plan) = value.get("planUsage").and_then(Value::as_object) else {
        return Vec::new();
    };
    let auto_pct = plan.get("autoPercentUsed").and_then(Value::as_f64);
    let api_pct = plan.get("apiPercentUsed").and_then(Value::as_f64);
    let total_pct = plan.get("totalPercentUsed").and_then(Value::as_f64);
    let split = !merged && (auto_pct.is_some() || api_pct.is_some());

    let mut windows = Vec::new();
    if split {
        if let Some(pct) = auto_pct {
            windows.push(window("Auto", pct, resets_at));
        }
        if let Some(pct) = api_pct {
            windows.push(window("API", pct, resets_at));
        }
    } else if let Some(pct) = total_pct {
        windows.push(window("Mensal", pct, resets_at));
    }
    windows
}

fn window(label: &str, used_percent: f64, resets_at: Option<i64>) -> QuotaWindow {
    QuotaWindow {
        label: label.to_owned(),
        group: None,
        amount: None,
        used_percent: if used_percent.is_finite() {
            used_percent.clamp(0.0, 100.0)
        } else {
            0.0
        },
        resets_at,
    }
}

fn parse_epoch_millis_or_secs(value: &Value) -> Option<i64> {
    let raw = value
        .as_i64()
        .or_else(|| value.as_str().and_then(|s| s.parse::<i64>().ok()))?;
    if raw <= 0 {
        return None;
    }
    Some(if raw > 100_000_000_000 {
        raw / 1_000
    } else {
        raw
    })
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
    fn parses_split_auto_and_api_cursor_usage() {
        let payload = json!({
            "billingCycleStart": 1761955200000_i64,
            "billingCycleEnd": 1764547200000_i64,
            "planUsage": {
                "autoPercentUsed": 24.5,
                "apiPercentUsed": 10.0,
                "totalPercentUsed": 18.0
            }
        });
        let windows = parse_cursor_usage(&payload, false);
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0].label, "Auto");
        assert_eq!(windows[0].used_percent, 24.5);
        assert_eq!(windows[0].resets_at, Some(1764547200));
        assert_eq!(windows[1].label, "API");
        assert_eq!(windows[1].used_percent, 10.0);
    }

    #[test]
    fn parses_merged_cursor_plan_as_monthly_window() {
        let payload = json!({
            "billingCycleEnd": "1764547200000",
            "planUsage": {
                "autoPercentUsed": 30.0,
                "totalPercentUsed": 42.0
            }
        });
        let windows = parse_cursor_usage(&payload, true);
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0].label, "Mensal");
        assert_eq!(windows[0].used_percent, 42.0);
        assert_eq!(windows[0].resets_at, Some(1764547200));
    }
}
