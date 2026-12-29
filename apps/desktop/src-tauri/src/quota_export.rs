use crate::{
    codex::QuotaSnapshot,
    codex_projection::general_windows,
    codex_rpc::{Identity, QuotaReading},
    connections::LocalDatabase,
    provider_core::SLOW_FAILURE_REST,
};
use quotadesk_quota_reader::{
    Access, CodexBinding, Measurement, Provider, Publisher, Route, SPACING_SECONDS, Source, State,
    answer_refresh, refresh_requested,
};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use time::OffsetDateTime;

pub const POLL_INTERVAL: Duration = Duration::from_secs(60);
/// How often to look for a reading that is due.
pub const CHECK_INTERVAL: Duration = Duration::from_secs(2);
/// Between two readings of a provider, also after a failure or when an agent asks for one.
const SPACING: Duration = Duration::from_secs(SPACING_SECONDS);
/// How long, in seconds, a service may go on answering with a window that has renewed. Codex
/// and Gemini did it for 20 to 30.
pub const RENEWAL_LAG: i64 = 120;

/// How long to wait before asking for the next window, both since the renewal, some seconds
/// ago, and since the last time. `None` when it is no longer expected: the account may not have
/// that window any more.
pub const fn renewal_pause(renewed_ago: i64) -> Option<Duration> {
    match renewed_ago {
        ..RENEWAL_LAG => Some(Duration::from_secs(15)),
        RENEWAL_LAG..600 => Some(SPACING),
        _ => None,
    }
}

/// How old a number gets before the next reading.
const fn refresh_after(provider: Provider) -> Duration {
    Duration::from_secs(match provider {
        // `claude_usage` has a pace of its own; the other sources are local files.
        Provider::Codex | Provider::Claude => 60,
        Provider::Antigravity => 120,
        Provider::OpenRouter => 600,
    })
}

// One failed reading still leaves time for the next one before the last measurement expires.
// `wait` goes from the start of the failed reading to the start of the next: a whole number of
// spacings, past the pause that the provider makes. Claude has this check next to its intervals.
const _: () = {
    const fn holds(provider: Provider, wait: Duration, reading: Duration) -> bool {
        refresh_after(provider).as_secs()
            + wait.as_secs()
            + reading.as_secs()
            + 2 * CHECK_INTERVAL.as_secs()
            < provider.ttl() as u64
    }
    assert!(holds(Provider::Codex, SPACING, crate::codex::READING_LIMIT));
    // Time for two: on a busy computer the Antigravity CLI may run out of it twice in a row.
    let limit = crate::antigravity::CLI_TIMEOUT;
    let twice = Duration::from_secs(2 * SPACING_SECONDS);
    assert!(holds(Provider::Antigravity, twice, limit));
    let rested = limit.as_secs() + SLOW_FAILURE_REST.as_secs();
    assert!(rested + 2 * CHECK_INTERVAL.as_secs() < SPACING_SECONDS);
    assert!(holds(
        Provider::OpenRouter,
        Duration::from_secs(240),
        crate::mcp::READ_LIMIT
    ));
};

/// Each provider with the connection that has its quota.
const PROVIDERS: [(Provider, &str, &str); 4] = [
    (Provider::Codex, "codex", "subscription"),
    (Provider::Claude, "claude", "subscription"),
    (Provider::Antigravity, "antigravity", "subscription"),
    (Provider::OpenRouter, "openrouter", "credits"),
];

pub struct QuotaExport {
    directory: PathBuf,
    inner: Mutex<ExportState>,
    settings: tokio::sync::Mutex<()>,
}

struct ExportState {
    publisher: Publisher,
    access: Option<Access>,
    providers: HashMap<Provider, ProviderState>,
    changing: HashMap<Provider, usize>,
    sequence: u64,
    dirty: bool,
    published_at: Option<OffsetDateTime>,
    retry_at: Option<Instant>,
    retries: u8,
}

#[derive(Default)]
struct ProviderState {
    connections: Vec<String>,
    generation: u64,
    sequence: u64,
    /// When the last background reading was asked for.
    asked: Option<OffsetDateTime>,
    /// When the last one that an agent wanted was.
    requested: Option<OffsetDateTime>,
    reading: Option<Reading>,
    /// Each reading keeps a copy until it ends, whoever asked for it.
    in_flight: Arc<()>,
}

impl ProviderState {
    /// The last reading, unless the clock was set back to before it.
    fn known(&self, now: OffsetDateTime) -> Option<&Reading> {
        self.reading
            .as_ref()
            .filter(|reading| reading.observed_at().is_none_or(|at| at <= now))
    }

    /// Decided by the number that agents have now: whatever leaves them without one, be it a
    /// failure, a renewal or a computer that slept, calls for the next reading.
    fn due(&self, provider: Provider, now: OffsetDateTime) -> bool {
        let asked = self.asked.filter(|asked| *asked <= now);
        let reading = self.known(now);
        let observed = reading.and_then(Reading::observed_at);
        if let Some(renewed) = reading.and_then(|reading| reading.renewed(now))
            && let Some(pause) = renewal_pause((now - renewed).whole_seconds())
        {
            let previous = asked.or(observed).unwrap_or(renewed);
            return now - previous.max(renewed) >= pause;
        }
        let recent = observed.is_some_and(|at| now - at < refresh_after(provider));
        !recent && asked.is_none_or(|asked| now - asked >= SPACING)
    }

    /// Whether the question of an agent makes for a reading ahead of time. In a loop, it makes for
    /// one in a minute.
    fn worth_asking(&self, provider: Provider, now: OffsetDateTime) -> bool {
        let recent =
            |at: Option<OffsetDateTime>| at.is_some_and(|at| at <= now && now - at < SPACING);
        let tried = match provider {
            // Most of its background readings only look at what `claude_usage` has.
            Provider::Claude => self.requested,
            _ => self.asked,
        };
        !recent(tried) && !recent(self.reading.as_ref().and_then(Reading::observed_at))
    }
}

/// Whoever makes this reading keeps it until the end.
pub struct Turn {
    pub provider: Provider,
    /// An agent waits for it.
    pub requested: bool,
    directory: PathBuf,
    _in_flight: Arc<()>,
}

