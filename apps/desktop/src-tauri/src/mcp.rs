use crate::{
    claude_usage::Setup,
    codex::{QuotaByAccount, QuotaSnapshot},
    connections::{LocalDatabase, ProviderConnection},
};
use async_trait::async_trait;
use rmcp::{
    RoleClient, ServiceExt,
    model::{CallToolRequestParams, ClientConfig},
    service::RunningService,
    transport::{
        StreamableHttpClientTransport,
        auth::{
            AuthClient, AuthError, AuthorizationManager, AuthorizationRequest,
            AuthorizationSession, CredentialStore, StoredCredentials,
        },
        streamable_http_client::StreamableHttpClientTransportConfig,
    },
};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    net::SocketAddr,
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::TcpListener,
    time::timeout,
};
use zeroize::Zeroize;

const MCP_TIMEOUT: Duration = Duration::from_secs(35);
const OAUTH_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const CALLBACK_REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_CALLBACK_BYTES: usize = 16 * 1024;
const MAX_RESULT_BYTES: usize = 1024 * 1024;

#[derive(Clone)]
struct CachedQuota {
    /// `None` when the next reading is due, whatever the age of this one.
    at: Option<Instant>,
    snapshot: QuotaSnapshot,
}

#[derive(Clone, Copy)]
struct ErrorCooldown {
    until: Instant,
    failures: u32,
}

/// One reading, from the stored credential to the answer.
pub const READ_LIMIT: Duration = Duration::from_secs(70);
/// Longer than one reading, so whoever waits gets its answer.
const CLAIM_LIMIT: Duration = Duration::from_secs(75);
/// Changing the login waits for longer than any reading takes: the authorization cannot be
/// used twice.
const LOGIN_CLAIM_LIMIT: Duration = Duration::from_secs(90);

/// How the last reading of a connection ended, for whoever was waiting for it.
struct Attempt {
    ended: Instant,
    error: Option<String>,
}

/// One reading per connection. Released on drop, so a cancelled reading never leaves the
/// connection marked as busy.
struct InFlight<'a> {
    set: &'a Mutex<HashSet<String>>,
    id: String,
}

impl<'a> InFlight<'a> {
    fn begin(set: &'a Mutex<HashSet<String>>, id: &str) -> Option<Self> {
        set.lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(id.to_owned())
            .then(|| Self {
                set,
                id: id.to_owned(),
            })
    }
}

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        self.set
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&self.id);
    }
}

#[derive(Default)]
pub struct McpQuotaCache {
    snapshots: Mutex<HashMap<String, CachedQuota>>,
    in_flight: Mutex<HashSet<String>>,
    error_cooldowns: Mutex<HashMap<String, ErrorCooldown>>,
    attempts: Mutex<HashMap<String, Attempt>>,
    /// Goes up each time a login starts to change.
    logins: AtomicU64,
    login_updates: Mutex<()>,
}

