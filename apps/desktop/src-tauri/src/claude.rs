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
/// A statusLine reading counts as current for 30 minutes, as in the WinForms `ClaudeQuota`.
const STATUS_LINE_FRESH_FOR: Duration = Duration::from_secs(30 * 60);
const MAX_STATUS_LINE_BYTES: u64 = 64 * 1024;
/// The script Claude Code runs as its statusLine; written to the profile folder so its path never moves.
pub const STATUS_LINE_SCRIPT: &str = include_str!("../../claude-statusline.ps1");
pub const STATUS_LINE_SCRIPT_NAME: &str = "claude-statusline.ps1";
const STATUS_LINE_CACHE_NAME: &str = "claude-limits.json";

static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Profile folder where the statusLine script writes `claude-limits.json`; set once at startup.
pub fn set_data_dir(path: PathBuf) {
    let _ = DATA_DIR.set(path);
}

/// Keeps an up-to-date copy of the statusLine script in the profile folder (UTF-8 with BOM, CRLF, as Windows
/// PowerShell 5.1 needs), rewriting it only when its content changed.
pub fn install_status_line_script(data_dir: &std::path::Path) -> std::io::Result<PathBuf> {
    let path = data_dir.join(STATUS_LINE_SCRIPT_NAME);
    let body = STATUS_LINE_SCRIPT
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\n', "\r\n");
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(body.as_bytes());
    if std::fs::read(&path).ok().as_deref() != Some(bytes.as_slice()) {
        std::fs::write(&path, bytes)?;
    }
    Ok(path)
}

#[tauri::command]
pub fn configure_claude_status_line() -> Result<String, String> {
    #[cfg(not(windows))]
    return Err("A configuração automática da linha de status está disponível no Windows.".into());

    #[cfg(windows)]
    {
        let profile = std::env::var_os("CLAUDE_CONFIG_DIR")
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join(".claude"))
            })
            .filter(|path| path.is_absolute())
            .ok_or("Não foi possível localizar a pasta de configuração do Claude Code.")?;
        let data = DATA_DIR
            .get()
            .ok_or("O perfil local do QuotaDesk não está disponível.")?;
        configure_status_line(&profile, data)?;
        Ok("Linha de status configurada no perfil do usuário. Abra uma nova sessão interativa do Claude Code, envie uma mensagem e volte para Verificar consumo.".into())
    }
}