impl Drop for Turn {
    fn drop(&mut self) {
        if self.requested {
            answer_refresh(&self.directory, self.provider);
        }
    }
}

#[derive(Clone, PartialEq)]
struct Reading {
    windows: HashMap<Option<&'static str>, Vec<Option<Measurement>>>,
    binding: Option<CodexBinding>,
}

impl Reading {
    fn measured(&self) -> impl Iterator<Item = &Measurement> {
        self.windows.values().flatten().flatten()
    }

    fn observed_at(&self) -> Option<OffsetDateTime> {
        self.measured().map(|window| window.observed_at).max()
    }

    /// The last renewal among the windows of which it still has the number from before.
    fn renewed(&self, now: OffsetDateTime) -> Option<OffsetDateTime> {
        self.measured()
            .filter_map(|window| window.reset_at)
            .filter(|reset| *reset <= now)
            .max()
    }

    /// A window that renewed stays, already expired, while an answer with the next one is
    /// expected. Without it nothing would tell that a number is missing.
    fn keep_renewed(&mut self, last: &Self, now: OffsetDateTime) {
        let awaited = |last: &Measurement| {
            let renewed = last.reset_at.filter(|reset| *reset <= now);
            renewed.is_some_and(|at| renewal_pause((now - at).whole_seconds()).is_some())
        };
        for (group, windows) in &mut self.windows {
            let last = last.windows.get(group).map_or(&[][..], Vec::as_slice);
            for (window, last) in windows.iter_mut().zip(last) {
                if window.is_none() {
                    *window = last.filter(awaited);
                }
            }
        }
    }
}

#[derive(Clone)]
pub struct Request {
    provider: Provider,
    generation: u64,
    sequence: u64,
    started: OffsetDateTime,
    connection: String,
    pub binding: Option<CodexBinding>,
    _in_flight: Arc<()>,
}

pub struct AccountChange<'a> {
    export: &'a QuotaExport,
    provider: Provider,
}

impl Drop for AccountChange<'_> {
    fn drop(&mut self) {
        let mut state = self.export.lock();
        if let Some(count) = state.changing.get_mut(&self.provider) {
            *count -= 1;
            if *count == 0 {
                state.changing.remove(&self.provider);
            }
        }
    }
}