impl McpQuotaCache {
    /// Takes the turn to read a connection, waiting for a reading already running.
    async fn claim(&self, id: &str, limit: Duration) -> Result<InFlight<'_>, String> {
        let deadline = Instant::now() + limit;
        loop {
            if let Some(claim) = InFlight::begin(&self.in_flight, id) {
                return Ok(claim);
            }
            if Instant::now() >= deadline {
                return Err(
                    "A consulta ainda está em andamento. Tente de novo em instantes.".into(),
                );
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    fn login_lock(&self) -> MutexGuard<'_, ()> {
        self.login_updates
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    fn finish_current(
        &self,
        id: &str,
        generation: u64,
        result: Result<QuotaSnapshot, String>,
    ) -> Result<QuotaSnapshot, String> {
        let _login = self.login_lock();
        if self.logins.load(Ordering::Acquire) != generation {
            return Err("A conta mudou durante a consulta".into());
        }
        self.finish(id, result)
    }

    /// Keeps what a reading brought. Called while its claim is held.
    fn finish(
        &self,
        id: &str,
        result: Result<QuotaSnapshot, String>,
    ) -> Result<QuotaSnapshot, String> {
        match &result {
            Ok(snapshot) => {
                if let Ok(mut cooldowns) = self.error_cooldowns.lock() {
                    cooldowns.remove(id);
                }
                self.lock().insert(
                    id.to_owned(),
                    CachedQuota {
                        at: Some(Instant::now()),
                        snapshot: snapshot.clone(),
                    },
                );
            }
            // The card must not go on showing the balance as current, nor ask again at once:
            // whoever asked for this reading shows its outcome from here.
            Err(message) => {
                self.mark_read_failed(id, message.clone());
                self.wait_after_failure(id);
            }
        }
        self.attempts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(
                id.to_owned(),
                Attempt {
                    ended: Instant::now(),
                    error: result.as_ref().err().cloned(),
                },
            );
        result
    }

    fn wait_after_failure(&self, id: &str) {
        let mut cooldowns = self
            .error_cooldowns
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let now = Instant::now();
        // Asked by hand during the wait: the next automatic reading stays when it was.
        if cooldowns.get(id).is_some_and(|waiting| now < waiting.until) {
            return;
        }
        let failures = cooldowns.get(id).map_or(0, |last| last.failures) + 1;
        let steps = [120, 300, 900, 1800];
        let delay = steps[(failures as usize - 1).min(steps.len() - 1)];
        cooldowns.insert(
            id.to_owned(),
            ErrorCooldown {
                until: now + Duration::from_secs(delay),
                failures,
            },
        );
    }

    /// Why the last reading of a connection failed.
    fn last_error(&self, id: &str) -> Option<String> {
        self.attempts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(id)
            .and_then(|attempt| attempt.error.clone())
    }

    /// The answer of a reading that ended after `asked`, good or bad.
    fn answered_since(&self, id: &str, asked: Instant) -> Option<Result<QuotaSnapshot, String>> {
        let error = {
            let attempts = self
                .attempts
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let attempt = attempts.get(id).filter(|attempt| attempt.ended >= asked)?;
            attempt.error.clone()
        };
        match error {
            Some(error) => Some(Err(error)),
            None => self
                .lock()
                .get(id)
                .map(|cached| Ok(cached.snapshot.clone())),
        }
    }

    /// `login` authorizes and makes the first reading. The balance of the previous account
    /// goes before the credential changes, with no other reading running, so nothing that
    /// fails from there on can leave it on the card. `changing` tells the panel at that moment.
    async fn change_login(
        &self,
        id: &str,
        changing: impl FnOnce(),
        login: impl Future<Output = Result<QuotaSnapshot, String>>,
    ) -> Result<QuotaSnapshot, String> {
        let _claim = self.claim(id, LOGIN_CLAIM_LIMIT).await?;
        let generation = {
            let _login = self.login_lock();
            self.clear_connection(id)
        };
        changing();
        self.finish_current(id, generation, login.await)
    }

    /// One reading, shared with whoever asked while another was running.
    async fn read_now(
        &self,
        id: &str,
        read: impl Future<Output = Result<QuotaSnapshot, String>>,
    ) -> Result<QuotaSnapshot, String> {
        let asked = Instant::now();
        let _claim = self.claim(id, CLAIM_LIMIT).await?;
        if let Some(answer) = self.answered_since(id, asked) {
            return answer;
        }
        let generation = self.logins.load(Ordering::Acquire);
        self.finish_current(id, generation, read.await)
    }

    fn mark_read_failed(&self, id: &str, message: String) -> QuotaSnapshot {
        if let Some(cached) = self.lock().get_mut(id) {
            cached.snapshot.stale = !cached.snapshot.windows.is_empty();
            cached.snapshot.setup = login_needed(&message);
            cached.snapshot.error = Some(message);
            return cached.snapshot.clone();
        }
        unavailable(&message)
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, CachedQuota>> {
        self.snapshots
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn connection_status(
        &self,
        db: &LocalDatabase,
        provider_id: &str,
    ) -> (&'static str, String) {
        let Ok(connections) = db.list() else {
            return ("unknown", "Não foi possível ler as conexões locais".into());
        };
        let active = connections
            .iter()
            .filter(|item| {
                item.enabled && item.provider_id == provider_id && item.option_id == "credits"
            })
            .collect::<Vec<_>>();
        if active.is_empty() {
            return ("unknown", "Adicione uma conexão de créditos".into());
        }
        let snapshots = self.lock();
        let connected = active.iter().any(|item| {
            snapshots
                .get(&item.id)
                .is_some_and(|cached| !cached.snapshot.windows.is_empty())
        });
        if connected {
            (
                "idle",
                "Conta conectada · créditos lidos sob demanda".into(),
            )
        } else {
            (
                "unknown",
                "Conexão cadastrada · autorize no navegador".into(),
            )
        }
    }

    /// The next reading asks the provider. The wait after a failure stays.
    pub fn make_due(&self) {
        for cached in self.lock().values_mut() {
            cached.at = None;
        }
    }

    pub fn forget(&self, id: &str) {
        let _login = self.login_lock();
        self.clear_connection(id);
    }

    fn clear_connection(&self, id: &str) -> u64 {
        self.lock().remove(id);
        if let Ok(mut cooldowns) = self.error_cooldowns.lock() {
            cooldowns.remove(id);
        }
        if let Ok(mut attempts) = self.attempts.lock() {
            attempts.remove(id);
        }
        self.logins.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub async fn read_provider(&self, db: &LocalDatabase, provider_id: &str) -> QuotaByAccount {
        let read = |connection| async move { read_connection(db, &connection).await };
        self.for_current_logins(|| self.gather(db, provider_id, read))
            .await
    }

    /// Gathering waits for each connection in turn. If the login of one already gathered
    /// changes meanwhile, its balance is of the previous account: gathers again.
    async fn for_current_logins<T, F: Future<Output = T>>(&self, gather: impl Fn() -> F) -> T {
        loop {
            let logins = self.logins.load(Ordering::Acquire);
            let gathered = gather().await;
            if logins == self.logins.load(Ordering::Acquire) {
                return gathered;
            }
        }
    }

    async fn gather<F: Future<Output = Result<QuotaSnapshot, String>>>(
        &self,
        db: &LocalDatabase,
        provider_id: &str,
        read_connection: impl Fn(ProviderConnection) -> F,
    ) -> QuotaByAccount {
        let nothing = |message: &str| QuotaByAccount {
            card: QuotaSnapshot {
                sequence: crate::codex::next_sequence(),
                ..unavailable(message)
            },
            ..QuotaByAccount::default()
        };
        if provider_id != "openrouter" {
            return nothing("Provider MCP não suportado");
        }
        let connections = match db.list() {
            Ok(items) => items
                .into_iter()
                .filter(|item| item.enabled && item.provider_id == provider_id)
                .collect::<Vec<_>>(),
            Err(error) => return nothing(&error),
        };
        if connections.is_empty() {
            return nothing("Adicione e ative uma conexão deste provider");
        }
        let interval = OPENROUTER_CACHE_FOR;
        let mut read = Vec::new();
        for connection in connections {
            // Claimed before looking at the cache: a reading that has just finished elsewhere
            // is then seen here instead of being made again.
            let claim = InFlight::begin(&self.in_flight, &connection.id);
            let cached = self.lock().get(&connection.id).cloned();
            let in_cooldown = self
                .error_cooldowns
                .lock()
                .ok()
                .and_then(|map| map.get(&connection.id).copied())
                .is_some_and(|cooldown| Instant::now() < cooldown.until);
            // A balance that a failure made old is due as soon as the wait ends.
            let is_fresh = cached.as_ref().is_some_and(|item| {
                item.at.is_some_and(|at| at.elapsed() < interval) && !item.snapshot.stale
            });
            let snapshot = if is_fresh || in_cooldown || claim.is_none() {
                cached.map(|item| item.snapshot).unwrap_or_else(|| {
                    if in_cooldown {
                        unavailable(&self.last_error(&connection.id).unwrap_or_else(|| {
                            "Aguardando intervalo após falha anterior".to_owned()
                        }))
                    } else {
                        unavailable("Consulta em andamento")
                    }
                })
            } else {
                let generation = self.logins.load(Ordering::Acquire);
                let result = read_connection(connection.clone()).await;
                match self.finish_current(&connection.id, generation, result) {
                    Ok(snapshot) => snapshot,
                    Err(message) => self
                        .lock()
                        .get(&connection.id)
                        .map(|cached| cached.snapshot.clone())
                        .unwrap_or_else(|| unavailable(&message)),
                }
            };
            read.push((connection, snapshot));
        }
        self.combine(read)
    }

    /// Reading one connection after another takes a while: what the cache has now is at least
    /// as new as what each of them answered.
    fn combine(&self, read: Vec<(ProviderConnection, QuotaSnapshot)>) -> QuotaByAccount {
        let cached = self.lock();
        let mut result = QuotaSnapshot {
            sequence: crate::codex::next_sequence(),
            ..QuotaSnapshot::default()
        };
        let mut accounts = BTreeMap::new();
        for (connection, answer) in read {
            let snapshot = cached
                .get(&connection.id)
                .map_or(answer, |cached| cached.snapshot.clone());
            accounts.insert(connection.id, snapshot.clone());
            result
                .windows
                .extend(snapshot.windows.into_iter().map(|mut window| {
                    window.label = format!("{} · {}", connection.display_name, window.label);
                    window
                }));
            result.checked_at = crate::codex::older(result.checked_at, snapshot.checked_at);
            result.last_attempt_at = result.last_attempt_at.max(snapshot.last_attempt_at);
            result.source_updated_at =
                crate::codex::older(result.source_updated_at, snapshot.source_updated_at);
            result.stale |= snapshot.stale;
            if result.error.is_none() {
                result.error = snapshot.error;
            }
        }
        QuotaByAccount {
            card: result,
            accounts,
        }
    }

    pub async fn connect(
        &self,
        db: &LocalDatabase,
        connection: &ProviderConnection,
        changing: impl FnOnce(),
    ) -> Result<QuotaSnapshot, String> {
        if !connection.enabled
            || connection.provider_id != "openrouter"
            || connection.option_id != "credits"
        {
            return Err("Ative uma conexão de créditos do OpenRouter".into());
        }
        let endpoint = endpoint_for(&connection.provider_id)?;
        let callback = TcpListener::bind(("127.0.0.1", 0))
            .await
            .map_err(|_| "Não foi possível abrir o retorno OAuth local".to_owned())?;
        let address = callback
            .local_addr()
            .map_err(|_| "Retorno OAuth local indisponível".to_owned())?;
        let redirect = format!("http://127.0.0.1:{}/oauth/callback", address.port());
        let store = OAuthCredentialStore::new(db.clone(), connection.id.clone());
        let mut manager = AuthorizationManager::new(endpoint).await.map_err(|_| {
            "Não foi possível descobrir a autenticação OAuth do provider".to_owned()
        })?;
        manager.set_credential_store(store);
        let metadata = manager
            .resolve_metadata()
            .await
            .map_err(|_| "O provider não publicou metadados OAuth compatíveis".to_owned())?;
        manager.set_metadata(metadata.metadata);
        let session = AuthorizationSession::new(
            manager,
            AuthorizationRequest::new(&redirect).with_client_name("QuotaDesk"),
        )
        .await
        .map_err(|(_, _)| "O provider recusou o registro OAuth do QuotaDesk".to_owned())?;
        let authorization_url = url::Url::parse(session.get_authorization_url())
            .map_err(|_| "URL de autorização inválida".to_owned())?;
        if authorization_url.scheme() != "https" || authorization_url.host_str().is_none() {
            return Err("O provider retornou uma URL de autorização insegura".into());
        }
        open_external_url(authorization_url.as_str())?;
        let callback_url = zeroize::Zeroizing::new(
            timeout(OAUTH_TIMEOUT, accept_callback(callback, address))
                .await
                .map_err(|_| "Login OAuth expirou após 15 minutos".to_owned())??,
        );
        if !still_enabled(db, &connection.id)? {
            return Err(
                "Esta conta foi desligada durante o login. Ligue-a e conecte de novo".into(),
            );
        }
        self.change_login(&connection.id, changing, async move {
            timeout(
                MCP_TIMEOUT,
                session.handle_callback_url(callback_url.as_str()),
            )
            .await
            .map_err(|_| "O provider demorou para concluir a autorização".to_owned())?
            .map_err(|_| "O provider recusou ou não concluiu a autorização".to_owned())?;
            let client = build_mcp_client_async(endpoint, session.auth_manager).await?;
            read_mcp_tool(client, &connection.provider_id).await
        })
        .await
    }

    pub async fn verify_connection(
        &self,
        db: &LocalDatabase,
        connection: &ProviderConnection,
    ) -> Result<QuotaSnapshot, String> {
        if !is_credit_connection(connection) {
            return Err(
                "A verificação MCP aceita apenas conexões de créditos do OpenRouter".into(),
            );
        }
        self.read_now(&connection.id, read_connection(db, connection))
            .await
    }
}

/// A login takes minutes in the browser, and the account may be turned off meanwhile.
fn still_enabled(db: &LocalDatabase, id: &str) -> Result<bool, String> {
    let connections = db.list()?;
    Ok(connections
        .iter()
        .any(|connection| connection.id == id && connection.enabled))
}

fn is_credit_connection(connection: &ProviderConnection) -> bool {
    connection.option_id == "credits" && connection.provider_id == "openrouter"
}

struct OAuthCredentialStore {
    database: LocalDatabase,
    connection_id: String,
}

impl OAuthCredentialStore {
    fn new(database: LocalDatabase, connection_id: String) -> Self {
        Self {
            database,
            connection_id,
        }
    }
}

#[async_trait]
impl CredentialStore for OAuthCredentialStore {
    async fn load(&self) -> Result<Option<StoredCredentials>, AuthError> {
        let Some(mut secret) = self
            .database
            .credential(&self.connection_id)
            .map_err(store_error)?
        else {
            return Ok(None);
        };
        let parsed = serde_json::from_slice(secret.expose())
            .map_err(|_| store_error("credencial OAuth local inválida"))?;
        secret.clear();
        Ok(Some(parsed))
    }

    async fn save(&self, credentials: StoredCredentials) -> Result<(), AuthError> {
        let mut payload = serde_json::to_vec(&credentials)
            .map_err(|_| store_error("não foi possível serializar credenciais OAuth"))?;
        let result = self
            .database
            .store_credential(&self.connection_id, &payload)
            .map_err(store_error);
        payload.zeroize();
        result
    }

    async fn clear(&self) -> Result<(), AuthError> {
        self.database
            .clear_credential(&self.connection_id)
            .map_err(store_error)
    }
}

fn store_error(error: impl std::fmt::Display) -> AuthError {
    AuthError::CredentialStoreError(error.to_string())
}

async fn accept_callback(listener: TcpListener, address: SocketAddr) -> Result<String, String> {
    accept_callback_with_timeout(listener, address, CALLBACK_REQUEST_TIMEOUT).await
}

async fn accept_callback_with_timeout(
    listener: TcpListener,
    address: SocketAddr,
    request_timeout: Duration,
) -> Result<String, String> {
    loop {
        let (mut stream, peer) = listener
            .accept()
            .await
            .map_err(|_| "Falha ao receber retorno OAuth".to_owned())?;
        if !peer.ip().is_loopback() {
            continue;
        }
        let callback = match read_callback_request(&mut stream, address, request_timeout).await {
            Ok(Some(callback)) => callback,
            Ok(None) => continue,
            Err(error) => return Err(error),
        };
        return Ok(callback);
    }
}

struct ZeroizingBuffer(Vec<u8>);

impl Drop for ZeroizingBuffer {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

async fn read_callback_request<S>(
    stream: &mut S,
    address: SocketAddr,
    request_timeout: Duration,
) -> Result<Option<String>, String>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut request = ZeroizingBuffer(vec![0u8; MAX_CALLBACK_BYTES]);
    let mut used = 0;
    let read_result = timeout(request_timeout, async {
        while used < request.0.len() {
            let read = match stream.read(&mut request.0[used..]).await {
                Ok(read) => read,
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::ConnectionReset
                            | std::io::ErrorKind::ConnectionAborted
                            | std::io::ErrorKind::BrokenPipe
                    ) =>
                {
                    return Ok::<_, String>(None);
                }
                Err(_) => return Err("Falha ao ler retorno OAuth".to_owned()),
            };
            if read == 0 {
                break;
            }
            used += read;
            if request.0[..used]
                .windows(4)
                .any(|window| window == b"\r\n\r\n")
            {
                return Ok::<_, String>(Some(used));
            }
        }
        Ok(None)
    })
    .await;
    used = match read_result {
        Ok(Ok(Some(used))) => used,
        Ok(Ok(None)) => {
            write_callback_response(
                stream,
                431,
                "Retorno muito grande ou incompleto. Volte ao QuotaDesk.",
            )
            .await;
            return Ok(None);
        }
        Ok(Err(error)) => return Err(error),
        Err(_) => {
            write_callback_response(stream, 408, "Retorno expirado. Volte ao QuotaDesk.").await;
            return Ok(None);
        }
    };

    let first_line = request.0[..used]
        .split(|byte| *byte == b'\n')
        .next()
        .unwrap_or_default();
    let line = match std::str::from_utf8(first_line) {
        Ok(line) => line.trim_end_matches('\r'),
        Err(_) => {
            write_callback_response(stream, 400, "Retorno inválido. Volte ao QuotaDesk.").await;
            return Ok(None);
        }
    };
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or_default();
    let path = parts.next().unwrap_or_default();
    if method != "GET" || !path.starts_with("/oauth/callback?") || path.len() > 8192 {
        write_callback_response(stream, 400, "Retorno inválido. Volte ao QuotaDesk.").await;
        return Ok(None);
    }
    let base = format!("http://127.0.0.1:{}/", address.port());
    let callback = match url::Url::parse(&base).and_then(|base| base.join(path)) {
        Ok(callback) => callback,
        Err(_) => {
            write_callback_response(stream, 400, "Retorno inválido. Volte ao QuotaDesk.").await;
            return Ok(None);
        }
    };
    if callback.path() != "/oauth/callback"
        || callback.host_str() != Some("127.0.0.1")
        || callback.port() != Some(address.port())
    {
        write_callback_response(stream, 400, "Retorno inválido. Volte ao QuotaDesk.").await;
        return Ok(None);
    }
    if callback.query_pairs().any(|(key, _)| key == "error") {
        write_callback_response(
            stream,
            200,
            "Autorização não concluída. Volte ao QuotaDesk.",
        )
        .await;
        return Err("Autorização recusada no navegador".into());
    }
    if callback.query_pairs().all(|(key, _)| key != "code")
        || callback.query_pairs().all(|(key, _)| key != "state")
    {
        write_callback_response(
            stream,
            400,
            "O provider não retornou os dados OAuth esperados.",
        )
        .await;
        return Ok(None);
    }
    write_callback_response(
        stream,
        200,
        "Autorização recebida. Você pode voltar ao QuotaDesk.",
    )
    .await;
    Ok(Some(callback.to_string()))
}

async fn write_callback_response<S>(stream: &mut S, status: u16, message: &str)
where
    S: AsyncWrite + Unpin,
{
    let body =
        format!("<!doctype html><meta charset=\"utf-8\"><title>QuotaDesk</title><p>{message}</p>");
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        408 => "Request Timeout",
        431 => "Request Header Fields Too Large",
        _ => "Error",
    };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes()).await;
}

fn endpoint_for(provider_id: &str) -> Result<&'static str, String> {
    match provider_id {
        "openrouter" => Ok("https://mcp.openrouter.ai/mcp"),
        _ => Err("Endpoint MCP não permitido".into()),
    }
}

fn tool_for(provider_id: &str) -> Result<&'static str, String> {
    match provider_id {
        "openrouter" => Ok("get-credits"),
        _ => Err("Ferramenta MCP não permitida".into()),
    }
}

