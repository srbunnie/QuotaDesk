use crate::codex::{QuotaSnapshot, QuotaWindow};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    process::Stdio,
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{process::Command, time::timeout};
use zeroize::Zeroize;

const REFRESH_INTERVAL: Duration = Duration::from_secs(60);
const DISCONNECTED_RETRY_INTERVAL: Duration = Duration::from_secs(10);
const DISCOVERY_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_RESPONSE_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Default, Serialize)]
pub struct AntigravitySnapshot {
    pub quota: QuotaSnapshot,
    pub activity_state: String,
    pub activity_detail: String,
}

#[derive(Default)]
pub struct AntigravityQuotaCache {
    snapshot: Mutex<AntigravitySnapshot>,
    last_attempt: Mutex<Option<Instant>>,
}

impl AntigravityQuotaCache {
    fn snapshot_lock(&self) -> MutexGuard<'_, AntigravitySnapshot> {
        self.snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn snapshot(&self) -> AntigravitySnapshot {
        self.snapshot_lock().clone()
    }

    pub async fn refresh_if_due(&self, force: bool) {
        let interval = {
            let snapshot = self.snapshot_lock();
            if snapshot.quota.windows.is_empty() || snapshot.quota.error.is_some() {
                DISCONNECTED_RETRY_INTERVAL
            } else {
                REFRESH_INTERVAL
            }
        };
        let due = self
            .last_attempt
            .lock()
            .map(|mut last| {
                if !force && last.is_some_and(|at| at.elapsed() < interval) {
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

        let result = read_local_status().await;
        let mut snapshot = self.snapshot_lock();
        match result {
            Ok(current) if !current.quota.windows.is_empty() => {
                *snapshot = current;
            }
            Ok(_) => {
                snapshot.quota.stale = !snapshot.quota.windows.is_empty();
                snapshot.quota.error = Some("O servidor local não informou limites".into());
                snapshot.activity_state = "unknown".into();
                snapshot.activity_detail = "Antigravity sem sinal local".into();
            }
            Err(message) => {
                snapshot.quota.stale = !snapshot.quota.windows.is_empty();
                snapshot.quota.error = Some(message);
                snapshot.activity_state = "unknown".into();
                snapshot.activity_detail = "Antigravity fechado ou sem sinal local".into();
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct DiscoveryRow {
    process_id: u32,
    executable_path: String,
    csrf_token: String,
    ports: Vec<u16>,
}

impl Drop for DiscoveryRow {
    fn drop(&mut self) {
        self.csrf_token.zeroize();
    }
}

struct LocalServer {
    pid: u32,
    csrf: String,
    ports: Vec<u16>,
}

impl Drop for LocalServer {
    fn drop(&mut self) {
        self.csrf.zeroize();
    }
}

pub async fn read_local_status() -> Result<AntigravitySnapshot, String> {
    let mut servers = discover_local_servers().await?;
    if servers.is_empty() {
        return Err("Antigravity fechado ou servidor local indisponível".into());
    }

    let client = reqwest::Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "Não foi possível preparar a consulta local ao Antigravity".to_owned())?;
    let mut found = None;
    for server in &mut servers {
        let result = try_server(&client, server).await;
        server.csrf.zeroize();
        if let Ok((windows, activity_state)) = result {
            if !windows.is_empty() {
                let activity_detail = match activity_state.as_str() {
                    "working" => "Execução ativa informada pelo Antigravity",
                    "waiting" => "Antigravity aguardando uma etapa",
                    "idle" => "Nenhuma execução ativa informada pelo Antigravity",
                    _ => "Limites disponíveis; atividade sem sinal local",
                };
                found = Some(AntigravitySnapshot {
                    quota: QuotaSnapshot {
                        windows,
                        checked_at: Some(unix_now()),
                        stale: false,
                        error: None,
                    },
                    activity_state,
                    activity_detail: activity_detail.into(),
                });
                break;
            }
        }
    }
    for server in &mut servers {
        server.csrf.zeroize();
    }
    found.ok_or_else(|| "Servidor local do Antigravity não retornou limites reconhecidos".into())
}

async fn discover_local_servers() -> Result<Vec<LocalServer>, String> {
    let script = r#"
$rows = @(Get-CimInstance Win32_Process -Filter "name like 'language_server%' or name = 'agy.exe'" | ForEach-Object {
    $path = $_.ExecutablePath
    $localPrograms = Join-Path $env:LOCALAPPDATA 'Programs\'
    $geminiBin = Join-Path $env:USERPROFILE '.gemini\bin\'
    $isAntigravity = ($path -and $path.StartsWith($localPrograms, [StringComparison]::OrdinalIgnoreCase) -and $path.Contains('antigravity', [StringComparison]::OrdinalIgnoreCase)) -or
                     ($path -and $path.StartsWith($geminiBin, [StringComparison]::OrdinalIgnoreCase))
    if (-not $isAntigravity) { return }
    $token = [regex]::Match($_.CommandLine, '--csrf_token(?:=|\s+)"?([^\s"]+)')
    if (-not $token.Success) { return }
    $ports = @(Get-NetTCPConnection -State Listen -OwningProcess $_.ProcessId -ErrorAction SilentlyContinue | ForEach-Object { $_.LocalPort })
    [pscustomobject]@{ ProcessId = $_.ProcessId; ExecutablePath = $path; CsrfToken = $token.Groups[1].Value; Ports = $ports }
})
ConvertTo-Json -InputObject $rows -Compress
"#;
    let mut command = Command::new("powershell.exe");
    command
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let output = timeout(DISCOVERY_TIMEOUT, command.output())
        .await
        .map_err(|_| "Descoberta do servidor Antigravity excedeu 10 segundos".to_owned())?
        .map_err(|_| "Não foi possível consultar os processos locais do Antigravity".to_owned())?;
    if !output.status.success() || output.stdout.len() > 256 * 1024 {
        return Err("Descoberta do servidor local do Antigravity falhou".into());
    }
    let mut stdout = output.stdout;
    let rows = serde_json::from_slice::<Value>(&stdout)
        .map_err(|_| "Resposta de descoberta do Antigravity inválida".to_owned())
        .and_then(|value| match value {
            Value::Array(rows) => serde_json::from_value::<Vec<DiscoveryRow>>(Value::Array(rows))
                .map_err(|_| "Resposta de descoberta do Antigravity inválida".to_owned()),
            Value::Object(_) => serde_json::from_value::<DiscoveryRow>(value)
                .map(|row| vec![row])
                .map_err(|_| "Resposta de descoberta do Antigravity inválida".to_owned()),
            _ => Err("Resposta de descoberta do Antigravity inválida".to_owned()),
        });
    stdout.zeroize();
    let mut rows = rows?;
    let servers = rows
        .drain(..)
        .filter_map(|mut row| {
            if !is_antigravity_path(&row.executable_path) {
                return None;
            }
            let csrf = std::mem::take(&mut row.csrf_token);
            Some(LocalServer {
                pid: row.process_id,
                csrf,
                ports: std::mem::take(&mut row.ports)
                    .into_iter()
                    .filter(|port| *port != 0)
                    .collect(),
            })
        })
        .collect();
    Ok(servers)
}

fn is_antigravity_path(path: &str) -> bool {
    let path = path.to_ascii_lowercase().replace('/', "\\");
    let local_programs = std::env::var("LOCALAPPDATA")
        .unwrap_or_default()
        .to_ascii_lowercase()
        .replace('/', "\\");
    let user_profile = std::env::var("USERPROFILE")
        .unwrap_or_default()
        .to_ascii_lowercase()
        .replace('/', "\\");
    let installed = !local_programs.is_empty()
        && path.starts_with(&format!("{local_programs}\\programs\\"))
        && path.contains("antigravity");
    let gemini =
        !user_profile.is_empty() && path.starts_with(&format!("{user_profile}\\.gemini\\bin\\"));
    installed || gemini
}

async fn try_server(
    client: &reqwest::Client,
    server: &LocalServer,
) -> Result<(Vec<QuotaWindow>, String), String> {
    for port in &server.ports {
        let url = format!("http://127.0.0.1:{port}/exa.language_server_pb.LanguageServerService");
        let summary = request_json(client, &url, "RetrieveUserQuotaSummary", &server.csrf).await;
        let mut windows = match summary {
            Ok(document) => parse_quota_summary(&document),
            Err(LocalRequestError::NotFound | LocalRequestError::Failed) => Vec::new(),
        };
        if windows.is_empty() {
            let legacy = request_json(client, &url, "GetUserStatus", &server.csrf).await;
            if let Ok(document) = legacy {
                windows = parse_legacy_quota(&document);
            }
        }
        if !windows.is_empty() {
            let activity_state = read_activity(client, &url, &server.csrf).await;
            return Ok((windows, activity_state));
        }
    }
    Err(format!(
        "Servidor Antigravity local {} não respondeu",
        server.pid
    ))
}

enum LocalRequestError {
    NotFound,
    Failed,
}

async fn request_json(
    client: &reqwest::Client,
    base: &str,
    method: &str,
    csrf: &str,
) -> Result<Value, LocalRequestError> {
    let mut response = client
        .post(format!("{base}/{method}"))
        .header("X-Codeium-Csrf-Token", csrf)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body("{}")
        .send()
        .await
        .map_err(|_| LocalRequestError::Failed)?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(LocalRequestError::NotFound);
    }
    if !response.status().is_success()
        || response
            .content_length()
            .is_some_and(|length| length > MAX_RESPONSE_BYTES as u64)
    {
        return Err(LocalRequestError::Failed);
    }
    let mut body = Vec::new();
    loop {
        let chunk = response
            .chunk()
            .await
            .map_err(|_| LocalRequestError::Failed)?;
        let Some(chunk) = chunk else { break };
        if body.len().saturating_add(chunk.len()) > MAX_RESPONSE_BYTES {
            body.zeroize();
            return Err(LocalRequestError::Failed);
        }
        body.extend_from_slice(&chunk);
    }
    let parsed = serde_json::from_slice(&body).map_err(|_| LocalRequestError::Failed);
    body.zeroize();
    parsed
}

async fn read_activity(client: &reqwest::Client, base: &str, csrf: &str) -> String {
    let response = client
        .post(format!("{base}/JetboxSubscribeToSummaries"))
        .header("X-Codeium-Csrf-Token", csrf)
        .header("Connect-Protocol-Version", "1")
        .header(reqwest::header::CONTENT_TYPE, "application/connect+json")
        .body(vec![0, 0, 0, 0, 2, b'{', b'}'])
        .send()
        .await;
    let Ok(mut response) = response else {
        return "unknown".into();
    };
    let document = if response.status() == reqwest::StatusCode::NOT_FOUND {
        request_json(client, base, "GetAllCascadeTrajectories", csrf).await
    } else if response.status().is_success() {
        read_connect_frame(&mut response).await
    } else {
        Err(LocalRequestError::Failed)
    };
    document
        .map(|document| parse_activity(&document))
        .unwrap_or_else(|_| "unknown".into())
}

async fn read_connect_frame(response: &mut reqwest::Response) -> Result<Value, LocalRequestError> {
    const MAX_FRAME_BYTES: usize = 1024 * 1024;
    let mut frame = Vec::with_capacity(4096);
    loop {
        let chunk = response
            .chunk()
            .await
            .map_err(|_| LocalRequestError::Failed)?;
        let Some(chunk) = chunk else {
            frame.zeroize();
            return Err(LocalRequestError::Failed);
        };
        if frame.len().saturating_add(chunk.len()) > MAX_FRAME_BYTES + 5 {
            frame.zeroize();
            return Err(LocalRequestError::Failed);
        }
        frame.extend_from_slice(&chunk);
        if frame.len() < 5 {
            continue;
        }
        if frame[0] != 0 {
            frame.zeroize();
            return Err(LocalRequestError::Failed);
        }
        let size = u32::from_be_bytes([frame[1], frame[2], frame[3], frame[4]]) as usize;
        if size > MAX_FRAME_BYTES {
            frame.zeroize();
            return Err(LocalRequestError::Failed);
        }
        if frame.len() >= 5 + size {
            let parsed =
                serde_json::from_slice(&frame[5..5 + size]).map_err(|_| LocalRequestError::Failed);
            frame.zeroize();
            return parsed;
        }
    }
}

fn parse_activity(root: &Value) -> String {
    let Some(object) = root.as_object() else {
        return "unknown".into();
    };
    let summaries = ["updates", "trajectorySummaries", "summaries"]
        .iter()
        .find_map(|key| object.get(*key));
    let Some(summaries) = summaries else {
        return if object.is_empty() {
            "idle".into()
        } else {
            "unknown".into()
        };
    };
    let Some(summaries) = summaries.as_object() else {
        return "unknown".into();
    };
    let mut unknown = false;
    let mut waiting = false;
    for item in summaries.values() {
        let Some(item) = item.as_object() else {
            unknown = true;
            continue;
        };
        if item
            .get("waitingSteps")
            .and_then(Value::as_array)
            .is_some_and(|steps| !steps.is_empty())
        {
            waiting = true;
            continue;
        }
        let Some(status) = item.get("status") else {
            if item.get("notFullyIdle") == Some(&Value::Bool(false)) {
                continue;
            }
            unknown = true;
            continue;
        };
        let status = status
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| status.to_string());
        match status.as_str() {
            "RUNNING"
            | "BUSY"
            | "CANCELING"
            | "2"
            | "3"
            | "4"
            | "CASCADE_RUN_STATUS_RUNNING"
            | "CASCADE_RUN_STATUS_BUSY"
            | "CASCADE_RUN_STATUS_CANCELING"
            | "CASCADE_STATUS_RUNNING" => {
                return "working".into();
            }
            "IDLE"
            | "1"
            | "CASCADE_RUN_STATUS_IDLE"
            | "CASCADE_STATUS_IDLE"
            | "CASCADE_STATUS_DONE"
            | "CASCADE_STATUS_CANCELED" => {}
            _ => unknown = true,
        }
    }
    if waiting {
        "waiting".into()
    } else if unknown {
        "unknown".into()
    } else {
        "idle".into()
    }
}

fn parse_quota_summary(root: &Value) -> Vec<QuotaWindow> {
    let Some(groups) = root
        .get("response")
        .and_then(|value| value.get("groups"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let mut windows = Vec::new();
    for group in groups {
        let Some(group_name) = group.get("displayName").and_then(Value::as_str) else {
            continue;
        };
        let Some(buckets) = group.get("buckets").and_then(Value::as_array) else {
            continue;
        };
        let group_name = normalize_group_name(group_name);
        for bucket in buckets {
            let Some(remaining) = bucket
                .get("remainingFraction")
                .and_then(Value::as_f64)
                .filter(|value| value.is_finite() && (0.0..=1.0).contains(value))
            else {
                continue;
            };
            let kind = bucket.get("window").and_then(Value::as_str).unwrap_or("");
            let label = match kind {
                "5h" => "5 horas".to_owned(),
                "weekly" => "Semanal".to_owned(),
                _ => bucket
                    .get("displayName")
                    .and_then(Value::as_str)
                    .or_else(|| (!kind.is_empty()).then_some(kind))
                    .unwrap_or("Limite")
                    .to_owned(),
            };
            let resets_at = bucket.get("resetTime").and_then(parse_epoch);
            windows.push(QuotaWindow {
                label,
                group: Some(group_name.clone()),
                amount: None,
                used_percent: (1.0 - remaining) * 100.0,
                resets_at,
            });
        }
    }
    windows
}

fn parse_legacy_quota(root: &Value) -> Vec<QuotaWindow> {
    let Some(models) = root
        .get("userStatus")
        .and_then(|value| value.get("cascadeModelConfigData"))
        .and_then(|value| value.get("clientModelConfigs"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let mut windows = Vec::new();
    for model in models {
        let Some(label) = model.get("label").and_then(Value::as_str) else {
            continue;
        };
        let Some(quota) = model.get("quotaInfo") else {
            continue;
        };
        let Some(remaining) = quota
            .get("remainingFraction")
            .and_then(Value::as_f64)
            .filter(|value| value.is_finite() && (0.0..=1.0).contains(value))
        else {
            continue;
        };
        let resets_at = quota.get("resetTime").and_then(parse_epoch);
        windows.push(QuotaWindow {
            label: label.to_owned(),
            group: None,
            amount: None,
            used_percent: (1.0 - remaining) * 100.0,
            resets_at,
        });
    }
    windows.sort_by(|left, right| {
        right
            .label
            .starts_with("Gemini")
            .cmp(&left.label.starts_with("Gemini"))
            .then_with(|| left.label.cmp(&right.label))
    });
    windows
}

fn normalize_group_name(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    let trimmed = lower.strip_suffix(" models").map_or(name.trim(), |_| {
        name.trim()
            .get(..name.trim().len().saturating_sub(7))
            .unwrap_or(name.trim())
    });
    trimmed.replace(" and ", " e ")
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
    fn parses_grouped_limits_and_ignores_amount_buckets() {
        let payload = json!({
            "response": { "groups": [
                { "displayName": "Gemini Models", "buckets": [
                    { "window": "5h", "remainingFraction": 0.72, "resetTime": 1_900_000_000 },
                    { "window": "weekly", "remainingFraction": 0.45 },
                    { "window": "credits", "remainingAmount": 120 }
                ]},
                { "displayName": "Claude and GPT models", "buckets": [
                    { "window": "weekly", "remainingFraction": 1.0 }
                ]}
            ]}
        });
        let windows = parse_quota_summary(&payload);
        assert_eq!(windows.len(), 3);
        assert_eq!(windows[0].label, "5 horas");
        assert_eq!(windows[0].group.as_deref(), Some("Gemini"));
        assert!((windows[0].used_percent - 28.0).abs() < f64::EPSILON * 64.0);
        assert_eq!(windows[0].resets_at, Some(1_900_000_000));
        assert_eq!(windows[2].label, "Semanal");
        assert_eq!(windows[2].group.as_deref(), Some("Claude e GPT"));
    }

    #[test]
    fn parses_legacy_model_limits_and_rejects_invalid_fractions() {
        let payload = json!({
            "userStatus": { "cascadeModelConfigData": { "clientModelConfigs": [
                { "label": "Gemini 2.5 Pro", "quotaInfo": { "remainingFraction": 0.5 } },
                { "label": "Invalid", "quotaInfo": { "remainingFraction": 1.2 } }
            ]}}
        });
        let windows = parse_legacy_quota(&payload);
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0].label, "Gemini 2.5 Pro");
        assert_eq!(windows[0].used_percent, 50.0);
    }

    #[test]
    fn maps_local_activity_states_for_the_voxel_room() {
        assert_eq!(
            parse_activity(&json!({"updates": {"run": {"status": "RUNNING"}}})),
            "working"
        );
        assert_eq!(
            parse_activity(&json!({"summaries": {"run": {"waitingSteps": [{}]}}})),
            "waiting"
        );
        assert_eq!(parse_activity(&json!({"updates": {}})), "idle");
        assert_eq!(
            parse_activity(&json!({"updates": {"run": {"status": "FUTURE"}}})),
            "unknown"
        );
    }
}
