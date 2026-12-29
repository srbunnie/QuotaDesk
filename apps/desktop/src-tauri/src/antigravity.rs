use crate::{
    codex::{QuotaSnapshot, QuotaWindow},
    provider_core::RefreshGate,
};
use serde::Serialize;
use serde_json::Value;
use std::{
    future::Future,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{process::Command, time::timeout};

const REFRESH_INTERVAL: Duration = Duration::from_secs(60);
const DISCONNECTED_RETRY_INTERVAL: Duration = Duration::from_secs(30);
/// The CLI took 29.5 s on a Windows PC short of memory; giving up earlier loses the reading
/// exactly when the machine is busy. The gate still allows a single process at a time.
pub const CLI_TIMEOUT: Duration = Duration::from_secs(45);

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
struct ReadError(String);

impl ReadError {
    fn message(self) -> String {
        self.0
    }
}

#[derive(Default)]
pub struct AntigravityQuotaCache {
    snapshot: Mutex<AntigravitySnapshot>,
    gate: RefreshGate,
}

impl AntigravityQuotaCache {
    fn snapshot_lock(&self) -> MutexGuard<'_, AntigravitySnapshot> {
        self.snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn snapshot(&self) -> AntigravitySnapshot {
        let mut numbered = self.snapshot_lock();
        numbered.quota.sequence = crate::codex::next_sequence();
        numbered.clone()
    }

    /// The connection was turned on or off, or removed: the login may be another one by now.
    pub fn forget(&self) {
        let mut snapshot = self.snapshot_lock();
        self.gate.forget();
        *snapshot = AntigravitySnapshot::default();
    }

    pub fn make_due(&self) {
        self.gate.make_due();
    }

    /// False when a reading is still running after its own time limit.
    pub async fn settled(&self) -> bool {
        self.gate
            .settled(CLI_TIMEOUT + Duration::from_secs(5))
            .await
    }

    pub async fn refresh_if_due(&self, force: bool, enabled: impl Fn() -> bool) {
        self.refresh_until_read(force, enabled, read_local_status)
            .await;
    }

    async fn refresh_until_read(
        &self,
        force: bool,
        enabled: impl Fn() -> bool,
        read: impl AsyncFn() -> Result<AntigravitySnapshot, ReadError>,
    ) {
        let nothing_yet = || self.snapshot_lock().quota.last_attempt_at.is_none();
        for _ in 0..2 {
            self.refresh_with(force, Instant::now(), read()).await;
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
        now: Instant,
        read: impl Future<Output = Result<AntigravitySnapshot, ReadError>>,
    ) {
        let interval = {
            let snapshot = self.snapshot_lock();
            if snapshot.quota.windows.is_empty() || snapshot.quota.error.is_some() {
                DISCONNECTED_RETRY_INTERVAL
            } else {
                REFRESH_INTERVAL
            }
        };
        let Some(permit) = self.gate.try_acquire_at(now, interval, force) else {
            return;
        };

        let result = read.await;
        let success = result
            .as_ref()
            .is_ok_and(|sample| !sample.quota.windows.is_empty());
        {
            let mut snapshot = self.snapshot_lock();
            if !permit.is_current() {
                return;
            }
            apply_result(&mut snapshot, result);
        }
        if success {
            permit.mark_success();
        } else {
            permit.mark_slow_error();
        }
    }
}

fn installed_cli(home: &Path, local_data: Option<&Path>, windows: bool) -> Option<PathBuf> {
    if !home.is_absolute() {
        return None;
    }
    let primary = if windows {
        local_data
            .filter(|path| path.is_absolute())
            .map(|path| path.join("agy").join("bin").join("agy.exe"))
    } else {
        Some(home.join(".local").join("bin").join("agy"))
    };
    let binary = if windows { "agy.exe" } else { "agy" };
    let legacy = home.join(".gemini").join("bin").join(binary);
    primary
        .into_iter()
        .chain([legacy])
        .find(|path| path.is_file())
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

fn local_folders() -> Option<(PathBuf, Option<PathBuf>)> {
    let home_var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    let home = std::env::var_os(home_var).map(PathBuf::from)?;
    let local = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else {
        None
    };
    Some((home, local))
}

pub fn is_installed() -> bool {
    local_folders()
        .and_then(|(home, local)| installed_cli(&home, local.as_deref(), cfg!(windows)))
        .is_some()
}

async fn read_local_status() -> Result<AntigravitySnapshot, ReadError> {
    let (home, local) = local_folders()
        .ok_or_else(|| ReadError("Perfil local do Antigravity indisponível".into()))?;
    let executable = installed_cli(&home, local.as_deref(), cfg!(windows))
        .ok_or_else(|| ReadError("CLI do Antigravity não encontrada no perfil local".into()))?;
    read_cli_quota(&executable, &home).await
}

async fn read_cli_quota(executable: &Path, home: &Path) -> Result<AntigravitySnapshot, ReadError> {
    use tokio::io::AsyncReadExt;
    const MAX_CLI_BYTES: usize = 256 * 1024;

    let mut command = Command::new(executable);
    command
        .current_dir(home)
        .args(["usage", "--json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let mut child = command
        .spawn()
        .map_err(|_| ReadError("Não foi possível iniciar a CLI do Antigravity".into()))?;
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| ReadError("Saída da CLI do Antigravity indisponível".into()))?
        .take((MAX_CLI_BYTES + 1) as u64);
    let mut bytes = zeroize::Zeroizing::new(Vec::new());
    timeout(CLI_TIMEOUT, async {
        stdout
            .read_to_end(&mut bytes)
            .await
            .map_err(|_| ReadError("Falha ao ler a saída da CLI do Antigravity".into()))?;
        if bytes.len() > MAX_CLI_BYTES {
            return Err(ReadError(
                "Saída da CLI do Antigravity acima do limite".into(),
            ));
        }
        let status = child
            .wait()
            .await
            .map_err(|_| ReadError("Não foi possível concluir a consulta do Antigravity".into()))?;
        if !status.success() {
            return Err(ReadError(
                "A CLI do Antigravity recusou a consulta de cota".into(),
            ));
        }
        let document = serde_json::from_slice(&bytes)
            .map_err(|_| ReadError("A CLI do Antigravity retornou JSON inválido".into()))?;
        let now = unix_now();
        let windows = current_windows(parse_cli_quota(&document), now)?;
        Ok(AntigravitySnapshot {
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
    .map_err(|_| {
        ReadError(format!(
            "A consulta de cota do Antigravity excedeu {} segundos",
            CLI_TIMEOUT.as_secs()
        ))
    })?
}

/// A percentage measured before the reset says nothing about the window that followed it.
fn current_windows(mut windows: Vec<QuotaWindow>, now: i64) -> Result<Vec<QuotaWindow>, ReadError> {
    if windows.is_empty() {
        return Err(ReadError(
            "A CLI do Antigravity não informou limites".into(),
        ));
    }
    windows.retain(|window| window.resets_at.is_none_or(|reset| reset > now));
    if windows.is_empty() {
        return Err(ReadError(
            "Os limites do Antigravity já renovaram; aguardando nova medição".into(),
        ));
    }
    Ok(windows)
}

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
    use std::task::{Context, Poll, Waker};

    fn create_fixture_executable(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"fixture").unwrap();
    }

    #[test]
    fn prefers_the_official_windows_install_over_the_legacy_location() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let home = root.join("profile");
        let local = root.join("local");
        let old = home.join(".gemini").join("bin").join("agy.exe");
        let current = local.join("agy").join("bin").join("agy.exe");
        create_fixture_executable(&old);
        create_fixture_executable(&current);
        assert_eq!(
            installed_cli(&home, Some(&local), true),
            Some(current.clone())
        );
        std::fs::remove_file(current).unwrap();
        assert_eq!(installed_cli(&home, Some(&local), true), Some(old.clone()));
        assert_eq!(
            installed_cli(&home, Some(Path::new("relative")), true),
            Some(old)
        );
    }

    #[test]
    fn discovers_the_standard_unix_install_without_searching_the_project() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let current = home.join(".local").join("bin").join("agy");
        let old = home.join(".gemini").join("bin").join("agy");
        create_fixture_executable(&old);
        create_fixture_executable(&current);
        assert_eq!(installed_cli(&home, None, false), Some(current.clone()));
        std::fs::remove_file(current).unwrap();
        assert_eq!(installed_cli(&home, None, false), Some(old));
        assert_eq!(installed_cli(Path::new("relative"), None, false), None);
    }

    #[test]
    fn whoever_asks_during_the_first_reading_gets_its_result() {
        tauri::async_runtime::block_on(async {
            let cache = AntigravityQuotaCache::default();
            let first = cache.refresh_with(false, Instant::now(), async {
                tokio::time::sleep(Duration::from_millis(150)).await;
                Err(ReadError("sem resposta".into()))
            });
            let second = async {
                cache.refresh_if_due(false, || true).await;
                cache.snapshot().quota.error
            };
            let (_, seen) = tokio::join!(first, second);
            assert!(seen.is_some());
        });
    }

    #[test]
    fn a_change_of_account_discards_the_cache_and_the_reading_in_flight() {
        let login = std::cell::Cell::new(80.0);
        let read = async || {
            let used_percent = login.get();
            tokio::time::sleep(Duration::from_millis(60)).await;
            let mut sample = AntigravitySnapshot::default();
            sample.quota.last_attempt_at = Some(100);
            sample.quota.windows.push(QuotaWindow {
                label: "Semanal".into(),
                group: None,
                amount: None,
                used_percent,
                resets_at: None,
            });
            Ok(sample)
        };
        tauri::async_runtime::block_on(async {
            let cache = AntigravityQuotaCache::default();
            let used = || {
                let windows = cache.snapshot().quota.windows;
                windows.first().map(|window| window.used_percent)
            };
            cache.refresh_until_read(false, || true, read).await;
            login.set(10.0);
            cache.refresh_until_read(true, || true, read).await;
            assert_eq!(used(), Some(80.0));
            cache.forget();
            assert_eq!(used(), None);
            let change = async {
                tokio::time::sleep(Duration::from_millis(20)).await;
                login.set(33.0);
                cache.forget();
                cache.refresh_until_read(false, || true, read).await;
                used()
            };
            let first = cache.refresh_until_read(false, || true, read);
            assert_eq!(tokio::join!(first, change).1, Some(33.0));
            assert_eq!(used(), Some(33.0));
        });
    }

    #[test]
    fn a_forced_refresh_cannot_start_while_the_first_process_is_pending() {
        let cache = AntigravityQuotaCache::default();
        let now = Instant::now();
        let mut first = std::pin::pin!(cache.refresh_with(false, now, std::future::pending()));
        let mut context = Context::from_waker(Waker::noop());
        assert_eq!(first.as_mut().poll(&mut context), Poll::Pending);
        let retry = now + crate::provider_core::FORCE_COOLDOWN;
        let mut second = std::pin::pin!(cache.refresh_with(true, retry, std::future::pending()));
        assert_eq!(second.as_mut().poll(&mut context), Poll::Ready(()));
    }

    #[test]
    fn what_agents_need_does_not_wait_for_the_pace_of_the_panel() {
        let cache = AntigravityQuotaCache::default();
        let start = Instant::now();
        let mut sample = AntigravitySnapshot::default();
        sample.quota.windows.push(QuotaWindow {
            label: "5 horas".into(),
            group: None,
            amount: None,
            used_percent: 25.0,
            resets_at: None,
        });
        let asked = |seconds: u64, works: bool| {
            let asked = std::cell::Cell::new(false);
            let read = async {
                asked.set(true);
                let failure = || ReadError("CLI indisponível".into());
                works.then(|| sample.clone()).ok_or_else(failure)
            };
            let now = start + Duration::from_secs(seconds);
            tauri::async_runtime::block_on(cache.refresh_with(false, now, read));
            asked.get()
        };
        assert!(asked(0, true) && !asked(1, true));
        cache.make_due();
        assert!(asked(1, false));
        // The rest after a failure, which may have taken all its time, stays.
        cache.make_due();
        assert!(!asked(4, true) && asked(6, true));
    }

    #[test]
    fn windows_measured_before_their_reset_are_not_current() {
        let window = |resets_at| QuotaWindow {
            label: "5 horas".into(),
            group: None,
            amount: None,
            used_percent: 50.0,
            resets_at,
        };
        let kept = current_windows(
            [Some(99), Some(100), Some(101), None].map(window).to_vec(),
            100,
        );
        let resets: Vec<_> = kept.unwrap().iter().map(|w| w.resets_at).collect();
        assert_eq!(resets, [Some(101), None]);
        assert!(current_windows(vec![window(Some(100))], 100).is_err());
        assert!(current_windows(Vec::new(), 100).is_err());
    }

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
    fn keeps_the_last_measurement_through_a_failed_and_cancelled_refresh_then_recovers() {
        let cache = AntigravityQuotaCache::default();
        let mut context = Context::from_waker(Waker::noop());
        let start = Instant::now();
        let interval = crate::provider_core::FORCE_COOLDOWN;
        let mut snapshot = AntigravitySnapshot::default();
        snapshot.quota.checked_at = Some(100);
        snapshot.quota.windows.push(QuotaWindow {
            label: "Semanal".into(),
            group: None,
            amount: None,
            used_percent: 25.0,
            resets_at: None,
        });

        let ok = std::future::ready(Ok(snapshot.clone()));
        assert_eq!(
            std::pin::pin!(cache.refresh_with(true, start, ok)).poll(&mut context),
            Poll::Ready(())
        );
        let error = std::future::ready(Err(ReadError("CLI indisponível".into())));
        assert_eq!(
            std::pin::pin!(cache.refresh_with(true, start + interval, error)).poll(&mut context),
            Poll::Ready(())
        );
        let previous = cache.snapshot();
        assert_eq!(previous.source_state, SOURCE_ERROR);
        assert!(previous.quota.stale);
        assert_eq!(previous.quota.checked_at, Some(100));
        assert_eq!(previous.quota.windows[0].used_percent, 25.0);
        assert_eq!(previous.quota.error.as_deref(), Some("CLI indisponível"));

        {
            let waiting = std::future::pending();
            let attempt = std::pin::pin!(cache.refresh_with(true, start + 2 * interval, waiting));
            assert_eq!(attempt.poll(&mut context), Poll::Pending);
        }
        snapshot.quota.checked_at = Some(200);
        let ok = std::future::ready(Ok(snapshot));
        assert_eq!(
            std::pin::pin!(cache.refresh_with(true, start + 3 * interval, ok)).poll(&mut context),
            Poll::Ready(())
        );
        let current = cache.snapshot();
        assert_eq!(current.quota.checked_at, Some(200));
        assert!(!current.quota.stale);
        assert!(current.quota.error.is_none());
    }
}
