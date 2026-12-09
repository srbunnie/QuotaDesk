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
const DISCONNECTED_RETRY_INTERVAL: Duration = Duration::from_secs(30);
// A protected server without a discovery file rarely gains one within seconds; avoid spawning PowerShell every 10 s.
const PROTECTED_RETRY_INTERVAL: Duration = Duration::from_secs(30);
const DISCOVERY_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_RESPONSE_BYTES: usize = 4 * 1024 * 1024;

/// `source_state` values the UI understands.
pub const SOURCE_OK: &str = "ok";
pub const SOURCE_CLOSED: &str = "closed";
pub const SOURCE_TOKEN_PROTECTED: &str = "token_protected";
pub const SOURCE_ERROR: &str = "error";
pub const SOURCE_DISABLED: &str = "disabled";

const PROTECTED_MESSAGE: &str = "O Antigravity está aberto, mas não publicou o arquivo de descoberta do servidor local (~/.gemini/antigravity/daemon). Reinicie o Antigravity; se continuar, consulte a cota nas Configurações dele ou com /usage no agy.";

#[derive(Clone, Default, Serialize)]
pub struct AntigravitySnapshot {
    pub quota: QuotaSnapshot,
    pub activity_state: String,
    pub activity_detail: String,
    /// Why the reading looks the way it does: ok, closed, token_protected, error or disabled.
    pub source_state: String,
}

#[derive(Debug, PartialEq)]
pub enum ReadError {
    /// No Antigravity server process is running.
    Closed,
    /// Antigravity runs in host-bridge mode (token over stdin) and no discovery file of its own names the
    /// token. We never read the stdin pipe or process memory, so we stop here.
    TokenProtected,
    Other(String),
}