impl QuotaExport {
    pub fn new(directory: PathBuf) -> Self {
        Self {
            inner: Mutex::new(ExportState {
                publisher: Publisher::new(directory.clone()),
                access: None,
                providers: HashMap::new(),
                changing: HashMap::new(),
                sequence: 0,
                dirty: false,
                published_at: None,
                retry_at: None,
                retries: 0,
            }),
            directory,
            settings: tokio::sync::Mutex::new(()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, ExportState> {
        self.inner.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn synchronize(&self, state: &mut ExportState) {
        let access = Access::load(&self.directory).ok();
        if state.access != access {
            state.publisher.withdraw();
            match (&state.access, &access) {
                (Some(previous), Some(current)) if previous.same_scope(current) => {
                    state.invalidate(Provider::Codex);
                }
                _ => state.providers.clear(),
            }
            state.access = access;
            state.dirty = true;
            state.retry_at = None;
        }
    }

    pub fn poll(&self, db: &LocalDatabase) -> bool {
        let mut state = self.lock();
        self.synchronize(&mut state);
        if state.access.is_none() {
            return false;
        }
        match db.list() {
            Ok(connections) => {
                state.sync_connections(&connections);
                state.dirty = true;
                state.flush();
            }
            Err(_) => {
                state.publisher.withdraw();
                state.providers.clear();
                state.dirty = true;
            }
        }
        true
    }

    pub fn retry(&self) {
        let mut state = self.lock();
        let failed = state.dirty && state.retry_at.is_some_and(|retry| Instant::now() >= retry);
        // The clock was set back: agents refuse a file from the future.
        let ahead = state
            .published_at
            .is_some_and(|at| at > OffsetDateTime::now_utc());
        if failed || ahead {
            self.synchronize(&mut state);
            state.dirty = true;
            state.flush();
        }
    }

    /// The providers to read now. Each one counts as asked for.
    pub fn due(&self) -> Vec<Turn> {
        let mut state = self.lock();
        let now = OffsetDateTime::now_utc();
        let mut due = Vec::new();
        if state.access.is_none() {
            return due;
        }
        for (provider, ..) in PROVIDERS {
            let waited_for = refresh_requested(&self.directory, provider);
            let readable = state.target(provider).is_some();
            let Some(entry) = state.providers.get_mut(&provider).filter(|_| readable) else {
                if waited_for {
                    answer_refresh(&self.directory, provider);
                }
                continue;
            };
            // Let the reading in flight finish before scheduling work or answering an agent.
            if Arc::strong_count(&entry.in_flight) > 1 {
                continue;
            }
            let requested = waited_for;
            if entry.due(provider, now) || requested && entry.worth_asking(provider, now) {
                entry.asked = Some(now);
                if requested {
                    entry.requested = entry.asked;
                }
                due.push(Turn {
                    provider,
                    requested,
                    directory: self.directory.clone(),
                    _in_flight: Arc::clone(&entry.in_flight),
                });
            } else if requested {
                // Read less than a minute ago, or at least tried.
                answer_refresh(&self.directory, provider);
            }
        }
        due
    }

    pub fn connection_changed(&self, db: &LocalDatabase, provider: Provider) -> AccountChange<'_> {
        let mut state = self.lock();
        *state.changing.entry(provider).or_default() += 1;
        let change = AccountChange {
            export: self,
            provider,
        };
        self.synchronize(&mut state);
        if state.access.is_none() {
            return change;
        }
        state.invalidate(provider);
        if let Ok(connections) = db.list() {
            state.sync_connections(&connections);
            state.flush();
        } else {
            state.publisher.withdraw();
            state.providers.clear();
        }
        change
    }

    pub fn start(&self, provider: Provider) -> Option<Request> {
        let mut state = self.lock();
        self.synchronize(&mut state);
        let (generation, connection, binding) = state.target(provider)?;
        let in_flight = Arc::clone(&state.providers.get(&provider)?.in_flight);
        state.sequence += 1;
        Some(Request {
            provider,
            generation,
            sequence: state.sequence,
            started: OffsetDateTime::now_utc(),
            connection,
            binding,
            _in_flight: in_flight,
        })
    }

    pub fn codex(&self, request: Request, reading: &QuotaReading, now: OffsetDateTime) {
        let measured = match (&reading.identity, &reading.value) {
            _ if reading.mixed => None,
            (Identity::Verified(login), Some(value)) => {
                general_windows(value, login, now.unix_timestamp()).map(|windows| Reading {
                    windows: HashMap::from([(
                        None,
                        windows
                            .into_iter()
                            .map(|window| {
                                window.and_then(|item| {
                                    percentage(item.remaining_percent, now, item.resets_at, None)
                                })
                            })
                            .collect(),
                    )]),
                    binding: request.binding.clone(),
                })
            }
            // Not an answer about the account: see `finish`.
            (Identity::Verified(_) | Identity::Unconfirmed, _) => return,
            _ => None,
        };
        self.finish(request, measured);
    }

    pub fn snapshot(&self, request: Request, snapshot: &QuotaSnapshot) {
        // Neither says for sure when, or of whom, it was measured: see `claude::trust`.
        let for_the_card = matches!(
            snapshot.claude_source,
            Some(Source::ClaudeStatusLine | Source::ClaudeHistory)
        );
        if snapshot.stale || snapshot.checked_at.is_none() || for_the_card {
            return;
        }
        let windows = match request.provider {
            Provider::Claude => HashMap::from([(None, percent_windows(snapshot, None))]),
            Provider::Antigravity => HashMap::from([
                (Some("gemini"), percent_windows(snapshot, Some("gemini"))),
                (
                    Some("claude-gpt"),
                    percent_windows(snapshot, Some("claude-gpt")),
                ),
            ]),
            Provider::OpenRouter => HashMap::from([(
                None,
                vec![timestamp(snapshot.checked_at).and_then(|observed| {
                    measurement(
                        snapshot.remaining_usd?,
                        observed,
                        None,
                        snapshot.source_updated_at,
                    )
                })],
            )]),
            Provider::Codex => return,
        };
        let reading = Reading {
            windows,
            binding: None,
        };
        self.finish(request, Some(reading));
    }

    /// Each connection has a balance of its own: only the one in use is published.
    pub fn balance(&self, request: &Request, connection: &str, snapshot: &QuotaSnapshot) {
        if request.connection == connection {
            self.snapshot(request.clone(), snapshot);
        }
    }

    /// Takes a new measurement, or drops the last one when it cannot be of the current account.
    /// A failed attempt never gets here: it does not change what was measured, and the validity
    /// of the last measurement retires it.
    fn finish(&self, request: Request, reading: Option<Reading>) {
        let mut state = self.lock();
        self.synchronize(&mut state);
        if state.apply(request, reading, OffsetDateTime::now_utc()) {
            state.flush();
        }
    }
}

impl ExportState {
    /// The account that a reading has to be of, when there is a single one to publish.
    fn target(&self, provider: Provider) -> Option<(u64, String, Option<CodexBinding>)> {
        let access = self.access.as_ref()?;
        let entry = self.providers.get(&provider)?;
        let allowed = access
            .allowed_routes
            .iter()
            .any(|route| Provider::from_route(route) == Some(provider));
        let [connection] = entry.connections.as_slice() else {
            return None;
        };
        if !allowed || self.changing.contains_key(&provider) {
            return None;
        }
        let binding = match provider {
            Provider::Codex => Some(access.codex_binding()?),
            _ => None,
        };
        Some((entry.generation, connection.clone(), binding))
    }

    fn invalidate(&mut self, provider: Provider) {
        self.sequence += 1;
        let entry = self.providers.entry(provider).or_default();
        entry.generation = self.sequence;
        entry.asked = None;
        entry.reading = None;
        self.dirty = true;
    }

    fn sync_connections(&mut self, connections: &[crate::connections::ProviderConnection]) {
        for (provider, provider_id, option_id) in PROVIDERS {
            let mut enabled: Vec<_> = connections
                .iter()
                .filter(|connection| {
                    connection.enabled
                        && connection.provider_id == provider_id
                        && connection.option_id == option_id
                })
                .map(|connection| connection.id.clone())
                .collect();
            enabled.sort_unstable();
            let known = self.providers.get(&provider);
            if known.is_none_or(|entry| entry.connections != enabled) {
                self.sequence += 1;
                let entry = ProviderState {
                    connections: enabled,
                    generation: self.sequence,
                    ..ProviderState::default()
                };
                self.providers.insert(provider, entry);
                self.dirty = true;
            }
        }
    }

    fn apply(
        &mut self,
        request: Request,
        mut reading: Option<Reading>,
        now: OffsetDateTime,
    ) -> bool {
        let Some(entry) = self.providers.get_mut(&request.provider) else {
            return false;
        };
        if request.generation != entry.generation || request.sequence <= entry.sequence {
            return false;
        }
        let known = entry.known(now).and_then(Reading::observed_at);
        let observed = reading.as_ref().and_then(Reading::observed_at);
        if let (Some(reading), Some(last)) = (&mut reading, &entry.reading) {
            reading.keep_renewed(last, now);
        }
        // A cached answer supersedes neither a newer measurement nor the one in progress. Most
        // dates are whole seconds: one of the second of the question counts as cached.
        if reading == entry.reading || observed.is_some_and(|new| Some(new) < known) {
            return false;
        }
        if observed.is_none_or(|at| at >= request.started) {
            entry.sequence = request.sequence;
        }
        entry.reading = reading;
        self.dirty = true;
        true
    }

    fn routes(&self, access: &Access, now: OffsetDateTime) -> Vec<Route> {
        let key = |route: &str| route.split_once('/').map(|(_, group)| group.to_owned());
        let mut counts = HashMap::new();
        for route in &access.allowed_routes {
            *counts
                .entry((Provider::from_route(route), key(route)))
                .or_insert(0usize) += 1;
        }
        access
            .allowed_routes
            .iter()
            .filter_map(|route| {
                let group = key(route);
                let provider = Provider::from_route(route)?;
                let entry = self.providers.get(&provider);
                let (state, reading) = match entry {
                    _ if counts[&(Some(provider), group.clone())] > 1 => (State::Ambiguous, None),
                    Some(entry) if entry.connections.is_empty() => (State::Disabled, None),
                    Some(entry) if entry.connections.len() > 1 => (State::Ambiguous, None),
                    _ => match entry.and_then(|entry| entry.known(now)) {
                        Some(reading) => (State::Fresh, Some(reading)),
                        None => (State::Unavailable, None),
                    },
                };
                let windows = reading
                    .and_then(|reading| reading.windows.get(&group.as_deref()))
                    .map_or(&[][..], Vec::as_slice);
                Some(Route::new(
                    route,
                    state,
                    windows,
                    reading.and_then(|reading| reading.binding.as_ref()),
                ))
            })
            .collect()
    }

    fn flush(&mut self) {
        let Some(access) = &self.access else { return };
        if !self.dirty {
            return;
        }
        let now = OffsetDateTime::now_utc();
        let routes = self.routes(access, now);
        self.dirty = self.publisher.publish(&routes, now).is_err();
        self.published_at = (!self.dirty).then_some(now);
        if self.dirty {
            self.retries = self.retries.saturating_add(1);
            self.retry_at =
                Some(Instant::now() + Duration::from_secs(if self.retries <= 3 { 2 } else { 60 }));
        } else {
            self.retries = 0;
            self.retry_at = None;
        }
    }
}

fn timestamp(value: Option<i64>) -> Option<OffsetDateTime> {
    OffsetDateTime::from_unix_timestamp(value?).ok()
}

fn measurement(
    remaining: f64,
    observed_at: OffsetDateTime,
    reset: Option<i64>,
    source: Option<i64>,
) -> Option<Measurement> {
    let reset_at = timestamp(reset);
    if !remaining.is_finite()
        || remaining < 0.0
        || reset_at.is_some_and(|reset| reset <= observed_at)
        || (reset.is_some() && reset_at.is_none())
        || observed_at > OffsetDateTime::now_utc()
    {
        return None;
    }
    Some(Measurement {
        source: None,
        remaining,
        observed_at,
        reset_at,
        source_updated_at: timestamp(source).filter(|source| *source <= observed_at),
    })
}

/// One in use without a renewal date is left out: nothing would tell when it stops being true.
fn percentage(
    remaining: f64,
    observed_at: OffsetDateTime,
    reset: Option<i64>,
    source: Option<i64>,
) -> Option<Measurement> {
    if remaining < 100.0 && reset.is_none() {
        return None;
    }
    measurement(remaining, observed_at, reset, source)
}

fn percent_windows(snapshot: &QuotaSnapshot, group: Option<&str>) -> Vec<Option<Measurement>> {
    let group_key =
        |group: Option<&str>| match group.map(|value| value.to_ascii_lowercase()).as_deref() {
            Some("gemini") => "gemini",
            Some("claude e gpt" | "claude and gpt" | "claude-gpt" | "claude & gpt") => "claude-gpt",
            Some(_) => "?",
            None => "",
        };
    ["5 horas", "Semanal"]
        .into_iter()
        .map(|label| {
            let observed = timestamp(snapshot.checked_at)?;
            let mut windows = snapshot.windows.iter().filter(|window| {
                window.label == label && group_key(window.group.as_deref()) == group.unwrap_or("")
            });
            let window = windows.next()?;
            if windows.next().is_some() || !(0.0..=100.0).contains(&window.used_percent) {
                return None;
            }
            percentage(
                100.0 - window.used_percent,
                observed,
                window.resets_at,
                snapshot.source_updated_at,
            )
            .map(|mut measurement| {
                measurement.source = snapshot.claude_source;
                measurement
            })
        })
        .collect()
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentAccess {
    enabled: bool,
    cli_path: Option<PathBuf>,
    codex: &'static str,
    projection: Option<quotadesk_quota_reader::Projection>,
}

const ACCESS_ERROR: &str = "Não foi possível atualizar o acesso local para agentes.";

fn cli_path() -> Option<PathBuf> {
    let executable = std::env::current_exe().ok()?;
    let path = executable.with_file_name(if cfg!(windows) {
        "quotadesk-cli.exe"
    } else {
        "quotadesk-cli"
    });
    path.is_file().then_some(path)
}

/// Whether the login in use in Codex is the linked one. The page asks at every reading, so Codex
/// itself is only asked when its last reading does not answer.
async fn codex_link(export: &QuotaExport) -> &'static str {
    let binding = {
        let mut state = export.lock();
        export.synchronize(&mut state);
        let Some(access) = &state.access else {
            return "notNeeded";
        };
        let routed = access
            .allowed_routes
            .iter()
            .any(|route| Provider::from_route(route) == Some(Provider::Codex));
        match state.providers.get(&Provider::Codex) {
            Some(entry) if routed && entry.connections.len() == 1 => {
                if entry.reading.is_some() {
                    return "linked";
                }
                access.codex_binding()
            }
            _ => return "notNeeded",
        }
    };
    let Some(binding) = binding else {
        return "missing";
    };
    match crate::codex::read_account(|email| binding.matches_email(email)).await {
        Some(Some(false)) => "different",
        Some(None) => "noSubscription",
        // Without an answer nothing says that the account changed.
        Some(Some(true)) | None => "linked",
    }
}

#[tauri::command]
pub async fn agent_access(
    export: tauri::State<'_, std::sync::Arc<QuotaExport>>,
) -> Result<AgentAccess, String> {
    let codex = codex_link(&export).await;
    let mut state = export.lock();
    export.synchronize(&mut state);
    let projection = quotadesk_quota_reader::read_projection(
        &export.directory,
        quotadesk_quota_reader::Selection::All,
        OffsetDateTime::now_utc(),
    )
    .ok();
    Ok(AgentAccess {
        enabled: state.access.is_some(),
        cli_path: cli_path(),
        codex,
        projection,
    })
}

#[tauri::command]
pub async fn set_agent_access(
    enabled: bool,
    export: tauri::State<'_, std::sync::Arc<QuotaExport>>,
    db: tauri::State<'_, LocalDatabase>,
) -> Result<(), String> {
    let _settings = export.settings.lock().await;
    let directory = &export.directory;
    if enabled {
        if Access::load(directory).is_ok() {
            export.poll(&db);
            return Ok(());
        }
        Access::prepare_directory(directory).map_err(|_| ACCESS_ERROR)?;
        let mut access = match Access::load_paused(directory) {
            Ok(saved) => saved,
            Err(_) => {
                let mut access = Access::new_local().map_err(|_| ACCESS_ERROR)?;
                if let Some(Some(result)) =
                    crate::codex::read_account(|email| access.link_codex(email)).await
                {
                    result.map_err(|_| ACCESS_ERROR)?;
                }
                access
            }
        };
        let mut state = export.lock();
        state.publisher.withdraw();
        // Keep a hand-edited configuration that appeared while the account was checked.
        if let Ok(current) = Access::load(directory) {
            access = current;
        } else if std::fs::symlink_metadata(directory.join("access.json")).is_ok() {
            return Err(
                "O arquivo access.json está inválido. Corrija ou apague o arquivo e tente de novo."
                    .into(),
            );
        }
        access.save(directory).map_err(|_| ACCESS_ERROR)?;
        drop(state);
        export.poll(&db);
    } else {
        let mut state = export.lock();
        state.publisher.withdraw();
        state.providers.clear();
        state.access = None;
        state.dirty = true;
        quotadesk_quota_reader::pause_access(directory).map_err(|_| ACCESS_ERROR)?;
    }
    Ok(())
}

#[tauri::command]
pub async fn link_codex_account(
    export: tauri::State<'_, std::sync::Arc<QuotaExport>>,
    db: tauri::State<'_, LocalDatabase>,
) -> Result<(), String> {
    let _settings = export.settings.lock().await;
    let previous = Access::load(&export.directory).map_err(|_| ACCESS_ERROR)?;
    let mut access = previous.clone();
    crate::codex::read_account(|email| access.link_codex(email))
        .await
        .flatten()
        .ok_or("O Codex não informou uma conta de assinatura compatível.")?
        .map_err(|_| ACCESS_ERROR)?;
    {
        let mut state = export.lock();
        if Access::load(&export.directory).ok().as_ref() != Some(&previous) {
            return Err(ACCESS_ERROR.into());
        }
        state.publisher.withdraw();
        access.save(&export.directory).map_err(|_| ACCESS_ERROR)?;
    }
    export.poll(&db);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use quotadesk_quota_reader::{Refresh, Selection, read_projection};
    use serde_json::Value;

    fn view(directory: &std::path::Path) -> Value {
        serde_json::to_value(
            read_projection(directory, Selection::All, OffsetDateTime::now_utc()).unwrap(),
        )
        .unwrap()
    }

    /// Each provider to be read, and whether an agent waits for it.
    fn turns(due: &[Turn]) -> Vec<(Provider, bool)> {
        due.iter()
            .map(|turn| (turn.provider, turn.requested))
            .collect()
    }

    #[test]
    fn readings_follow_the_account_generation_and_late_updates_cannot_win() {
        let temp = tempfile::tempdir().unwrap();
        let directory = temp.path().canonicalize().unwrap();
        let mut access = Access::new_local().unwrap();
        access.link_codex("person@example.com").unwrap();
        access.save(&directory).unwrap();
        let export = QuotaExport::new(directory.clone());
        let mut inner = export.lock();
        export.synchronize(&mut inner);
        let all = |state: &str| {
            view(&directory)["routes"]
                .as_array()
                .unwrap()
                .iter()
                .all(|route| route["limits"][0]["state"] == state)
        };
        inner.flush();
        assert!(all("unavailable"));
        inner.sync_connections(&[]);
        inner.flush();
        assert!(all("disabled"));

        let first_id = [
            "codex:local",
            "claude:local",
            "antigravity:local/gemini",
            "openrouter:local",
        ];
        let mut next = 0;
        for (index, provider) in [
            Provider::Codex,
            Provider::Claude,
            Provider::Antigravity,
            Provider::OpenRouter,
        ]
        .into_iter()
        .enumerate()
        {
            inner.providers.insert(
                provider,
                ProviderState {
                    connections: vec!["local".into()],
                    ..ProviderState::default()
                },
            );
            inner.dirty = true;
            inner.flush();
            assert_eq!(
                view(&directory)["routes"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|route| route["id"] == first_id[index])
                    .unwrap()["limits"][0]["state"],
                "unavailable"
            );

            let now = OffsetDateTime::now_utc().replace_nanosecond(0).unwrap();
            let group = (provider == Provider::Antigravity).then_some("gemini");
            let measured = |amount, age| {
                let observed = now - Duration::from_secs(age);
                Some(Reading {
                    windows: HashMap::from([(
                        group,
                        vec![measurement(amount, observed, None, None), None],
                    )]),
                    binding: (provider == Provider::Codex)
                        .then(|| access.codex_binding())
                        .flatten(),
                })
            };
            let mut request = |generation| {
                next += 1;
                Request {
                    provider,
                    generation,
                    sequence: next,
                    started: now - Duration::from_millis(44_500),
                    connection: "local".into(),
                    binding: None,
                    _in_flight: Arc::default(),
                }
            };
            // The panel gets the number of a cache while a reading asked before is running,
            // even one made in the second of the question.
            let running = request(0);
            assert!(inner.apply(request(0), measured(40.0, 45), now));
            assert!(inner.apply(running, measured(10.0, 40), now));
            let slow = request(0);
            assert!(inner.apply(request(0), measured(0.0, 30), now));
            assert!(!inner.apply(slow, measured(40.0, 0), now));
            // Asked later, answered from a cache older than what is known.
            assert!(!inner.apply(request(0), measured(40.0, 31), now));
            // The clock went back: what is known is ahead of it and cannot hold the place.
            let earlier = now - Duration::from_secs(60);
            assert!(inner.apply(request(0), measured(40.0, 90), earlier));
            assert!(inner.apply(request(0), measured(0.0, 0), now));
            inner.flush();
            let route = || {
                view(&directory)["routes"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|route| route["id"] == first_id[index])
                    .unwrap()
                    .clone()
            };
            let fresh = route();
            assert_eq!(fresh["limits"][0]["remaining"].as_f64(), Some(0.0));
            assert_eq!(fresh["limits"][0]["state"], "fresh");
            if provider != Provider::OpenRouter {
                assert_eq!(fresh["limits"][1]["state"], "unknown");
            }
            assert!(inner.apply(request(0), None, now));
            assert!(inner.apply(request(0), measured(0.0, 0), now));

            let entry = inner.providers.get_mut(&provider).unwrap();
            entry.generation = 10;
            entry.reading = None;
            assert!(!inner.apply(request(0), measured(40.0, 0), now));
            inner.dirty = true;
            inner.flush();
            assert_eq!(route()["limits"][0]["state"], "unavailable");
            assert!(route()["limits"][0]["remaining"].is_null());
        }
        drop(inner);
        drop(export);
        assert_eq!(view(&directory)["collector"], "inactive");
        let restarted = QuotaExport::new(directory.clone());
        let mut state = restarted.lock();
        restarted.synchronize(&mut state);
        state.flush();
        assert!(
            view(&directory)["routes"]
                .as_array()
                .unwrap()
                .iter()
                .all(|route| route["limits"][0]["remaining"].is_null())
        );
    }

    #[test]
    fn the_next_reading_is_decided_by_the_number_that_agents_have() {
        let start = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let at = |seconds: i64| start + time::Duration::seconds(seconds);
        let measured = |observed: i64, reset: Option<i64>| {
            Some(Reading {
                windows: HashMap::from([(
                    None,
                    vec![Some(Measurement {
                        source: None,
                        remaining: 40.0,
                        observed_at: at(observed),
                        reset_at: reset.map(at),
                        source_updated_at: None,
                    })],
                )]),
                binding: None,
            })
        };
        let mut entry = ProviderState::default();
        let codex = |entry: &ProviderState, now| entry.due(Provider::Codex, at(now));
        assert!(codex(&entry, 0));
        // A login or verification can supply the first number before any background poll.
        entry.reading = measured(0, None);
        assert!(!codex(&entry, 1), "the first reading is still recent");
        assert!(codex(&entry, 60));
        // A first reading of an expired window still follows the renewal delay.
        entry.reading = measured(31, Some(30));
        assert!(!codex(&entry, 44) && codex(&entry, 46));
        entry.reading = None;
        entry.asked = Some(at(0));
        // Without an answer yet, or after a failure.
        assert!(!codex(&entry, 59) && codex(&entry, 60));
        entry.reading = measured(2, None);
        assert!(!codex(&entry, 61) && codex(&entry, 62));
        // The panel read it meanwhile.
        entry.reading = measured(50, None);
        assert!(!codex(&entry, 109) && codex(&entry, 110));
        for (provider, age) in [(Provider::Antigravity, 120), (Provider::OpenRouter, 600)] {
            assert!(!entry.due(provider, at(50 + age - 1)) && entry.due(provider, at(50 + age)));
        }
        // A window renewed: often while the service may be opening the next one, and then at the
        // usual pace.
        entry.reading = measured(2, Some(30));
        assert!(!codex(&entry, 44) && codex(&entry, 45));
        entry.asked = Some(at(45));
        assert!(!codex(&entry, 59) && codex(&entry, 60));
        entry.asked = Some(at(140));
        assert!(!codex(&entry, 199) && codex(&entry, 200));
        entry.asked = Some(at(45));
        // The computer slept with a number that had just been read.
        entry.reading = measured(47, None);
        assert!(entry.due(Provider::OpenRouter, at(47 + 1200)));
        // The clock was set back to before the question, or only to before the answer.
        assert!(codex(&entry, 10));
        assert!(entry.known(at(46)).is_none() && !codex(&entry, 46) && codex(&entry, 107));
    }

    #[test]
    fn scheduled_reads_wait_for_the_panel_to_finish() {
        let temp = tempfile::tempdir().unwrap();
        let directory = temp.path().canonicalize().unwrap();
        Access::new_local().unwrap().save(&directory).unwrap();
        let export = QuotaExport::new(directory);
        {
            let mut state = export.lock();
            export.synchronize(&mut state);
            state.providers.insert(
                Provider::Antigravity,
                ProviderState {
                    connections: vec!["local".into()],
                    ..ProviderState::default()
                },
            );
        }

        let panel = export.start(Provider::Antigravity).unwrap();
        assert!(
            export.due().is_empty(),
            "the panel already started a reading"
        );
        drop(panel);
        assert_eq!(turns(&export.due()), [(Provider::Antigravity, false)]);
    }

    #[test]
    fn an_agent_may_ask_ahead_of_time_but_no_account_is_asked_twice_in_a_minute() {
        use Provider::{Antigravity, Claude};
        let temp = tempfile::tempdir().unwrap();
        let directory = temp.path().canonicalize().unwrap();
        Access::new_local().unwrap().save(&directory).unwrap();
        let export = QuotaExport::new(directory.clone());
        let ago = |seconds| Some(OffsetDateTime::now_utc() - Duration::from_secs(seconds));
        let measured = |provider, age| {
            let group = (provider == Antigravity).then_some("gemini");
            let window = measurement(40.0, ago(age).unwrap(), None, None);
            Some(Reading {
                windows: HashMap::from([(group, vec![window])]),
                binding: None,
            })
        };
        {
            let mut state = export.lock();
            export.synchronize(&mut state);
            for (provider, asked) in [(Claude, ago(50)), (Antigravity, ago(100))] {
                let entry = ProviderState {
                    connections: vec!["local".into()],
                    asked,
                    reading: measured(provider, 100),
                    ..ProviderState::default()
                };
                state.providers.insert(provider, entry);
            }
            state.flush();
        }
        let ask = || Refresh::ask(&directory, Selection::All, Duration::from_secs(60)).unwrap();
        let waited_for = |provider| refresh_requested(&directory, provider);
        assert!(export.due().is_empty());

        let mut agent = ask();
        assert!(waited_for(Provider::Codex) && waited_for(Provider::OpenRouter));
        let due = export.due();
        assert_eq!(turns(&due), [(Claude, true), (Antigravity, true)]);
        // The accounts that are not there have their answer.
        assert!(!waited_for(Provider::Codex) && !waited_for(Provider::OpenRouter));
        assert!(export.due().is_empty() && !agent.settled());
        drop(due);
        assert!(agent.settled());

        // Nothing came of it, and asking again right away does not change that.
        let mut agent = ask();
        assert!(waited_for(Claude) && waited_for(Antigravity));
        assert!(export.due().is_empty() && agent.settled());

        // The panel is reading it.
        let entry = |change: &dyn Fn(&mut ProviderState)| {
            change(export.lock().providers.get_mut(&Antigravity).unwrap());
        };
        entry(&|entry| entry.asked = ago(100));
        let panel = export.start(Antigravity);
        let mut agent = ask();
        assert!(export.due().is_empty() && waited_for(Antigravity) && !agent.settled());
        // It got a new number, or it failed.
        entry(&|entry| entry.reading = measured(Antigravity, 1));
        drop(panel);
        assert!(export.due().is_empty() && agent.settled());
        entry(&|entry| entry.reading = measured(Antigravity, 100));
        let _agent = ask();
        assert_eq!(turns(&export.due()), [(Antigravity, true)]);
    }

    #[test]
    fn a_window_that_renewed_is_asked_for_until_an_answer_has_the_next_one() {
        let start = OffsetDateTime::now_utc() - Duration::from_secs(600);
        let at = |seconds: i64| start + time::Duration::seconds(seconds);
        let window = |remaining, observed, reset| {
            Some(Measurement {
                source: None,
                remaining,
                observed_at: at(observed),
                reset_at: Some(at(reset)),
                source_updated_at: None,
            })
        };
        let provider = Provider::Antigravity;
        let mut state = QuotaExport::new(PathBuf::new()).inner.into_inner().unwrap();
        state.providers.insert(provider, ProviderState::default());
        let mut answer = |seconds: i64, five, week| {
            let entry = state.providers.get_mut(&provider).unwrap();
            entry.asked = Some(at(seconds));
            state.sequence += 1;
            let request = Request {
                provider,
                generation: 0,
                sequence: state.sequence,
                started: at(seconds),
                connection: "local".into(),
                binding: None,
                _in_flight: Arc::default(),
            };
            let reading = Reading {
                windows: HashMap::from([(Some("gemini"), vec![five, week])]),
                binding: None,
            };
            assert!(state.apply(request, Some(reading), at(seconds + 3)));
            let entry = &state.providers[&provider];
            let five = entry.reading.as_ref().unwrap().windows[&Some("gemini")][0];
            // When the next reading is due, in seconds after this one was asked for.
            let next = (0..200).find(|wait| entry.due(provider, at(seconds + wait)));
            (five.map(|five| five.remaining), next)
        };
        let week = |observed| window(90.0, observed, 90_000);
        assert_eq!(
            answer(0, window(5.0, 3, 100), week(3)),
            (Some(5.0), Some(115))
        );
        // Asked by the panel before the next window was open, and then by the motor. The number
        // from before stays, and its date tells agents that it has expired.
        assert_eq!(answer(104, None, week(107)), (Some(5.0), Some(15)));
        assert_eq!(answer(119, None, week(122)), (Some(5.0), Some(15)));
        assert_eq!(answer(215, None, week(218)), (Some(5.0), Some(60)));
        let next = window(99.0, 278, 18_100);
        assert_eq!(answer(275, next, week(278)), (Some(99.0), Some(123)));
        // Any other window that is missing is not waited for.
        assert_eq!(answer(400, None, week(403)), (None, Some(123)));
        // Nor one that the account may not have any more.
        let last = window(5.0, 520, 530);
        assert_eq!(answer(517, last, week(520)), (Some(5.0), Some(28)));
        assert_eq!(answer(1_000, None, week(1_003)), (Some(5.0), Some(60)));
        assert_eq!(answer(1_160, None, week(1_163)), (None, Some(123)));
    }

    #[test]
    fn a_clock_set_back_holds_only_the_readings_ahead_of_it() {
        let temp = tempfile::tempdir().unwrap();
        let directory = temp.path().canonicalize().unwrap();
        Access::new_local().unwrap().save(&directory).unwrap();
        let export = QuotaExport::new(directory.clone());
        let mut inner = export.lock();
        export.synchronize(&mut inner);
        let now = OffsetDateTime::now_utc();
        for (provider, observed_at) in [
            (Provider::Claude, now + Duration::from_secs(300)),
            (Provider::OpenRouter, now),
        ] {
            let window = Some(Measurement {
                source: None,
                remaining: 40.0,
                observed_at,
                reset_at: None,
                source_updated_at: None,
            });
            inner.providers.insert(
                provider,
                ProviderState {
                    connections: vec!["local".into()],
                    reading: Some(Reading {
                        windows: HashMap::from([(None, vec![window, window])]),
                        binding: None,
                    }),
                    ..ProviderState::default()
                },
            );
        }
        inner.dirty = true;
        inner.flush();
        let states = || {
            let shown = view(&directory);
            assert_eq!(shown["collector"], "active");
            [1, 4].map(|route| shown["routes"][route]["state"].clone())
        };
        assert_eq!(states(), ["unavailable", "fresh"]);
        // A file from the future is written again without waiting for the next minute.
        inner.published_at = Some(now + Duration::from_secs(300));
        drop(inner);
        export.retry();
        assert!(export.lock().published_at.unwrap() < now + Duration::from_secs(60));
        assert_eq!(states(), ["unavailable", "fresh"]);
    }

    #[test]
    fn turning_a_connection_off_drops_its_number_and_the_reading_in_flight() {
        let temp = tempfile::tempdir().unwrap();
        let directory = temp.path().canonicalize().unwrap();
        Access::new_local().unwrap().save(&directory).unwrap();
        let db = LocalDatabase::open(directory.join("test.sqlite3")).unwrap();
        let id = "c".repeat(32);
        let connection = serde_json::json!({
            "id": id, "providerId": "claude", "optionId": "subscription",
            "displayName": "Claude", "billingMode": "subscription", "enabled": true,
        });
        db.save(serde_json::from_value(connection).unwrap(), None)
            .unwrap();
        let export = QuotaExport::new(directory.clone());
        let window = || view(&directory)["routes"][1]["limits"][0].clone();
        let read = |request, used_percent, age, stale| {
            let sample = QuotaSnapshot {
                windows: vec![crate::codex::QuotaWindow {
                    label: "5 horas".into(),
                    group: None,
                    amount: None,
                    used_percent,
                    resets_at: Some(OffsetDateTime::now_utc().unix_timestamp() + 900),
                }],
                checked_at: Some(OffsetDateTime::now_utc().unix_timestamp() - age),
                stale,
                ..QuotaSnapshot::default()
            };
            export.snapshot(request, &sample);
        };
        let start = || export.start(Provider::Claude);

        assert!(export.due().is_empty());
        assert!(export.poll(&db));
        assert_eq!(window()["state"], "unavailable");
        assert_eq!(turns(&export.due()), [(Provider::Claude, false)]);
        assert!(export.due().is_empty());
        read(start().unwrap(), 60.0, 20, false);
        assert_eq!(window()["remaining"], 40.0);
        // A failed attempt leaves the measurement to its own validity.
        read(start().unwrap(), 60.0, 20, true);
        assert_eq!(window()["state"], "fresh");

        let in_flight = start().unwrap();
        db.set_enabled(id.clone(), false).unwrap();
        drop(export.connection_changed(&db, Provider::Claude));
        assert_eq!(window()["state"], "disabled");
        read(in_flight, 10.0, 0, false);
        assert_eq!(window()["state"], "disabled");
        assert!(window()["remaining"].is_null());

        db.set_enabled(id, true).unwrap();
        let changing = export.connection_changed(&db, Provider::Claude);
        assert_eq!(window()["state"], "unavailable");
        assert!(start().is_none() && export.due().is_empty());
        drop(changing);
        // Another account is read right away.
        assert_eq!(turns(&export.due()), [(Provider::Claude, false)]);
        read(start().unwrap(), 10.0, 0, false);
        assert_eq!(window()["remaining"], 90.0);
    }

    #[test]
    fn only_the_balance_of_the_connection_in_use_is_published() {
        let temp = tempfile::tempdir().unwrap();
        let directory = temp.path().canonicalize().unwrap();
        Access::new_local().unwrap().save(&directory).unwrap();
        let db = LocalDatabase::open(directory.join("test.sqlite3")).unwrap();
        let [old, new] = ["a", "b"].map(|letter| letter.repeat(32));
        for id in [&old, &new] {
            let connection = serde_json::json!({
                "id": id, "providerId": "openrouter", "optionId": "credits",
                "displayName": "OpenRouter", "billingMode": "credits", "enabled": true,
            });
            db.save(serde_json::from_value(connection).unwrap(), None)
                .unwrap();
        }
        let export = QuotaExport::new(directory.clone());
        assert!(export.poll(&db) && export.start(Provider::OpenRouter).is_none());

        db.set_enabled(old.clone(), false).unwrap();
        assert!(export.poll(&db));
        let request = export.start(Provider::OpenRouter).unwrap();
        let shown_after = |connection: &str, amount| {
            let balance = QuotaSnapshot {
                remaining_usd: Some(amount),
                checked_at: Some(OffsetDateTime::now_utc().unix_timestamp()),
                ..QuotaSnapshot::default()
            };
            export.balance(&request, connection, &balance);
            view(&directory)["routes"][4]["limits"][0]["remaining"].as_f64()
        };
        assert_eq!(shown_after(&old, 99.0), None);
        assert_eq!(shown_after(&new, 7.0), Some(7.0));
    }

    #[test]
    fn a_codex_reading_already_tells_which_account_is_in_use() {
        let temp = tempfile::tempdir().unwrap();
        let directory = temp.path().canonicalize().unwrap();
        let export = QuotaExport::new(directory.clone());
        let link = || tauri::async_runtime::block_on(codex_link(&export));
        assert_eq!(link(), "notNeeded");

        let mut access = Access::new_local().unwrap();
        access.save(&directory).unwrap();
        assert_eq!(link(), "notNeeded");
        let codex = |reading| ProviderState {
            connections: vec!["local".into()],
            reading,
            ..ProviderState::default()
        };
        export.lock().providers.insert(Provider::Codex, codex(None));
        assert_eq!(link(), "missing");

        access.link_codex("person@example.com").unwrap();
        access.save(&directory).unwrap();
        export.synchronize(&mut export.lock());
        let reading = Reading {
            windows: HashMap::new(),
            binding: access.codex_binding(),
        };
        export
            .lock()
            .providers
            .insert(Provider::Codex, codex(Some(reading)));
        assert_eq!(link(), "linked");
    }

    #[test]
    fn aliases_and_two_openrouter_connections_are_ambiguous() {
        let temp = tempfile::tempdir().unwrap();
        let directory = temp.path().canonicalize().unwrap();
        let mut access = Access::new_local().unwrap();
        access.allowed_routes.push("claude:other".into());
        access.save(&directory).unwrap();
        let export = QuotaExport::new(directory.clone());
        let mut inner = export.lock();
        export.synchronize(&mut inner);
        inner.providers.insert(
            Provider::OpenRouter,
            ProviderState {
                connections: vec!["one".into(), "two".into()],
                ..ProviderState::default()
            },
        );
        inner.flush();
        let projection = view(&directory);
        for route in projection["routes"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|route| {
                let id = route["id"].as_str().unwrap();
                id.starts_with("claude:") || id.starts_with("openrouter:")
            })
        {
            assert_eq!(route["limits"][0]["state"], "ambiguous");
        }
    }
}
