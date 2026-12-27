use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File, Metadata},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use time::OffsetDateTime;

const MAX_BYTES: usize = 256 * 1024;
const VERSION: u8 = 1;
const ACCESS: &str = "access.json";
const SNAPSHOT: &str = "snapshot.json";

#[derive(Debug, Clone, Copy)]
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

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Access {
    v: u8,
    domain_id: String,
    environment_id: String,
    allowed_routes: Vec<String>,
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
    #[serde(flatten)]
    route: Route,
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

fn route_set(values: &[&str]) -> bool {
    !values.is_empty()
        && values.len() <= 64
        && values.iter().all(|value| route_id(value))
        && values.iter().collect::<HashSet<_>>().len() == values.len()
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
    fs::OpenOptions::new()
        .read(true)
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
    let metadata = fs::symlink_metadata(path).map_err(|error| {
        if path.file_name().is_some_and(|name| name == ACCESS)
            && error.kind() == io::ErrorKind::NotFound
        {
            ReadError::ScopeDenied
        } else {
            ReadError::LocalUnavailable
        }
    })?;
    if !bounded_regular(&metadata) {
        return Err(ReadError::InvalidSnapshot);
    }
    let file = open_regular(path).map_err(|_| ReadError::LocalUnavailable)?;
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
    RouteView { route, state }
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
        .filter(|route| selected.contains(&route.id.as_str()))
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
    snapshot.routes.retain(|route| access.allows(&route.id));
    let bytes = serde_json::to_vec(&snapshot).map_err(|_| ReadError::InvalidSnapshot)?;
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
    staged
        .persist(path)
        .map_err(|_| ReadError::LocalUnavailable)?;
    Ok(())
}