async fn read_connection(
    db: &LocalDatabase,
    connection: &ProviderConnection,
) -> Result<QuotaSnapshot, String> {
    timeout(READ_LIMIT, request_balance(db, connection))
        .await
        .unwrap_or_else(|_| Err("O provider demorou para responder".into()))
}

async fn request_balance(
    db: &LocalDatabase,
    connection: &ProviderConnection,
) -> Result<QuotaSnapshot, String> {
    let endpoint = endpoint_for(&connection.provider_id)?;
    let store = OAuthCredentialStore::new(db.clone(), connection.id.clone());
    let mut manager = AuthorizationManager::new(endpoint)
        .await
        .map_err(|_| "Não foi possível preparar OAuth do provider".to_owned())?;
    manager.set_credential_store(store);
    if !manager
        .initialize_from_store()
        .await
        .map_err(|_| "Não foi possível abrir a credencial OAuth protegida".to_owned())?
    {
        return Err("Conecte a conta por ação explícita".into());
    }
    match manager.get_access_token().await {
        Ok(_) => {}
        Err(AuthError::AuthorizationRequired | AuthError::TokenRefreshRejected(_)) => {
            return Err(Setup::SignIn.message().into());
        }
        Err(AuthError::TokenRefreshFailed(_)) => {
            return Err("Não foi possível renovar o token OAuth do provider".into());
        }
        Err(_) => {
            return Err("Não foi possível autenticar a credencial OAuth protegida".into());
        }
    }
    let client = build_mcp_client_async(endpoint, manager).await?;
    read_mcp_tool(client, &connection.provider_id).await
}

