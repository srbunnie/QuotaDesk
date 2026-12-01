use crate::codex::{QuotaSnapshot, QuotaWindow};
use serde::Deserialize;
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use zeroize::Zeroizing;

const KIMI_CODE_BASE_URL: &str = "https://api.kimi.com/coding/v1";
const REFRESH_INTERVAL: Duration = Duration::from_secs(60);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;

#[derive(Default)]
pub struct KimiQuotaCache {
    snapshot: Mutex<QuotaSnapshot>,
    last_attempt: Mutex<Option<Instant>>,
}

impl KimiQuotaCache {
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

        let result = read_quota().await;
        let now = unix_now();
        let mut snapshot = self.snapshot_lock();
        match result {
            Ok(windows) => {
                *snapshot = QuotaSnapshot {
                    windows,
                    resets: None,
                    checked_at: Some(now),
                    last_attempt_at: Some(now),
                    source_updated_at: Some(now),
                    stale: false,
                    error: None,
                };
            }
            Err(message) => {
                snapshot.last_attempt_at = Some(now);
                snapshot.stale = !snapshot.windows.is_empty();
                snapshot.error = Some(message);
            }
        }
    }
}

#[derive(Deserialize)]
struct KimiTokenFile {
    access_token: String,
    expires_at: Option<f64>,
}

fn kimi_home_candidates() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(configured) = std::env::var_os("KIMI_SHARE_DIR") {
        dirs.push(PathBuf::from(configured));
    }
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        let home = PathBuf::from(home);
        dirs.push(home.join(".kimi"));
        dirs.push(home.join(".kimi-code"));
    }
    dirs
}

pub(crate) fn parse_kimi_config(config: &str) -> (Option<String>, Option<String>) {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Section {
        None,
        Provider,
        Oauth,
    }
    let mut section = Section::None;
    let mut base_url = None;
    let mut key = None;

    for raw in config.lines() {
        let line = raw.trim();
        if line.starts_with('[') {
            section = if line.contains("managed:kimi-code") && line.contains(".oauth") {
                Section::Oauth
            } else if line.contains("managed:kimi-code") {
                Section::Provider
            } else {
                Section::None
            };
            continue;
        }
        match section {
            Section::Provider => {
                if base_url.is_none()
                    && let Some(val) = extract_toml_string(line, "base_url")
                {
                    base_url = Some(val);
                }
            }
            Section::Oauth => {
                if key.is_none()
                    && let Some(val) = extract_toml_string(line, "key")
                {
                    key = Some(val);
                }
            }
            Section::None => {}
        }
    }
    (base_url, key)
}

fn extract_toml_string(line: &str, key: &str) -> Option<String> {
    let rest = line.strip_prefix(key)?.trim_start();
    let rest = rest.strip_prefix('=')?.trim_start();
    let quote = rest.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let after = &rest[1..];
    let end = after.find(quote)?;
    Some(after[..end].to_owned())
}

fn safe_credential_name(key: &str) -> Option<&str> {
    let name = key.strip_prefix("oauth/").unwrap_or(key);
    if name.is_empty() || name.starts_with('.') || name.contains('/') || name.contains('\\') {
        return None;
    }
    Some(name)
}

fn sanitize_https_url(url: &str) -> Option<String> {
    let parsed = reqwest::Url::parse(url).ok()?;
    if parsed.scheme() != "https"
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return None;
    }
    Some(parsed.as_str().trim_end_matches('/').to_owned())
}

fn read_local_kimi_sign_in() -> Result<(String, Zeroizing<String>), String> {
    for home in kimi_home_candidates() {
        let config_path = home.join("config.toml");
        let Ok(config_raw) = std::fs::read_to_string(&config_path) else {
            continue;
        };
        let (base_url, key) = parse_kimi_config(&config_raw);
        let cred_name = safe_credential_name(key.as_deref().unwrap_or("oauth/kimi-code"))
            .ok_or_else(|| "Nome de credencial Kimi inválido".to_owned())?;
        let cred_path = Path::new(&home)
            .join("credentials")
            .join(format!("{cred_name}.json"));
        let Ok(token_raw) = std::fs::read_to_string(&cred_path) else {
            continue;
        };
        let token_raw = Zeroizing::new(token_raw);
        let parsed: KimiTokenFile = serde_json::from_str(&token_raw)
            .map_err(|_| "Token local do Kimi inválido".to_owned())?;
        if let Some(expires_at) = parsed.expires_at
            && expires_at <= unix_now() as f64
        {
            return Err("Sessão local do Kimi expirada".into());
        }
        let url_candidate = std::env::var("KIMI_CODE_BASE_URL")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .or(base_url)
            .unwrap_or_else(|| KIMI_CODE_BASE_URL.to_owned());
        let api_url = sanitize_https_url(&url_candidate)
            .ok_or_else(|| "URL do Kimi inválida (exige HTTPS)".to_owned())?;
        return Ok((api_url, Zeroizing::new(parsed.access_token)));
    }
    Err("Sessão local do Kimi CLI não encontrada".into())
}