#[cfg(windows)]
fn configure_status_line(profile: &std::path::Path, data: &std::path::Path) -> Result<(), String> {
    use std::io::{Read, Write};
    use std::os::windows::fs::MetadataExt;
    const MAX_SETTINGS_BYTES: u64 = 1024 * 1024;
    let settings = profile.join("settings.json");
    let check_settings_file = || match std::fs::symlink_metadata(&settings) {
        Ok(metadata)
            if !metadata.is_file()
                || metadata.file_attributes() & 0x400 != 0
                || metadata.permissions().readonly() =>
        {
            Err("O settings.json é um link ou está protegido. Use o guia de configuração manual.")
        }
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err("Não foi possível acessar o settings.json do Claude Code."),
    };
    check_settings_file()?;
    let script = data.join(STATUS_LINE_SCRIPT_NAME);
    let script_path = script
        .to_str()
        .filter(|path| !path.contains(['"', '$', '%', '`', '!', '\r', '\n']))
        .ok_or("O caminho do QuotaDesk requer configuração manual.")?
        .replace('\\', "/");
    let mut original = Vec::new();
    let exists = match std::fs::File::open(&settings) {
        Ok(file) => {
            file.take(MAX_SETTINGS_BYTES + 1)
                .read_to_end(&mut original)
                .map_err(|_| "Não foi possível ler o settings.json do Claude Code.")?;
            if original.len() as u64 > MAX_SETTINGS_BYTES {
                return Err("O settings.json do Claude Code requer configuração manual.".into());
            }
            true
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => return Err("Não foi possível abrir o settings.json do Claude Code.".into()),
    };
    let document: Value = if exists {
        serde_json::from_slice(original.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&original))
            .map_err(|_| "O settings.json do Claude Code não pôde ser interpretado. Confira o guia de configuração manual.")?
    } else {
        serde_json::json!({})
    };
    let object = document
        .as_object()
        .ok_or("O settings.json do Claude Code precisa conter um objeto JSON.")?;
    if let Some(line) = object.get("statusLine") {
        let command = line
            .get("command")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let points_to_our_script =
            command
                .to_ascii_lowercase()
                .rfind(" -file ")
                .is_some_and(|index| {
                    let existing =
                        std::path::Path::new(command[index + 7..].trim().trim_matches('"'));
                    existing
                        .to_string_lossy()
                        .replace('\\', "/")
                        .eq_ignore_ascii_case(&script_path)
                        || std::fs::canonicalize(existing)
                            .ok()
                            .zip(std::fs::canonicalize(&script).ok())
                            .is_some_and(|(old, current)| old == current)
                });
        if line.get("type").and_then(Value::as_str) != Some("command") || !points_to_our_script {
            return Err("O Claude Code já tem outra linha de status. Ela foi preservada. Abra o guia para ajustar a configuração manualmente.".into());
        }
        install_status_line_script(data)
            .map_err(|_| "Não foi possível reparar o script da linha de status do QuotaDesk.")?;
        return Ok(());
    }

    std::fs::create_dir_all(profile)
        .map_err(|_| "Não foi possível criar a pasta do Claude Code.")?;
    install_status_line_script(data)
        .map_err(|_| "Não foi possível instalar o script da linha de status do QuotaDesk.")?;
    let entry = serde_json::json!({
        "type": "command",
        "command": format!("powershell.exe -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File \"{script_path}\""),
    });
    let mut temporary = tempfile::NamedTempFile::new_in(profile)
        .map_err(|_| "Não foi possível preparar a configuração do Claude Code.")?;
    let original_text = if exists {
        original.as_slice()
    } else {
        b"{\n}\n"
    };
    // Insert one member without re-serializing any existing settings, including hooks.
    let close = original_text
        .iter()
        .rposition(|&byte| byte == b'}')
        .ok_or("Objeto JSON incompleto.")?;
    let offset = original_text[..close]
        .iter()
        .rposition(|byte| !byte.is_ascii_whitespace())
        .ok_or("Objeto JSON vazio.")?
        + 1;
    let separator = if object.is_empty() { "" } else { "," };
    let newline = if original_text.windows(2).any(|bytes| bytes == b"\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let content = format!("{separator}{newline}  \"statusLine\": {entry}");
    temporary
        .write_all(&original_text[..offset])
        .and_then(|_| temporary.write_all(content.as_bytes()))
        .and_then(|_| temporary.write_all(&original_text[offset..]))
        .map_err(|_| "Não foi possível gravar a configuração do Claude Code.")?;
    let save_error =
        "O settings.json mudou durante a instalação ou não pôde ser salvo. Tente novamente.";
    if exists {
        check_settings_file()?;
        if std::fs::read(&settings).map_err(|_| save_error)? != original {
            return Err(save_error.into());
        }
        temporary.persist(&settings).map_err(|_| save_error)?;
    } else {
        temporary
            .persist_noclobber(&settings)
            .map_err(|_| save_error)?;
    }
    Ok(())
}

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
    let now = SystemTime::now();
    let status_line = DATA_DIR
        .get()
        .and_then(|dir| read_status_line(&dir.join(STATUS_LINE_CACHE_NAME), now));
    let mut snapshot = merge_sources(status_line, read_plan_history(), now);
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
        resets: None,
        checked_at: Some(sample_seconds),
        last_attempt_at: Some(now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64),
        source_updated_at: Some(sample_seconds),
        stale,
        error: None,
    }
}

fn unix_seconds(at: SystemTime) -> i64 {
    at.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64
}

/// Epoch seconds, epoch milliseconds or an RFC 3339 string, as Claude Code has sent `resets_at`.
fn epoch_value(value: &Value) -> Option<i64> {
    if let Some(number) = value.as_i64() {
        return Some(if number > 100_000_000_000 {
            number / 1000
        } else {
            number
        });
    }
    if let Some(number) = value.as_f64().filter(|number| number.is_finite()) {
        return Some(number as i64);
    }
    value
        .as_str()
        .and_then(|text| chrono_free_rfc3339(text.trim()))
}