async fn build_mcp_client_async(
    endpoint: &str,
    manager: AuthorizationManager,
) -> Result<RunningService<RoleClient, ClientConfig>, String> {
    let client = reqwest::Client::builder()
        .timeout(MCP_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "Não foi possível preparar conexão MCP".to_owned())?;
    let transport = StreamableHttpClientTransport::with_client(
        AuthClient::new(client, manager),
        StreamableHttpClientTransportConfig::with_uri(endpoint),
    );
    timeout(MCP_TIMEOUT, ClientConfig::default().serve(transport))
        .await
        .map_err(|_| "Inicialização MCP excedeu 35 segundos".to_owned())?
        .map_err(|error| {
            if error.is_authorization_required() {
                Setup::SignIn.message().to_owned()
            } else {
                "Não foi possível falar com o OpenRouter".to_owned()
            }
        })
}

async fn call_mcp_tool_json(
    client: &RunningService<RoleClient, ClientConfig>,
    tool: &'static str,
) -> Result<Result<Value, String>, String> {
    let result = timeout(
        MCP_TIMEOUT,
        client.peer().call_tool(CallToolRequestParams::new(tool)),
    )
    .await
    .map_err(|_| "Consulta de créditos MCP excedeu 35 segundos".to_owned())?
    .map_err(|_| "O provider não respondeu à consulta de créditos".to_owned())?;
    let mut payload =
        serde_json::to_vec(&result).map_err(|_| "Resposta MCP inválida".to_owned())?;
    if payload.len() > MAX_RESULT_BYTES {
        payload.zeroize();
        return Err("Resposta MCP excedeu o limite local de 1 MiB".into());
    }
    let value = serde_json::from_slice::<Value>(&payload)
        .map_err(|_| "Resposta MCP inválida".to_owned())?;
    payload.zeroize();
    if result.is_error.unwrap_or(false) {
        return Ok(Err(describe_mcp_tool_error(&value)));
    }
    Ok(Ok(value))
}

fn describe_mcp_tool_error(root: &Value) -> String {
    let text = root
        .get("content")
        .and_then(|items| items.as_array())
        .into_iter()
        .flatten()
        .filter_map(|item| item.get("text").and_then(|text| text.as_str()))
        .collect::<Vec<_>>()
        .join(" ");
    let lower = text.to_ascii_lowercase();
    if lower.contains("management keys") || lower.contains("organization admins") {
        "O provider recusou os créditos da organização para esta chave".into()
    } else {
        "O provider recusou a consulta de saldo desta conta".into()
    }
}