pub async fn read_quota() -> Result<Vec<QuotaWindow>, String> {
    let (api_url, token) = read_local_kimi_sign_in()?;
    let client = reqwest::Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "Não foi possível preparar a consulta ao Kimi".to_owned())?;

    let response = client
        .get(format!("{api_url}/usages"))
        .bearer_auth(&*token)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|_| "Falha ao consultar a cota do Kimi".to_owned())?;

    if response.status().as_u16() == 401 || response.status().as_u16() == 403 {
        return Err("Sessão local do Kimi expirada ou não autorizada".into());
    }
    if !response.status().is_success() {
        return Err(format!("Kimi retornou HTTP {}", response.status().as_u16()));
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|_| "Resposta do Kimi interrompida".to_owned())?;
    if bytes.len() > MAX_RESPONSE_BYTES {
        return Err("Resposta do Kimi excedeu o limite seguro".into());
    }
    let payload: Value =
        serde_json::from_slice(&bytes).map_err(|_| "Resposta JSON do Kimi inválida".to_owned())?;
    let windows = parse_kimi_usage(&payload);
    if windows.is_empty() {
        return Err("Kimi não retornou janelas de cota reconhecidas".into());
    }
    Ok(windows)
}

pub(crate) fn parse_kimi_usage(value: &Value) -> Vec<QuotaWindow> {
    let mut windows = Vec::new();
    let usages = value.get("usages");

    if let Some(rolling) = value
        .get("limits")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|item| parse_detail(item.get("detail").unwrap_or(item)))
        .or_else(|| {
            usages
                .and_then(|u| u.get("limit_5h"))
                .and_then(parse_ratio_window)
        })
    {
        windows.push(QuotaWindow {
            label: "5 horas".into(),
            group: None,
            amount: None,
            used_percent: rolling.0,
            resets_at: rolling.1,
        });
    }

    if let Some(weekly) = value.get("usage").and_then(parse_detail).or_else(|| {
        usages
            .and_then(|u| u.get("limit_7d"))
            .and_then(parse_ratio_window)
    }) {
        windows.push(QuotaWindow {
            label: "Semanal".into(),
            group: None,
            amount: None,
            used_percent: weekly.0,
            resets_at: weekly.1,
        });
    }

    if let Some(monthly) = usages
        .and_then(|u| u.get("limit_month_total"))
        .and_then(parse_ratio_window)
    {
        windows.push(QuotaWindow {
            label: "Mensal".into(),
            group: None,
            amount: None,
            used_percent: monthly.0,
            resets_at: monthly.1,
        });
    }

    windows
}

fn parse_detail(value: &Value) -> Option<(f64, Option<i64>)> {
    let limit = parse_num(value.get("limit")?)?;
    if limit <= 0.0 {
        return None;
    }
    let spent = value.get("used").and_then(parse_num).or_else(|| {
        value
            .get("remaining")
            .and_then(parse_num)
            .map(|rem| limit - rem)
    })?;
    let resets_at = value
        .get("resetTime")
        .and_then(Value::as_str)
        .and_then(parse_rfc3339);
    Some((((spent / limit) * 100.0).clamp(0.0, 100.0), resets_at))
}

fn parse_ratio_window(value: &Value) -> Option<(f64, Option<i64>)> {
    let ratio = parse_num(value.get("used_ratio")?)?;
    let resets_at = value
        .get("reset_time")
        .and_then(Value::as_str)
        .and_then(parse_rfc3339);
    Some(((ratio * 100.0).clamp(0.0, 100.0), resets_at))
}

fn parse_num(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|s| s.parse::<f64>().ok()))
        .filter(|v| v.is_finite())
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
    fn parses_kimi_toml_and_usages_windows() {
        let toml = r#"
[providers."managed:kimi-code"]
base_url = "https://api.kimi.com/coding/v1"

[providers."managed:kimi-code".oauth]
key = "oauth/kimi-code"
"#;
        let (url, key) = parse_kimi_config(toml);
        assert_eq!(url.as_deref(), Some("https://api.kimi.com/coding/v1"));
        assert_eq!(key.as_deref(), Some("oauth/kimi-code"));

        let payload = json!({
            "usages": {
                "limit_5h": { "used_ratio": 0.25, "reset_time": "2026-11-29T23:00:00Z" },
                "limit_7d": { "used_ratio": 0.60, "reset_time": "2026-12-05T00:00:00Z" },
                "limit_month_total": { "used_ratio": 0.15 }
            }
        });
        let windows = parse_kimi_usage(&payload);
        assert_eq!(windows.len(), 3);
        assert_eq!(windows[0].label, "5 horas");
        assert_eq!(windows[0].used_percent, 25.0);
        assert_eq!(windows[1].label, "Semanal");
        assert_eq!(windows[1].used_percent, 60.0);
        assert_eq!(windows[2].label, "Mensal");
        assert_eq!(windows[2].used_percent, 15.0);
    }
}
