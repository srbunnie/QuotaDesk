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
/// Windows runs it with PowerShell; macOS with `sh`, reading JSON through the bundled `plutil`.
#[cfg(windows)]
pub const STATUS_LINE_SCRIPT: &str = include_str!("../../claude-statusline.ps1");
#[cfg(windows)]
pub const STATUS_LINE_SCRIPT_NAME: &str = "claude-statusline.ps1";
#[cfg(not(windows))]
pub const STATUS_LINE_SCRIPT: &str = include_str!("../../claude-statusline.sh");
#[cfg(not(windows))]
pub const STATUS_LINE_SCRIPT_NAME: &str = "claude-statusline.sh";
const STATUS_LINE_CACHE_NAME: &str = "claude-limits.json";
const T3_SOURCE_SETTING: &str = "claude-use-t3-cache";
const MAX_T3_CACHE_BYTES: u64 = 1024 * 1024;

static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

#[tauri::command]
pub fn claude_t3_source_enabled() -> bool {
    DATA_DIR
        .get()
        .is_some_and(|dir| dir.join(T3_SOURCE_SETTING).is_file())
}

#[tauri::command]
pub fn set_claude_t3_source(enabled: bool) -> Result<(), String> {
    let dir = DATA_DIR
        .get()
        .ok_or("O perfil local do QuotaDesk não está disponível.")?;
    let setting = dir.join(T3_SOURCE_SETTING);
    if enabled {
        if read_t3_quota(SystemTime::now()).is_none() {
            return Err("O cache do perfil padrão do T3 Code ainda não tem cotas do Claude. Confira Uso › Limites no T3 Code.".into());
        }
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&setting)
            .map(|_| ())
            .or_else(|error| {
                if error.kind() == std::io::ErrorKind::AlreadyExists && setting.is_file() {
                    Ok(())
                } else {
                    Err(error)
                }
            })
            .map_err(|_| "Não foi possível ativar a leitura do T3 Code.".to_owned())
    } else {
        std::fs::remove_file(setting)
            .or_else(|error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    Ok(())
                } else {
                    Err(error)
                }
            })
            .map_err(|_| "Não foi possível desativar a leitura do T3 Code.".to_owned())
    }
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct T3ClaudeCache {
    usage_limits: T3ClaudeLimits,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct T3ClaudeLimits {
    checked_at: String,
    windows: Vec<T3ClaudeWindow>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct T3ClaudeWindow {
    kind: String,
    used_percent: f64,
    resets_at: Option<String>,
}

fn read_t3_quota(now: SystemTime) -> Option<QuotaSnapshot> {
    use std::io::Read;
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())?;
    let path = home.join(".t3/caches/claudeAgent.json");
    if !std::fs::symlink_metadata(&path).ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(MAX_T3_CACHE_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_T3_CACHE_BYTES {
        return None;
    }
    parse_t3_quota(&bytes, now)
}

fn parse_t3_quota(bytes: &[u8], now: SystemTime) -> Option<QuotaSnapshot> {
    use time::{OffsetDateTime, format_description::well_known::Rfc3339};
    // Deserialize only the limits. Ignore sign-in metadata and all other provider fields.
    let limits = serde_json::from_slice::<T3ClaudeCache>(bytes)
        .ok()?
        .usage_limits;
    let now = unix_seconds(now);
    let captured = OffsetDateTime::parse(&limits.checked_at, &Rfc3339)
        .ok()?
        .unix_timestamp();
    if captured <= 0 || captured > now.saturating_add(60) {
        return None;
    }
    let mut windows = Vec::new();
    for (kind, label) in [("session", "5 horas"), ("weekly", "Semanal")] {
        let mut matching = limits.windows.iter().filter(|window| window.kind == kind);
        let Some(window) = matching.next() else {
            continue;
        };
        if matching.next().is_some() || !(0.0..=100.0).contains(&window.used_percent) {
            continue;
        }
        let resets_at = match &window.resets_at {
            Some(value) => {
                let Ok(reset) = OffsetDateTime::parse(value, &Rfc3339) else {
                    continue;
                };
                Some(reset.unix_timestamp())
            }
            None => None,
        };
        if resets_at.is_some_and(|reset| reset <= now) {
            continue;
        }
        windows.push(QuotaWindow {
            label: label.into(),
            group: None,
            amount: None,
            used_percent: window.used_percent,
            resets_at,
        });
    }
    if windows.is_empty() {
        return None;
    }
    Some(QuotaSnapshot {
        windows,
        checked_at: Some(captured),
        source_updated_at: Some(captured),
        last_attempt_at: Some(now),
        stale: now - captured >= STATUS_LINE_FRESH_FOR.as_secs() as i64,
        ..QuotaSnapshot::default()
    })
}

/// Profile folder where the statusLine script writes `claude-limits.json`; set once at startup.
pub fn set_data_dir(path: PathBuf) {
    let _ = DATA_DIR.set(path);
}

/// Keeps an up-to-date copy of the statusLine script in the profile folder, rewriting it only when its content
/// changed. Windows PowerShell 5.1 needs UTF-8 with BOM and CRLF; `sh` needs LF and the executable bit.
/// Other systems get no script: the `sh` version depends on macOS's `plutil`.
pub fn install_status_line_script(data_dir: &std::path::Path) -> std::io::Result<PathBuf> {
    if !cfg!(any(windows, target_os = "macos")) {
        return Err(std::io::ErrorKind::Unsupported.into());
    }
    let path = data_dir.join(STATUS_LINE_SCRIPT_NAME);
    let bytes = status_line_script_bytes(STATUS_LINE_SCRIPT, cfg!(windows));
    if std::fs::read(&path).ok().as_deref() != Some(bytes.as_slice()) {
        std::fs::write(&path, &bytes)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path)?.permissions().mode();
        if mode & 0o777 != 0o755 {
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
        }
    }
    Ok(path)
}

#[tauri::command]
pub fn configure_claude_status_line() -> Result<String, String> {
    #[cfg(not(any(windows, target_os = "macos")))]
    return Err(
        "A configuração automática da linha de status está disponível no Windows e no macOS."
            .into(),
    );

    #[cfg(any(windows, target_os = "macos"))]
    {
        let profile = std::env::var_os("CLAUDE_CONFIG_DIR")
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
                    .map(|home| PathBuf::from(home).join(".claude"))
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

/// True for Windows junctions and other reparse points; on Unix a symlink is already caught by `is_file`.
#[cfg(any(windows, target_os = "macos"))]
fn is_reparse_point(metadata: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        let _ = metadata;
        false
    }
}

/// Whether an existing statusLine command already runs the QuotaDesk script, so it is safe to repair.
/// Windows: `... -File "<script>"`. macOS: `[/bin/]sh "<script>"` or the bare quoted path, where `$HOME` / `~`
/// at the start is expanded as the shell would.
#[cfg(any(not(windows), test))]
fn unix_command_targets_script(
    command: &str,
    script: &std::path::Path,
    home: Option<&std::path::Path>,
) -> bool {
    let command = command.trim();
    let target = ["/bin/sh ", "sh "]
        .iter()
        .find_map(|prefix| command.strip_prefix(prefix))
        .unwrap_or(command)
        .trim()
        .trim_matches('"');
    let expanded = ["$HOME/", "${HOME}/", "~/"]
        .iter()
        .find_map(|prefix| target.strip_prefix(prefix))
        .and_then(|rest| home.map(|home| home.join(rest)))
        .unwrap_or_else(|| PathBuf::from(target));
    expanded == script
        || std::fs::canonicalize(&expanded)
            .ok()
            .zip(std::fs::canonicalize(script).ok())
            .is_some_and(|(old, current)| old == current)
}

#[cfg(any(windows, target_os = "macos"))]
fn configure_status_line(profile: &std::path::Path, data: &std::path::Path) -> Result<(), String> {
    use std::io::{Read, Write};
    const MAX_SETTINGS_BYTES: u64 = 1024 * 1024;
    let settings = profile.join("settings.json");
    let check_settings_file = || match std::fs::symlink_metadata(&settings) {
        Ok(metadata)
            if !metadata.is_file()
                || is_reparse_point(&metadata)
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
        // Inside the double quotes of the command a backslash would be an escape for `sh`.
        .filter(|path| cfg!(windows) || !path.contains('\\'))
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
        #[cfg(windows)]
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
        #[cfg(not(windows))]
        let points_to_our_script = unix_command_targets_script(
            command,
            &script,
            std::env::var_os("HOME").map(PathBuf::from).as_deref(),
        );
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
    let command = if cfg!(windows) {
        format!(
            "powershell.exe -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File \"{script_path}\""
        )
    } else {
        format!("/bin/sh \"{script_path}\"")
    };
    let entry = serde_json::json!({ "type": "command", "command": command });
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
        // The temporary file is created private (0600); keep the mode the user's settings.json had.
        #[cfg(unix)]
        {
            if let Ok(metadata) = std::fs::metadata(&settings) {
                let _ = temporary.as_file().set_permissions(metadata.permissions());
            }
        }
        temporary.persist(&settings).map_err(|_| save_error)?;
    } else {
        temporary
            .persist_noclobber(&settings)
            .map_err(|_| save_error)?;
    }
    Ok(())
}

fn status_line_script_bytes(script: &str, windows: bool) -> Vec<u8> {
    let body = script.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    if !windows {
        return body.into_bytes();
    }
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(body.replace('\n', "\r\n").as_bytes());
    bytes
}

pub fn cached_plan_history(force: bool) -> QuotaSnapshot {
    if claude_t3_source_enabled() {
        return read_t3_quota(SystemTime::now()).unwrap_or_else(|| {
            unavailable(
                "Aguardando cotas do perfil padrão do T3 Code. Confira Uso › Limites no T3 Code.",
            )
        });
    }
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
    #[cfg(target_os = "macos")]
    candidates.extend(macos_history_candidate(std::env::var_os("HOME")));
    candidates
        .into_iter()
        .filter(|path| path.is_file())
        .max_by_key(|path| {
            path.metadata()
                .and_then(|metadata| metadata.modified())
                .ok()
        })
}

/// The Claude desktop app keeps its Electron profile under Application Support on macOS.
#[cfg(any(target_os = "macos", test))]
fn macos_history_path(home: &std::path::Path) -> PathBuf {
    home.join("Library/Application Support/Claude/plan-usage-history.json")
}

/// Ignores a missing, empty or relative HOME so the read never depends on the working directory.
#[cfg(any(target_os = "macos", test))]
fn macos_history_candidate(home: Option<std::ffi::OsString>) -> Option<PathBuf> {
    let home = PathBuf::from(home?);
    home.is_absolute().then(|| macos_history_path(&home))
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

    #[test]
    fn t3_limits_use_original_timestamp_and_skip_expired_or_scoped_windows() {
        let now = UNIX_EPOCH + Duration::from_secs(1_893_456_000);
        let mut sample = json!({
            "auth": {"unrelated": true},
            "usageLimits": {
                "checkedAt": "2029-12-31T23:59:00.000Z",
                "windows": [
                    {"kind":"session", "usedPercent":100, "resetsAt":"2029-12-31T23:00:00Z"},
                    {"kind":"weekly", "usedPercent":0, "resetsAt":"2030-01-03T00:00:00Z"},
                    {"kind":"weekly_scoped", "usedPercent":99}
                ]
            }
        });
        let snapshot = parse_t3_quota(&serde_json::to_vec(&sample).unwrap(), now).unwrap();
        assert_eq!(snapshot.checked_at, Some(1_893_455_940));
        assert!(!snapshot.stale);
        assert_eq!(snapshot.windows.len(), 1);
        assert_eq!(snapshot.windows[0].label, "Semanal");
        assert_eq!(snapshot.windows[0].used_percent, 0.0);
        sample["usageLimits"]["checkedAt"] = json!("2029-12-31T22:00:00Z");
        assert!(
            parse_t3_quota(&serde_json::to_vec(&sample).unwrap(), now)
                .unwrap()
                .stale
        );
        sample["usageLimits"]["windows"][1]["usedPercent"] = json!(120);
        assert!(parse_t3_quota(&serde_json::to_vec(&sample).unwrap(), now).is_none());
    }

    #[test]
    fn macos_history_lives_in_the_claude_app_profile() {
        assert_eq!(
            macos_history_path(std::path::Path::new("/tmp/qd-home")),
            PathBuf::from(
                "/tmp/qd-home/Library/Application Support/Claude/plan-usage-history.json"
            )
        );
    }

    #[test]
    fn macos_history_candidate_needs_an_absolute_home() {
        let home = std::env::temp_dir();
        assert_eq!(
            macos_history_candidate(Some(home.clone().into_os_string())),
            Some(macos_history_path(&home))
        );
        assert_eq!(macos_history_candidate(None), None);
        assert_eq!(macos_history_candidate(Some("".into())), None);
        assert_eq!(macos_history_candidate(Some("relative/home".into())), None);
    }

    #[test]
    fn status_line_script_uses_each_shells_line_endings() {
        let windows = status_line_script_bytes("\u{feff}a\r\nb\n", true);
        assert_eq!(windows, b"\xEF\xBB\xBFa\r\nb\r\n");
        let unix = status_line_script_bytes("#!/bin/sh\r\necho ok\n", false);
        assert_eq!(unix, b"#!/bin/sh\necho ok\n");
    }

    #[test]
    fn unix_status_line_command_is_matched_only_when_it_runs_our_script() {
        let home = std::path::Path::new("/Users/ana");
        let script = home
            .join("Library/Application Support/com.quotadesk.opensource.dev/claude-statusline.sh");
        let ours = |command: &str| unix_command_targets_script(command, &script, Some(home));
        assert!(ours(&format!("/bin/sh \"{}\"", script.display())));
        assert!(ours(&format!("\"{}\"", script.display())));
        assert!(ours(
            "/bin/sh \"$HOME/Library/Application Support/com.quotadesk.opensource.dev/claude-statusline.sh\""
        ));
        assert!(ours(
            "sh \"~/Library/Application Support/com.quotadesk.opensource.dev/claude-statusline.sh\""
        ));
        assert!(!ours("/bin/sh \"$HOME/.claude/my-statusline.sh\""));
        assert!(!ours("~/bin/ccusage statusline"));
        assert!(!ours(""));
        assert!(!unix_command_targets_script("$HOME/x.sh", &script, None));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn installs_an_executable_sh_status_line_on_macos() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("quotadesk-statusline-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = install_status_line_script(&dir).unwrap();
        assert_eq!(path.file_name().unwrap(), "claude-statusline.sh");
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.starts_with(b"#!/bin/sh\n"));
        assert!(!bytes.contains(&b'\r'));
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o755
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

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
#[cfg(any(windows, target_os = "macos"))]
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
    // The button points at the script of the running OS: `.ps1` on Windows, `.sh` on macOS.
    let command = document["statusLine"]["command"].as_str().unwrap();
    assert!(command.contains(STATUS_LINE_SCRIPT_NAME));
    assert_eq!(command.starts_with("powershell.exe "), cfg!(windows));
    assert_eq!(command.starts_with("/bin/sh \""), !cfg!(windows));
    assert!(data.path().join(STATUS_LINE_SCRIPT_NAME).is_file());
    configure_status_line(profile.path(), data.path()).unwrap();
    assert_eq!(std::fs::read(&settings).unwrap(), configured);

    let custom = br#"{"statusLine":{"type":"command","command":"custom-status-line"}}"#;
    std::fs::write(&settings, custom).unwrap();
    assert!(configure_status_line(profile.path(), data.path()).is_err());
    assert_eq!(std::fs::read(&settings).unwrap(), custom);
}
