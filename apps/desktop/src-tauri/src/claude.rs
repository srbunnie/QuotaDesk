use crate::codex::{QuotaSnapshot, QuotaWindow};
use serde_json::Value;
use std::{
    path::PathBuf,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const STALE_AFTER: Duration = Duration::from_secs(40 * 60);
const MAX_HISTORY_BYTES: u64 = 16 * 1024 * 1024;
const CACHE_FOR: Duration = Duration::from_secs(45);

pub fn cached_plan_history(force: bool) -> QuotaSnapshot {
    static CACHE: OnceLock<Mutex<Option<(Instant, QuotaSnapshot)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    let mut cache = cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((checked, snapshot)) = cache.as_ref() {
        if !force && checked.elapsed() < CACHE_FOR {
            return snapshot.clone();
        }
    }
    let previous = cache.as_ref().map(|(_, snapshot)| snapshot.clone());
    let mut snapshot = read_plan_history();
    if snapshot.windows.is_empty() {
        if let Some(previous) = previous.filter(|snapshot| !snapshot.windows.is_empty()) {
            snapshot.windows = previous.windows;
            snapshot.checked_at = previous.checked_at;
            snapshot.stale = true;
        }
    }
    *cache = Some((Instant::now(), snapshot.clone()));
    snapshot
}

pub fn read_plan_history() -> QuotaSnapshot {
    let now = SystemTime::now();
    let Some(path) = history_path() else {
        return unavailable("Histórico local de uso do Claude não encontrado");
    };
    let Ok(metadata) = path.metadata() else {
        return unavailable("Não foi possível consultar o histórico local do Claude");
    };
    if metadata.len() > MAX_HISTORY_BYTES {
        return unavailable("Histórico local do Claude excede o limite de leitura");
    }
    let Ok(contents) = std::fs::read(&path) else {
        return unavailable("Não foi possível ler o histórico local do Claude");
    };
    let Ok(document) = serde_json::from_slice::<Value>(&contents) else {
        return unavailable("Histórico local do Claude está em formato inválido");
    };
    parse_plan_history(&document, now)
}

fn history_path() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let mut candidates = Vec::new();
    if let Some(appdata) = appdata {
        candidates.push(appdata.join("Claude/plan-usage-history.json"));
    }
    if let Some(local) = local {
        candidates.push(local.join(
            "Packages/Claude_pzs8sxrjxfjjc/LocalCache/Roaming/Claude/plan-usage-history.json",
        ));
        let moved = local.join("Claude-Data");
        if let Ok(packages) = std::fs::read_dir(moved) {
            candidates.extend(
                packages
                    .flatten()
                    .map(|entry| entry.path().join("plan-usage-history.json")),
            );
        }
    }
    candidates
        .into_iter()
        .filter(|path| path.is_file())
        .max_by_key(|path| {
            path.metadata()
                .and_then(|metadata| metadata.modified())
                .ok()
        })
}

fn parse_plan_history(document: &Value, now: SystemTime) -> QuotaSnapshot {
    let Some(samples) = document.get("samples").and_then(Value::as_array) else {
        return unavailable("Histórico local do Claude não contém amostras de uso");
    };
    let now_millis = now
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;
    let valid_sample_time =
        |millis: i64| millis > 0 && millis <= now_millis.saturating_add(86_400_000);
    let latest_org = samples
        .iter()
        .filter_map(|sample| {
            let at = sample.get("t").and_then(Value::as_i64)?;
            valid_sample_time(at).then_some((at, sample))
        })
        .max_by_key(|(at, _)| *at)
        .and_then(|(_, sample)| sample.get("org").and_then(Value::as_str).map(str::to_owned));

    let mut ordered: Vec<_> = samples
        .iter()
        .filter_map(|sample| {
            let millis = sample.get("t")?.as_i64()?;
            if !valid_sample_time(millis) {
                return None;
            }
            let org = sample.get("org").and_then(Value::as_str).map(str::to_owned);
            (org == latest_org).then_some((millis, sample))
        })
        .collect();
    ordered.sort_by_key(|(millis, _)| *millis);
    let Some((last_millis, _)) = ordered.last() else {
        return unavailable("O app Claude ainda não registrou uso do plano");
    };

    let latest_for = |key: &str| {
        ordered.iter().rev().find_map(|(millis, sample)| {
            let value = sample.get("u")?.get(key)?.as_f64()?;
            value
                .is_finite()
                .then_some((*millis, value.clamp(0.0, 100.0)))
        })
    };
    let mut windows = Vec::new();
    let mut latest_usage_at = Vec::new();
    for (key, label) in [("fh", "5 horas"), ("sd", "Semanal")] {
        if let Some((millis, used)) = latest_for(key) {
            windows.push(QuotaWindow {
                label: label.to_owned(),
                group: None,
                amount: None,
                used_percent: used,
                resets_at: None,
            });
            latest_usage_at.push(millis);
        }
    }
    if windows.is_empty() {
        return unavailable("O app Claude ainda não registrou percentuais de uso do plano");
    }

    let sample_time = UNIX_EPOCH + Duration::from_millis((*last_millis).max(0) as u64);
    let sample_seconds = sample_time
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let stale = latest_usage_at.iter().any(|millis| {
        let at = UNIX_EPOCH + Duration::from_millis((*millis).max(0) as u64);
        now.duration_since(at).unwrap_or_default() > STALE_AFTER
    });
    QuotaSnapshot {
        windows,
        checked_at: Some(sample_seconds),
        last_attempt_at: Some(now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64),
        source_updated_at: Some(sample_seconds),
        stale,
        error: None,
    }
}

fn unavailable(message: &str) -> QuotaSnapshot {
    QuotaSnapshot {
        error: Some(message.to_owned()),
        ..QuotaSnapshot::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_current_account_samples_without_inventing_reset_times() {
        let now = UNIX_EPOCH + Duration::from_millis(1_800_000_000_000);
        let payload = json!({
            "samples": [
                { "t": 1_799_999_000_000i64, "org": "old", "u": { "fh": 10, "sd": 20 } },
                { "t": 1_799_999_900_000i64, "org": "current", "u": { "fh": 24.6, "sd": 31 } },
                { "t": 1_800_000_000_000i64, "org": "current", "u": { "fh": 36.2, "sd": 32 } }
            ]
        });
        let snapshot = parse_plan_history(&payload, now);
        assert_eq!(snapshot.windows.len(), 2);
        assert_eq!(snapshot.windows[0].used_percent, 36.2);
        assert_eq!(snapshot.windows[0].resets_at, None);
        assert_eq!(snapshot.windows[1].used_percent, 32.0);
        assert!(!snapshot.stale);
    }

    #[test]
    fn marks_old_samples_stale_and_rejects_unknown_history() {
        let now = UNIX_EPOCH + Duration::from_millis(1_800_000_000_000);
        let old = json!({ "samples": [{ "t": 1_799_000_000_000i64, "u": { "fh": 8 } }] });
        assert!(parse_plan_history(&old, now).stale);
        assert!(parse_plan_history(&json!({}), now).windows.is_empty());
    }
}
