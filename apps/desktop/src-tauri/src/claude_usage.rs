use crate::codex::{QuotaSnapshot, QuotaWindow, used_share};
use crate::provider_core::{RefreshGate, RefreshPermit};
use crate::quota_export::{POLL_INTERVAL, renewal_pause};
use serde_json::Value;
use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime},
};
use tokio::{io::AsyncReadExt, process::Command};
use zeroize::Zeroizing;

/// How old a measurement gets before the next query.
const INTERVAL: Duration = Duration::from_secs(5 * 60);
/// Between two queries, also after a failure.
const SPACING: Duration = Duration::from_secs(60);
const DEADLINE: Duration = Duration::from_secs(45);
const OUTPUT_LIMIT: u64 = 1024 * 1024;
const MINIMUM: semver::Version = semver::Version::new(2, 1, 273);
// One failed query still leaves time for the next one before the last measurement expires,
// even when both start a whole tick late.
const _: () = assert!(
    INTERVAL.as_secs() + SPACING.as_secs() + 2 * POLL_INTERVAL.as_secs() + DEADLINE.as_secs()
        < quotadesk_quota_reader::CLAUDE_TTL_SECONDS as u64
);

pub const SAFETY_NOTICE: &str =
    "Consulta do Claude suspensa até reiniciar. O CLI informou consumo ou uma sessão.";

/// The executable whose version was already accepted.
type VersionCheck = Option<(PathBuf, SystemTime, u64)>;

/// What the owner has to do on this computer before there is a current reading.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Setup {
    Install,
    Update,
    /// OpenRouter: the stored login is no longer accepted.
    SignIn,
}

impl Setup {
    pub fn message(self) -> &'static str {
        match self {
            Self::Install => "Claude Code não encontrado neste computador. Instale para ler a cota",
            Self::Update => "Esta versão do Claude Code não informa a cota. Atualize para ler",
            Self::SignIn => "O login do OpenRouter venceu ou foi revogado",
        }
    }
}

struct Cache {
    attempt: Option<Instant>,
    failures: u32,
    version: VersionCheck,
    setup: Option<Setup>,
    snapshot: Option<QuotaSnapshot>,
}

impl Cache {
    const fn new() -> Self {
        Self {
            attempt: None,
            failures: 0,
            version: None,
            setup: None,
            snapshot: None,
        }
    }

    /// `clock` is in Unix seconds, as the dates of the measurement: `Instant` may stop while the
    /// computer sleeps.
    fn due(&self, now: Instant, clock: i64, force: bool) -> bool {
        let spacing = match &self.snapshot {
            Some(last) if self.failures == 0 => {
                let resets = last.windows.iter().filter_map(|window| window.resets_at);
                let renewed = resets.map(|reset| clock - reset).filter(|ago| *ago >= 0);
                let pause = renewed
                    .min()
                    .and_then(|ago| Some((ago, renewal_pause(ago)?)));
                // Ahead of the clock when it was set back.
                let age = clock - last.checked_at.unwrap_or(0);
                match pause {
                    // The next window has not been seen yet, and does not wait for its turn.
                    Some((ago, pause)) if ago >= pause.as_secs() as i64 => pause,
                    None if !(0..INTERVAL.as_secs() as i64).contains(&age) => Duration::ZERO,
                    _ => INTERVAL,
                }
            }
            // A failure or two may be a busy computer. After that there is no hurry.
            _ if self.failures <= 2 => SPACING,
            _ => INTERVAL,
        };
        let spacing = if force { spacing.min(SPACING) } else { spacing };
        self.attempt
            .is_none_or(|last| now.saturating_duration_since(last) >= spacing)
    }

    /// Another account: nothing here is about it, and it is read right away.
    fn forget(&mut self) {
        self.attempt = None;
        self.failures = 0;
        self.snapshot = None;
    }

