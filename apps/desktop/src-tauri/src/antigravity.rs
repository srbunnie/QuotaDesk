use crate::codex::QuotaSnapshot;
#[cfg(any(windows, test))]
use crate::codex::QuotaWindow;
use serde::Serialize;
#[cfg(windows)]
use serde_json::Value;
use std::{
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
#[cfg(windows)]
use {
    std::process::Stdio,
    tokio::{process::Command, time::timeout},
};

const REFRESH_INTERVAL: Duration = Duration::from_secs(60);
const DISCONNECTED_RETRY_INTERVAL: Duration = Duration::from_secs(30);
#[cfg(windows)]
const CLI_TIMEOUT: Duration = Duration::from_secs(10);

pub const SOURCE_OK: &str = "ok";
pub const SOURCE_ERROR: &str = "error";
pub const SOURCE_DISABLED: &str = "disabled";

#[derive(Clone, Default, Serialize)]
pub struct AntigravitySnapshot {
    pub quota: QuotaSnapshot,
    pub activity_state: String,
    pub activity_detail: String,
    /// Why the reading looks the way it does: ok, error or disabled.
    pub source_state: String,
}

#[derive(Debug, PartialEq)]
pub struct ReadError(String);

impl ReadError {
    pub fn message(self) -> String {
        self.0
    }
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
        apply_result(&mut self.snapshot_lock(), result);
    }
}

/// Keeps the last real reading (marked stale) and says why a new one is missing.
fn apply_result(
    snapshot: &mut AntigravitySnapshot,
    result: Result<AntigravitySnapshot, ReadError>,
) {
    let error = match result {
        Ok(current) if !current.quota.windows.is_empty() => {
            *snapshot = current;
            return;
        }
        Ok(_) => "A CLI do Antigravity não informou limites".to_owned(),
        Err(error) => error.message(),
    };
    snapshot.quota.last_attempt_at = Some(unix_now());
    snapshot.quota.stale = !snapshot.quota.windows.is_empty();
    snapshot.quota.error = Some(error);
    snapshot.activity_state = "unknown".into();
    snapshot.activity_detail = "Cota indisponível na CLI do Antigravity".into();
    snapshot.source_state = SOURCE_ERROR.into();
}

pub async fn read_local_status() -> Result<AntigravitySnapshot, ReadError> {
    #[cfg(windows)]
    if let Some(snapshot) = read_cli_quota().await {
        return Ok(snapshot);
    }
    Err(ReadError(
        "Cota indisponível. Use o Antigravity CLI com suporte a agy usage --json.".into(),
    ))
}

#[cfg(windows)]
async fn read_cli_quota() -> Option<AntigravitySnapshot> {
    use tokio::io::AsyncReadExt;
    const MAX_CLI_BYTES: usize = 256 * 1024;

    let profile = std::path::PathBuf::from(std::env::var_os("USERPROFILE")?);
    let executable = profile.join(".gemini/bin/agy.exe");
    if !executable.is_file() {
        return None;
    }
    let mut child = Command::new(executable)
        .current_dir(profile)
        .args(["usage", "--json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?.take((MAX_CLI_BYTES + 1) as u64);
    let mut bytes = zeroize::Zeroizing::new(Vec::new());
    timeout(CLI_TIMEOUT, async {
        stdout.read_to_end(&mut bytes).await.ok()?;
        if bytes.len() > MAX_CLI_BYTES || !child.wait().await.ok()?.success() {
            return None;
        }
        let document = serde_json::from_slice(&bytes).ok()?;
        let windows = parse_cli_quota(&document);
        if windows.is_empty() {
            return None;
        }
        let now = unix_now();
        Some(AntigravitySnapshot {
            quota: QuotaSnapshot {
                windows,
                checked_at: Some(now),
                last_attempt_at: Some(now),
                source_updated_at: Some(now),
                ..Default::default()
            },
            activity_state: "unknown".into(),
            activity_detail: "Cotas da CLI do Antigravity; atividade sem sinal local".into(),
            source_state: SOURCE_OK.into(),
        })
    })
    .await
    .ok()
    .flatten()
}

#[cfg(windows)]
fn parse_cli_quota(root: &Value) -> Vec<QuotaWindow> {
    let mut windows = Vec::new();
    let Some(groups) = root
        .pointer("/command/data/groups")
        .and_then(Value::as_array)
    else {
        return windows;
    };
    for group in groups {
        let Some(name) = group
            .get("name")
            .and_then(Value::as_str)
            .filter(|name| !name.trim().is_empty())
        else {
            continue;
        };
        let Some(buckets) = group.get("buckets").and_then(Value::as_array) else {
            continue;
        };
        let name = normalize_group_name(name);
        for bucket in buckets {
            let label = match bucket.get("window").and_then(Value::as_str) {
                Some("5h") => "5 horas",
                Some("weekly") => "Semanal",
                _ => continue,
            };
            let Some(remaining) = bucket
                .get("remaining_fraction")
                .and_then(Value::as_f64)
                .filter(|value| (0.0..=1.0).contains(value))
            else {
                continue;
            };
            windows.push(QuotaWindow {
                label: label.into(),
                group: Some(name.clone()),
                amount: None,
                used_percent: (1.0 - remaining) * 100.0,
                resets_at: bucket.get("reset_time").and_then(parse_epoch),
            });
        }
    }
    windows
}

#[cfg(windows)]
fn normalize_group_name(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    let trimmed = lower.strip_suffix(" models").map_or(name.trim(), |_| {
        name.trim()
            .get(..name.trim().len().saturating_sub(7))
            .unwrap_or(name.trim())
    });
    trimmed.replace(" and ", " e ")
}

#[cfg(windows)]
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
    #[cfg(windows)]
    #[test]
    fn cli_quota_accepts_percentages_and_keeps_an_unknown_reset() {
        let sample = serde_json::json!({"command": {"data": {"groups": [
            {"name": "Gemini Models", "buckets": [
                {"window": "5h", "remaining_fraction": 0.25, "reset_time": "2030-01-01T00:00:00Z"},
                {"window": "weekly", "remaining_fraction": 0, "reset_time": null},
                {"window": "weekly", "remaining_fraction": 2},
                {"window": "weekly", "remaining_count": 5}
            ]}
        ]}}});
        let windows = super::parse_cli_quota(&sample);
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0].group.as_deref(), Some("Gemini"));
        assert_eq!(windows[0].used_percent, 75.0);
        assert_eq!(windows[0].resets_at, Some(1_893_456_000));
        assert_eq!(windows[1].used_percent, 100.0);
        assert_eq!(windows[1].resets_at, None);
    }

    #[test]
    fn cli_failure_preserves_the_last_usable_reading_as_stale() {
        use super::*;
        let mut snapshot = AntigravitySnapshot::default();
        snapshot.quota.windows.push(QuotaWindow {
            label: "Semanal".into(),
            group: None,
            amount: None,
            used_percent: 25.0,
            resets_at: None,
        });

        apply_result(&mut snapshot, Err(ReadError("CLI indisponível".into())));

        assert_eq!(snapshot.source_state, SOURCE_ERROR);
        assert!(snapshot.quota.stale);
        assert_eq!(snapshot.quota.windows[0].used_percent, 25.0);
        assert_eq!(snapshot.quota.error.as_deref(), Some("CLI indisponível"));
    }
}
