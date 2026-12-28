use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fmt,
    fs::{self, File, Metadata, TryLockError},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    thread,
    time::{Duration as StdDuration, Instant},
};
use time::{Duration, OffsetDateTime};

const MAX_BYTES: usize = 256 * 1024;
const VERSION: u8 = 1;
const ACCESS: &str = "access.json";
const SNAPSHOT: &str = "snapshot.json";
const SNAPSHOT_LOCK: &str = "snapshot.lock";
const PUBLISHER_LOCK: &str = "publisher.lock";
const SNAPSHOT_VERSION: u8 = 2;
const SNAPSHOT_ATTEMPTS: usize = 20;
const CODEX_BINDING_DOMAIN: &[u8] = b"quotadesk:codex-account-binding:v1";

pub const CODEX_TTL_SECONDS: i64 = 180;
pub const CLAUDE_TTL_SECONDS: i64 = 600;
pub const ANTIGRAVITY_TTL_SECONDS: i64 = 300;
pub const OPENROUTER_TTL_SECONDS: i64 = 1200;
/// No account is asked more often than this, except right after a renewal. A number less old is
/// as new as an agent can have.
pub const SPACING_SECONDS: u64 = 60;
pub const IDENTIFIER: &str = match option_env!("QUOTADESK_IDENTIFIER") {
    Some(value) => value,
    None => "com.quotadesk.opensource.dev",
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Provider {
    Codex,
    Claude,
    Antigravity,
    OpenRouter,
}

impl Provider {
    pub fn from_route(route: &str) -> Option<Self> {
        match route.split_once(':')?.0 {
            "codex" => Some(Self::Codex),
            "claude" => Some(Self::Claude),
            "antigravity" => Some(Self::Antigravity),
            "openrouter" => Some(Self::OpenRouter),
            _ => None,
        }
    }

    pub const fn ttl(self) -> i64 {
        match self {
            Self::Codex => CODEX_TTL_SECONDS,
            Self::Claude => CLAUDE_TTL_SECONDS,
            Self::Antigravity => ANTIGRAVITY_TTL_SECONDS,
            Self::OpenRouter => OPENROUTER_TTL_SECONDS,
        }
    }

    fn windows(self) -> &'static [&'static str] {
        match self {
            Self::OpenRouter => &["balance"],
            _ => &["5h", "7d"],
        }
    }

    fn source(self) -> Source {
        match self {
            Self::Codex => Source::CodexAppServer,
            Self::Claude => Source::ClaudeUsage,
            Self::Antigravity => Source::AntigravityCli,
            Self::OpenRouter => Source::OpenRouterCredits,
        }
    }

    fn billing(self) -> Billing {
        match self {
            Self::OpenRouter => Billing::Prepaid,
            _ => Billing::Subscription,
        }
    }

    fn unit(self) -> Unit {
        match self {
            Self::OpenRouter => Unit::Usd,
            _ => Unit::Percent,
        }
    }

    fn request(self) -> &'static str {
        match self {
            Self::Codex => "refresh-codex",
            Self::Claude => "refresh-claude",
            Self::Antigravity => "refresh-antigravity",
            Self::OpenRouter => "refresh-openrouter",
        }
    }
}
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
        constant_time_eq(&email_digest(&self.salt, normalized), &self.email_sha256)
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CodexAccount {
    route: String,
    salt: String,
    email_sha256: String,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Access {
    v: u8,
    domain_id: String,
    environment_id: String,
    pub allowed_routes: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    codex_account: Option<CodexAccount>,
}

impl Access {
    pub fn load(directory: &Path) -> Result<Self, ReadError> {
        Self::load_named(directory, ACCESS)
    }

    fn load_named(directory: &Path, name: &str) -> Result<Self, ReadError> {
        if !local_directory(directory) {
            return Err(ReadError::LocalUnavailable);
        }
        let access: Self = parse(&contents_with_delays(&directory.join(name), &[])?)?;
        access.validate()?;
        Ok(access)
    }

    fn validate(&self) -> Result<(), ReadError> {
        if self.v != VERSION || !id(&self.domain_id) || !id(&self.environment_id) {
            return Err(ReadError::InvalidSnapshot);
        }
        let allowed: Vec<_> = self.allowed_routes.iter().map(String::as_str).collect();
        if !route_set(&allowed) {
            return Err(ReadError::ScopeDenied);
        }
        if let Some(codex) = &self.codex_account {
            if !codex_route_id(&codex.route) || !self.allows(&codex.route) {
                return Err(ReadError::ScopeDenied);
            }
            if !valid_salt(&codex.salt) || decode_sha256_hex(&codex.email_sha256).is_none() {
                return Err(ReadError::InvalidSnapshot);
            }
        }
        Ok(())
    }

    pub fn same_scope(&self, other: &Self) -> bool {
        self.domain_id == other.domain_id
            && self.environment_id == other.environment_id
            && self.allowed_routes == other.allowed_routes
    }

    pub fn new_local() -> Result<Self, ReadError> {
        Ok(Self {
            v: VERSION,
            domain_id: "local".into(),
            environment_id: format!("pc-{}", random_hex::<4>()?),
            allowed_routes: [
                "codex:local",
                "claude:local",
                "antigravity:local/gemini",
                "antigravity:local/claude-gpt",
                "openrouter:local",
            ]
            .map(str::to_owned)
            .into(),
            codex_account: None,
        })
    }

    pub fn load_paused(directory: &Path) -> Result<Self, ReadError> {
        Self::load_named(directory, "access-off.json")
    }

    pub fn link_codex(&mut self, email: &str) -> Result<(), ReadError> {
        let route = self
            .codex_account
            .as_ref()
            .map(|entry| entry.route.clone())
            .or_else(|| {
                let mut routes = self
                    .allowed_routes
                    .iter()
                    .filter(|route| codex_route_id(route));
                let route = routes.next()?;
                routes.next().is_none().then(|| route.clone())
            })
            .ok_or(ReadError::ScopeDenied)?;
        let salt = random_hex::<16>()?;
        let email_sha256 = encode_hex(&email_digest(&salt, email));
        self.codex_account = Some(CodexAccount {
            route,
            salt,
            email_sha256,
        });
        Ok(())
    }

    pub fn prepare_directory(directory: &Path) -> Result<(), ReadError> {
        if local_directory(directory) {
            return Ok(());
        }
        if !directory.parent().is_some_and(local_directory) {
            return Err(ReadError::LocalUnavailable);
        }
        fs::create_dir(directory).map_err(|_| ReadError::LocalUnavailable)?;
        if !local_directory(directory) {
            return Err(ReadError::LocalUnavailable);
        }
        Ok(())
    }

    pub fn save(&self, directory: &Path) -> Result<(), ReadError> {
        self.validate()?;
        if !local_directory(directory) {
            return Err(ReadError::LocalUnavailable);
        }
        write_atomic(directory, ACCESS, self).map_err(|(error, _)| error)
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

    pub fn codex_binding(&self) -> Option<CodexBinding> {
        let codex = self.codex_account.as_ref()?;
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
        match (Provider::from_route(&route.id), route.account) {
            (Some(Provider::Codex), Account::Confirmed) => self
                .codex_binding()
                .is_some_and(|binding| route.matches_binding(&binding)),
            (Some(Provider::Codex), Account::LocalLogin) => {
                route.binding.is_none() && route.limits.iter().all(|limit| !limit.measured())
            }
            (_, Account::LocalLogin) => route.binding.is_none(),
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    v: u8,
    domain_id: String,
    environment_id: String,
    #[serde(with = "time::serde::rfc3339")]
    generated_at: OffsetDateTime,
    routes: Vec<Route>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Route {
    id: String,
    billing: Billing,
    account: Account,
    limits: Vec<Limit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    binding: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Account {
    Confirmed,
    LocalLogin,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measurement {
    pub source: Option<Source>,
    pub remaining: f64,
    pub observed_at: OffsetDateTime,
    pub reset_at: Option<OffsetDateTime>,
    pub source_updated_at: Option<OffsetDateTime>,
}

impl Route {
    fn recheck(&mut self, now: OffsetDateTime) {
        for limit in &mut self.limits {
            limit.recheck(now);
        }
    }

    pub fn new(
        id: &str,
        state: State,
        measurements: &[Option<Measurement>],
        binding: Option<&CodexBinding>,
    ) -> Self {
        let provider = Provider::from_route(id).expect("validated route");
        let binding = binding.filter(|binding| provider == Provider::Codex && binding.route == id);
        let limits = provider
            .windows()
            .iter()
            .enumerate()
            .map(|(index, &window)| {
                let mut limit = Limit {
                    limit_id: format!("{}-{index}", &encode_hex(&Sha256::digest(id))[..60]),
                    window: window.into(),
                    unit: provider.unit(),
                    state,
                    remaining: None,
                    source: provider.source(),
                    observed_at: None,
                    expires_at: None,
                    reset_at: None,
                    source_updated_at: None,
                };
                if matches!(state, State::Fresh | State::Stale) {
                    if let Some(measurement) = measurements.get(index).copied().flatten() {
                        limit.remaining = Some(measurement.remaining);
                        limit.source = measurement.source.unwrap_or(limit.source);
                        limit.observed_at = Some(measurement.observed_at);
                        limit.reset_at = measurement.reset_at;
                        limit.source_updated_at = measurement.source_updated_at;
                        limit.set_expiry(provider);
                    } else {
                        limit.state = State::Unknown;
                    }
                }
                limit
            })
            .collect();
        Self {
            id: id.to_owned(),
            billing: provider.billing(),
            account: if binding.is_some() {
                Account::Confirmed
            } else {
                Account::LocalLogin
            },
            limits,
            binding: binding.map(|binding| binding.binding_token.clone()),
        }
    }

    fn matches_binding(&self, binding: &CodexBinding) -> bool {
        self.id == binding.route
            && self.binding.as_deref().is_some_and(|token| {
                constant_time_eq(token.as_bytes(), binding.binding_token.as_bytes())
            })
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Billing {
    Subscription,
    Prepaid,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Limit {
    limit_id: String,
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

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    CodexAppServer,
    ClaudeStatusLine,
    ClaudeT3Cache,
    ClaudeHistory,
    ClaudeUsage,
    AntigravityCli,
    OpenRouterCredits,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Unit {
    Percent,
    Usd,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Fresh,
    Stale,
    Unknown,
    Unavailable,
    Disabled,
    Ambiguous,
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
    account: Account,
    limits: Vec<Limit>,
    state: RouteState,
}

impl RouteView {
    /// Whether it is on and nothing in it was measured after `since`.
    fn outdated(&self, since: OffsetDateTime) -> bool {
        self.limits.iter().all(|limit| {
            !matches!(limit.state, State::Disabled | State::Ambiguous)
                && limit.observed_at.is_none_or(|at| at < since)
        })
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Collector {
    Active,
    Inactive,
}

#[derive(Debug, Serialize)]
pub struct Projection {
    v: u8,
    dispatch_authorized: bool,
    collector: Collector,
    domain_id: String,
    environment_id: String,
    #[serde(with = "time::serde::rfc3339")]
    generated_at: OffsetDateTime,
    routes: Vec<RouteView>,
    /// Only in the answer to a `Refresh`.
    #[serde(skip_serializing_if = "Option::is_none")]
    not_refreshed: Option<Vec<String>>,
}

impl Projection {
    /// Without a state per window, only what is valid now may appear as a number.
    pub fn compact(&self) -> serde_json::Value {
        let routes = self.routes.iter().map(|route| {
            let fresh = || route.limits.iter().filter(|limit| limit.state == State::Fresh);
            let mut projection = serde_json::json!({
                "billing": route.billing,
                "account": route.account,
                "state": route.state,
                "expires_at": fresh().filter_map(|limit| limit.expires_at)
                    .min().and_then(|value| value.format(&time::format_description::well_known::Rfc3339).ok())
            });
            for window in Provider::from_route(&route.id).expect("validated route").windows() {
                projection[*window] = serde_json::json!(
                    fresh().find(|limit| limit.window == *window).and_then(|limit| limit.remaining));
            }
            (route.id.clone(), projection)
        }).collect::<serde_json::Map<_, _>>();
        let mut answer =
            serde_json::json!({ "v": VERSION, "collector": self.collector, "routes": routes });
        if let Some(routes) = &self.not_refreshed {
            answer["not_refreshed"] = serde_json::json!(routes);
        }
        answer
    }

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
    match provider {
        "antigravity" => account
            .split_once('/')
            .is_some_and(|(alias, group)| id(alias) && matches!(group, "gemini" | "claude-gpt")),
        "codex" | "claude" | "openrouter" => id(account),
        _ => false,
    }
}

fn codex_route_id(value: &str) -> bool {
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

fn email_digest(salt: &str, email: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(salt.as_bytes());
    hasher.update(b":");
    hasher.update(email.trim().to_ascii_lowercase().as_bytes());
    hasher.finalize().into()
}

fn random_hex<const N: usize>() -> Result<String, ReadError> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| ReadError::LocalUnavailable)?;
    Ok(encode_hex(&bytes))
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

#[cfg(windows)]
fn open_publisher_lock(path: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x00200000;
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(3)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

#[cfg(unix)]
fn open_publisher_lock(path: &Path) -> io::Result<File> {
    use rustix::fs::{Mode, OFlags, open};
    Ok(open(
        path,
        OFlags::RDWR | OFlags::CREATE | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
        Mode::RUSR | Mode::WUSR,
    )?
    .into())
}

fn bounded_regular(metadata: &Metadata) -> bool {
    metadata.is_file() && !reparse_point(metadata) && metadata.len() <= MAX_BYTES as u64
}

fn parse<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, ReadError> {
    serde_json::from_slice(bytes).map_err(|_| ReadError::InvalidSnapshot)
}

fn contents(path: &Path) -> Result<Vec<u8>, ReadError> {
    contents_with_delays(path, &TRANSIENT_RETRY_DELAYS_MS)
}

fn contents_with_delays(path: &Path, delays: &[u64]) -> Result<Vec<u8>, ReadError> {
    let mut attempt = 0;
    let file = loop {
        let metadata = match fs::symlink_metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if is_transient_replace_error(&error) && attempt < delays.len() => {
                thread::sleep(StdDuration::from_millis(delays[attempt]));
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
            Err(error) if is_transient_replace_error(&error) && attempt < delays.len() => {
                thread::sleep(StdDuration::from_millis(delays[attempt]));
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
    Ok(bytes)
}

impl Limit {
    fn measured(&self) -> bool {
        matches!(self.state, State::Fresh | State::Stale)
    }

    fn set_expiry(&mut self, provider: Provider) {
        self.expires_at = self.observed_at.map(|observed| {
            let deadline = observed.saturating_add(Duration::seconds(provider.ttl()));
            self.reset_at.map_or(deadline, |reset| reset.min(deadline))
        });
    }

    fn valid(&self, generated_at: OffsetDateTime) -> bool {
        let measured = self.measured();
        id(&self.limit_id)
            && id(&self.window)
            && match self.remaining {
                Some(value) => {
                    measured
                        && value.is_finite()
                        && value >= 0.0
                        && (self.unit != Unit::Percent || value <= 100.0)
                }
                None => !measured,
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
        }
    }
}

impl Snapshot {
    fn validate(&self, now: OffsetDateTime) -> Result<(), ReadError> {
        if self.v != SNAPSHOT_VERSION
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
            let provider = Provider::from_route(&route.id).ok_or(ReadError::InvalidSnapshot)?;
            let mut limit_ids = HashSet::new();
            let mut windows = HashSet::new();
            for limit in &route.limits {
                let mut expected = limit.clone();
                expected.set_expiry(provider);
                if !provider.windows().contains(&limit.window.as_str())
                    || !windows.insert(&limit.window)
                    || limit.unit != provider.unit()
                    || (limit.measured() && limit.expires_at != expected.expires_at)
                    || !limit_ids.insert(&limit.limit_id)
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
    route.recheck(now);
    let current = route
        .limits
        .iter()
        .filter(|limit| limit.state == State::Fresh)
        .count();
    let state = if current == 0 {
        RouteState::Unavailable
    } else if current == route.limits.len() {
        RouteState::Fresh
    } else {
        RouteState::Partial
    };
    RouteView {
        id: route.id,
        billing: route.billing,
        account: route.account,
        limits: route.limits,
        state,
    }
}

fn write_atomic(
    directory: &Path,
    name: &str,
    value: &impl Serialize,
) -> Result<(), (ReadError, bool)> {
    let invalid = (ReadError::InvalidSnapshot, false);
    let unavailable = (ReadError::LocalUnavailable, false);
    let bytes = serde_json::to_vec(value).map_err(|_| invalid)?;
    if bytes.len() > MAX_BYTES {
        return Err(invalid);
    }
    let path = directory.join(name);
    match fs::symlink_metadata(&path) {
        Ok(entry) if !entry.is_file() || reparse_point(&entry) => return Err(invalid),
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            return Err((
                ReadError::LocalUnavailable,
                is_transient_replace_error(&error),
            ));
        }
        _ => {}
    }
    let mut staged = tempfile::NamedTempFile::new_in(directory).map_err(|_| unavailable)?;
    staged
        .write_all(&bytes)
        .and_then(|()| staged.as_file().sync_all())
        .map_err(|_| unavailable)?;
    replace(staged, &path).map_err(|error| {
        (
            ReadError::LocalUnavailable,
            is_transient_replace_error(&error),
        )
    })?;
    Ok(())
}

#[cfg(not(windows))]
fn replace(staged: tempfile::NamedTempFile, path: &Path) -> io::Result<()> {
    staged
        .persist(path)
        .map(|_| ())
        .map_err(|error| error.error)
}

#[cfg(windows)]
fn replace(staged: tempfile::NamedTempFile, path: &Path) -> io::Result<()> {
    use std::os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{
        DELETE, FILE_FLAG_OPEN_REPARSE_POINT, FILE_RENAME_INFO, FileRenameInfoEx,
        SetFileInformationByHandle,
    };
    let open_for_rename = |path: &Path| {
        fs::OpenOptions::new()
            .access_mode(DELETE)
            .share_mode(7)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
    };
    // The extended rename keeps existing readers on the old file. Require delete sharing.
    let destination = match open_for_rename(path) {
        Ok(file) if bounded_regular(&file.metadata()?) => Some(file),
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid destination",
            ));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let source = open_for_rename(staged.path())?;
    let name: Vec<u16> = path.as_os_str().encode_wide().collect();
    let offset = std::mem::offset_of!(FILE_RENAME_INFO, FileName);
    let length = name.len() * std::mem::size_of::<u16>();
    // Windows ignores `FileNameLength` and reads the name until its NUL.
    let bytes = offset + length + std::mem::size_of::<u16>();
    let mut storage = vec![
        0usize;
        bytes
            .max(std::mem::size_of::<FILE_RENAME_INFO>())
            .div_ceil(std::mem::size_of::<usize>())
    ];
    let info = storage.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    // The aligned buffer includes the fixed header and the variable UTF-16 name.
    let renamed = unsafe {
        (*info).Anonymous.Flags = 0x1 | 0x2;
        (*info).FileNameLength = length as u32;
        std::ptr::copy_nonoverlapping(
            name.as_ptr(),
            info.cast::<u8>().add(offset).cast::<u16>(),
            name.len(),
        );
        SetFileInformationByHandle(
            source.as_raw_handle(),
            FileRenameInfoEx,
            info.cast(),
            bytes as u32,
        )
    };
    if renamed != 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    if matches!(error.raw_os_error(), Some(1 | 50 | 87)) {
        // Older filesystems can still publish when all reader handles are closed.
        drop(destination);
        drop(source);
        return staged
            .persist(path)
            .map(|_| ())
            .map_err(|error| error.error);
    }
    Err(error)
}

struct FileLock(File);

impl Drop for FileLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

impl FileLock {
    fn acquire(path: &Path) -> Result<Self, ReadError> {
        let file = open_publisher_lock(path).map_err(|_| ReadError::LocalUnavailable)?;
        if !file.metadata().is_ok_and(|meta| bounded_regular(&meta)) {
            return Err(ReadError::InvalidSnapshot);
        }
        for delay in TRANSIENT_RETRY_DELAYS_MS {
            match file.try_lock() {
                Ok(()) => return Ok(Self(file)),
                Err(TryLockError::WouldBlock) => thread::sleep(StdDuration::from_millis(delay)),
                Err(TryLockError::Error(_)) => break,
            }
        }
        Err(ReadError::LocalUnavailable)
    }

    fn names(&self, path: &Path) -> bool {
        let Ok(metadata) = fs::symlink_metadata(path) else {
            return false;
        };
        if !bounded_regular(&metadata) {
            return false;
        }
        // Windows denies deletion while the publisher has the handle open.
        #[cfg(windows)]
        {
            true
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            self.0
                .metadata()
                .is_ok_and(|owned| owned.dev() == metadata.dev() && owned.ino() == metadata.ino())
        }
    }
}

fn active(directory: &Path) -> bool {
    let Ok(file) = open_regular(&directory.join(SNAPSHOT_LOCK)) else {
        return false;
    };
    if !file
        .metadata()
        .is_ok_and(|metadata| bounded_regular(&metadata))
    {
        return false;
    }
    match file.try_lock_shared() {
        Err(TryLockError::WouldBlock) => true,
        Ok(()) => {
            let _ = file.unlock();
            false
        }
        Err(TryLockError::Error(_)) => false,
    }
}

/// The owner of the managed directory. The application serializes its publications here.
pub struct Publisher {
    directory: PathBuf,
    /// Held from the first publication to the end: another process must not write here, not
    /// even while nothing is published.
    owner: Option<FileLock>,
    /// Held only while the file has what the application knows.
    locked: Option<FileLock>,
}

impl Publisher {
    pub fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            owner: None,
            locked: None,
        }
    }

    pub fn withdraw(&mut self) {
        self.locked.take();
    }

    pub fn publish(&mut self, routes: &[Route], now: OffsetDateTime) -> Result<(), ReadError> {
        let result = self.try_publish(routes, now);
        if result.is_err() {
            self.withdraw();
        }
        result
    }

    fn try_publish(&mut self, routes: &[Route], now: OffsetDateTime) -> Result<(), ReadError> {
        let directory = &self.directory;
        if !local_directory(directory) {
            return Err(ReadError::LocalUnavailable);
        }
        let access: Access = parse(&contents_with_delays(&directory.join(ACCESS), &[])?)?;
        access.validate()?;
        let owner_path = directory.join(PUBLISHER_LOCK);
        if !self
            .owner
            .as_ref()
            .is_some_and(|lock| lock.names(&owner_path))
        {
            self.owner = None;
            self.owner = Some(FileLock::acquire(&owner_path)?);
        }
        let lock_path = directory.join(SNAPSHOT_LOCK);
        if self
            .locked
            .as_ref()
            .is_some_and(|lock| !lock.names(&lock_path))
        {
            self.locked.take();
        }
        let snapshot = Snapshot {
            v: SNAPSHOT_VERSION,
            generated_at: now,
            domain_id: access.domain_id.clone(),
            environment_id: access.environment_id.clone(),
            routes: routes
                .iter()
                .filter(|route| access.allows(&route.id) && access.binding_valid_for_route(route))
                .cloned()
                .map(|mut route| {
                    route.recheck(now);
                    route
                })
                .collect(),
        };
        snapshot.validate(now)?;
        let mut delays = TRANSIENT_RETRY_DELAYS_MS.into_iter();
        loop {
            match write_atomic(directory, SNAPSHOT, &snapshot) {
                Ok(()) => break,
                Err((error, retry)) => {
                    self.locked.take();
                    let Some(delay) = delays.next().filter(|_| retry) else {
                        return Err(error);
                    };
                    thread::sleep(StdDuration::from_millis(delay));
                    if parse::<Access>(&contents_with_delays(&directory.join(ACCESS), &[])?)?
                        != access
                    {
                        return Err(ReadError::ScopeDenied);
                    }
                }
            }
        }
        if self.locked.is_none() {
            self.locked = Some(FileLock::acquire(&lock_path)?);
        }
        if !self
            .locked
            .as_ref()
            .is_some_and(|lock| lock.names(&lock_path))
            || parse::<Access>(&contents_with_delays(&directory.join(ACCESS), &[])?)? != access
        {
            return Err(ReadError::LocalUnavailable);
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub enum Selection<'a> {
    All,
    Routes(&'a [&'a str]),
}

pub fn read_projection(
    directory: &Path,
    selection: Selection<'_>,
    now: OffsetDateTime,
) -> Result<Projection, ReadError> {
    let started = std::time::Instant::now();
    if let Selection::Routes(selected) = selection
        && !route_set(selected)
    {
        return Err(ReadError::InvalidInput);
    }
    let access = Access::load(directory)?;
    let all: Vec<_> = access.allowed_routes.iter().map(String::as_str).collect();
    let selected = match selection {
        Selection::All => &all,
        Selection::Routes(selected) => selected,
    };
    if selected.iter().any(|id| !access.allows(id)) {
        return Err(ReadError::ScopeDenied);
    }
    let path = directory.join(SNAPSHOT);
    let read = || {
        if fs::symlink_metadata(&path).is_err_and(|error| error.kind() == io::ErrorKind::NotFound) {
            Ok(None)
        } else {
            contents(&path).map(Some)
        }
    };
    let mut first = read()?;
    for _ in 0..SNAPSHOT_ATTEMPTS {
        let held = active(directory);
        let second = read()?;
        if first != second {
            first = second;
            continue;
        }
        if Access::load(directory)? != access {
            return Err(ReadError::ScopeDenied);
        }
        let snapshot = second.as_deref().map(parse::<Snapshot>).transpose()?;
        if let Some(snapshot) = &snapshot {
            snapshot.validate(now + started.elapsed())?;
            access.check_scope(snapshot)?;
        }
        let generated_at = snapshot
            .as_ref()
            .map_or(OffsetDateTime::UNIX_EPOCH, |snap| snap.generated_at);
        let collected = held && snapshot.is_some();
        let mut routes: HashMap<_, _> = snapshot
            .filter(|_| collected)
            .into_iter()
            .flat_map(|snapshot| snapshot.routes)
            .filter(|route| access.binding_valid_for_route(route))
            .map(|route| (route.id.clone(), route))
            .collect();
        return Ok(Projection {
            v: VERSION,
            dispatch_authorized: false,
            collector: if collected {
                Collector::Active
            } else {
                Collector::Inactive
            },
            domain_id: access.domain_id,
            environment_id: access.environment_id,
            generated_at,
            routes: selected
                .iter()
                .map(|id| {
                    let route = routes
                        .remove(*id)
                        .unwrap_or_else(|| Route::new(id, State::Unavailable, &[], None));
                    view(route, now)
                })
                .collect(),
            not_refreshed: None,
        });
    }
    Err(ReadError::LocalUnavailable)
}

/// Whether an agent waits for `provider` to be read again.
pub fn refresh_requested(directory: &Path, provider: Provider) -> bool {
    fs::symlink_metadata(directory.join(provider.request())).is_ok_and(|metadata| {
        // Windows refuses to remove read-only files, so they cannot carry a request.
        bounded_regular(&metadata) && !(cfg!(windows) && metadata.permissions().readonly())
    })
}

/// Tells the agents that asked for `provider` not to wait any longer.
pub fn answer_refresh(directory: &Path, provider: Provider) {
    let _ = fs::remove_file(directory.join(provider.request()));
}

/// An agent asks for numbers less than a minute old. It leaves an empty file for each provider
/// without them. The application decides whether to ask the service, and removes the file when
/// it has nothing newer to give.
pub struct Refresh<'a> {
    directory: &'a Path,
    selection: Selection<'a>,
    since: OffsetDateTime,
    waiting: Vec<Provider>,
    deadline: Instant,
}

impl<'a> Refresh<'a> {
    pub fn ask(
        directory: &'a Path,
        selection: Selection<'a>,
        limit: StdDuration,
    ) -> Result<Self, ReadError> {
        let now = OffsetDateTime::now_utc();
        let since = now - StdDuration::from_secs(SPACING_SECONDS);
        let projection = read_projection(directory, selection, now)?;
        let mut waiting = Vec::new();
        if matches!(projection.collector, Collector::Active) {
            for route in projection.routes {
                let provider = Provider::from_route(&route.id).expect("validated route");
                if !route.outdated(since) || waiting.contains(&provider) {
                    continue;
                }
                match File::create_new(directory.join(provider.request())) {
                    Err(error) if error.kind() != io::ErrorKind::AlreadyExists => {}
                    _ => waiting.push(provider),
                }
            }
        }
        Ok(Self {
            directory,
            selection,
            since,
            waiting,
            deadline: Instant::now() + limit,
        })
    }

    /// Whether there is nothing left to wait for.
    pub fn settled(&mut self) -> bool {
        self.waiting
            .retain(|provider| refresh_requested(self.directory, *provider));
        self.waiting.is_empty() || Instant::now() >= self.deadline || !active(self.directory)
    }

    /// What there is now, and which routes did not get a new number.
    pub fn read(&self) -> Result<Projection, ReadError> {
        let mut projection =
            read_projection(self.directory, self.selection, OffsetDateTime::now_utc())?;
        let outdated = projection
            .routes
            .iter()
            .filter(|route| route.outdated(self.since));
        projection.not_refreshed = Some(outdated.map(|route| route.id.clone()).collect());
        Ok(projection)
    }
}

pub fn pause_access(directory: &Path) -> Result<(), ReadError> {
    if !local_directory(directory) {
        return if fs::symlink_metadata(directory)
            .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
        {
            Ok(())
        } else {
            Err(ReadError::LocalUnavailable)
        };
    }
    let path = directory.join(ACCESS);
    let paused = directory.join("access-off.json");
    if fs::symlink_metadata(&paused).is_ok_and(|meta| !bounded_regular(&meta)) {
        return Err(ReadError::InvalidSnapshot);
    }
    match fs::symlink_metadata(&path) {
        Ok(meta) if !bounded_regular(&meta) => return Err(ReadError::InvalidSnapshot),
        Ok(_) => fs::rename(&path, paused).map_err(|_| ReadError::LocalUnavailable)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(_) => return Err(ReadError::LocalUnavailable),
    }
    let snapshot = directory.join(SNAPSHOT);
    match fs::symlink_metadata(&snapshot) {
        Ok(meta) if bounded_regular(&meta) => {
            fs::remove_file(snapshot).map_err(|_| ReadError::LocalUnavailable)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        _ => Err(ReadError::LocalUnavailable),
    }
}