async fn read_mcp_tool(
    client: RunningService<RoleClient, ClientConfig>,
    provider_id: &str,
) -> Result<QuotaSnapshot, String> {
    let tool = tool_for(provider_id)?;
    match call_mcp_tool_json(&client, tool).await? {
        Ok(value) => parse_openrouter(&value),
        Err(error) => Err(error),
    }
}

const OPENROUTER_CACHE_FOR: Duration = Duration::from_secs(9 * 60);

fn parse_openrouter(root: &Value) -> Result<QuotaSnapshot, String> {
    let fields: [&[&str]; 2] = [
        &["total_credits", "totalCredits"],
        &["total_usage", "totalUsage"],
    ];
    let [total, used] = find_together(root, &fields)
        .filter(|values| values.iter().all(|value| *value >= 0.0))
        .ok_or_else(|| "Resposta OpenRouter sem créditos e gasto".to_owned())?;
    let remaining = (total - used).max(0.0);
    let percent = if total <= 0.0 {
        100.0
    } else {
        ((used / total) * 100.0).clamp(0.0, 100.0)
    };
    let mut snap = snapshot(
        "Saldo",
        percent,
        if total == 0.0 {
            "Sem créditos comprados".into()
        } else {
            format!(
                "US$ {} de US$ {}",
                decimal_comma(remaining, 2),
                decimal_comma(total, 2)
            )
        },
    );
    snap.remaining_usd = Some(remaining);
    snap.windows.push(crate::codex::QuotaWindow {
        label: "Custo API".into(),
        group: None,
        amount: Some(format!("US$ {} gastos", decimal_comma(used, 2))),
        used_percent: percent,
        resets_at: None,
    });
    Ok(snap)
}

fn parse_magnific(root: &Value) -> Result<QuotaSnapshot, String> {
    let available = find_number(root, &["available"])
        .filter(|value| *value >= 0.0)
        .ok_or_else(|| "Resposta Magnific sem créditos disponíveis".to_owned())?;
    let total = find_number(root, &["totalPlan", "total_plan"])
        .filter(|value| *value >= 0.0)
        .ok_or_else(|| "Resposta Magnific sem total do plano".to_owned())?;
    let unlimited = find_bool(root, &["isUnlimitedMode", "is_unlimited_mode"]).unwrap_or(false);
    let percent = if unlimited {
        0.0
    } else if total <= 0.0 {
        100.0
    } else {
        (((total - available).max(0.0) / total) * 100.0).clamp(0.0, 100.0)
    };
    let amount = if unlimited {
        "Ilimitado".into()
    } else {
        format!(
            "{} de {} créditos",
            decimal_comma(available, 0),
            decimal_comma(total, 0)
        )
    };
    let mut snap = snapshot("Créditos", percent, amount);
    if !unlimited {
        let used = (total - available).max(0.0);
        snap.windows.push(crate::codex::QuotaWindow {
            label: "Consumo API".into(),
            group: None,
            amount: Some(format!("{} créditos usados", decimal_comma(used, 0))),
            used_percent: percent,
            resets_at: None,
        });
    }
    Ok(snap)
}

fn snapshot(label: &str, used_percent: f64, amount: String) -> QuotaSnapshot {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    QuotaSnapshot {
        windows: vec![crate::codex::QuotaWindow {
            label: label.into(),
            group: None,
            amount: Some(amount),
            used_percent,
            resets_at: None,
        }],
        resets: None,
        checked_at: Some(now),
        last_attempt_at: Some(now),
        source_updated_at: Some(now),
        stale: false,
        ..Default::default()
    }
}

/// A failure that only a new login solves, unlike one that may pass by itself.
fn login_needed(message: &str) -> Option<Setup> {
    (message == Setup::SignIn.message()).then_some(Setup::SignIn)
}

fn unavailable(message: &str) -> QuotaSnapshot {
    QuotaSnapshot {
        setup: login_needed(message),
        error: Some(message.into()),
        ..QuotaSnapshot::default()
    }
}

fn decimal_comma(value: f64, decimals: usize) -> String {
    format!("{value:.decimals$}").replace('.', ",")
}

fn find_number(root: &Value, names: &[&str]) -> Option<f64> {
    find_together(root, &[names]).map(|[value]| value)
}

/// The numbers of the first object that has all of them: from two objects they could be of two
/// accounts.
fn find_together<const N: usize>(root: &Value, fields: &[&[&str]; N]) -> Option<[f64; N]> {
    match root {
        Value::Object(map) => {
            let field = |names: &&[&str]| {
                map.iter()
                    .filter(|(name, _)| names.iter().any(|known| name.eq_ignore_ascii_case(known)))
                    .find_map(|(_, value)| {
                        let text = || value.as_str()?.parse().ok();
                        value.as_f64().or_else(text)
                    })
            };
            let found: Option<Vec<f64>> = fields.iter().map(field).collect();
            found
                .and_then(|values| values.try_into().ok())
                .or_else(|| map.values().find_map(|value| find_together(value, fields)))
        }
        Value::Array(items) => items.iter().find_map(|value| find_together(value, fields)),
        Value::String(text) => serde_json::from_str(json_from_mcp_text(text))
            .ok()
            .and_then(|parsed| find_together(&parsed, fields)),
        _ => None,
    }
}

fn find_bool(root: &Value, names: &[&str]) -> Option<bool> {
    match root {
        Value::Object(map) => {
            for (name, value) in map {
                if names
                    .iter()
                    .any(|candidate| name.eq_ignore_ascii_case(candidate))
                {
                    if let Some(found) = value.as_bool() {
                        return Some(found);
                    }
                }
            }
            map.values().find_map(|value| find_bool(value, names))
        }
        Value::Array(items) => items.iter().find_map(|value| find_bool(value, names)),
        Value::String(text) => serde_json::from_str::<Value>(json_from_mcp_text(text))
            .ok()
            .and_then(|parsed| find_bool(&parsed, names)),
        _ => None,
    }
}

fn json_from_mcp_text(text: &str) -> &str {
    let trimmed = text.trim();
    if trimmed.starts_with("```") && trimmed.ends_with("```") {
        trimmed
            .find('\n')
            .map(|line_end| trimmed[line_end + 1..trimmed.len() - 3].trim())
            .unwrap_or(trimmed)
    } else {
        trimmed
    }
}

#[cfg(windows)]
pub(crate) fn open_external_url(url: &str) -> Result<(), String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "Shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            hwnd: *mut std::ffi::c_void,
            operation: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show: i32,
        ) -> isize;
    }
    let operation: Vec<u16> = OsStr::new("open").encode_wide().chain(Some(0)).collect();
    let target: Vec<u16> = OsStr::new(url).encode_wide().chain(Some(0)).collect();
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            operation.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        )
    };
    if result <= 32 {
        Err("Não foi possível abrir o navegador para autorização".into())
    } else {
        Ok(())
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn open_external_url(url: &str) -> Result<(), String> {
    std::process::Command::new("open")
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|_| "Não foi possível abrir o navegador para autorização".into())
}

