use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fmt,
    fs::{self, File, Metadata},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    thread,
    time::Duration as StdDuration,
};
use time::{Duration, OffsetDateTime};

const MAX_BYTES: usize = 256 * 1024;
const VERSION: u8 = 1;
const ACCESS: &str = "access.json";
const SNAPSHOT: &str = "snapshot.json";
const CODEX_BINDING_DOMAIN: &[u8] = b"quotadesk:codex-personal-binding:v1";
/// How long a published Codex reading counts as current.
pub const CODEX_TTL_SECONDS: i64 = 180;
const CODEX_LIMIT_5H: &str = "codex-personal-5h";
const CODEX_LIMIT_7D: &str = "codex-personal-7d";
const TRANSIENT_RETRY_DELAYS_MS: [u64; 10] = [1, 2, 4, 8, 12, 16, 24, 32, 48, 64];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadError {
    InvalidInput,
    ScopeDenied,
    InvalidSnapshot,
    LocalUnavailable,
}

impl ReadError {
    pub fn response(self) -> (u8, &'static str) {
        match self {
            Self::InvalidInput => (2, "invalid_input"),
            Self::ScopeDenied => (3, "scope_denied"),
            Self::InvalidSnapshot => (5, "invalid_snapshot"),
            Self::LocalUnavailable => (5, "local_unavailable"),
        }
    }
}

#[derive(Clone, Eq)]
pub struct CodexBinding {
    domain_id: String,
    environment_id: String,
    route: String,
    salt: String,
    email_sha256: [u8; 32],
    binding_token: String,
}

impl PartialEq for CodexBinding {
    fn eq(&self, other: &Self) -> bool {
        self.domain_id == other.domain_id
            && self.environment_id == other.environment_id
            && self.route == other.route
            && self.salt == other.salt
            && constant_time_eq(&self.email_sha256, &other.email_sha256)
            && constant_time_eq(
                self.binding_token.as_bytes(),
                other.binding_token.as_bytes(),
            )
    }
}

impl fmt::Debug for CodexBinding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CodexBinding")
            .field("domain_id", &self.domain_id)
            .field("environment_id", &self.environment_id)
            .field("route", &self.route)
            .finish_non_exhaustive()
    }
}