    /// A failed query does not change what was measured: the validity of the last measurement
    /// retires it. A window that renewed stays until an answer has the next one, only for `due`:
    /// `claude` drops it by its date.
    fn settle(
        &mut self,
        result: Result<QuotaSnapshot, Failure>,
        clock: i64,
        permit: RefreshPermit<'_>,
    ) {
        self.setup = match result {
            Err(Failure::Setup(setup)) => Some(setup),
            _ => None,
        };
        match result {
            Ok(mut snapshot) => {
                let last = self
                    .snapshot
                    .take()
                    .map_or_else(Vec::new, |last| last.windows);
                for window in last {
                    let awaited = window.resets_at.is_some_and(|reset| {
                        reset <= clock && renewal_pause(clock - reset).is_some()
                    });
                    if awaited && snapshot.windows.iter().all(|new| new.label != window.label) {
                        snapshot.windows.push(window);
                    }
                }
                self.snapshot = Some(snapshot);
                self.failures = 0;
                permit.mark_success();
                return;
            }
            Err(Failure::Cached) => permit.mark_rate_limited(None),
            Err(_) => permit.mark_error(),
        }
        self.failures = self.failures.saturating_add(1);
    }
}

static GATE: std::sync::LazyLock<RefreshGate> = std::sync::LazyLock::new(RefreshGate::default);
static CACHE: Mutex<Cache> = Mutex::new(Cache::new());
static SUSPENDED: AtomicBool = AtomicBool::new(false);

fn cache() -> MutexGuard<'static, Cache> {
    CACHE.lock().unwrap_or_else(|error| error.into_inner())
}

pub fn forget() {
    let mut cache = cache();
    GATE.forget();
    cache.forget();
}

pub async fn read(data_dir: &Path, force: bool) -> Option<QuotaSnapshot> {
    if suspended() {
        return None;
    }
    let (permit, mut version) = {
        let mut cache = cache();
        let now = Instant::now();
        let clock = time::OffsetDateTime::now_utc().unix_timestamp();
        let permit = cache
            .due(now, clock, force)
            .then(|| GATE.try_acquire_at(now, Duration::ZERO, force))
            .flatten();
        let Some(permit) = permit else {
            return cache.snapshot.clone();
        };
        cache.attempt = Some(now);
        (permit, cache.version.clone())
    };
    let workdir = data_dir.join("claude-usage");
    let result = match executable() {
        Some(executable) if own_directory(&workdir) => {
            query(&executable, &workdir, &mut version, DEADLINE).await
        }
        Some(_) => Err(Failure::Unavailable),
        None => Err(Failure::Setup(Setup::Install)),
    };
    if matches!(result, Err(Failure::Consumption)) {
        SUSPENDED.store(true, Ordering::Release);
        cache().snapshot = None;
    }
    let mut cache = cache();
    if permit.is_current() {
        cache.version = version;
        let clock = time::OffsetDateTime::now_utc().unix_timestamp();
        cache.settle(result, clock, permit);
    }
    cache.snapshot.clone()
}

pub fn setup() -> Option<Setup> {
    cache().setup
}

pub fn suspended() -> bool {
    SUSPENDED.load(Ordering::Acquire)
}

fn executable() -> Option<PathBuf> {
    let binary = if cfg!(windows) {
        "claude.exe"
    } else {
        "claude"
    };
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    let primary = home.map(|home| PathBuf::from(home).join(".local").join("bin"));
    let path = std::env::var_os("PATH").unwrap_or_default();
    primary
        .into_iter()
        .chain(std::env::split_paths(&path))
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(binary))
        .find(|candidate| candidate.is_file())
}