#[cfg(target_os = "linux")]
pub(crate) fn open_external_url(url: &str) -> Result<(), String> {
    std::process::Command::new("xdg-open")
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|_| "Não foi possível abrir o navegador para autorização".into())
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
pub(crate) fn open_external_url(_url: &str) -> Result<(), String> {
    Err("A abertura do navegador não é compatível com este sistema".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio::net::TcpStream;

    fn balance(label: &str) -> QuotaSnapshot {
        QuotaSnapshot {
            windows: vec![crate::codex::QuotaWindow {
                label: label.to_owned(),
                group: None,
                amount: None,
                used_percent: 10.0,
                resets_at: None,
            }],
            checked_at: Some(1),
            ..QuotaSnapshot::default()
        }
    }

    fn cached_label(cache: &McpQuotaCache) -> Option<String> {
        let snapshots = cache.lock();
        let cached = snapshots.get("credits")?;
        Some(cached.snapshot.windows.first()?.label.clone())
    }

    /// Stands for the provider: counts the requests and takes a while to answer.
    async fn answer(
        requests: &std::cell::Cell<u32>,
        result: Result<QuotaSnapshot, String>,
    ) -> Result<QuotaSnapshot, String> {
        requests.set(requests.get() + 1);
        tokio::time::sleep(Duration::from_millis(150)).await;
        result
    }

    #[test]
    fn whoever_waits_for_a_reading_shares_its_answer_even_when_it_failed() {
        for result in [Ok(balance("A")), Err("fora do ar".to_owned())] {
            let cache = McpQuotaCache::default();
            let requests = std::cell::Cell::new(0);
            let read = || cache.read_now("credits", answer(&requests, result.clone()));
            tauri::async_runtime::block_on(async {
                let (first, second) = tokio::join!(read(), read());
                assert_eq!(requests.get(), 1);
                assert_eq!(first.is_ok(), result.is_ok());
                assert_eq!(second.is_ok(), result.is_ok());
                // Asked after that one ended: a new question.
                let _ = read().await;
                assert_eq!(requests.get(), 2);
            });
        }
    }

    #[test]
    fn a_login_only_ends_for_an_account_that_is_still_on() {
        let folder = tempfile::tempdir().unwrap();
        let db = LocalDatabase::open(folder.path().join("isolated.sqlite3")).unwrap();
        let id = "a".repeat(32);
        assert!(!still_enabled(&db, &id).unwrap());
        let connection = json!({
            "id": id, "providerId": "openrouter", "optionId": "credits",
            "displayName": "OpenRouter", "billingMode": "credits", "enabled": true,
        });
        db.save(serde_json::from_value(connection).unwrap(), None)
            .unwrap();
        assert!(still_enabled(&db, &id).unwrap());
        db.set_enabled(id.clone(), false).unwrap();
        assert!(!still_enabled(&db, &id).unwrap());
    }

    #[test]
    fn a_failed_check_is_the_answer_until_the_wait_ends() {
        let folder = tempfile::tempdir().unwrap();
        let db = LocalDatabase::open(folder.path().join("isolated.sqlite3")).unwrap();
        let id = "a".repeat(32);
        let connection = json!({
            "id": id, "providerId": "openrouter", "optionId": "credits",
            "displayName": "OpenRouter", "billingMode": "credits", "enabled": true,
        });
        let connection = serde_json::from_value(connection).unwrap();
        db.save(connection, None).unwrap();
        // Nothing read before, a balance out of date and one still within its hour.
        let hours_ago = |hours: u64| Instant::now().checked_sub(Duration::from_secs(hours * 3600));
        for read_at in [None, hours_ago(2), hours_ago(0)] {
            let cache = McpQuotaCache::default();
            if let Some(at) = read_at {
                let (at, snapshot) = (Some(at), balance("A"));
                cache
                    .lock()
                    .insert(id.clone(), CachedQuota { at, snapshot });
            }
            let requests = std::cell::Cell::new(0);
            let failure = || answer(&requests, Err("fora do ar".to_owned()));
            tauri::async_runtime::block_on(async {
                // What "Verificar agora" does: the check, and then the card.
                assert!(cache.read_now(&id, failure()).await.is_err());
                cache.make_due();
                let card = cache.gather(&db, "openrouter", |_| failure()).await.card;
                assert_eq!(requests.get(), 1, "the provider was asked twice");
                assert_eq!(card.error.as_deref(), Some("fora do ar"));
                assert_eq!(card.stale, read_at.is_some());

                // Checking again during the wait asks again, and does not move its end.
                let until = || cache.error_cooldowns.lock().unwrap()[&id].until;
                let ends = until();
                assert!(cache.read_now(&id, failure()).await.is_err());
                assert_eq!(requests.get(), 2);
                assert_eq!(until(), ends);
                let wait = |failures| {
                    let mut cooldowns = cache.error_cooldowns.lock().unwrap();
                    let waiting = cooldowns.get_mut(&id).unwrap();
                    assert_eq!(waiting.failures, failures);
                    let left = waiting.until - Instant::now();
                    waiting.until = Instant::now();
                    left.as_secs()
                };
                assert!(wait(1) <= 120);
                let _ = cache.gather(&db, "openrouter", |_| failure()).await;
                assert_eq!(requests.get(), 3);
                assert!(wait(2) > 120);
                let read = |_| answer(&requests, Ok(balance("A")));
                assert!(!cache.gather(&db, "openrouter", read).await.card.stale);
                assert!(cache.error_cooldowns.lock().unwrap().is_empty());
                // The balance just read is enough, unless the agents need another one.
                let _ = cache.gather(&db, "openrouter", read).await;
                assert_eq!(requests.get(), 4);
                cache.make_due();
                let _ = cache.gather(&db, "openrouter", read).await;
                assert_eq!(requests.get(), 5);
            });
        }
    }

    /// Gives the same answer to every request.
    async fn server(answer: &'static str) -> String {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let endpoint = format!("http://{}/mcp", listener.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let _ = stream.read(&mut [0; 8192]).await;
                let _ = stream.write_all(answer.as_bytes()).await;
            }
        });
        endpoint
    }

    #[test]
    fn only_a_refused_login_asks_for_a_new_one() {
        tauri::async_runtime::block_on(async {
            let refused = "HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Bearer\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let broken = "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            for (answer, setup) in [(refused, Some(Setup::SignIn)), (broken, None)] {
                let endpoint = server(answer).await;
                let manager = AuthorizationManager::new(endpoint.as_str()).await.unwrap();
                let client = build_mcp_client_async(&endpoint, manager).await;
                let failure = client.err().unwrap();
                assert_eq!(login_needed(&failure), setup, "{failure}");

                let cache = McpQuotaCache::default();
                assert!(cache.finish("credits", Ok(balance("A"))).is_ok());
                assert!(cache.finish("credits", Err(failure)).is_err());
                let kept = cache.lock()["credits"].snapshot.clone();
                assert!(kept.stale && kept.setup == setup);
                assert!(cache.finish("credits", Ok(balance("A"))).is_ok());
                assert_eq!(cache.lock()["credits"].snapshot.setup, None);
            }
        });
    }

    #[test]
    fn a_new_login_never_leaves_the_balance_of_the_previous_account() {
        let cache = McpQuotaCache::default();
        let requests = std::cell::Cell::new(0);
        tauri::async_runtime::block_on(async {
            // Account A is still being read when B is authorized, and B then fails.
            let (_, failed) = tokio::join!(
                cache.read_now("credits", answer(&requests, Ok(balance("A")))),
                cache.change_login(
                    "credits",
                    || assert_eq!(cached_label(&cache), None),
                    answer(&requests, Err("recusado".into())),
                ),
            );
            assert!(failed.is_err());
            assert_eq!(cached_label(&cache), None);
            let login = cache.change_login("credits", || (), answer(&requests, Ok(balance("B"))));
            assert!(login.await.is_ok());
            assert_eq!(cached_label(&cache).as_deref(), Some("B"));
        });
    }

    #[test]
    fn a_login_that_changes_while_connections_are_gathered_starts_over() {
        let cache = McpQuotaCache::default();
        let requests = std::cell::Cell::new(0);
        tauri::async_runtime::block_on(async {
            let _ = cache.finish("credits", Ok(balance("A")));
            let gather = || async {
                let first = cached_label(&cache);
                // Another connection takes a while.
                let _ = answer(&requests, Err(String::new())).await;
                first.map_or_else(QuotaSnapshot::default, |label| balance(&label))
            };
            let change = async {
                tokio::time::sleep(Duration::from_millis(50)).await;
                cache
                    .change_login("credits", || (), async { Err("recusado".into()) })
                    .await
            };
            let (shown, _) = tokio::join!(cache.for_current_logins(gather), change);
            assert!(shown.windows.is_empty());
            assert_eq!(requests.get(), 2);
        });
    }

    #[test]
    fn each_account_answers_for_itself_with_the_newest_reading() {
        let cache = McpQuotaCache::default();
        let connection = |id: &str| ProviderConnection {
            id: id.into(),
            provider_id: "openrouter".into(),
            option_id: "credits".into(),
            display_name: format!("Conta {id}"),
            billing_mode: "credits".into(),
            enabled: true,
            created_at: 0,
            account_label: None,
            workspace_id: None,
            endpoint: None,
            has_secret: true,
        };
        // A was read again while B, which failed, was still being waited for.
        let _ = cache.finish("a", Ok(balance("nova")));
        let read = vec![
            (connection("a"), balance("antiga")),
            (connection("b"), unavailable("sem resposta")),
        ];
        let quota = cache.combine(read.clone());
        assert_eq!(quota.card.windows.len(), 1);
        assert_eq!(quota.card.windows[0].label, "Conta a · nova");
        assert_eq!(quota.accounts["a"].windows[0].label, "nova");
        assert!(quota.accounts["a"].error.is_none());
        assert!(quota.accounts["b"].windows.is_empty());
        assert_eq!(quota.accounts["b"].error.as_deref(), Some("sem resposta"));
        assert!(cache.combine(read).card.sequence > quota.card.sequence);
    }

    #[test]
    fn a_connection_is_read_once_at_a_time_and_a_cancelled_read_frees_it() {
        let set = Mutex::default();
        let reading = InFlight::begin(&set, "credits");
        assert!(reading.is_some());
        assert!(InFlight::begin(&set, "credits").is_none());
        assert!(InFlight::begin(&set, "other").is_some());
        drop(reading);
        assert!(InFlight::begin(&set, "credits").is_some());
    }

    #[test]
    fn failed_read_keeps_cached_balance_marked_stale_on_later_reads() {
        let cache = McpQuotaCache::default();
        let at = Some(Instant::now());
        let snapshot = parse_openrouter(&json!({"total_credits":30,"total_usage":10})).unwrap();
        cache
            .lock()
            .insert("credits".into(), CachedQuota { at, snapshot });
        let failed = cache.mark_read_failed("credits", "Leitura indisponível".into());
        let snapshots = cache.lock();
        let reused = &snapshots["credits"];
        assert_eq!(reused.at, at);
        assert!(failed.stale && reused.snapshot.stale);
        assert!(reused.snapshot.error.is_some());
        let labels: Vec<_> = reused
            .snapshot
            .windows
            .iter()
            .map(|window| window.label.as_str())
            .collect();
        assert_eq!(labels, ["Saldo", "Custo API"]);
    }

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
    }

    #[test]
    fn explicit_mcp_verification_is_limited_to_credit_connections() {
        let connection = |provider_id: &str, option_id: &str| ProviderConnection {
            id: "a".repeat(32),
            provider_id: provider_id.into(),
            option_id: option_id.into(),
            display_name: "Teste local".into(),
            billing_mode: "credits".into(),
            enabled: true,
            created_at: 0,
            account_label: None,
            workspace_id: None,
            endpoint: None,
            has_secret: true,
        };

        assert!(!is_credit_connection(&connection("magnific", "credits")));
        assert!(is_credit_connection(&connection("openrouter", "credits")));
        assert!(!is_credit_connection(&connection("claude", "api")));
        assert!(!is_credit_connection(&connection(
            "openrouter",
            "subscription"
        )));
    }

    async fn send_callback(address: SocketAddr, request: &str) -> String {
        let mut stream = TcpStream::connect(address).await.unwrap();
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut response = Vec::new();
        stream.read_to_end(&mut response).await.unwrap();
        String::from_utf8(response).unwrap()
    }

    #[test]
    fn parses_openrouter_credit_shapes_without_inventing_missing_values() {
        let result = parse_openrouter(
            &json!({"structuredContent":{"total_credits":20.0,"total_usage":7.5}}),
        )
        .unwrap();
        assert_eq!(result.windows[0].used_percent, 37.5);
        assert!(
            result.windows[0]
                .amount
                .as_deref()
                .unwrap()
                .contains("12,50")
        );
        assert!(parse_openrouter(&json!({"total_credits":20.0})).is_err());
        // From two objects they could be of two accounts.
        let apart =
            json!({"a": {"total_credits": 100, "total_usage": "?"}, "b": {"total_usage": 5}});
        assert!(parse_openrouter(&apart).is_err());
        let fenced =
            json!({"content":[{"text":"```json\n{\"total_credits\":4,\"total_usage\":1}\n```"}]});
        assert_eq!(
            parse_openrouter(&fenced).unwrap().windows[0].used_percent,
            25.0
        );
    }

    #[test]
    fn keeps_zero_usage_and_rejects_incomplete_credit_balances() {
        let zero = parse_openrouter(&json!({"total_credits":20.0,"total_usage":0.0})).unwrap();
        assert_eq!(zero.windows[0].used_percent, 0.0);
        assert!(zero.windows[0].amount.as_deref().unwrap().contains("20,00"));
        assert!(parse_openrouter(&json!({"total_credits":0.0,"total_usage":0.0})).is_ok());
        assert!(parse_magnific(&json!({"credits":{"available":10}})).is_err());
    }

    #[test]
    fn parses_magnific_unlimited_and_regular_credit_balances() {
        let regular = parse_magnific(&json!({"credits":{"available":60,"totalPlan":100}})).unwrap();
        assert_eq!(regular.windows[0].used_percent, 40.0);
        assert!(regular.windows[0].amount.as_deref().unwrap().contains("60"));
        let unlimited = parse_magnific(
            &json!({"plan":{"isUnlimitedMode":true},"credits":{"available":0,"totalPlan":0}}),
        )
        .unwrap();
        assert_eq!(unlimited.windows[0].amount.as_deref(), Some("Ilimitado"));
        let empty = parse_magnific(&json!({"credits":{"available":0,"totalPlan":100}})).unwrap();
        assert_eq!(empty.windows[0].used_percent, 100.0);
        assert!(empty.windows[0].amount.as_deref().unwrap().contains("0"));
    }

    #[test]
    fn callback_rejects_invalid_requests_then_accepts_only_loopback_oauth_shape() {
        runtime().block_on(async {
            let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
            let address = listener.local_addr().unwrap();
            let server = tokio::spawn(accept_callback_with_timeout(
                listener,
                address,
                Duration::from_secs(1),
            ));

            let invalid = send_callback(
                address,
                "POST /oauth/callback?code=x&state=y HTTP/1.1\r\nHost: localhost\r\n\r\n",
            )
            .await;
            assert!(invalid.starts_with("HTTP/1.1 400 Bad Request"));
            assert!(invalid.contains("Cache-Control: no-store"));

            let incomplete = send_callback(
                address,
                "GET /oauth/callback?code=x HTTP/1.1\r\nHost: localhost\r\n\r\n",
            )
            .await;
            assert!(incomplete.starts_with("HTTP/1.1 400 Bad Request"));

            let valid = send_callback(
                address,
                "GET /oauth/callback?code=fake-code&state=fake-state HTTP/1.1\r\nHost: localhost\r\n\r\n",
            )
            .await;
            assert!(valid.starts_with("HTTP/1.1 200 OK"));
            assert!(valid.contains("Cache-Control: no-store"));
            let callback = server.await.unwrap().unwrap();
            let parsed = url::Url::parse(&callback).unwrap();
            assert_eq!(parsed.host_str(), Some("127.0.0.1"));
            assert_eq!(parsed.port(), Some(address.port()));
            assert_eq!(parsed.query_pairs().find(|(key, _)| key == "code").unwrap().1, "fake-code");
            assert_eq!(parsed.query_pairs().find(|(key, _)| key == "state").unwrap().1, "fake-state");
        });
    }

    #[test]
    fn callback_partial_request_times_out_and_listener_remains_available() {
        runtime().block_on(async {
            let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
            let address = listener.local_addr().unwrap();
            let server = tokio::spawn(accept_callback_with_timeout(
                listener,
                address,
                Duration::from_millis(30),
            ));

            let mut partial = TcpStream::connect(address).await.unwrap();
            partial
                .write_all(b"GET /oauth/callback?code=fake HTTP/1.1\r\n")
                .await
                .unwrap();
            let mut response = Vec::new();
            partial.read_to_end(&mut response).await.unwrap();
            assert!(String::from_utf8(response)
                .unwrap()
                .starts_with("HTTP/1.1 408 Request Timeout"));

            let valid = send_callback(
                address,
                "GET /oauth/callback?code=fake-code&state=fake-state HTTP/1.1\r\nHost: localhost\r\n\r\n",
            )
            .await;
            assert!(valid.starts_with("HTTP/1.1 200 OK"));
            assert!(server.await.unwrap().is_ok());
        });
    }

    #[test]
    fn callback_slow_drip_cannot_extend_the_total_request_deadline() {
        runtime().block_on(async {
            let address = SocketAddr::from(([127, 0, 0, 1], 1234));
            let (mut server_stream, client_stream) = tokio::io::duplex(1024);
            let server = tokio::spawn(async move {
                read_callback_request(&mut server_stream, address, Duration::from_millis(250)).await
            });

            let (mut reader, mut writer) = tokio::io::split(client_stream);
            let request = b"GET /oauth/callback?code=fake-code&state=fake-state HTTP/1.1\r\nHost: localhost\r\n\r\n".to_vec();
            // The whole request takes over 4 seconds: a deadline renewed by each byte would never
            // come before that, however busy the computer is.
            let sender = tokio::spawn(async move {
                for byte in request {
                    if writer.write_all(&[byte]).await.is_err() {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            });
            let mut status_line = Vec::new();
            let started = Instant::now();
            let mut byte = [0u8; 1];
            loop {
                match reader.read(&mut byte).await {
                    Ok(0) => break,
                    Ok(_) => {
                        status_line.push(byte[0]);
                        if byte[0] == b'\n' {
                            break;
                        }
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::ConnectionReset => break,
                    Err(error) => panic!("failed while reading callback status: {error}"),
                }
            }
            let elapsed = started.elapsed();
            sender.abort();
            let _ = sender.await;
            assert!(String::from_utf8(status_line)
                .unwrap()
                .starts_with("HTTP/1.1 408 Request Timeout"));
            assert!(elapsed < Duration::from_secs(3));
            assert!(server.await.unwrap().unwrap().is_none());
        });
    }

    #[test]
    fn callback_error_query_stops_oauth_flow_with_generic_message() {
        runtime().block_on(async {
            let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
            let address = listener.local_addr().unwrap();
            let server = tokio::spawn(accept_callback_with_timeout(
                listener,
                address,
                Duration::from_secs(1),
            ));
            let response = send_callback(
                address,
                "GET /oauth/callback?error=access_denied&state=fake-state HTTP/1.1\r\nHost: localhost\r\n\r\n",
            )
            .await;
            assert!(response.starts_with("HTTP/1.1 200 OK"));
            assert_eq!(
                server.await.unwrap().unwrap_err(),
                "Autorização recusada no navegador"
            );
        });
    }

    #[test]
    fn accept_callback_continues_after_reset_preconnect_socket() {
        runtime().block_on(async {
            let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
            let address = listener.local_addr().unwrap();
            let server = tokio::spawn(accept_callback_with_timeout(
                listener,
                address,
                Duration::from_secs(1),
            ));
            let preconnect = TcpStream::connect(address).await.unwrap();
            drop(preconnect);
            let response = send_callback(
                address,
                "GET /oauth/callback?code=ok&state=valid HTTP/1.1\r\nHost: localhost\r\n\r\n",
            )
            .await;
            assert!(response.starts_with("HTTP/1.1 200 OK"));
            let callback = server.await.unwrap().unwrap();
            assert!(callback.contains("code=ok"));
        });
    }
}