impl ReadError {
    pub fn message(self) -> String {
        match self {
            Self::Closed => "Antigravity fechado. Abra o aplicativo para consultar a cota".into(),
            Self::TokenProtected => PROTECTED_MESSAGE.into(),
            Self::Other(message) => message,
        }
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
            if snapshot.source_state == SOURCE_TOKEN_PROTECTED {
                PROTECTED_RETRY_INTERVAL
            } else if snapshot.quota.windows.is_empty() || snapshot.quota.error.is_some() {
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
    let (error, detail, source_state) = match result {
        Ok(current) if !current.quota.windows.is_empty() => {
            *snapshot = current;
            return;
        }
        Ok(_) => (
            "O servidor local não informou limites".to_owned(),
            "Antigravity sem sinal local",
            SOURCE_ERROR,
        ),
        Err(error) => {
            let (detail, source_state) = match &error {
                ReadError::Closed => ("Antigravity fechado", SOURCE_CLOSED),
                ReadError::TokenProtected => (
                    "Antigravity aberto; esta versão não compartilha a cota",
                    SOURCE_TOKEN_PROTECTED,
                ),
                ReadError::Other(_) => ("Antigravity sem sinal local", SOURCE_ERROR),
            };
            (error.message(), detail, source_state)
        }
    };
    snapshot.quota.last_attempt_at = Some(unix_now());
    snapshot.quota.stale = !snapshot.quota.windows.is_empty();
    snapshot.quota.error = Some(error);
    snapshot.activity_state = "unknown".into();
    snapshot.activity_detail = detail.into();
    snapshot.source_state = source_state.into();
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct DiscoveryRow {
    process_id: u32,
    executable_path: String,
    #[serde(default)]
    csrf_token: String,
    #[serde(default)]
    host_bridge: bool,
    #[serde(default)]
    hub_discovery: bool,
    #[serde(default)]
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

struct Discovery {
    servers: Vec<LocalServer>,
    /// Antigravity servers in host-bridge mode, whose session token never leaves the app.
    protected: usize,
}

pub async fn read_local_status() -> Result<AntigravitySnapshot, ReadError> {
    match read_server_status().await {
        Ok(snapshot) => Ok(snapshot),
        Err(error) => {
            #[cfg(windows)]
            if let Some(snapshot) = read_cli_quota().await {
                return Ok(snapshot);
            }
            Err(error)
        }
    }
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
    timeout(DISCOVERY_TIMEOUT, async {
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

async fn read_server_status() -> Result<AntigravitySnapshot, ReadError> {
    let Discovery {
        mut servers,
        protected,
    } = discover_local_servers().await.map_err(ReadError::Other)?;
    if servers.is_empty() {
        return Err(if protected > 0 {
            ReadError::TokenProtected
        } else {
            ReadError::Closed
        });
    }

    let client = reqwest::Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| {
            ReadError::Other("Não foi possível preparar a consulta local ao Antigravity".into())
        })?;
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
                let now = unix_now();
                found = Some(AntigravitySnapshot {
                    quota: QuotaSnapshot {
                        windows,
                        resets: None,
                        checked_at: Some(now),
                        last_attempt_at: Some(now),
                        source_updated_at: Some(now),
                        stale: false,
                        error: None,
                    },
                    activity_state,
                    activity_detail: activity_detail.into(),
                    source_state: SOURCE_OK.into(),
                });
                break;
            }
        }
    }
    for server in &mut servers {
        server.csrf.zeroize();
    }
    // An older server with a visible token may run next to a protected one: only then is "protected" the reason.
    found.ok_or_else(|| {
        if protected > 0 {
            ReadError::TokenProtected
        } else {
            ReadError::Other(
                "Servidor local do Antigravity não retornou limites reconhecidos".into(),
            )
        }
    })
}

async fn discover_local_servers() -> Result<Discovery, String> {
    let mut rows = timeout(DISCOVERY_TIMEOUT, discovery_rows())
        .await
        .map_err(|_| "Descoberta do servidor Antigravity excedeu 10 segundos".to_owned())??;
    let mut protected = 0;
    let servers = rows
        .drain(..)
        .filter_map(|mut row| {
            if !is_antigravity_path(&row.executable_path) {
                return None;
            }
            if row.csrf_token.is_empty() {
                if !row.host_bridge && !row.hub_discovery {
                    return None;
                }
                // The hub writes its own discovery file; without it the token stays private when host-bridge is active.
                return match read_hub_discovery(row.process_id, &row.ports) {
                    Some((csrf, port)) => Some(LocalServer {
                        pid: row.process_id,
                        csrf,
                        ports: vec![port],
                    }),
                    None => {
                        if row.host_bridge {
                            protected += 1;
                        }
                        None
                    }
                };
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
    Ok(Discovery { servers, protected })
}

/// Windows: Antigravity's `language_server` / `agy.exe` processes, their token and listening ports via CIM.
#[cfg(not(target_os = "macos"))]
async fn discovery_rows() -> Result<Vec<DiscoveryRow>, String> {
    let script = r#"
$rows = @(Get-CimInstance Win32_Process -Filter "name like 'language_server%' or name = 'agy.exe'" | ForEach-Object {
    $path = $_.ExecutablePath
    $localPrograms = Join-Path $env:LOCALAPPDATA 'Programs\'
    $geminiBin = Join-Path $env:USERPROFILE '.gemini\bin\'
    # powershell.exe is Windows PowerShell 5.1 (.NET Framework): String.Contains has no StringComparison overload there.
    $isAntigravity = ($path -and $path.StartsWith($localPrograms, [StringComparison]::OrdinalIgnoreCase) -and $path.IndexOf('antigravity', [StringComparison]::OrdinalIgnoreCase) -ge 0) -or
                     ($path -and $path.StartsWith($geminiBin, [StringComparison]::OrdinalIgnoreCase))
    if (-not $isAntigravity) { return }
    $token = [regex]::Match($_.CommandLine, '--csrf_token(?:=|\s+)"?([^\s"]+)')
    if (-not $token.Success) {
        # Antigravity 2.34+ passes the token over stdin or starts `agy.exe --hub`, both writing ~/.gemini/antigravity/daemon/*.json.
        $ports = @(Get-NetTCPConnection -State Listen -OwningProcess $_.ProcessId -ErrorAction SilentlyContinue | ForEach-Object { $_.LocalPort })
        $hasStdin = [bool]($_.CommandLine -match '--read_host_bridge_token_from_stdin')
        $hasHub = [bool]($_.CommandLine -match '--hub(?:=|\s|$)')
        if ($hasStdin -or $hasHub -or $ports.Count -gt 0) {
            [pscustomobject]@{ ProcessId = $_.ProcessId; ExecutablePath = $path; HostBridge = $hasStdin; HubDiscovery = $true; Ports = $ports }
        }
        return
    }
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
    rows
}

/// macOS: the `language_server` bundled in Antigravity.app, found with the system `ps`; its loopback ports come
/// from `lsof`. The token is taken from the command line or, failing that, from the hub discovery file.
#[cfg(target_os = "macos")]
async fn discovery_rows() -> Result<Vec<DiscoveryRow>, String> {
    let listing = run_tool("/bin/ps", &["-axww", "-o", "pid=,comm="], true)
        .await
        .ok_or_else(|| {
            "Não foi possível consultar os processos locais do Antigravity".to_owned()
        })?;
    let candidates: Vec<(u32, String)> = parse_process_listing(&listing)
        .into_iter()
        .filter(|(_, path)| is_antigravity_path(path))
        .take(8)
        .collect();
    let mut rows = Vec::new();
    for (pid, path) in candidates {
        let pid_text = pid.to_string();
        let mut command_line =
            run_tool("/bin/ps", &["-ww", "-o", "command=", "-p", &pid_text], true)
                .await
                .unwrap_or_default();
        let csrf_token = csrf_from_command_line(&command_line).unwrap_or_default();
        let host_bridge = command_line.contains("--read_host_bridge_token_from_stdin");
        command_line.zeroize();
        // lsof exits with 1 when the process has no listening socket; its output is still meaningful.
        let ports = run_tool(
            "/usr/sbin/lsof",
            &["-nP", "-a", "-p", &pid_text, "-iTCP", "-sTCP:LISTEN", "-Fn"],
            false,
        )
        .await
        .map(|text| parse_lsof_listening_ports(&text))
        .unwrap_or_default();
        rows.push(DiscoveryRow {
            process_id: pid,
            executable_path: path,
            csrf_token,
            host_bridge,
            hub_discovery: true,
            ports,
        });
    }
    Ok(rows)
}

#[cfg(target_os = "macos")]
async fn run_tool(program: &str, args: &[&str], require_success: bool) -> Option<String> {
    let output = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .ok()?;
    if (require_success && !output.status.success()) || output.stdout.len() > 1024 * 1024 {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}

/// `ps -o pid=,comm=` lines: the pid, then the full executable path (which may contain spaces).
#[cfg(any(target_os = "macos", test))]
fn parse_process_listing(text: &str) -> Vec<(u32, String)> {
    text.lines()
        .filter_map(|line| {
            let (pid, path) = line.trim_start().split_once(char::is_whitespace)?;
            Some((pid.parse().ok()?, path.trim().to_owned()))
        })
        .collect()
}

#[cfg(any(target_os = "macos", test))]
fn csrf_from_command_line(command_line: &str) -> Option<String> {
    let mut parts = command_line.split_whitespace();
    while let Some(part) = parts.next() {
        let value = if part == "--csrf_token" {
            parts.next()?
        } else if let Some(value) = part.strip_prefix("--csrf_token=") {
            value
        } else {
            continue;
        };
        let value = value.trim_matches('"');
        return (!value.is_empty() && value.len() <= 256).then(|| value.to_owned());
    }
    None
}

/// Ports from `lsof -Fn` name lines (`n127.0.0.1:65217`). Only IPv4 loopback: requests go to 127.0.0.1, so a
/// port bound just to ::1 could belong to another process and must not receive the token.
#[cfg(any(target_os = "macos", test))]
fn parse_lsof_listening_ports(text: &str) -> Vec<u16> {
    let mut ports: Vec<u16> = text
        .lines()
        .filter_map(|line| line.strip_prefix('n'))
        .filter_map(|name| {
            let (host, port) = name.rsplit_once(':')?;
            (host == "127.0.0.1").then(|| port.parse().ok()).flatten()
        })
        .filter(|port| *port != 0)
        .collect();
    ports.sort_unstable();
    ports.dedup();
    ports
}

const MAX_HUB_FILE_BYTES: u64 = 16 * 1024;

/// `~/.gemini/antigravity/daemon/hub_<port>.json`, written by Antigravity 2.34+ for local clients.
/// Undocumented: if Google moves or drops it, discovery falls back to the "not shared" state.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HubFile {
    pid: u32,
    http_port: u16,
    #[serde(default)]
    csrf_token: String,
}

impl Drop for HubFile {
    fn drop(&mut self) {
        self.csrf_token.zeroize();
    }
}

fn hub_directory() -> Option<std::path::PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(
        std::path::PathBuf::from(home)
            .join(".gemini")
            .join("antigravity")
            .join("daemon"),
    )
}

fn is_discovery_filename(name: &str) -> bool {
    (name.starts_with("hub_") || name.starts_with("ls_")) && name.ends_with(".json")
}

/// Token and plain-HTTP port of the running server `pid`. Old files of exited sessions pile up in the
/// folder, so a file counts only when its pid is this live server and its port is one the server listens on.
fn read_hub_discovery(pid: u32, listening: &[u16]) -> Option<(String, u16)> {
    let entries = std::fs::read_dir(hub_directory()?).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !is_discovery_filename(&name) {
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if !metadata.is_file() || metadata.len() > MAX_HUB_FILE_BYTES {
            continue;
        }
        let Ok(mut bytes) = std::fs::read(entry.path()) else {
            continue;
        };
        let found = parse_hub_file(&bytes, pid, listening);
        bytes.zeroize();
        if found.is_some() {
            return found;
        }
    }
    None
}

fn parse_hub_file(bytes: &[u8], pid: u32, listening: &[u16]) -> Option<(String, u16)> {
    let mut hub = serde_json::from_slice::<HubFile>(bytes).ok()?;
    let port_ok =
        hub.http_port != 0 && (listening.is_empty() || listening.contains(&hub.http_port));
    if hub.pid != pid || !port_ok || hub.csrf_token.is_empty() || hub.csrf_token.len() > 256 {
        return None;
    }
    Some((std::mem::take(&mut hub.csrf_token), hub.http_port))
}

#[cfg(target_os = "macos")]
fn is_antigravity_path(path: &str) -> bool {
    let home = std::env::var("HOME").unwrap_or_default();
    is_antigravity_macos_path(path, &home)
}

/// The server bundled in Antigravity.app, in /Applications or ~/Applications, or the `agy` CLI in ~/.gemini/bin.
#[cfg(any(target_os = "macos", test))]
fn is_antigravity_macos_path(path: &str, home: &str) -> bool {
    let bundled = path.ends_with("/Antigravity.app/Contents/Resources/bin/language_server")
        && (path.starts_with("/Applications/")
            || (!home.is_empty() && path.starts_with(&format!("{home}/Applications/"))));
    let gemini = !home.is_empty() && path.starts_with(&format!("{home}/.gemini/bin/"));
    bundled || gemini
}

#[cfg(not(target_os = "macos"))]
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
    use super::*;
    use serde_json::json;

    #[test]
    fn macos_discovery_helpers_find_the_bundled_server_its_token_and_loopback_ports() {
        let listing = "  101 /sbin/launchd\n 6269 /Applications/Antigravity.app/Contents/Resources/bin/language_server\n 6300 /Applications/Antigravity.app/Contents/Frameworks/Antigravity Helper (Renderer).app/Contents/MacOS/Antigravity Helper (Renderer)\n";
        let rows = parse_process_listing(listing);
        assert_eq!(rows.len(), 3);
        assert_eq!(
            rows[2].1,
            "/Applications/Antigravity.app/Contents/Frameworks/Antigravity Helper (Renderer).app/Contents/MacOS/Antigravity Helper (Renderer)"
        );
        let home = "/Users/someone";
        assert!(is_antigravity_macos_path(&rows[1].1, home));
        assert!(!is_antigravity_macos_path(&rows[2].1, home));
        assert!(is_antigravity_macos_path(
            &format!("{home}/Applications/Antigravity.app/Contents/Resources/bin/language_server"),
            home
        ));
        assert!(is_antigravity_macos_path(
            &format!("{home}/.gemini/bin/agy"),
            home
        ));
        assert!(!is_antigravity_macos_path(
            "/tmp/Antigravity.app/Contents/Resources/bin/language_server",
            home
        ));

        assert_eq!(
            csrf_from_command_line(
                "language_server --standalone --csrf_token abc-123 --app_data_dir antigravity"
            )
            .as_deref(),
            Some("abc-123")
        );
        assert_eq!(
            csrf_from_command_line("agy --csrf_token=\"xyz\"").as_deref(),
            Some("xyz")
        );
        assert_eq!(
            csrf_from_command_line("language_server --read_host_bridge_token_from_stdin"),
            None
        );

        let lsof = "p6269\nf14\nn127.0.0.1:65217\nf15\nn127.0.0.1:65216\nf16\nn*:7000\nf17\nn[::1]:65300\n";
        assert_eq!(parse_lsof_listening_ports(lsof), vec![65216, 65217]);
    }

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
    fn explains_a_token_protected_server_and_keeps_the_last_reading() {
        let mut snapshot = AntigravitySnapshot::default();
        apply_result(&mut snapshot, Err(ReadError::TokenProtected));
        assert_eq!(snapshot.source_state, SOURCE_TOKEN_PROTECTED);
        assert_eq!(snapshot.quota.error.as_deref(), Some(PROTECTED_MESSAGE));
        assert!(!snapshot.quota.stale);

        let mut snapshot = AntigravitySnapshot::default();
        snapshot.quota.windows.push(QuotaWindow {
            label: "Semanal".into(),
            group: Some("Gemini".into()),
            amount: None,
            used_percent: 40.0,
            resets_at: None,
        });
        apply_result(&mut snapshot, Err(ReadError::TokenProtected));
        assert!(snapshot.quota.stale);
        assert_eq!(snapshot.quota.windows.len(), 1);

        apply_result(&mut snapshot, Err(ReadError::Closed));
        assert_eq!(snapshot.source_state, SOURCE_CLOSED);
    }

    #[test]
    fn host_bridge_rows_need_no_token_or_ports() {
        let rows: Vec<DiscoveryRow> = serde_json::from_value(json!([
            { "ProcessId": 7, "ExecutablePath": "x", "HostBridge": true },
            { "ProcessId": 8, "ExecutablePath": "y", "HostBridge": false, "HubDiscovery": true, "Ports": [53972] }
        ]))
        .expect("host bridge and hub discovery rows");
        assert!(rows[0].host_bridge);
        assert!(!rows[0].hub_discovery);
        assert!(rows[0].csrf_token.is_empty());
        assert!(rows[0].ports.is_empty());
        assert!(!rows[1].host_bridge);
        assert!(rows[1].hub_discovery);
        assert_eq!(rows[1].ports, vec![53972]);
        assert!(is_discovery_filename("hub_53972.json"));
        assert!(is_discovery_filename("ls_70753f9b73558f25.json"));
        assert!(!is_discovery_filename("ls_70753f9b73558f25.log"));
    }

    #[test]
    fn hub_file_counts_only_for_the_live_server_and_its_listening_port() {
        let file = br#"{"pid":42,"httpsPort":5001,"httpPort":5002,"lsVersion":"2.36.0","csrfToken":"abc"}"#;
        assert_eq!(
            parse_hub_file(file, 42, &[5001, 5002]),
            Some(("abc".to_owned(), 5002))
        );
        // Leftover file of an exited session, or a port the server does not own.
        assert_eq!(parse_hub_file(file, 7, &[5002]), None);
        assert_eq!(parse_hub_file(file, 42, &[9999]), None);
        // Port list unavailable: trust the pid match.
        assert_eq!(
            parse_hub_file(file, 42, &[]),
            Some(("abc".to_owned(), 5002))
        );
        assert_eq!(
            parse_hub_file(br#"{"pid":42,"httpPort":5002,"csrfToken":""}"#, 42, &[]),
            None
        );
        assert_eq!(parse_hub_file(b"not json", 42, &[]), None);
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
