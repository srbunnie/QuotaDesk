use crate::codex::{QuotaSnapshot, QuotaWindow, used_share};
use crate::quota_export::RENEWAL_LAG;
use quotadesk_quota_reader::Source;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    io::Write,
    path::PathBuf,
    sync::{
        Mutex, MutexGuard, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const STALE_AFTER: Duration = Duration::from_secs(40 * 60);
const MAX_HISTORY_BYTES: u64 = 16 * 1024 * 1024;
const CACHE_FOR: Duration = Duration::from_secs(45);
const RENEWED_LIMITS: &str =
    "Os limites do Claude Code já renovaram; aguardando a próxima resposta";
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
const RENEWALS_NAME: &str = "claude-renewals.json";
const WINDOW_LABELS: [&str; 2] = ["5 horas", "Semanal"];
const T3_SOURCE_SETTING: &str = "claude-use-t3-cache";
const MAX_T3_CACHE_BYTES: u64 = 1024 * 1024;

static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();
/// What the database said, at startup, about the last change of account.
static SINCE_AT_START: OnceLock<Option<i64>> = OnceLock::new();

#[tauri::command]
pub fn claude_t3_source_enabled() -> bool {
    DATA_DIR
        .get()
        .is_some_and(|dir| dir.join(T3_SOURCE_SETTING).is_file())
}

#[tauri::command]
pub fn set_claude_t3_source(
    enabled: bool,
    db: tauri::State<'_, crate::connections::LocalDatabase>,
    export: tauri::State<'_, std::sync::Arc<crate::quota_export::QuotaExport>>,
) -> Result<(), String> {
    let dir = DATA_DIR
        .get()
        .ok_or("O perfil local do QuotaDesk não está disponível.")?;
    let setting = dir.join(T3_SOURCE_SETTING);
    if enabled && read_t3_quota(SystemTime::now()).is_none() {
        return Err("O cache do perfil padrão do T3 Code ainda não tem cotas do Claude. Confira Uso › Limites no T3 Code.".into());
    }
    // The number that agents have may be of the source that is being left.
    let _changing = export.connection_changed(&db, quotadesk_quota_reader::Provider::Claude);
    // Held while the setting changes: a reading sees one source from beginning to end.
    let mut cache = PLAN_CACHE.lock();
    if enabled {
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
            .map_err(|_| "Não foi possível ativar a leitura do T3 Code.".to_owned())?;
    } else {
        std::fs::remove_file(setting)
            .or_else(|error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    Ok(())
                } else {
                    Err(error)
                }
            })
            .map_err(|_| "Não foi possível desativar a leitura do T3 Code.".to_owned())?;
    }
    ACCOUNT_CHANGES.fetch_add(1, Ordering::AcqRel);
    *cache = None;
    Ok(())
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
        let used_percent = used_share(window.used_percent);
        let Some(used_percent) = used_percent.filter(|_| matching.next().is_none()) else {
            continue;
        };
        let resets_at = match &window.resets_at {
            Some(value) => {
                let Ok(reset) = OffsetDateTime::parse(value, &Rfc3339) else {
                    continue;
                };
                Some(reset.unix_timestamp())
            }
            None => None,
        };
        windows.push(QuotaWindow {
            label: label.into(),
            group: None,
            amount: None,
            used_percent,
            resets_at,
        });
    }
    if windows.is_empty() {
        return None;
    }
    Some(QuotaSnapshot {
        windows,
        claude_source: Some(Source::ClaudeT3Cache),
        checked_at: Some(captured),
        source_updated_at: Some(captured),
        last_attempt_at: Some(now),
        stale: now - captured >= STATUS_LINE_FRESH_FOR.as_secs() as i64,
        ..QuotaSnapshot::default()
    })
}