/// The query always runs from the same folder of the app, never from a project.
fn own_directory(path: &Path) -> bool {
    if std::fs::create_dir(path).is_err_and(|error| error.kind() != ErrorKind::AlreadyExists) {
        return false;
    }
    path.symlink_metadata().is_ok_and(|meta| {
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 {
                return false;
            }
        }
        meta.is_dir()
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Failure {
    Unavailable,
    Setup(Setup),
    Cached,
    Consumption,
}

async fn query(
    path: &Path,
    directory: &Path,
    version: &mut VersionCheck,
    deadline: Duration,
) -> Result<QuotaSnapshot, Failure> {
    let stamp = || {
        let meta = path.metadata().ok()?;
        Some((meta.modified().ok()?, meta.len()))
    };
    let (modified, size) = stamp().ok_or(Failure::Unavailable)?;
    let current = (path.to_owned(), modified, size);
    if version.as_ref() != Some(&current) {
        // Only an accepted version is remembered: a check that failed on a busy computer must
        // not turn this source off until the app restarts.
        let output = run(path, directory, &["--version"], deadline, 4096).await?;
        let found = String::from_utf8_lossy(&output)
            .split_whitespace()
            .next()
            .and_then(|value| semver::Version::parse(value).ok())
            .ok_or(Failure::Unavailable)?;
        if !found.pre.is_empty() || found < MINIMUM {
            return Err(Failure::Setup(Setup::Update));
        }
        *version = Some(current);
    }
    if stamp() != Some((modified, size)) {
        return Err(Failure::Unavailable);
    }
    let mut output = run(
        path,
        directory,
        &[
            "-p",
            "/usage",
            "--output-format",
            "stream-json",
            "--verbose",
            "--no-session-persistence",
            "--safe-mode",
            "--strict-mcp-config",
            "--tools",
            "",
            "--max-turns",
            "1",
        ],
        deadline,
        OUTPUT_LIMIT,
    )
    .await?;
    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    let result = parse(&output, now);
    use zeroize::Zeroize;
    output.zeroize();
    result
}

fn clear_variable(key: &std::ffi::OsStr) -> bool {
    let key = key.to_string_lossy().to_ascii_uppercase();
    key.starts_with("ANTHROPIC_")
        || key == "CLAUDECODE"
        || (key.starts_with("CLAUDE_") && key != "CLAUDE_CONFIG_DIR")
}

async fn run(
    path: &Path,
    directory: &Path,
    args: &[&str],
    deadline: Duration,
    cap: u64,
) -> Result<Zeroizing<Vec<u8>>, Failure> {
    let mut command = Command::new(path);
    command
        .args(args)
        .current_dir(directory)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .env("DISABLE_AUTOUPDATER", "1");
    for (name, _) in std::env::vars_os().filter(|(name, _)| clear_variable(name)) {
        command.env_remove(name);
    }
    #[cfg(windows)]
    let job = Job::new().ok_or(Failure::Unavailable)?;
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    #[cfg(unix)]
    command.process_group(0);
    let mut child = command.spawn().map_err(|_| Failure::Unavailable)?;
    #[cfg(windows)]
    job.attach(&child).ok_or(Failure::Unavailable)?;
    #[cfg(unix)]
    let _group = Group(child.id().ok_or(Failure::Unavailable)? as i32);
    let stdout = child.stdout.take().ok_or(Failure::Unavailable)?;
    let mut output = Zeroizing::new(Vec::new());
    let status = tokio::time::timeout(deadline, async {
        stdout.take(cap + 1).read_to_end(&mut output).await?;
        if output.len() as u64 > cap {
            return Ok(false);
        }
        child.wait().await.map(|status| status.success())
    })
    .await
    .ok()
    .and_then(Result::<bool, std::io::Error>::ok);
    if status != Some(true) {
        return Err(Failure::Unavailable);
    }
    Ok(output)
}

#[cfg(unix)]
struct Group(i32);

#[cfg(unix)]
impl Drop for Group {
    fn drop(&mut self) {
        unsafe extern "C" {
            fn kill(pid: i32, sig: i32) -> i32;
        }
        // The child runs in its own group, so the signal reaches its descendants.
        unsafe {
            kill(-self.0, 9);
        }
    }
}

#[cfg(windows)]
struct Job(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Job {
    fn new() -> Option<Self> {
        use windows_sys::Win32::System::JobObjects::*;
        let job = Self(unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) });
        if job.0.is_null() {
            return None;
        }
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let ok = unsafe {
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(&info).cast(),
                std::mem::size_of_val(&info) as u32,
            )
        };
        (ok != 0).then_some(job)
    }

    fn attach(&self, child: &tokio::process::Child) -> Option<()> {
        use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;
        let ok = unsafe { AssignProcessToJobObject(self.0, child.raw_handle()?) };
        (ok != 0).then_some(())
    }
}

#[cfg(windows)]
// The owned handle may be closed from any thread.
unsafe impl Send for Job {}