impl CodexBinding {
    pub fn matches_email(&self, email: &str) -> bool {
        let normalized = email.trim();
        if normalized.is_empty() {
            return false;
        }
        let mut hasher = Sha256::new();
        hasher.update(self.salt.as_bytes());
        hasher.update(b":");
        hasher.update(normalized.to_ascii_lowercase().as_bytes());
        let digest = hasher.finalize();
        constant_time_eq(digest.as_slice(), &self.email_sha256)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CodexWindowName {
    FiveHours,
    Weekly,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CodexWindow {
    pub name: CodexWindowName,
    pub remaining_percent: f64,
    pub reset_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CodexUpdate<'a> {
    Measured {
        observed_at: OffsetDateTime,
        windows: &'a [CodexWindow],
    },
    Stale,
    Unavailable,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CodexPersonal {
    route: String,
    salt: String,
    email_sha256: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Access {
    v: u8,
    domain_id: String,
    environment_id: String,
    allowed_routes: Vec<String>,
    #[serde(default)]
    codex_personal: Option<CodexPersonal>,
}

impl Access {
    fn load(directory: &Path) -> Result<Self, ReadError> {
        if !local_directory(directory) {
            return Err(ReadError::LocalUnavailable);
        }
        let access: Self = load(&directory.join(ACCESS))?;
        if access.v != VERSION || !id(&access.domain_id) || !id(&access.environment_id) {
            return Err(ReadError::InvalidSnapshot);
        }
        let allowed: Vec<_> = access.allowed_routes.iter().map(String::as_str).collect();
        if !route_set(&allowed) {
            return Err(ReadError::ScopeDenied);
        }
        if let Some(codex) = &access.codex_personal {
            if !codex_personal_route_id(&codex.route) || !access.allows(&codex.route) {
                return Err(ReadError::ScopeDenied);
            }
            if !valid_salt(&codex.salt) || decode_sha256_hex(&codex.email_sha256).is_none() {
                return Err(ReadError::InvalidSnapshot);
            }
        }
        Ok(access)
    }

    fn allows(&self, route: &str) -> bool {
        self.allowed_routes.iter().any(|allowed| allowed == route)
    }

    fn check_scope(&self, snapshot: &Snapshot) -> Result<(), ReadError> {
        if snapshot.domain_id != self.domain_id || snapshot.environment_id != self.environment_id {
            return Err(ReadError::ScopeDenied);
        }
        Ok(())
    }

    fn codex_binding(&self) -> Option<CodexBinding> {
        let codex = self.codex_personal.as_ref()?;
        let salt = codex.salt.to_ascii_lowercase();
        let email_sha256 = decode_sha256_hex(&codex.email_sha256)?;
        let email_sha256_hex = encode_hex(&email_sha256);
        let binding_token = derive_codex_binding_token(
            &self.domain_id,
            &self.environment_id,
            &codex.route,
            &salt,
            &email_sha256_hex,
        );
        Some(CodexBinding {
            domain_id: self.domain_id.clone(),
            environment_id: self.environment_id.clone(),
            route: codex.route.clone(),
            salt,
            email_sha256,
            binding_token,
        })
    }

    fn binding_valid_for_route(&self, route: &Route) -> bool {
        let bound_alias = self
            .codex_personal
            .as_ref()
            .is_some_and(|codex| codex.route == route.id);
        if !bound_alias && !route_requires_codex_binding(route) {
            return true;
        }
        let Some(binding) = self.codex_binding() else {
            return false;
        };
        route.matches_binding(&binding)
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    v: u8,
    domain_id: String,
    environment_id: String,
    #[serde(with = "time::serde::rfc3339")]
    generated_at: OffsetDateTime,
    routes: Vec<Route>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Route {
    id: String,
    billing: Billing,
    limits: Vec<Limit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    binding: Option<String>,
}

impl Route {
    fn matches_binding(&self, binding: &CodexBinding) -> bool {
        self.id == binding.route
            && self.binding.as_deref().is_some_and(|token| {
                constant_time_eq(token.as_bytes(), binding.binding_token.as_bytes())
            })
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Billing {
    Subscription,
    Prepaid,
    Api,
    Free,
    Unknown,
}

#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Limit {
    limit_id: String,
    cycle_id: Option<String>,
    window: String,
    unit: Unit,
    state: State,
    remaining: Option<f64>,
    source: Source,
    #[serde(default, with = "time::serde::rfc3339::option")]
    observed_at: Option<OffsetDateTime>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    expires_at: Option<OffsetDateTime>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    reset_at: Option<OffsetDateTime>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    source_updated_at: Option<OffsetDateTime>,
}

#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Source {
    Fixture,
    CodexAppServer,
    ClaudeStatusLine,
    AntigravityCli,
    OpenRouterCredits,
    OpenCodeGoUsage,
}

#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Unit {
    Percent,
    Credits,
    Usd,
}

#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Fresh,
    Stale,
    Unknown,
    Unavailable,
    Disabled,
    NotApplicable,
    Ambiguous,
    Unlimited,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum RouteState {
    Fresh,
    Partial,
    Unavailable,
}

#[derive(Debug, Serialize)]
struct RouteView {
    id: String,
    billing: Billing,
    limits: Vec<Limit>,
    state: RouteState,
}

#[derive(Debug, Serialize)]
pub struct Projection {
    v: u8,
    dispatch_authorized: bool,
    domain_id: String,
    environment_id: String,
    #[serde(with = "time::serde::rfc3339")]
    generated_at: OffsetDateTime,
    routes: Vec<RouteView>,
}

impl Projection {
    pub fn exit_code(&self) -> u8 {
        if self
            .routes
            .iter()
            .all(|route| route.state == RouteState::Fresh)
        {
            0
        } else {
            4
        }
    }
}

fn id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || b"-_.".contains(&ch))
}

fn route_id(value: &str) -> bool {
    let Some((provider, account)) = value.split_once(':') else {
        return false;
    };
    id(provider)
        && account
            .split_once('/')
            .map_or_else(|| id(account), |(account, group)| id(account) && id(group))
}

fn codex_personal_route_id(value: &str) -> bool {
    value.strip_prefix("codex:").is_some_and(id)
}

fn route_set(values: &[&str]) -> bool {
    !values.is_empty()
        && values.len() <= 64
        && values.iter().all(|value| route_id(value))
        && values.iter().collect::<HashSet<_>>().len() == values.len()
}

fn valid_salt(value: &str) -> bool {
    value.len() >= 32 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn decode_sha256_hex(value: &str) -> Option<[u8; 32]> {
    let bytes = value.as_bytes();
    if bytes.len() != 64 {
        return None;
    }
    let (pairs, remainder) = bytes.as_chunks::<2>();
    if !remainder.is_empty() {
        return None;
    }
    let mut out = [0u8; 32];
    for (index, &[high, low]) in pairs.iter().enumerate() {
        let high = hex_nibble(high)?;
        let low = hex_nibble(low)?;
        out[index] = (high << 4) | low;
    }
    Some(out)
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&a, &b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

fn derive_codex_binding_token(
    domain_id: &str,
    environment_id: &str,
    route: &str,
    salt_lower: &str,
    email_sha256_lower: &str,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(CODEX_BINDING_DOMAIN);
    hasher.update(b"\0");
    hasher.update(domain_id.as_bytes());
    hasher.update(b"\0");
    hasher.update(environment_id.as_bytes());
    hasher.update(b"\0");
    hasher.update(route.as_bytes());
    hasher.update(b"\0");
    hasher.update(salt_lower.as_bytes());
    hasher.update(b"\0");
    hasher.update(email_sha256_lower.as_bytes());
    encode_hex(hasher.finalize().as_slice())
}

fn route_requires_codex_binding(route: &Route) -> bool {
    route.binding.is_some()
        || route
            .limits
            .iter()
            .any(|limit| limit.source == Source::CodexAppServer)
}

#[cfg(windows)]
fn is_transient_replace_error(error: &io::Error) -> bool {
    const ERROR_ACCESS_DENIED: i32 = 5;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    const ERROR_LOCK_VIOLATION: i32 = 33;
    const ERROR_DELETE_PENDING: i32 = 303;
    matches!(
        error.raw_os_error(),
        Some(
            ERROR_ACCESS_DENIED
                | ERROR_SHARING_VIOLATION
                | ERROR_LOCK_VIOLATION
                | ERROR_DELETE_PENDING
        )
    )
}

#[cfg(not(windows))]
fn is_transient_replace_error(_error: &io::Error) -> bool {
    false
}

#[cfg(windows)]
fn reparse_point(metadata: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_attributes() & 0x400 != 0
}

#[cfg(not(windows))]
fn reparse_point(metadata: &Metadata) -> bool {
    metadata.file_type().is_symlink()
}

fn local_directory(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        if !matches!(
            path.components().next(),
            Some(Component::Prefix(prefix))
                if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
        ) {
            return false;
        }
    }
    if !path.is_absolute() {
        return false;
    }
    let mut prefix = PathBuf::new();
    for component in path.components() {
        use std::path::Component;
        match component {
            Component::Prefix(_) | Component::RootDir => prefix.push(component),
            Component::Normal(_) => {
                prefix.push(component);
                if !fs::symlink_metadata(&prefix)
                    .is_ok_and(|entry| entry.is_dir() && !reparse_point(&entry))
                {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}

#[cfg(windows)]
fn open_regular(path: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x00200000;
    const FILE_SHARE_READ: u32 = 0x00000001;
    const FILE_SHARE_WRITE: u32 = 0x00000002;
    const FILE_SHARE_DELETE: u32 = 0x00000004;
    fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

#[cfg(unix)]
fn open_regular(path: &Path) -> io::Result<File> {
    use rustix::fs::{Mode, OFlags, open};
    Ok(open(
        path,
        OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
        Mode::empty(),
    )?
    .into())
}

fn bounded_regular(metadata: &Metadata) -> bool {
    metadata.is_file() && !reparse_point(metadata) && metadata.len() <= MAX_BYTES as u64
}

fn load<T: DeserializeOwned>(path: &Path) -> Result<T, ReadError> {
    let is_access = path.file_name().is_some_and(|name| name == ACCESS);
    let mut attempt = 0;
    let file = loop {
        let metadata = match fs::symlink_metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if is_access && error.kind() == io::ErrorKind::NotFound => {
                return Err(ReadError::ScopeDenied);
            }
            Err(error)
                if is_transient_replace_error(&error)
                    && attempt < TRANSIENT_RETRY_DELAYS_MS.len() =>
            {
                thread::sleep(StdDuration::from_millis(TRANSIENT_RETRY_DELAYS_MS[attempt]));
                attempt += 1;
                continue;
            }
            Err(_) => return Err(ReadError::LocalUnavailable),
        };
        if !bounded_regular(&metadata) {
            return Err(ReadError::InvalidSnapshot);
        }
        match open_regular(path) {
            Ok(file) => break file,
            Err(error) if is_access && error.kind() == io::ErrorKind::NotFound => {
                return Err(ReadError::ScopeDenied);
            }
            Err(error)
                if is_transient_replace_error(&error)
                    && attempt < TRANSIENT_RETRY_DELAYS_MS.len() =>
            {
                thread::sleep(StdDuration::from_millis(TRANSIENT_RETRY_DELAYS_MS[attempt]));
                attempt += 1;
            }
            Err(_) => return Err(ReadError::LocalUnavailable),
        }
    };
    let metadata = file.metadata().map_err(|_| ReadError::LocalUnavailable)?;
    if !bounded_regular(&metadata) {
        return Err(ReadError::InvalidSnapshot);
    }
    let mut bytes = Vec::new();
    file.take((MAX_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| ReadError::LocalUnavailable)?;
    if bytes.len() > MAX_BYTES {
        return Err(ReadError::InvalidSnapshot);
    }
    serde_json::from_slice(&bytes).map_err(|_| ReadError::InvalidSnapshot)
}

impl Limit {
    fn valid(&self, generated_at: OffsetDateTime) -> bool {
        let numeric = matches!(self.state, State::Fresh | State::Stale);
        let measured = numeric || self.state == State::Unlimited;
        id(&self.limit_id)
            && id(&self.window)
            && self.cycle_id.as_deref().is_none_or(id)
            && match self.remaining {
                Some(value) => {
                    numeric
                        && value.is_finite()
                        && value >= 0.0
                        && (self.unit != Unit::Percent || value <= 100.0)
                }
                None => !numeric,
            }
            && self.observed_at.is_none_or(|value| value <= generated_at)
            && self
                .source_updated_at
                .is_none_or(|value| self.observed_at.is_some_and(|observed| value <= observed))
            && (!measured
                || self
                    .reset_at
                    .is_none_or(|reset| self.observed_at.is_some_and(|observed| observed <= reset)))
            && (!measured
                || matches!((self.observed_at, self.expires_at), (Some(observed), Some(expires)) if expires >= observed))
    }

    fn recheck(&mut self, now: OffsetDateTime) {
        let expired = self.expires_at.is_some_and(|time| now >= time)
            || self.reset_at.is_some_and(|time| now >= time);
        if expired && self.state == State::Fresh {
            self.state = State::Stale;
        } else if expired && self.state == State::Unlimited {
            self.state = State::Unavailable;
        }
    }
}

impl Snapshot {
    fn validate(&self, now: OffsetDateTime) -> Result<(), ReadError> {
        if self.v != VERSION
            || self.generated_at > now
            || !id(&self.domain_id)
            || !id(&self.environment_id)
            || self.routes.len() > 64
        {
            return Err(ReadError::InvalidSnapshot);
        }
        let mut routes = HashSet::new();
        let mut shared_limits = HashMap::new();
        for route in &self.routes {
            if !route_id(&route.id) || !routes.insert(&route.id) || route.limits.len() > 64 {
                return Err(ReadError::InvalidSnapshot);
            }
            let mut limit_ids = HashSet::new();
            for limit in &route.limits {
                if !limit_ids.insert(&limit.limit_id)
                    || !limit.valid(self.generated_at)
                    || shared_limits
                        .insert(&limit.limit_id, limit)
                        .is_some_and(|last| last != limit)
                {
                    return Err(ReadError::InvalidSnapshot);
                }
            }
        }
        Ok(())
    }
}

fn view(mut route: Route, now: OffsetDateTime) -> RouteView {
    for limit in &mut route.limits {
        limit.recheck(now);
    }
    let applicable = route
        .limits
        .iter()
        .filter(|limit| limit.state != State::NotApplicable);
    let total = applicable.clone().count();
    let current = applicable
        .filter(|limit| matches!(limit.state, State::Fresh | State::Unlimited))
        .count();
    let state = if current == 0 {
        RouteState::Unavailable
    } else if current == total {
        RouteState::Fresh
    } else {
        RouteState::Partial
    };
    RouteView {
        id: route.id,
        billing: route.billing,
        limits: route.limits,
        state,
    }
}

fn write_snapshot_atomic(directory: &Path, snapshot: &Snapshot) -> Result<(), ReadError> {
    let bytes = serde_json::to_vec(snapshot).map_err(|_| ReadError::InvalidSnapshot)?;
    if bytes.len() > MAX_BYTES {
        return Err(ReadError::InvalidSnapshot);
    }
    let mut staged =
        tempfile::NamedTempFile::new_in(directory).map_err(|_| ReadError::LocalUnavailable)?;
    staged
        .write_all(&bytes)
        .and_then(|()| staged.as_file().sync_all())
        .map_err(|_| ReadError::LocalUnavailable)?;
    let path = directory.join(SNAPSHOT);
    match fs::symlink_metadata(&path) {
        Ok(entry) if !entry.is_file() || reparse_point(&entry) => {
            return Err(ReadError::InvalidSnapshot);
        }
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            return Err(ReadError::LocalUnavailable);
        }
        _ => {}
    }
    let mut attempt = 0;
    loop {
        match staged.persist(&path) {
            Ok(_) => return Ok(()),
            Err(error)
                if is_transient_replace_error(&error.error)
                    && attempt < TRANSIENT_RETRY_DELAYS_MS.len() =>
            {
                staged = error.file;
                thread::sleep(StdDuration::from_millis(TRANSIENT_RETRY_DELAYS_MS[attempt]));
                attempt += 1;
            }
            Err(_) => return Err(ReadError::LocalUnavailable),
        }
    }
}

fn codex_non_measured_limit(limit_id: &str, window: &str, state: State) -> Limit {
    Limit {
        limit_id: limit_id.to_owned(),
        cycle_id: None,
        window: window.to_owned(),
        unit: Unit::Percent,
        state,
        remaining: None,
        source: Source::CodexAppServer,
        observed_at: None,
        expires_at: None,
        reset_at: None,
        source_updated_at: None,
    }
}

fn codex_measured_limit(
    limit_id: &str,
    window_label: &str,
    observed_at: OffsetDateTime,
    now: OffsetDateTime,
    window: Option<&CodexWindow>,
) -> Limit {
    match window {
        Some(window) => {
            let remaining = if window.remaining_percent == 0.0 {
                0.0
            } else {
                window.remaining_percent
            };
            let mut limit = Limit {
                limit_id: limit_id.to_owned(),
                cycle_id: None,
                window: window_label.to_owned(),
                unit: Unit::Percent,
                state: State::Fresh,
                remaining: Some(remaining),
                source: Source::CodexAppServer,
                observed_at: Some(observed_at),
                expires_at: Some(observed_at + Duration::seconds(CODEX_TTL_SECONDS)),
                reset_at: window.reset_at.filter(|&reset| reset >= observed_at),
                source_updated_at: None,
            };
            limit.recheck(now);
            limit
        }
        None => codex_non_measured_limit(limit_id, window_label, State::Unknown),
    }
}

fn codex_stale_limit(limit_id: &str, window_label: &str, previous: Option<&Route>) -> Limit {
    let Some(route) = previous else {
        return codex_non_measured_limit(limit_id, window_label, State::Unavailable);
    };
    let Some(limit) = route
        .limits
        .iter()
        .find(|limit| limit.window == window_label && limit.source == Source::CodexAppServer)
    else {
        return codex_non_measured_limit(limit_id, window_label, State::Unavailable);
    };
    match limit.state {
        State::Fresh | State::Stale => Limit {
            limit_id: limit_id.to_owned(),
            cycle_id: limit.cycle_id.clone(),
            window: window_label.to_owned(),
            unit: Unit::Percent,
            state: State::Stale,
            remaining: limit.remaining,
            source: Source::CodexAppServer,
            observed_at: limit.observed_at,
            expires_at: limit.expires_at,
            reset_at: limit.reset_at,
            source_updated_at: limit.source_updated_at,
        },
        State::Unknown => codex_non_measured_limit(limit_id, window_label, State::Unknown),
        _ => codex_non_measured_limit(limit_id, window_label, State::Unavailable),
    }
}

pub fn codex_binding(directory: &Path) -> Result<Option<CodexBinding>, ReadError> {
    let access = Access::load(directory)?;
    Ok(access.codex_binding())
}

pub fn publish_codex(
    directory: &Path,
    binding: &CodexBinding,
    update: CodexUpdate<'_>,
    now: OffsetDateTime,
) -> Result<(), ReadError> {
    let access = Access::load(directory)?;
    let Some(current) = access.codex_binding() else {
        return Err(ReadError::ScopeDenied);
    };
    if current != *binding {
        return Err(ReadError::ScopeDenied);
    }

    let measured = match update {
        CodexUpdate::Measured {
            observed_at,
            windows,
        } => {
            if observed_at > now {
                return Err(ReadError::InvalidInput);
            }
            let mut five_hours = None;
            let mut weekly = None;
            for window in windows {
                if !window.remaining_percent.is_finite()
                    || !(0.0..=100.0).contains(&window.remaining_percent)
                {
                    return Err(ReadError::InvalidInput);
                }
                match window.name {
                    CodexWindowName::FiveHours => {
                        if five_hours.replace(window).is_some() {
                            return Err(ReadError::InvalidInput);
                        }
                    }
                    CodexWindowName::Weekly => {
                        if weekly.replace(window).is_some() {
                            return Err(ReadError::InvalidInput);
                        }
                    }
                }
            }
            Some((observed_at, five_hours, weekly))
        }
        CodexUpdate::Stale | CodexUpdate::Unavailable => None,
    };

    let snapshot_path = directory.join(SNAPSHOT);
    let previous = match fs::symlink_metadata(&snapshot_path) {
        Ok(entry) if !entry.is_file() || reparse_point(&entry) => {
            return Err(ReadError::InvalidSnapshot);
        }
        Ok(_) => match load::<Snapshot>(&snapshot_path) {
            Ok(previous) => Some(previous),
            // A locked file may still hold other routes; replacing it would drop them.
            Err(ReadError::LocalUnavailable) => return Err(ReadError::LocalUnavailable),
            // Damaged content cannot be kept, so the new file takes over.
            Err(_) => None,
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(_) => return Err(ReadError::LocalUnavailable),
    }
    .filter(|prev| access.check_scope(prev).is_ok() && prev.validate(now).is_ok());

    let mut previous_codex = None;
    let mut routes = Vec::new();
    if let Some(prev) = previous {
        for route in prev.routes {
            if route.id == binding.route {
                if route.matches_binding(binding) {
                    previous_codex = Some(route);
                }
            } else if access.allows(&route.id) && access.binding_valid_for_route(&route) {
                routes.push(route);
            }
        }
    }

    let limits = match (update, measured) {
        (CodexUpdate::Measured { .. }, Some((observed_at, five_hours, weekly))) => vec![
            codex_measured_limit(CODEX_LIMIT_5H, "5h", observed_at, now, five_hours),
            codex_measured_limit(CODEX_LIMIT_7D, "7d", observed_at, now, weekly),
        ],
        (CodexUpdate::Stale, _) => vec![
            codex_stale_limit(CODEX_LIMIT_5H, "5h", previous_codex.as_ref()),
            codex_stale_limit(CODEX_LIMIT_7D, "7d", previous_codex.as_ref()),
        ],
        (CodexUpdate::Unavailable, _) | (CodexUpdate::Measured { .. }, None) => vec![
            codex_non_measured_limit(CODEX_LIMIT_5H, "5h", State::Unavailable),
            codex_non_measured_limit(CODEX_LIMIT_7D, "7d", State::Unavailable),
        ],
    };

    routes.push(Route {
        id: binding.route.clone(),
        billing: Billing::Subscription,
        limits,
        binding: Some(binding.binding_token.clone()),
    });

    let snapshot = Snapshot {
        v: VERSION,
        domain_id: access.domain_id,
        environment_id: access.environment_id,
        generated_at: now,
        routes,
    };
    snapshot.validate(now)?;
    write_snapshot_atomic(directory, &snapshot)
}

pub fn read_projection(
    directory: &Path,
    allow: &str,
    now: OffsetDateTime,
) -> Result<Projection, ReadError> {
    let selected: Vec<_> = allow.split(',').collect();
    if !route_set(&selected) {
        return Err(ReadError::InvalidInput);
    }
    let access = Access::load(directory)?;
    if selected.iter().any(|id| !access.allows(id)) {
        return Err(ReadError::ScopeDenied);
    }
    let snapshot: Snapshot = load(&directory.join(SNAPSHOT))?;
    access.check_scope(&snapshot)?;
    snapshot.validate(now)?;
    let mut routes: HashMap<_, _> = snapshot
        .routes
        .into_iter()
        .filter(|route| {
            selected.contains(&route.id.as_str()) && access.binding_valid_for_route(route)
        })
        .map(|route| (route.id.clone(), route))
        .collect();
    let routes = selected
        .into_iter()
        .map(|id| {
            view(
                routes.remove(id).unwrap_or_else(|| Route {
                    id: id.to_owned(),
                    billing: Billing::Unknown,
                    limits: Vec::new(),
                    binding: None,
                }),
                now,
            )
        })
        .collect();
    Ok(Projection {
        v: VERSION,
        dispatch_authorized: false,
        domain_id: snapshot.domain_id,
        environment_id: snapshot.environment_id,
        generated_at: snapshot.generated_at,
        routes,
    })
}

/// Called only by the owner of the managed directory, with already sanitized data.
pub fn publish_snapshot(
    directory: &Path,
    mut snapshot: Snapshot,
    now: OffsetDateTime,
) -> Result<(), ReadError> {
    let access = Access::load(directory)?;
    access.check_scope(&snapshot)?;
    snapshot.validate(now)?;
    snapshot
        .routes
        .retain(|route| access.allows(&route.id) && access.binding_valid_for_route(route));
    write_snapshot_atomic(directory, &snapshot)
}