/// Minimal RFC 3339 parser (`2026-12-02T20:21:00Z` / `+00:00` / fractional seconds), to avoid a date crate.
fn chrono_free_rfc3339(text: &str) -> Option<i64> {
    let (date, rest) = text.split_once('T')?;
    let mut parts = date.split('-');
    let (year, month, day): (i64, i64, i64) = (
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    );
    let (clock, offset) = if let Some(clock) = rest.strip_suffix('Z') {
        (clock, 0)
    } else {
        let at = rest.rfind(['+', '-'])?;
        let (clock, zone) = rest.split_at(at);
        let sign = if zone.starts_with('-') { -1 } else { 1 };
        let (hours, minutes) = zone[1..].split_once(':')?;
        (
            clock,
            sign * (hours.parse::<i64>().ok()? * 3600 + minutes.parse::<i64>().ok()? * 60),
        )
    };
    let mut time = clock.split(':');
    let hour: i64 = time.next()?.parse().ok()?;
    let minute: i64 = time.next()?.parse().ok()?;
    let second: f64 = time.next().unwrap_or("0").parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Days from the civil date (Howard Hinnant's algorithm).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hour * 3600 + minute * 60 + second as i64 - offset)
}

/// Reads the limits the statusLine script saved: exact percentages and reset times, as Claude Code sent them.
/// A window whose reset already passed is dropped, since it no longer describes current usage.
pub fn read_status_line(path: &std::path::Path, now: SystemTime) -> Option<QuotaSnapshot> {
    let metadata = path.metadata().ok()?;
    if metadata.len() > MAX_STATUS_LINE_BYTES {
        return None;
    }
    let document: Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    let limits = document.get("rate_limits")?.as_object()?;
    let captured = document
        .get("captured_at")
        .and_then(epoch_value)
        .or_else(|| metadata.modified().ok().map(unix_seconds))?;
    let now_seconds = unix_seconds(now);
    let mut windows = Vec::new();
    for (key, label) in [("five_hour", "5 horas"), ("seven_day", "Semanal")] {
        let Some(window) = limits.get(key) else {
            continue;
        };
        let Some(used) = window
            .get("used_percentage")
            .and_then(Value::as_f64)
            .filter(|used| used.is_finite())
        else {
            continue;
        };
        let resets_at = window
            .get("resets_at")
            .or_else(|| window.get("resetsAt"))
            .and_then(epoch_value);
        if resets_at.is_some_and(|reset| reset <= now_seconds) {
            continue;
        }
        windows.push(QuotaWindow {
            label: label.to_owned(),
            group: None,
            amount: None,
            used_percent: used.clamp(0.0, 100.0),
            resets_at,
        });
    }
    let stale = now_seconds - captured > STATUS_LINE_FRESH_FOR.as_secs() as i64;
    Some(QuotaSnapshot {
        error: windows.is_empty().then(|| {
            "Os limites do Claude Code já renovaram; aguardando a próxima resposta".to_owned()
        }),
        windows,
        resets: None,
        checked_at: Some(captured),
        last_attempt_at: Some(now_seconds),
        source_updated_at: Some(captured),
        stale,
    })
}

/// WinForms `ClaudeQuota.MergeSources`: the statusLine reading wins when it is at least as recent as the app's
/// history or still fresh; otherwise the history is shown, keeping any exact reset time the statusLine knows.
pub fn merge_sources(
    status_line: Option<QuotaSnapshot>,
    history: QuotaSnapshot,
    now: SystemTime,
) -> QuotaSnapshot {
    let Some(status_line) = status_line.filter(|snapshot| !snapshot.windows.is_empty()) else {
        return history;
    };
    let fresh = status_line
        .checked_at
        .is_some_and(|at| unix_seconds(now) - at < STATUS_LINE_FRESH_FOR.as_secs() as i64);
    if history.windows.is_empty() || status_line.checked_at >= history.checked_at || fresh {
        return status_line;
    }
    let mut history = history;
    let now_seconds = unix_seconds(now);
    for window in &mut history.windows {
        if let Some(reset) = status_line
            .windows
            .iter()
            .find(|exact| exact.label == window.label)
            .and_then(|exact| exact.resets_at)
            .filter(|reset| *reset > now_seconds)
        {
            window.resets_at = Some(reset);
        }
    }
    history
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

    fn temp_file(name: &str, contents: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("quotadesk-{name}-{}.json", std::process::id()));
        std::fs::write(&path, contents).expect("write fixture");
        path
    }

    #[test]
    fn status_line_gives_exact_percentages_and_resets_and_drops_renewed_windows() {
        let now = UNIX_EPOCH + Duration::from_secs(2_000_000_000);
        let path = temp_file(
            "status-line",
            r#"{"captured_at":"2033-05-18T03:30:00Z","rate_limits":{"five_hour":{"used_percentage":42.5,"resets_at":2000010000},"seven_day":{"used_percentage":18,"resets_at":1999999000}}}"#,
        );
        let snapshot = read_status_line(&path, now).expect("status line");
        assert_eq!(
            snapshot.windows.len(),
            1,
            "the weekly window already renewed"
        );
        assert_eq!(snapshot.windows[0].label, "5 horas");
        assert_eq!(snapshot.windows[0].resets_at, Some(2_000_010_000));
        assert_eq!(snapshot.checked_at, Some(1_999_999_800));
        assert!(!snapshot.stale);
        std::fs::remove_file(path).expect("remove fixture");
    }

    #[test]
    fn rfc3339_and_millisecond_epochs_parse_to_seconds() {
        assert_eq!(
            chrono_free_rfc3339("2033-05-18T03:33:20Z"),
            Some(2_000_000_000)
        );
        assert_eq!(
            chrono_free_rfc3339("2033-05-18T00:33:20-03:00"),
            Some(2_000_000_000)
        );
        assert_eq!(
            chrono_free_rfc3339("2033-05-18T03:33:20.123+00:00"),
            Some(2_000_000_000)
        );
        assert_eq!(
            epoch_value(&json!(2_000_000_000_000_i64)),
            Some(2_000_000_000)
        );
        assert_eq!(chrono_free_rfc3339("not a date"), None);
    }

    #[test]
    fn merge_prefers_a_recent_status_line_and_keeps_its_exact_resets_otherwise() {
        let now = UNIX_EPOCH + Duration::from_secs(2_000_000_000);
        let window = |label: &str, used: f64, reset: Option<i64>| QuotaWindow {
            label: label.into(),
            group: None,
            amount: None,
            used_percent: used,
            resets_at: reset,
        };
        let snapshot = |windows, at: i64| QuotaSnapshot {
            windows,
            checked_at: Some(at),
            ..QuotaSnapshot::default()
        };
        let history = snapshot(
            vec![window("5 horas", 10.0, None), window("Semanal", 30.0, None)],
            1_999_999_000,
        );
        let fresh = snapshot(
            vec![window("5 horas", 12.0, Some(2_000_005_000))],
            1_999_999_500,
        );
        assert_eq!(
            merge_sources(Some(fresh), history.clone(), now).windows[0].used_percent,
            12.0
        );
        let old = snapshot(
            vec![window("5 horas", 5.0, Some(2_000_005_000))],
            1_999_990_000,
        );
        let merged = merge_sources(Some(old), history.clone(), now);
        assert_eq!(
            merged.windows[0].used_percent, 10.0,
            "the newer history wins over an old statusLine"
        );
        assert_eq!(
            merged.windows[0].resets_at,
            Some(2_000_005_000),
            "but keeps the exact reset"
        );
        assert_eq!(merge_sources(None, history.clone(), now).windows.len(), 2);
    }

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
#[cfg(windows)]
#[test]
fn setup_preserves_hooks_and_does_not_replace_custom_status_line() {
    let profile = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let settings = profile.path().join("settings.json");
    std::fs::write(
        &settings,
        br#"{"hooks":{"SessionStart":[]},"language":"pt-BR"}"#,
    )
    .unwrap();
    configure_status_line(profile.path(), data.path()).unwrap();
    let configured = std::fs::read(&settings).unwrap();
    let document: Value = serde_json::from_slice(&configured).unwrap();
    assert_eq!(
        document.pointer("/hooks/SessionStart"),
        Some(&serde_json::json!([]))
    );
    assert_eq!(document["language"], "pt-BR");
    assert_eq!(document["statusLine"]["type"], "command");
    assert!(data.path().join(STATUS_LINE_SCRIPT_NAME).is_file());
    configure_status_line(profile.path(), data.path()).unwrap();
    assert_eq!(std::fs::read(&settings).unwrap(), configured);

    let custom = br#"{"statusLine":{"type":"command","command":"custom-status-line"}}"#;
    std::fs::write(&settings, custom).unwrap();
    assert!(configure_status_line(profile.path(), data.path()).is_err());
    assert_eq!(std::fs::read(&settings).unwrap(), custom);
}