/// Profile folder where the statusLine script writes `claude-limits.json`; set once at startup.
/// `since` is the last change of account, as in `account_changed`.
pub fn set_data_dir(path: PathBuf, since: Option<i64>) {
    let _ = SINCE_AT_START.set(since);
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
        Ok("Linha de status configurada. Abra uma nova sessão do Claude Code no terminal, envie uma mensagem e verifique de novo.".into())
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

/// An old number of the desktop app needs no Claude Code, but one that is already here and too
/// old can be updated.
fn ask_for_setup(snapshot: &mut QuotaSnapshot, setup: Option<crate::claude_usage::Setup>) {
    let useful = snapshot.windows.is_empty()
        || (snapshot.stale && setup == Some(crate::claude_usage::Setup::Update));
    if let Some(setup) = setup.filter(|_| useful) {
        snapshot.setup = Some(setup);
        snapshot.error = Some(setup.message().to_owned());
    }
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

/// The sources are files of up to 16 MiB: reading them never blocks the async workers.
pub async fn plan_history(force: bool) -> QuotaSnapshot {
    let before = account_changes();
    let official = if let Some(directory) = DATA_DIR.get() {
        crate::claude_usage::read(directory, force).await
    } else {
        None
    };
    // Before the files are read: they do not have the renewals that this one tells.
    let official = official.map(|official| {
        with_renewals(|known| known.current(official, unix_seconds(SystemTime::now())))
    });
    let mut local = tauri::async_runtime::spawn_blocking(move || cached_plan_history(force))
        .await
        .unwrap_or_else(|_| unavailable("Não foi possível ler as cotas locais do Claude"));
    if before != account_changes() {
        return unavailable("A conta do Claude mudou durante a consulta");
    }
    if let Some(official) = official {
        local = preferred(local, official, SystemTime::now());
    }
    ask_for_setup(&mut local, crate::claude_usage::setup());
    if crate::claude_usage::suspended() {
        local.notice = Some(crate::claude_usage::SAFETY_NOTICE.into());
    }
    local
}

static PLAN_CACHE: PlanCache = PlanCache::new();
static KNOWN_RENEWALS: Mutex<Option<KnownRenewals>> = Mutex::new(None);
static ACCOUNT_CHANGES: AtomicU64 = AtomicU64::new(0);
static PLAN_READINGS: AtomicU64 = AtomicU64::new(0);
/// The T3 Code file is small: kept only so that one answer is made of the same reading.
const T3_CACHE_FOR: Duration = Duration::from_secs(5);

/// How many times the account behind the local files may have changed.
pub fn account_changes() -> u64 {
    ACCOUNT_CHANGES.load(Ordering::Acquire)
}

/// Changes whenever what `plan_history` would answer from here may have changed.
pub fn version() -> (u64, u64) {
    (account_changes(), PLAN_READINGS.load(Ordering::Acquire))
}

/// The connection was turned on or off, or removed: the login may be another one by now. The
/// local files may still have numbers of the previous one, so what was measured until `since`,
/// which the database keeps, is only shown as old.
pub fn account_changed(since: Option<i64>) {
    crate::claude_usage::forget();
    let mut cache = PLAN_CACHE.lock();
    ACCOUNT_CHANGES.fetch_add(1, Ordering::AcqRel);
    *cache = None;
    with_renewals(|known| {
        if let Some(since) = since {
            *known = Renewals::starting_at(since);
        }
    });
}

#[derive(Clone, Copy, PartialEq)]
enum PlanSource {
    Local,
    T3Code,
}

struct PlanReading {
    at: SystemTime,
    source: PlanSource,
    /// The renewals known when it was asked for.
    renewed: Vec<(&'static str, i64)>,
    snapshot: QuotaSnapshot,
}

/// The last reading of the plan limits, and where it came from.
struct PlanCache(Mutex<Option<PlanReading>>);

impl PlanCache {
    const fn new() -> Self {
        Self(Mutex::new(None))
    }

    fn lock(&self) -> MutexGuard<'_, Option<PlanReading>> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The source is asked with the cache locked: chosen before that, it could be another one
    /// by the time the reading is kept. `renewed` lists the renewals known now: a reading made
    /// without one of them may have an old percentage, whatever its date. `read` gets the last
    /// reading of the same source.
    fn read(
        &self,
        force: bool,
        source: impl FnOnce() -> PlanSource,
        renewed: impl FnOnce() -> Vec<(&'static str, i64)>,
        read: impl FnOnce(PlanSource, Option<QuotaSnapshot>) -> QuotaSnapshot,
    ) -> QuotaSnapshot {
        let mut cache = self.lock();
        let (source, renewed) = (source(), renewed());
        let last = cache.take().filter(|last| last.source == source);
        let keep_for = match source {
            PlanSource::Local => CACHE_FOR,
            PlanSource::T3Code => T3_CACHE_FOR,
        };
        let last = match last {
            Some(last)
                if !force
                    && last.at.elapsed().is_ok_and(|age| age < keep_for)
                    && last.renewed == renewed =>
            {
                return cache.insert(last).snapshot.clone();
            }
            last => last.map(|last| last.snapshot),
        };
        let snapshot = read(source, last);
        PLAN_READINGS.fetch_add(1, Ordering::AcqRel);
        *cache = Some(PlanReading {
            at: SystemTime::now(),
            source,
            renewed,
            snapshot: snapshot.clone(),
        });
        snapshot
    }
}

pub fn cached_plan_history(force: bool) -> QuotaSnapshot {
    let source = || {
        if claude_t3_source_enabled() {
            PlanSource::T3Code
        } else {
            PlanSource::Local
        }
    };
    let renewed = || with_renewals(|known| known.observe(&[], unix_seconds(SystemTime::now())));
    PLAN_CACHE.read(force, source, renewed, |source, previous| {
        let now = SystemTime::now();
        let status_line = DATA_DIR
            .get()
            .and_then(|dir| read_status_line(&dir.join(STATUS_LINE_CACHE_NAME), now));
        with_renewals(|known| {
            let t3 = (source == PlanSource::T3Code)
                .then(|| read_t3_quota(now))
                .flatten()
                .map(|t3| known.current(t3, unix_seconds(now)));
            let local = read_sources(status_line, read_plan_history, previous, known, now);
            match t3 {
                Some(t3) => preferred(local, t3, now),
                None => local,
            }
        })
    })
}

fn preferred(
    current: QuotaSnapshot,
    mut candidate: QuotaSnapshot,
    now: SystemTime,
) -> QuotaSnapshot {
    candidate.stale = !valid(&candidate, now);
    if better(&candidate, &current, now) {
        candidate
    } else {
        current
    }
}

/// Recent enough for agents.
fn valid(snapshot: &QuotaSnapshot, now: SystemTime) -> bool {
    !snapshot.stale
        && snapshot.checked_at.is_some_and(|at| {
            unix_seconds(now).saturating_sub(at) < quotadesk_quota_reader::CLAUDE_TTL_SECONDS
        })
}

/// Which of two readings to show: one of them, never a mix, because nothing says that both are
/// of the same account. The more trusted source wins while its reading is valid.
fn better(candidate: &QuotaSnapshot, current: &QuotaSnapshot, now: SystemTime) -> bool {
    let rank = |snapshot: &QuotaSnapshot| {
        let trusted = valid(snapshot, now).then(|| trust(snapshot.claude_source));
        (trusted, snapshot.checked_at)
    };
    !candidate.windows.is_empty()
        && (current.windows.is_empty() || rank(candidate) >= rank(current))
}

/// The official answer and the file of T3 Code say when they were measured. The status line of
/// an idle session repeats its last number, maybe of hours ago, as if it were of now. The desktop
/// app may have another login, and never tells a renewal.
fn trust(source: Option<Source>) -> u8 {
    match source {
        Some(Source::ClaudeUsage) => 3,
        Some(Source::ClaudeT3Cache) => 2,
        Some(Source::ClaudeStatusLine) => 1,
        _ => 0,
    }
}

/// Renewals seen so far, by window. A later sample may bring only the other window, and the app
/// may restart in between: neither makes a percentage from before the renewal current again.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
struct Renewals {
    next: BTreeMap<String, i64>,
    passed: BTreeMap<String, i64>,
    /// When the account these belong to was last turned on or off. The database decides; here it
    /// tells whether the file is of the same account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    since: Option<i64>,
}

impl Renewals {
    /// What was known about renewals belongs to the previous account.
    fn starting_at(since: i64) -> Self {
        Self {
            since: Some(since),
            ..Self::default()
        }
    }

    /// A window the account has, by a renewal still ahead, which the reading did not bring.
    fn missing_from(&self, shown: &QuotaSnapshot, now: i64) -> Option<&'static str> {
        WINDOW_LABELS.into_iter().find(|label| {
            self.next.get(*label).is_some_and(|reset| *reset > now)
                && shown.windows.iter().all(|window| window.label != *label)
        })
    }

    /// A reading without what was measured before a renewal, its own or one told by another
    /// source.
    fn current(&mut self, snapshot: QuotaSnapshot, now: i64) -> QuotaSnapshot {
        let renewed = if measured_before(&snapshot, self.since) {
            // What it tells is about the previous account.
            self.observe(&[], now)
        } else {
            self.observe(&snapshot.windows, now)
        };
        let mut snapshot = old_if_before(snapshot, self.since);
        drop_renewed(&mut snapshot, &renewed, now);
        snapshot
    }

    /// Learns the renewals that a reading tells, and lists the ones that have already passed.
    fn observe(&mut self, windows: &[QuotaWindow], now: i64) -> Vec<(&'static str, i64)> {
        let mut known = Vec::new();
        for label in WINDOW_LABELS {
            let mut passed = self.passed.get(label).copied();
            if let Some(reset) = self.next.get(label).copied().filter(|reset| *reset <= now) {
                self.next.remove(label);
                passed = passed.max(Some(reset));
            }
            let window = windows.iter().find(|window| window.label == label);
            match window.and_then(|window| window.resets_at) {
                Some(reset) if reset <= now => passed = passed.max(Some(reset)),
                // Each source rounds the same date in its own way: only another one is saved.
                Some(reset)
                    if self
                        .next
                        .get(label)
                        .is_none_or(|next| next.abs_diff(reset) > 60) =>
                {
                    self.next.insert(label.to_owned(), reset);
                }
                _ => {}
            }
            // A date ahead of the clock says that the clock was set back.
            if let Some(reset) = passed.filter(|reset| *reset <= now) {
                self.passed.insert(label.to_owned(), reset);
                known.push((label, reset));
            }
        }
        known
    }

    fn load(path: &std::path::Path, since: Option<i64>, now: i64) -> Self {
        let saved = match std::fs::read(path) {
            Ok(text) => serde_json::from_slice::<Self>(&text).ok(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some(Self::default()),
            Err(_) => None,
        };
        match saved {
            Some(saved) if saved.since >= since => saved,
            // Of the previous account: the last change did not get to the file.
            Some(_) => Self {
                since,
                ..Self::default()
            },
            // It had something that can no longer be read: any number measured until now may be
            // from before a renewal.
            None => Self::starting_at(now),
        }
    }

    fn save(&self, path: &std::path::Path) -> std::io::Result<()> {
        let folder = path.parent().unwrap_or(std::path::Path::new("."));
        let mut temporary = tempfile::NamedTempFile::new_in(folder)?;
        temporary.write_all(&serde_json::to_vec(self)?)?;
        temporary.as_file().sync_all()?;
        temporary.persist(path)?;
        Ok(())
    }
}

struct KnownRenewals {
    now: Renewals,
    /// What the file has. While it differs, each reading tries to save again.
    saved: Option<Renewals>,
}

impl KnownRenewals {
    fn open(path: Option<&std::path::Path>, since: Option<i64>, now: i64) -> Self {
        let loaded = path.map_or_else(Renewals::default, |path| Renewals::load(path, since, now));
        Self {
            saved: None,
            now: loaded,
        }
    }

    fn change<T>(
        &mut self,
        path: Option<&std::path::Path>,
        change: impl FnOnce(&mut Renewals) -> T,
    ) -> T {
        let result = change(&mut self.now);
        if self.saved.as_ref() != Some(&self.now)
            && path.is_some_and(|path| self.now.save(path).is_ok())
        {
            self.saved = Some(self.now.clone());
        }
        result
    }
}

/// Changes are saved: a restart must not make an old percentage current again.
fn with_renewals<T>(change: impl FnOnce(&mut Renewals) -> T) -> T {
    let path = DATA_DIR.get().map(|folder| folder.join(RENEWALS_NAME));
    let mut known = KNOWN_RENEWALS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    known
        .get_or_insert_with(|| {
            let since = SINCE_AT_START.get().copied().flatten();
            KnownRenewals::open(path.as_deref(), since, unix_seconds(SystemTime::now()))
        })
        .change(path.as_deref(), change)
}

fn measured_before(snapshot: &QuotaSnapshot, since: Option<i64>) -> bool {
    since.is_some_and(|since| snapshot.checked_at.is_some_and(|at| at <= since))
}

/// The files do not say whose numbers they are: those from before the account was changed here
/// may be of the previous one.
fn old_if_before(mut snapshot: QuotaSnapshot, since: Option<i64>) -> QuotaSnapshot {
    if measured_before(&snapshot, since) && !snapshot.windows.is_empty() {
        snapshot.stale = true;
        snapshot.notice = Some(
            "Medida antes da última mudança nesta conta. Use o Claude para atualizar".to_owned(),
        );
    }
    snapshot
}

fn read_sources(
    status_line: Option<QuotaSnapshot>,
    history: impl FnOnce(&[(&str, i64)]) -> QuotaSnapshot,
    previous: Option<QuotaSnapshot>,
    known: &mut Renewals,
    now: SystemTime,
) -> QuotaSnapshot {
    let since = known.since;
    let (old_line, line) = match status_line {
        Some(line) if measured_before(&line, since) => (Some(line), None),
        line => (None, line),
    };
    let told = line.as_ref().map_or(&[][..], |line| &line.windows);
    let renewed = known.observe(told, unix_seconds(now));
    let history = history(&renewed);
    // An old line steps back only when the history has something to show after the change.
    let line = line.or_else(|| {
        old_line.filter(|_| history.windows.is_empty() || measured_before(&history, since))
    });
    let mut shown = resolve_sources(line, history, previous, &renewed, now);
    if !shown.stale
        && !shown.windows.is_empty()
        && shown.error.is_none()
        && let Some(label) = known.missing_from(&shown, unix_seconds(now))
    {
        shown.error = Some(format!(
            "Sem a janela {label}: a leitura mais recente do Claude não a trouxe"
        ));
    }
    old_if_before(shown, since)
}

fn read_plan_history(renewed: &[(&str, i64)]) -> QuotaSnapshot {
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
    parse_plan_history(&document, renewed, now)
}

/// Claude Code or the desktop app, by what they leave on the computer; no file is opened.
pub fn is_installed() -> bool {
    let folder = |name: &str| std::env::var_os(name).map(PathBuf::from);
    history_path().is_some()
        || leaves_signs_of_claude(
            folder(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).as_deref(),
            folder("CLAUDE_CONFIG_DIR").as_deref(),
            std::env::var_os("PATH")
                .iter()
                .flat_map(|path| std::env::split_paths(path)),
        )
}

fn leaves_signs_of_claude(
    home: Option<&std::path::Path>,
    config: Option<&std::path::Path>,
    path: impl Iterator<Item = PathBuf>,
) -> bool {
    let absolute = |folder: &std::path::Path| folder.is_absolute().then(|| folder.to_path_buf());
    let home = home.and_then(absolute);
    let profile = config
        .and_then(absolute)
        .or_else(|| home.as_ref().map(|home| home.join(".claude")));
    let programs: &[&str] = if cfg!(windows) {
        &["claude.exe", "claude.cmd"]
    } else {
        &["claude"]
    };
    profile.is_some_and(|folder| folder.is_dir())
        || path
            .filter(|folder| folder.is_absolute())
            .chain(home.map(|home| home.join(".local/bin")))
            .any(|folder| programs.iter().any(|name| folder.join(name).is_file()))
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

/// Each window comes from the last sample that has it, so the two may have been measured at
/// different times. A measure from before a renewal in `renewed` is left out by its own time,
/// and so is one from right after it, which may still be the percentage of before.
fn parse_plan_history(document: &Value, renewed: &[(&str, i64)], now: SystemTime) -> QuotaSnapshot {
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
    if ordered.is_empty() {
        return unavailable("O app Claude ainda não registrou uso do plano");
    }

    let latest_for = |key: &str| {
        ordered.iter().rev().find_map(|(millis, sample)| {
            let used = sample.get("u")?.get(key)?.as_f64()?;
            Some((*millis, used_share(used)?))
        })
    };
    let mut windows = Vec::new();
    let mut measured_at = Vec::new();
    let mut only_renewed = false;
    for (key, label) in [("fh", "5 horas"), ("sd", "Semanal")] {
        if let Some((millis, used)) = latest_for(key) {
            let before_renewal = |(name, reset): &(&str, i64)| {
                *name == label && millis / 1000 < *reset + RENEWAL_LAG
            };
            if renewed.iter().any(before_renewal) {
                only_renewed = true;
                continue;
            }
            windows.push(QuotaWindow {
                label: label.to_owned(),
                group: None,
                amount: None,
                used_percent: used,
                resets_at: None,
            });
            measured_at.push(millis);
        }
    }
    let Some(oldest) = measured_at.into_iter().min() else {
        return unavailable(if only_renewed {
            RENEWED_LIMITS
        } else {
            "O app Claude ainda não registrou percentuais de uso do plano"
        });
    };
    // The card is only as recent as its oldest window.
    let sample_seconds = oldest / 1000;
    let stale = unix_seconds(now) - sample_seconds > STALE_AFTER.as_secs() as i64;
    QuotaSnapshot {
        windows,
        resets: None,
        claude_source: Some(Source::ClaudeHistory),
        checked_at: Some(sample_seconds),
        last_attempt_at: Some(now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64),
        source_updated_at: Some(sample_seconds),
        stale,
        ..Default::default()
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
    let date = time::format_description::well_known::Rfc3339;
    time::OffsetDateTime::parse(value.as_str()?.trim(), &date)
        .ok()
        .map(time::OffsetDateTime::unix_timestamp)
}

/// Drops what was measured before a renewal. A window with its own renewal still ahead is current
/// by itself.
fn drop_renewed(snapshot: &mut QuotaSnapshot, renewed: &[(&'static str, i64)], now: i64) {
    let measured = snapshot.checked_at.unwrap_or(0);
    snapshot.windows.retain(|window| match window.resets_at {
        Some(reset) => reset > now,
        None => !renewed
            .iter()
            .any(|(label, reset)| *label == window.label && measured < *reset),
    });
}

/// `history` was already read without what was measured before a renewal in `renewed`.
fn resolve_sources(
    status_line: Option<QuotaSnapshot>,
    history: QuotaSnapshot,
    previous: Option<QuotaSnapshot>,
    renewed: &[(&'static str, i64)],
    now: SystemTime,
) -> QuotaSnapshot {
    let line = status_line.map(|mut line| {
        drop_renewed(&mut line, renewed, unix_seconds(now));
        if line.windows.is_empty() {
            line.error = Some(RENEWED_LIMITS.to_owned());
        }
        line
    });
    let shown = match &line {
        Some(line) if better(line, &history, now) => line.clone(),
        _ => history.clone(),
    };
    let with_previous = shown_or_previous(shown, previous, renewed, unix_seconds(now));
    // Said only when the other source has it: otherwise nothing was left out.
    let left_out = lacking(&with_previous, &history)
        .or_else(|| lacking(&with_previous, line.as_ref().unwrap_or(&history)));
    match left_out {
        Some(label) if !with_previous.windows.is_empty() && !with_previous.stale => QuotaSnapshot {
            error: Some(format!(
                "Sem a janela {label}: a leitura mais recente do Claude não a trouxe, e a outra fonte pode ser de outra conta"
            )),
            ..with_previous
        },
        _ => with_previous,
    }
}

/// With nothing to show now, the last reading stays on the card, as old. It never completes a
/// new one: nothing says that both are of the same account.
fn shown_or_previous(
    snapshot: QuotaSnapshot,
    previous: Option<QuotaSnapshot>,
    renewed: &[(&'static str, i64)],
    now: i64,
) -> QuotaSnapshot {
    let Some(mut previous) = previous.filter(|_| snapshot.windows.is_empty()) else {
        return snapshot;
    };
    drop_renewed(&mut previous, renewed, now);
    if previous.windows.is_empty() {
        return snapshot;
    }
    QuotaSnapshot {
        windows: previous.windows,
        checked_at: previous.checked_at,
        stale: true,
        ..snapshot
    }
}

/// Reads the limits the statusLine script saved: exact percentages and reset times, as Claude Code sent them.
/// A window that has already renewed is still here, for `Renewals` to learn from it.
fn read_status_line(path: &std::path::Path, now: SystemTime) -> Option<QuotaSnapshot> {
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
        let used = window.get("used_percentage").and_then(Value::as_f64);
        let Some(used_percent) = used.and_then(used_share) else {
            continue;
        };
        let resets_at = window
            .get("resets_at")
            .or_else(|| window.get("resetsAt"))
            .and_then(epoch_value);
        windows.push(QuotaWindow {
            label: label.to_owned(),
            group: None,
            amount: None,
            used_percent,
            resets_at,
        });
    }
    let stale = now_seconds - captured > STATUS_LINE_FRESH_FOR.as_secs() as i64;
    Some(QuotaSnapshot {
        windows,
        claude_source: Some(Source::ClaudeStatusLine),
        checked_at: Some(captured),
        last_attempt_at: Some(now_seconds),
        source_updated_at: Some(captured),
        stale,
        ..QuotaSnapshot::default()
    })
}

/// The first window that only `other` has.
fn lacking(shown: &QuotaSnapshot, other: &QuotaSnapshot) -> Option<&'static str> {
    let has = |snapshot: &QuotaSnapshot, label: &str| {
        snapshot.windows.iter().any(|window| window.label == label)
    };
    WINDOW_LABELS
        .into_iter()
        .find(|label| !has(shown, label) && has(other, label))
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
    fn the_most_trusted_source_wins_while_its_reading_is_valid() {
        use Source::{ClaudeHistory as App, ClaudeStatusLine as Line};
        use Source::{ClaudeT3Cache as T3, ClaudeUsage as Official};
        let now = UNIX_EPOCH + Duration::from_secs(1_893_456_000);
        let at = unix_seconds(now);
        let sample = |(source, age): (Source, i64)| QuotaSnapshot {
            windows: vec![QuotaWindow {
                label: "Semanal".into(),
                group: None,
                amount: None,
                used_percent: 10.0,
                resets_at: None,
            }],
            checked_at: Some(at - age),
            claude_source: Some(source),
            ..QuotaSnapshot::default()
        };
        for (winner, other, stale) in [
            ((Official, 599), (T3, 0), false),
            ((Official, 599), (Line, 0), false),
            ((T3, 599), (Line, 0), false),
            ((Line, 599), (App, 0), false),
            // Too old for the agents: the newer one, whatever its source.
            ((App, 0), (Official, 600), false),
            ((App, 700), (Official, 900), true),
            ((Line, 700), (App, 900), true),
        ] {
            for (current, candidate) in [(winner, other), (other, winner)] {
                let mut current = sample(current);
                current.stale = !valid(&current, now);
                let shown = preferred(current, sample(candidate), now);
                let source = shown.claude_source.unwrap();
                assert_eq!((source, at - shown.checked_at.unwrap()), winner);
                assert_eq!(shown.stale, stale);
            }
        }
    }

    #[test]
    fn the_owner_is_asked_for_claude_code_only_when_it_would_bring_the_number() {
        use crate::claude_usage::Setup::{self, Install, Update};
        let asked = |window: Option<bool>, setup: Option<Setup>| {
            let mut snapshot = QuotaSnapshot {
                windows: window
                    .map(|_| QuotaWindow {
                        label: "Semanal".into(),
                        group: None,
                        amount: None,
                        used_percent: 10.0,
                        resets_at: None,
                    })
                    .into_iter()
                    .collect(),
                stale: window.unwrap_or_default(),
                ..QuotaSnapshot::default()
            };
            ask_for_setup(&mut snapshot, setup);
            assert_eq!(
                snapshot.error.as_deref(),
                snapshot.setup.map(Setup::message)
            );
            snapshot.setup
        };
        let (stale, current) = (Some(true), Some(false));
        assert_eq!(asked(None, Some(Install)), Some(Install));
        assert_eq!(asked(None, Some(Update)), Some(Update));
        assert_eq!(asked(stale, Some(Update)), Some(Update));
        assert_eq!(asked(stale, Some(Install)), None);
        assert_eq!(asked(current, Some(Update)), None);
        assert_eq!(asked(None, None), None);
    }

    #[test]
    fn readings_are_never_completed_by_one_another_nor_by_a_renewed_window() {
        let now = UNIX_EPOCH + Duration::from_secs(1_893_456_000);
        let at = unix_seconds(now);
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("claude-limits.json");
        // Both go through the real parsers, so the history has no reset times, as in use.
        let line = |captured: i64, limits: Value| {
            let document = json!({"captured_at": captured, "rate_limits": limits});
            std::fs::write(&path, document.to_string()).unwrap();
            read_status_line(&path, now)
        };
        let told = |line: &Option<QuotaSnapshot>| {
            let windows = line.as_ref().map_or(&[][..], |line| &line.windows);
            Renewals::default().observe(windows, at)
        };
        let resolve = |line: Option<QuotaSnapshot>, history, previous| {
            let renewed = told(&line);
            resolve_sources(line, history, previous, &renewed, now)
        };
        let samples = |samples: Value, line: &Option<QuotaSnapshot>| {
            parse_plan_history(&json!({"samples": samples}), &told(line), now)
        };
        let sample =
            |sampled: i64, used: Value| json!({"t": sampled * 1000, "org": "a", "u": used});
        let history = |sampled: i64, line: &Option<QuotaSnapshot>| {
            samples(json!([sample(sampled, json!({"fh": 80, "sd": 29}))]), line)
        };
        let shown = |snapshot: &QuotaSnapshot| -> Vec<(String, f64)> {
            let pair = |window: &QuotaWindow| (window.label.clone(), window.used_percent);
            snapshot.windows.iter().map(pair).collect()
        };
        let weekly = json!({"used_percentage": 30, "resets_at": at + 90_000});
        let weekly_only = || line(at - 60, json!({"seven_day": weekly.clone()}));
        let five = |used: i64| json!({"used_percentage": used, "resets_at": at + 9_000});
        let of_history = [("5 horas".to_owned(), 80.0), ("Semanal".to_owned(), 29.0)];
        let of_line = |used: f64| [("Semanal".to_owned(), 30.0), ("5 horas".to_owned(), used)];

        // The history may be of another account: its 80% never completes the line.
        let alone = resolve(weekly_only(), history(at - 300, &None), None);
        assert_eq!(shown(&alone), of_line(0.0)[..1]);
        assert_eq!(alone.checked_at, Some(at - 60));
        assert!(alone.error.unwrap().contains("Sem a janela 5 horas"));
        // Not even a newer one, while the line is valid. After that it is shown whole.
        let alone = resolve(weekly_only(), history(at - 30, &None), None);
        assert_eq!(shown(&alone), of_line(0.0)[..1]);
        let old = line(at - 700, json!({"seven_day": weekly.clone()}));
        let whole = resolve(old, history(at - 30, &None), None);
        assert_eq!(shown(&whole), of_history);
        assert!(whole.error.is_none() && whole.windows[1].resets_at.is_none());

        // An earlier line had both windows, and the same weekly renewal proves no account.
        let absent = || unavailable("sem histórico");
        let earlier = || {
            let limits = json!({"five_hour": five(70), "seven_day": weekly.clone()});
            resolve(line(at - 300, limits), absent(), None)
        };
        assert_eq!(shown(&earlier()).len(), 2);
        let kept = resolve(weekly_only(), absent(), Some(earlier()));
        assert_eq!(shown(&kept), of_line(0.0)[..1]);
        assert_eq!((kept.checked_at, kept.stale), (Some(at - 60), false));
        // With nothing to show, it stays, as old.
        let kept = resolve(None, absent(), Some(earlier()));
        assert!(kept.stale && kept.error.is_some());
        assert_eq!((shown(&kept).len(), kept.checked_at), (2, Some(at - 300)));

        // The line says the 5-hour window renewed 150 s ago: 80% was measured before that.
        let renewed_limits = json!({
            "five_hour": {"used_percentage": 81, "resets_at": at - 150},
            "seven_day": weekly.clone()
        });
        let renewed = || line(at - 200, renewed_limits.clone());
        let after = resolve(renewed(), history(at - 300, &renewed()), Some(kept));
        assert_eq!(shown(&after), of_line(0.0)[..1]);
        assert!(after.error.is_none());
        // A sample taken a while after the renewal is a real reading of the new window.
        assert_eq!(shown(&history(at - 30, &renewed())), of_history);
        assert_eq!(shown(&history(at - 31, &renewed())), of_history[1..]);

        // 80% measured before the renewal, and a later sample with the weekly window only: the
        // time of the later sample must not lend itself to the 80%.
        let split = json!([
            sample(at - 300, json!({"fh": 80, "sd": 28})),
            sample(at - 50, json!({"sd": 29}))
        ]);
        let later = samples(split.clone(), &renewed());
        assert_eq!(shown(&later), of_history[1..]);
        assert_eq!(later.checked_at, Some(at - 50));
        // The line is still recent and has every window the history kept, so it is the one shown.
        let after = resolve(renewed(), later, None);
        assert_eq!(shown(&after), of_line(0.0)[..1]);
        assert_eq!((after.checked_at, after.error), (Some(at - 200), None));
        // Without a known renewal both are shown, dated by the older one.
        assert_eq!(samples(split, &None).checked_at, Some(at - 300));
    }

    /// The files keep the numbers of whoever used the computer before the account was changed.
    #[test]
    fn what_was_measured_before_a_change_of_account_is_never_current() {
        let now = UNIX_EPOCH + Duration::from_secs(1_893_456_000);
        let at = unix_seconds(now);
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("claude-limits.json");
        let window = |used: i64, reset: i64| json!({"used_percentage": used, "resets_at": reset});
        let line = |captured: i64, used: i64| {
            let limits = json!({
                "five_hour": window(used, at + 9_000), "seven_day": window(used, at + 90_000)
            });
            let document = json!({"captured_at": captured, "rate_limits": limits});
            std::fs::write(&path, document.to_string()).unwrap();
            read_status_line(&path, now)
        };
        let sampled = |captured: i64, used: i64| {
            let samples = json!({"samples": [
                {"t": captured * 1000, "org": "a", "u": {"fh": used, "sd": used}}
            ]});
            move |renewed: &[(&str, i64)]| parse_plan_history(&samples, renewed, now)
        };
        let nothing = |_: &[(&str, i64)]| unavailable("sem histórico");
        let seen = |shown: QuotaSnapshot| (shown.windows[0].used_percent, shown.stale);

        let mut known = Renewals::default();
        let before = read_sources(line(at - 60, 72), nothing, None, &mut known, now);
        assert_eq!(seen(before), (72.0, false));

        known = Renewals::starting_at(at - 30);
        // Only the previous numbers: shown as old, saying why.
        let old = read_sources(line(at - 60, 72), nothing, None, &mut known, now);
        assert!(
            old.notice
                .as_ref()
                .unwrap()
                .contains("antes da última mudança")
        );
        assert_eq!(seen(old), (72.0, true));
        // Their renewals say nothing about the new account.
        assert!(known.next.is_empty() && known.passed.is_empty());
        // The first number after the change wins, whichever source has it.
        let new = read_sources(
            line(at - 60, 72),
            sampled(at - 10, 5),
            None,
            &mut known,
            now,
        );
        assert!(new.notice.is_none());
        assert_eq!(seen(new), (5.0, false));
        let new = read_sources(
            line(at - 10, 5),
            sampled(at - 60, 72),
            None,
            &mut known,
            now,
        );
        assert_eq!(seen(new), (5.0, false));

        // Kept across a restart.
        let saved = folder.path().join("claude-renewals.json");
        known.save(&saved).unwrap();
        assert!(Renewals::load(&saved, Some(at - 30), at) == known);
        // A file from the previous version has no such field.
        std::fs::write(&saved, r#"{"next":{"Semanal":5},"passed":{}}"#).unwrap();
        let loaded = Renewals::load(&saved, None, at);
        assert_eq!((loaded.since, loaded.next["Semanal"]), (None, 5));
        // The database knows of a change that did not get to the file: it is of another account.
        let loaded = Renewals::load(&saved, Some(at - 30), at);
        assert!(loaded == Renewals::starting_at(at - 30));
        // Damaged: nothing measured until now is called current, whatever the database says.
        std::fs::write(&saved, "{").unwrap();
        for since in [None, Some(at - 30)] {
            let mut known = Renewals::load(&saved, since, at);
            let old = read_sources(line(at - 60, 72), nothing, None, &mut known, now);
            assert_eq!(seen(old), (72.0, true));
        }
        // Without the file there is nothing to doubt but the database.
        std::fs::remove_file(&saved).unwrap();
        assert!(Renewals::load(&saved, None, at) == Renewals::default());
        assert_eq!(Renewals::load(&saved, Some(at), at).since, Some(at));

        // What could not be saved is tried again at the next reading, even if nothing changed.
        let late = folder.path().join("ainda-nao-existe").join("renewals.json");
        let mut known = KnownRenewals::open(Some(&late), None, at);
        known.change(Some(&late), |known| *known = Renewals::starting_at(at));
        assert!(!late.exists());
        std::fs::create_dir(late.parent().unwrap()).unwrap();
        known.change(Some(&late), |_| ());
        assert_eq!(Renewals::load(&late, None, at + 5).since, Some(at));

        // A window known to exist, and not told now, is said to be missing.
        let mut known = Renewals::default();
        known.next.insert("5 horas".into(), at + 9_000);
        let weekly =
            json!({"captured_at": at - 60, "rate_limits": {"seven_day": window(30, at + 90_000)}});
        std::fs::write(&path, weekly.to_string()).unwrap();
        let shown = read_sources(read_status_line(&path, now), nothing, None, &mut known, now);
        assert!(
            shown
                .error
                .as_ref()
                .unwrap()
                .contains("Sem a janela 5 horas")
        );
        assert_eq!(seen(shown), (30.0, false));
    }

    #[test]
    fn a_reading_waiting_for_the_cache_uses_the_source_of_when_its_turn_comes() {
        use PlanSource::{Local, T3Code};
        for (before, after) in [(T3Code, Local), (Local, T3Code)] {
            let cache = PlanCache::new();
            let chosen = Mutex::new(before);
            let read = |force| {
                let source = || {
                    // Whoever changes the source holds the same lock.
                    assert!(cache.0.try_lock().is_err());
                    *chosen.lock().unwrap()
                };
                cache.read(force, source, Vec::new, |source, previous| {
                    assert!(previous.is_none(), "reading of the other source reused");
                    unavailable(if source == T3Code { "t3" } else { "local" })
                })
            };
            let expected = if after == T3Code { "t3" } else { "local" };
            std::thread::scope(|scope| {
                // The source is being changed when a forced reading arrives.
                let mut changing = cache.lock();
                let waiting = scope.spawn(|| read(true));
                std::thread::sleep(Duration::from_millis(50));
                *chosen.lock().unwrap() = after;
                *changing = None;
                drop(changing);
                assert_eq!(waiting.join().unwrap().error.as_deref(), Some(expected));
            });
            assert_eq!(read(false).error.as_deref(), Some(expected));
            // Even if something of the other source were kept, it would not be used.
            *chosen.lock().unwrap() = before;
            assert_ne!(read(false).error.as_deref(), Some(expected));
        }
    }

    #[test]
    fn a_renewal_is_remembered_after_a_sample_with_the_other_window_only() {
        let folder = tempfile::tempdir().unwrap();
        let (path, saved) = (folder.path().join("a.json"), folder.path().join("b.json"));
        let start = 1_893_456_000;
        let reset = start + 600;
        // One reading of the app: what the status line file holds and what the history has.
        let read = |known: &mut Renewals, at: i64, limits: Value, sampled: i64| {
            let now = UNIX_EPOCH + Duration::from_secs(at as u64);
            let line = json!({"captured_at": at, "rate_limits": limits});
            std::fs::write(&path, line.to_string()).unwrap();
            let line = read_status_line(&path, now);
            let renewed = known.observe(&line.as_ref().unwrap().windows, at);
            let samples = json!({"samples": [{"t": sampled * 1000, "org": "a", "u": {"fh": 80}}]});
            let history = parse_plan_history(&samples, &renewed, now);
            // Each source on its own: whichever is chosen, neither may bring the old one back.
            let absent = unavailable("sem histórico");
            [
                resolve_sources(line, absent, None, &renewed, now),
                resolve_sources(None, history, None, &renewed, now),
            ]
            .iter()
            .flat_map(|shown| &shown.windows)
            .any(|window| window.label == "5 horas")
        };
        let weekly = json!({"used_percentage": 30, "resets_at": start + 90_000});
        let five = json!({"used_percentage": 80, "resets_at": reset});
        let both = json!({"five_hour": five, "seven_day": weekly.clone()});
        let weekly = json!({"seven_day": weekly});

        // Told while it was still ahead, then only the weekly window is reported.
        let mut known = Renewals::default();
        assert!(read(&mut known, start, both.clone(), start));
        assert!(read(&mut known, start + 60, weekly.clone(), start));
        known.save(&saved).unwrap();
        assert!(!read(&mut known, reset + 60, weekly.clone(), start));
        assert!(!read(&mut known, reset + 120, weekly.clone(), start));
        assert!(read(&mut known, reset + 180, weekly.clone(), reset + 170));

        // Told when it had already passed.
        let mut known = Renewals::default();
        assert!(!read(&mut known, reset + 60, both, start));
        assert!(!read(&mut known, reset + 120, weekly.clone(), start));

        // The app was closed in between, and the new window is reported once.
        let mut known = Renewals::load(&saved, None, start);
        let new = json!({"five_hour": {"used_percentage": 5, "resets_at": reset + 18_000}});
        assert!(read(&mut known, reset + 60, new, start));
        assert!(!read(&mut known, reset + 120, weekly, start));
    }

    /// The history has no renewal times: what any other source tells has to reach it.
    #[test]
    fn a_renewal_told_by_any_source_retires_the_percentage_of_the_history() {
        let start = 1_893_456_000;
        let reset = start + 600;
        let at = |seconds: i64| UNIX_EPOCH + Duration::from_secs(seconds as u64);
        let window = |label: &str, resets_at| QuotaWindow {
            label: label.into(),
            group: None,
            amount: None,
            used_percent: 80.0,
            resets_at: Some(resets_at),
        };
        let official = QuotaSnapshot {
            windows: vec![window("5 horas", reset), window("Semanal", start + 90_000)],
            checked_at: Some(start),
            ..QuotaSnapshot::default()
        };
        let labels = |shown: &QuotaSnapshot| -> Vec<String> {
            shown
                .windows
                .iter()
                .map(|window| window.label.clone())
                .collect()
        };
        let history = |known: &mut Renewals, sampled: i64, now: i64| {
            let samples = json!({"samples": [
                {"t": sampled * 1000, "org": "a", "u": {"fh": 80, "sd": 30}}
            ]});
            let history = |renewed: &[(&str, i64)]| parse_plan_history(&samples, renewed, at(now));
            labels(&read_sources(None, history, None, known, at(now)))
        };
        let both = ["5 horas", "Semanal"];

        let mut known = Renewals::default();
        assert_eq!(labels(&known.current(official.clone(), start)), both);
        assert_eq!(history(&mut known, reset - 10, reset - 1), both);
        assert_eq!(history(&mut known, reset - 10, reset), both[1..]);
        assert_eq!(labels(&known.current(official.clone(), reset)), both[1..]);
        assert_eq!(history(&mut known, reset + 119, reset + 130), both[1..]);
        assert_eq!(history(&mut known, reset + 120, reset + 130), both);

        // T3 Code told it only after it had passed.
        let t3 = json!({"usageLimits": {"checkedAt": "2029-12-31T23:59:00Z", "windows": [
            {"kind": "session", "usedPercent": 80, "resetsAt": "2030-01-01T00:10:00Z"}
        ]}});
        let t3 = parse_t3_quota(t3.to_string().as_bytes(), at(reset + 5)).unwrap();
        let mut known = Renewals::default();
        assert!(known.current(t3, reset + 5).windows.is_empty());
        assert_eq!(history(&mut known, reset - 10, reset + 5), both[1..]);

        // The previous account's say nothing about this one.
        let mut known = Renewals::starting_at(start);
        assert!(known.current(official.clone(), start + 1).stale);
        assert!(known.next.is_empty());

        // The same date, rounded differently, is not another renewal.
        let mut known = Renewals::default();
        known.current(official.clone(), start);
        let learned = known.clone();
        known.observe(&[window("5 horas", reset - 1)], start);
        assert!(known == learned);
        known.observe(&[window("5 horas", reset + 18_000)], start);
        assert_eq!(known.next["5 horas"], reset + 18_000);
    }

    /// From the sources to what an agent gets.
    #[test]
    fn agents_get_only_what_says_when_it_was_measured_and_when_it_renews() {
        use quotadesk_quota_reader::{Access, Provider, Selection, read_projection};
        let temp = tempfile::tempdir().unwrap();
        let directory = temp.path().canonicalize().unwrap();
        Access::new_local().unwrap().save(&directory).unwrap();
        let path = directory.join("test.sqlite3");
        let db = crate::connections::LocalDatabase::open(path).unwrap();
        let connection = json!({
            "id": "c".repeat(32), "providerId": "claude", "optionId": "subscription",
            "displayName": "Claude", "billingMode": "subscription", "enabled": true,
        });
        db.save(serde_json::from_value(connection).unwrap(), None)
            .unwrap();
        let export = crate::quota_export::QuotaExport::new(directory.clone());
        assert!(export.poll(&db));

        let now = SystemTime::now();
        let clock = unix_seconds(now);
        let mut known = Renewals::default();
        // How much was used of each window, and in how many seconds it renews.
        let sample = |source, windows: [(f64, Option<i64>); 2]| QuotaSnapshot {
            windows: WINDOW_LABELS
                .into_iter()
                .zip(windows)
                .map(|(label, (used_percent, renews_in))| QuotaWindow {
                    label: label.into(),
                    group: None,
                    amount: None,
                    used_percent,
                    resets_at: renews_in.map(|seconds| clock + seconds),
                })
                .collect(),
            checked_at: Some(clock),
            claude_source: Some(source),
            ..QuotaSnapshot::default()
        };
        // An idle session has just repeated an old number in its status line, and the desktop
        // app has a sample of 25 seconds ago.
        let mut agents_get = |official: Option<[(f64, Option<i64>); 2]>| {
            let request = export.start(Provider::Claude).unwrap();
            let official = official.map(|windows| sample(Source::ClaudeUsage, windows));
            let official = official.map(|official| known.current(official, clock));
            let idle = [(1.0, Some(900)), (2.0, Some(9_000))];
            let line = Some(sample(Source::ClaudeStatusLine, idle));
            let samples = json!({"samples": [
                {"t": (clock - 25) * 1000, "org": "a", "u": {"fh": 80, "sd": 30}}
            ]});
            let history = |renewed: &[(&str, i64)]| parse_plan_history(&samples, renewed, now);
            let mut shown = read_sources(line, history, None, &mut known, now);
            assert!(official.is_some() || !shown.stale && shown.windows.len() == 2);
            if let Some(official) = official {
                shown = preferred(shown, official, now);
            }
            export.snapshot(request, &shown);
            let now = time::OffsetDateTime::now_utc();
            let view = read_projection(&directory, Selection::All, now).unwrap();
            let route = &view.compact()["routes"]["claude:local"];
            ["5h", "7d"].map(|window| route[window].as_f64())
        };
        assert_eq!(agents_get(None), [None, None]);
        assert_eq!(
            agents_get(Some([(90.0, Some(-1)), (90.0, Some(-1))])),
            [None, None]
        );
        assert_eq!(
            agents_get(Some([(90.0, Some(900)), (60.0, Some(9_000))])),
            [Some(10.0), Some(40.0)]
        );
        assert_eq!(
            agents_get(Some([(90.0, Some(-1)), (60.0, Some(9_000))])),
            [None, Some(40.0)]
        );
        // In use, but without saying until when; and not in use yet.
        assert_eq!(
            agents_get(Some([(5.0, None), (60.0, Some(9_000))])),
            [None, Some(40.0)]
        );
        assert_eq!(
            agents_get(Some([(0.0, None), (60.0, Some(9_000))])),
            [Some(100.0), Some(40.0)]
        );
    }

    #[test]
    fn a_kept_reading_is_made_again_only_for_a_renewal_that_it_did_not_know() {
        let reset = 1_893_456_000;
        let at = |seconds: i64| UNIX_EPOCH + Duration::from_secs(seconds as u64);
        let told = |resets_at| QuotaWindow {
            label: "5 horas".into(),
            group: None,
            amount: None,
            used_percent: 80.0,
            resets_at: Some(resets_at),
        };
        // The last sample with each window, and when it was measured.
        let run = |five: i64, week: i64, steps: &[(i64, Option<i64>, usize, usize)]| {
            let cache = PlanCache::new();
            let known = Mutex::new(Renewals::default());
            let known = || known.lock().unwrap();
            let readings = std::cell::Cell::new(0);
            let samples = json!({"samples": [
                {"t": five * 1000, "org": "a", "u": {"fh": 80}},
                {"t": week * 1000, "org": "a", "u": {"sd": 30}},
            ]});
            for (now, official, windows, made) in steps {
                if let Some(reset) = official {
                    known().observe(&[told(*reset)], *now);
                }
                let renewed = || known().observe(&[], *now);
                let shown = cache.read(
                    false,
                    || PlanSource::Local,
                    renewed,
                    |_, previous| {
                        readings.set(readings.get() + 1);
                        let history = |renewed: &[(&str, i64)]| {
                            parse_plan_history(&samples, renewed, at(*now))
                        };
                        read_sources(None, history, previous, &mut known(), at(*now))
                    },
                );
                assert_eq!((shown.windows.len(), readings.get()), (*windows, *made));
            }
        };
        // Told after the reading was kept, by an answer that still had the window of before.
        run(
            reset - 90,
            reset - 90,
            &[
                (reset + 10, None, 2, 1),
                (reset + 13, Some(reset), 1, 2),
                (reset + 14, None, 1, 2),
            ],
        );
        // It passes in the very second after which the reading was kept.
        run(
            reset - 10,
            reset - 10,
            &[(reset - 1, Some(reset), 2, 1), (reset, None, 1, 2)],
        );
        // A percentage from after the renewal next to an older one: the same answer is kept.
        run(
            reset + 120,
            reset - 90,
            &[(reset + 130, Some(reset), 2, 1), (reset + 140, None, 2, 1)],
        );
    }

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
        let snapshot = Renewals::default().current(snapshot, unix_seconds(now));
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
        for window in 0..2 {
            sample["usageLimits"]["windows"][window]["usedPercent"] = json!(-1);
        }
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
    fn claude_is_found_by_its_profile_or_program() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let found = |home: &str, config: Option<&str>, path: &str| {
            super::leaves_signs_of_claude(
                Some(&root.join(home)),
                config.map(|name| root.join(name)).as_deref(),
                [root.join(path)].into_iter(),
            )
        };
        assert!(!found("home", None, "tools"));
        std::fs::create_dir_all(root.join("home/.claude")).unwrap();
        assert!(found("home", None, "tools"));
        // A configured profile replaces the default one.
        assert!(!found("home", Some("elsewhere"), "tools"));
        std::fs::create_dir_all(root.join("tools")).unwrap();
        let program = if cfg!(windows) {
            "claude.cmd"
        } else {
            "claude"
        };
        std::fs::write(root.join("tools").join(program), b"").unwrap();
        assert!(found("other", None, "tools"));
        assert!(!super::leaves_signs_of_claude(
            Some(std::path::Path::new("relative")),
            None,
            std::iter::empty()
        ));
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
        let snapshot = Renewals::default().current(snapshot, unix_seconds(now));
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
        for date in [
            json!("2033-05-18T03:33:20Z"),
            json!("2033-05-18T00:33:20-03:00"),
            json!("2033-05-18T03:33:20.123+00:00"),
            json!(2_000_000_000),
            json!(2_000_000_000_000_i64),
        ] {
            assert_eq!(epoch_value(&date), Some(2_000_000_000), "{date}");
        }
        assert_eq!(epoch_value(&json!("not a date")), None);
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
        let snapshot = parse_plan_history(&payload, &[], now);
        assert_eq!(snapshot.windows.len(), 2);
        assert_eq!(snapshot.windows[0].used_percent, 36.2);
        assert_eq!(snapshot.windows[0].resets_at, None);
        assert_eq!(snapshot.windows[1].used_percent, 32.0);
        assert!(!snapshot.stale);
    }

    #[test]
    fn marks_old_samples_stale_and_rejects_unknown_history() {
        let now = UNIX_EPOCH + Duration::from_millis(1_800_000_000_000);
        let odd =
            json!({ "samples": [{ "t": 1_800_000_000_000i64, "u": { "fh": -1, "sd": 130 } }] });
        let odd = parse_plan_history(&odd, &[], now).windows;
        assert_eq!((odd.len(), odd[0].used_percent), (1, 100.0));
        let old = json!({ "samples": [{ "t": 1_799_000_000_000i64, "u": { "fh": 8 } }] });
        assert!(parse_plan_history(&old, &[], now).stale);
        assert!(parse_plan_history(&json!({}), &[], now).windows.is_empty());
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