#[cfg(windows)]
impl Drop for Job {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                windows_sys::Win32::Foundation::CloseHandle(self.0);
            }
        }
    }
}

fn parse(output: &[u8], now: i64) -> Result<QuotaSnapshot, Failure> {
    let mut report = None;
    let mut result_seen = false;
    let mut cached = false;
    for line in output
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.iter().all(u8::is_ascii_whitespace))
    {
        let message: Value = serde_json::from_slice(line).map_err(|_| Failure::Unavailable)?;
        match message.get("type").and_then(Value::as_str) {
            Some("assistant") if message.get("usage_report").is_some() => {
                let lower = String::from_utf8_lossy(line).to_ascii_lowercase();
                if lower.contains("last-known") || lower.contains("rate limited") {
                    cached = true;
                    continue;
                }
                let Some(limits) = message
                    .pointer("/usage_report/rate_limits/limits")
                    .and_then(Value::as_array)
                else {
                    continue;
                };
                let mut windows = Vec::new();
                for (kind, label) in [("session", "5 horas"), ("weekly_all", "Semanal")] {
                    let mut matches = limits
                        .iter()
                        .filter(|row| row["kind"].as_str() == Some(kind));
                    let Some(row) = matches.next().filter(|_| matches.next().is_none()) else {
                        continue;
                    };
                    let Some(used_percent) = row["percent"].as_f64().and_then(used_share) else {
                        continue;
                    };
                    let resets_at = match row.get("resets_at") {
                        Some(reset) if !reset.is_null() => {
                            let Some(reset) = reset
                                .as_str()
                                .and_then(|value| {
                                    time::OffsetDateTime::parse(
                                        value,
                                        &time::format_description::well_known::Iso8601::DEFAULT,
                                    )
                                    .ok()
                                })
                                .map(|reset| reset.unix_timestamp())
                            else {
                                continue;
                            };
                            Some(reset)
                        }
                        _ => None,
                    };
                    windows.push(QuotaWindow {
                        label: label.into(),
                        used_percent,
                        resets_at,
                        group: None,
                        amount: None,
                    });
                }
                report = Some(windows);
            }
            Some("result") => {
                let turns = message["num_turns"].as_u64();
                let cost = message["total_cost_usd"].as_f64();
                let usage = &message["usage"];
                let tokens = [
                    "input_tokens",
                    "output_tokens",
                    "cache_creation_input_tokens",
                    "cache_read_input_tokens",
                ];
                if turns.is_some_and(|turns| turns != 0)
                    || cost.is_some_and(|cost| cost != 0.0)
                    || tokens
                        .iter()
                        .any(|key| usage[*key].as_u64().is_some_and(|value| value != 0))
                {
                    return Err(Failure::Consumption);
                }
                result_seen = turns == Some(0)
                    && cost == Some(0.0)
                    && usage["input_tokens"].as_u64() == Some(0)
                    && usage["output_tokens"].as_u64() == Some(0)
                    && message["is_error"].as_bool() == Some(false);
            }
            _ => {}
        }
    }
    if cached {
        return Err(Failure::Cached);
    }
    let windows = report
        .filter(|windows| !windows.is_empty() && result_seen)
        .ok_or(Failure::Unavailable)?;
    Ok(QuotaSnapshot {
        windows,
        claude_source: Some(quotadesk_quota_reader::Source::ClaudeUsage),
        checked_at: Some(now),
        last_attempt_at: Some(now),
        source_updated_at: Some(now),
        ..QuotaSnapshot::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fake_cli_checks_version_flags_limits_and_safe_failures() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let source = root.join("fake_claude.rs");
        let path = root.join(if cfg!(windows) {
            "fake_claude.exe"
        } else {
            "fake_claude"
        });
        std::fs::write(
            &source,
            r#"
            use std::{fs, time::Duration};
            fn main() {
                let args: Vec<_> = std::env::args().skip(1).collect();
                let folder = std::env::current_exe().unwrap().parent().unwrap().to_owned();
                if args == ["--version"] {
                    print!("{}", fs::read_to_string(folder.join("version.txt")).unwrap());
                    return;
                }
                assert_eq!(args, ["-p", "/usage", "--output-format", "stream-json", "--verbose",
                    "--no-session-persistence", "--safe-mode", "--strict-mcp-config", "--tools", "",
                    "--max-turns", "1"]);
                assert_eq!(std::env::var("DISABLE_AUTOUPDATER").unwrap(), "1");
                assert!(std::env::vars_os().all(|(key, _)| {
                    let key = key.to_string_lossy().to_ascii_uppercase();
                    !key.starts_with("ANTHROPIC_") && key != "CLAUDECODE"
                        && (!key.starts_with("CLAUDE_") || key == "CLAUDE_CONFIG_DIR")
                }));
                let stream = fs::read_to_string(folder.join("stream.txt")).unwrap();
                if stream == "wait" {
                    std::thread::sleep(Duration::from_secs(20));
                } else {
                    print!("{stream}");
                }
            }
        "#,
        )
        .unwrap();
        let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
        let result = std::process::Command::new(rustc)
            .arg(&source)
            .arg("-o")
            .arg(&path)
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let work = root.join("empty");
        assert!(own_directory(&work));
        let version_file = root.join("version.txt");
        let stream_file = root.join("stream.txt");
        let assist = serde_json::json!({"type":"assistant","usage_report":{"rate_limits":{"limits":[
            {"kind":"session","percent":100,"resets_at":null},{"kind":"weekly_sonnet","percent":15}
        ]}}});
        let mut result = serde_json::json!({"type":"result","num_turns":0,"total_cost_usd":0,"is_error":false,
            "usage":{"input_tokens":0,"output_tokens":0}});
        tauri::async_runtime::block_on(async {
            let limit = Duration::from_secs(4);
            let mut version = None;
            // Without the file the version check itself fails; none of these is remembered.
            for (found, failure) in [
                (None, Failure::Unavailable),
                (Some("Claude Code"), Failure::Unavailable),
                (Some("2.1.272"), Failure::Setup(Setup::Update)),
            ] {
                if let Some(found) = found {
                    std::fs::write(&version_file, found).unwrap();
                }
                assert_eq!(
                    query(&path, &work, &mut version, limit).await.unwrap_err(),
                    failure
                );
            }
            std::fs::write(&version_file, "2.1.273 (Claude Code)").unwrap();
            std::fs::write(&stream_file, format!("{assist}\n{result}\n")).unwrap();
            let snapshot = query(&path, &work, &mut version, limit).await.unwrap();
            assert_eq!(snapshot.windows.len(), 1);
            assert_eq!(snapshot.windows[0].used_percent, 100.0);

            let mut cached = assist.clone();
            cached["message"] =
                serde_json::json!({"content":[{"text":"Showing LAST-KNOWN usage"}]});
            std::fs::write(&stream_file, format!("{cached}\n{result}\n")).unwrap();
            assert_eq!(
                query(&path, &work, &mut version, limit).await.unwrap_err(),
                Failure::Cached
            );

            result["num_turns"] = serde_json::json!(1);
            std::fs::write(&stream_file, format!("{assist}\n{result}\n")).unwrap();
            assert_eq!(
                query(&path, &work, &mut version, limit).await.unwrap_err(),
                Failure::Consumption
            );

            std::fs::write(&stream_file, format!("{assist}\n{{")).unwrap();
            assert_eq!(
                query(&path, &work, &mut version, limit).await.unwrap_err(),
                Failure::Unavailable
            );
            std::fs::write(&stream_file, "wait").unwrap();
            assert_eq!(
                query(&path, &work, &mut version, Duration::from_millis(150))
                    .await
                    .unwrap_err(),
                Failure::Unavailable
            );
            assert_eq!(
                query(&root.join("absent"), &work, &mut version, limit)
                    .await
                    .unwrap_err(),
                Failure::Unavailable
            );
        });
    }

    #[test]
    fn the_next_query_follows_the_measurement_its_renewals_and_the_failures() {
        const CLOCK: i64 = 1_800_000_000;
        let gate = RefreshGate::default();
        let start = Instant::now();
        let after = |seconds: i64| start + Duration::from_secs(seconds as u64);
        let due =
            |cache: &Cache, seconds: i64, force| cache.due(after(seconds), CLOCK + seconds, force);
        let measured = |seconds: i64, reset: Option<i64>| {
            Ok(QuotaSnapshot {
                windows: vec![QuotaWindow {
                    label: "5 horas".into(),
                    used_percent: 10.0,
                    resets_at: reset.map(|reset| CLOCK + reset),
                    group: None,
                    amount: None,
                }],
                checked_at: Some(CLOCK + seconds),
                ..QuotaSnapshot::default()
            })
        };
        let attempt = |cache: &mut Cache, seconds: i64, result| {
            assert!(!due(cache, seconds - 1, false) && due(cache, seconds, false));
            cache.attempt = Some(after(seconds));
            let permit = gate.try_acquire_at(after(seconds), Duration::ZERO, false);
            cache.settle(result, CLOCK + seconds, permit.unwrap());
        };
        let mut cache = Cache::new();
        assert!(due(&cache, 0, false));
        cache.attempt = Some(after(0));
        cache.snapshot = measured(0, None).ok();
        assert!(!due(&cache, 59, true) && due(&cache, 60, true));

        // Two failures are retried before the last measurement expires, and do not retire it.
        attempt(&mut cache, 300, Err(Failure::Setup(Setup::Update)));
        assert!(cache.snapshot.as_ref().is_some_and(|last| !last.stale));
        assert_eq!(cache.setup, Some(Setup::Update));
        attempt(&mut cache, 360, Err(Failure::Unavailable));
        assert_eq!(cache.setup, None);
        attempt(&mut cache, 420, Err(Failure::Unavailable));
        assert!(!due(&cache, 479, true) && due(&cache, 480, true));

        // A renewal is followed soon, even right after a query. The answers still have the
        // window that ended.
        attempt(&mut cache, 720, measured(720, Some(750)));
        let without_it = |seconds: i64| {
            let answer: Result<QuotaSnapshot, Failure> = measured(seconds, Some(90_000));
            answer.map(|mut snapshot| {
                snapshot.windows[0].label = "Semanal".into();
                snapshot
            })
        };
        for seconds in (765..870).step_by(15) {
            // Or do not have any.
            let empty = seconds % 2 == 0;
            let same = measured(seconds + 4, Some(750));
            attempt(
                &mut cache,
                seconds,
                if empty { without_it(seconds) } else { same },
            );
        }
        attempt(&mut cache, 915, measured(915, Some(9_000)));
        assert!(!due(&cache, 1_214, false) && due(&cache, 1_215, false));
        // The computer slept, and this clock did not count it.
        assert!(cache.due(after(916), CLOCK + 1_215, false));
        // The clock was set back to before the measurement.
        assert!(!due(&cache, 916, false) && cache.due(after(916), CLOCK + 914, false));

        // The account no longer has that window: it is not waited for forever.
        attempt(&mut cache, 1_215, measured(1_215, Some(1_500)));
        for seconds in (1_515..1_620).step_by(15).chain((1_665..2_100).step_by(60)) {
            attempt(&mut cache, seconds, without_it(seconds));
        }
        assert_eq!(cache.snapshot.as_ref().unwrap().windows.len(), 2);
        attempt(&mut cache, 2_385, without_it(2_385));
        assert_eq!(cache.snapshot.as_ref().unwrap().windows.len(), 1);
        assert!(!due(&cache, 2_684, false) && due(&cache, 2_685, false));

        cache.forget();
        assert!(due(&cache, 2_386, false));
    }

    #[test]
    fn environment_filter_keeps_only_the_configuration_override() {
        use std::ffi::OsStr;
        for key in [
            "anthropic_base_url",
            "ANTHROPIC_AUTH_TOKEN",
            "claudecode",
            "CLAUDE_MODEL",
            "CLAUDE_CODE_USE_BEDROCK",
        ] {
            assert!(clear_variable(OsStr::new(key)));
        }
        for key in ["CLAUDE_CONFIG_DIR", "PATH", "SystemRoot"] {
            assert!(!clear_variable(OsStr::new(key)));
        }
    }
}
