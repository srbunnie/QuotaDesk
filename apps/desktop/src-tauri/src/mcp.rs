use crate::{
    codex::QuotaSnapshot,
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
    collections::{HashMap, HashSet},
    net::SocketAddr,
    sync::{Mutex, MutexGuard},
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
    at: Instant,
    snapshot: QuotaSnapshot,
}

#[derive(Clone, Copy)]
struct ErrorCooldown {
    until: Instant,
    failures: u32,
}

#[derive(Default)]
pub struct McpQuotaCache {
    snapshots: Mutex<HashMap<String, CachedQuota>>,
    in_flight: Mutex<HashSet<String>>,
    error_cooldowns: Mutex<HashMap<String, ErrorCooldown>>,
}

impl McpQuotaCache {
    fn mark_read_failed(&self, id: &str, message: String) -> QuotaSnapshot {
        if let Some(cached) = self.lock().get_mut(id) {
            cached.snapshot.stale = !cached.snapshot.windows.is_empty();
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

    pub async fn read_provider(&self, db: &LocalDatabase, provider_id: &str) -> QuotaSnapshot {
        if provider_id != "openrouter" {
            return unavailable("Provider MCP não suportado");
        }
        let connections = match db.list() {
            Ok(items) => items
                .into_iter()
                .filter(|item| item.enabled && item.provider_id == provider_id)
                .collect::<Vec<_>>(),
            Err(error) => return unavailable(&error),
        };
        if connections.is_empty() {
            return unavailable("Adicione e ative uma conexão deste provider");
        }
        let interval = Duration::from_secs(60 * 60);
        let mut result = QuotaSnapshot::default();
        for connection in connections {
            let cached = self.lock().get(&connection.id).cloned();
            let in_cooldown = self
                .error_cooldowns
                .lock()
                .ok()
                .and_then(|map| map.get(&connection.id).copied())
                .is_some_and(|cooldown| Instant::now() < cooldown.until);
            let is_busy = self
                .in_flight
                .lock()
                .ok()
                .is_some_and(|set| set.contains(&connection.id));
            let snapshot = if cached
                .as_ref()
                .is_some_and(|item| item.at.elapsed() < interval)
                || in_cooldown
                || is_busy
            {
                cached.map(|item| item.snapshot).unwrap_or_else(|| {
                    if in_cooldown {
                        unavailable("Aguardando intervalo após falha anterior")
                    } else {
                        unavailable("Consulta em andamento")
                    }
                })
            } else {
                if let Ok(mut set) = self.in_flight.lock() {
                    set.insert(connection.id.clone());
                }
                let read_result = read_connection(db, &connection).await;
                let snapshot = match read_result {
                    Ok(snapshot) => {
                        if let Ok(mut cooldowns) = self.error_cooldowns.lock() {
                            cooldowns.remove(&connection.id);
                        }
                        self.lock().insert(
                            connection.id.clone(),
                            CachedQuota {
                                at: Instant::now(),
                                snapshot: snapshot.clone(),
                            },
                        );
                        snapshot
                    }
                    Err(message) => {
                        let last = self.mark_read_failed(&connection.id, message);
                        if let Ok(mut cooldowns) = self.error_cooldowns.lock() {
                            let prev = cooldowns
                                .get(&connection.id)
                                .map(|c| c.failures)
                                .unwrap_or(0);
                            let steps = [120u64, 300, 900, 1800];
                            let delay = steps[(prev as usize).min(steps.len() - 1)];
                            cooldowns.insert(
                                connection.id.clone(),
                                ErrorCooldown {
                                    until: Instant::now() + Duration::from_secs(delay),
                                    failures: prev.saturating_add(1),
                                },
                            );
                        }
                        last
                    }
                };
                if let Ok(mut set) = self.in_flight.lock() {
                    set.remove(&connection.id);
                }
                snapshot
            };
            result
                .windows
                .extend(snapshot.windows.into_iter().map(|mut window| {
                    window.label = format!("{} · {}", connection.display_name, window.label);
                    window
                }));
            result.checked_at = result.checked_at.max(snapshot.checked_at);
            result.stale |= snapshot.stale;
            if result.error.is_none() {
                result.error = snapshot.error;
            }
        }
        result
    }

    pub async fn connect(
        &self,
        db: &LocalDatabase,
        connection: &ProviderConnection,
    ) -> Result<QuotaSnapshot, String> {
        if !connection.enabled
            || connection.provider_id != "openrouter"
            || connection.option_id != "credits"
        {
            return Err("Ative uma conexão de créditos do Magnific ou OpenRouter".into());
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
        let authorization = session
            .handle_callback_url(callback_url.as_str())
            .await
            .map_err(|_| "O provider recusou ou não concluiu a autorização".to_owned());
        authorization?;
        let client = build_mcp_client_async(endpoint, session.auth_manager).await?;
        let snapshot = read_mcp_tool(client, &connection.provider_id).await?;
        self.lock().insert(
            connection.id.clone(),
            CachedQuota {
                at: Instant::now(),
                snapshot: snapshot.clone(),
            },
        );
        Ok(snapshot)
    }

    pub async fn verify_connection(
        &self,
        db: &LocalDatabase,
        connection: &ProviderConnection,
    ) -> Result<QuotaSnapshot, String> {
        if !is_credit_connection(connection) {
            return Err(
                "A verificação MCP aceita apenas conexões de créditos do Magnific ou OpenRouter"
                    .into(),
            );
        }
        let snapshot = read_connection(db, connection).await?;
        self.lock().insert(
            connection.id.clone(),
            CachedQuota {
                at: Instant::now(),
                snapshot: snapshot.clone(),
            },
        );
        Ok(snapshot)
    }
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
            return Err("Autorização MCP ausente ou expirada; conecte a conta novamente".into());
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
        .map_err(|_| "Autorização MCP ausente ou recusada".to_owned())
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

fn parse_openrouter(root: &Value) -> Result<QuotaSnapshot, String> {
    let total = find_number(root, &["total_credits", "totalCredits"])
        .filter(|value| *value >= 0.0)
        .ok_or_else(|| "Resposta OpenRouter sem total de créditos".to_owned())?;
    let used = find_number(root, &["total_usage", "totalUsage"])
        .filter(|value| *value >= 0.0)
        .ok_or_else(|| "Resposta OpenRouter sem gasto total".to_owned())?;
    let remaining = (total - used).max(0.0);
    let percent = if total <= 0.0 {
        100.0
    } else {
        ((used / total) * 100.0).clamp(0.0, 100.0)
    };
    let mut snap = snapshot(
        "Saldo",
        percent,
        format!(
            "US$ {} de US$ {}",
            decimal_comma(remaining, 2),
            decimal_comma(total, 2)
        ),
    );
    snap.windows.push(crate::codex::QuotaWindow {
        label: "Custo API".into(),
        group: None,
        amount: Some(format!("US$ {} gastos", decimal_comma(used, 2))),
        used_percent: percent,
        resets_at: None,
    });
    Ok(snap)
}

fn parse_openrouter_current_key(root: &Value) -> Result<QuotaSnapshot, String> {
    let data = extract_openrouter_data(root)
        .ok_or_else(|| "Resposta OpenRouter sem dados da chave".to_owned())?;
    let key_limit = direct_number(&data, &["limit"]).filter(|value| *value >= 0.0);
    let key_remaining =
        direct_number(&data, &["limit_remaining", "limitRemaining"]).filter(|value| *value >= 0.0);
    let key_usage = direct_number(&data, &["usage"]).filter(|value| *value >= 0.0);
    let effective_budget = data
        .get("effective_budget")
        .or_else(|| data.get("effectiveBudget"))
        .filter(|value| value.is_object());
    let budget_limit = effective_budget
        .and_then(|budget| direct_number(budget, &["limit_usd", "limitUsd"]))
        .filter(|value| *value >= 0.0);
    let budget_remaining = effective_budget
        .and_then(|budget| direct_number(budget, &["remaining_usd", "remainingUsd"]))
        .filter(|value| *value >= 0.0);
    let budget_spend = effective_budget
        .and_then(|budget| direct_number(budget, &["spend_usd", "spendUsd"]))
        .filter(|value| *value >= 0.0);
    let resets_at = effective_budget
        .and_then(|budget| budget.get("resets_at").or_else(|| budget.get("resetsAt")))
        .and_then(|value| value.as_str())
        .and_then(parse_rfc3339_secs);

    let (limit, remaining, used) = match (key_limit, budget_limit) {
        (Some(limit), _) => {
            let used = key_usage.unwrap_or(0.0);
            let remaining = key_remaining.unwrap_or_else(|| (limit - used).max(0.0));
            (Some(limit), Some(remaining), used)
        }
        (None, Some(limit)) => {
            let used = budget_spend.or(key_usage).unwrap_or(0.0);
            let remaining = budget_remaining.unwrap_or_else(|| (limit - used).max(0.0));
            (Some(limit), Some(remaining), used)
        }
        (None, None) => {
            let used = key_usage
                .ok_or_else(|| "Resposta OpenRouter sem uso ou limite da chave".to_owned())?;
            (None, None, used)
        }
    };

    let (percent, amount, window_reset) = match (limit, remaining) {
        (Some(total), Some(rem)) => {
            let spent = (total - rem).max(0.0);
            let pct = if total <= 0.0 {
                100.0
            } else {
                ((spent / total) * 100.0).clamp(0.0, 100.0)
            };
            (
                pct,
                format!(
                    "US$ {} de US$ {}",
                    decimal_comma(rem, 2),
                    decimal_comma(total, 2)
                ),
                resets_at,
            )
        }
        _ => (0.0, "Sem limite definido".into(), None),
    };

    let mut snap = snapshot("Saldo", percent, amount);
    snap.windows[0].resets_at = window_reset;
    snap.windows.push(crate::codex::QuotaWindow {
        label: "Custo API".into(),
        group: None,
        amount: Some(format!("US$ {} gastos", decimal_comma(used, 2))),
        used_percent: percent,
        resets_at: None,
    });
    Ok(snap)
}

fn extract_openrouter_data(root: &Value) -> Option<Value> {
    if let Some(structured) = root
        .get("structuredContent")
        .filter(|value| value.is_object())
    {
        return Some(
            structured
                .get("data")
                .filter(|value| value.is_object())
                .cloned()
                .unwrap_or_else(|| structured.clone()),
        );
    }
    if let Some(items) = root.get("content").and_then(|value| value.as_array()) {
        for item in items {
            let Some(text) = item.get("text").and_then(|value| value.as_str()) else {
                continue;
            };
            if let Ok(parsed) = serde_json::from_str::<Value>(json_from_mcp_text(text))
                && parsed.is_object()
            {
                return Some(
                    parsed
                        .get("data")
                        .filter(|value| value.is_object())
                        .cloned()
                        .unwrap_or(parsed),
                );
            }
        }
    }
    if root.is_object() {
        return Some(
            root.get("data")
                .filter(|value| value.is_object())
                .cloned()
                .unwrap_or_else(|| root.clone()),
        );
    }
    None
}

fn direct_number(root: &Value, names: &[&str]) -> Option<f64> {
    let map = root.as_object()?;
    for (name, value) in map {
        if names
            .iter()
            .any(|candidate| name.eq_ignore_ascii_case(candidate))
        {
            let number = value
                .as_f64()
                .or_else(|| value.as_str()?.parse::<f64>().ok());
            if number.is_some() {
                return number;
            }
        }
    }
    None
}

fn parse_rfc3339_secs(text: &str) -> Option<i64> {
    time::OffsetDateTime::parse(text, &time::format_description::well_known::Rfc3339)
        .ok()
        .map(|dt| dt.unix_timestamp())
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
        error: None,
    }
}

fn unavailable(message: &str) -> QuotaSnapshot {
    QuotaSnapshot {
        error: Some(message.into()),
        ..QuotaSnapshot::default()
    }
}

fn decimal_comma(value: f64, decimals: usize) -> String {
    format!("{value:.decimals$}").replace('.', ",")
}

fn find_number(root: &Value, names: &[&str]) -> Option<f64> {
    match root {
        Value::Object(map) => {
            for (name, value) in map {
                if names
                    .iter()
                    .any(|candidate| name.eq_ignore_ascii_case(candidate))
                {
                    let number = value
                        .as_f64()
                        .or_else(|| value.as_str()?.parse::<f64>().ok());
                    if number.is_some() {
                        return number;
                    }
                }
            }
            map.values().find_map(|value| find_number(value, names))
        }
        Value::Array(items) => items.iter().find_map(|value| find_number(value, names)),
        Value::String(text) => {
            let trimmed = json_from_mcp_text(text);
            serde_json::from_str::<Value>(trimmed)
                .ok()
                .and_then(|parsed| find_number(&parsed, names))
        }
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

    #[test]
    fn failed_read_keeps_cached_balance_marked_stale_on_later_reads() {
        let cache = McpQuotaCache::default();
        let at = Instant::now();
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
            let sender = tokio::spawn(async move {
                for byte in request.into_iter().take(10) {
                    if writer.write_all(&[byte]).await.is_err() {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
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
            assert!(elapsed < Duration::from_millis(350));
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
    fn parses_openrouter_current_key_limits_and_budgets() {
        let content_text = serde_json::to_string(&json!({
            "data": {
                "limit": 10.0,
                "limit_remaining": 7.5,
                "usage": 2.5,
                "effective_budget": {
                    "limit_usd": 10.0,
                    "remaining_usd": 7.5,
                    "spend_usd": 2.5,
                    "resets_at": "2026-12-31T23:59:59Z"
                },
                "free_model_daily_requests": { "limit": 1000, "remaining": 1000, "used": 0 }
            }
        }))
        .unwrap();
        let snap = parse_openrouter_current_key(&json!({
            "content": [{ "type": "text", "text": content_text }]
        }))
        .unwrap();
        assert_eq!(snap.windows.len(), 2);
        assert_eq!(snap.windows[0].label, "Saldo");
        assert_eq!(snap.windows[0].used_percent, 25.0);
        assert!(snap.windows[0].amount.as_deref().unwrap().contains("7,50"));
        assert!(snap.windows[0].resets_at.is_some());
        assert_eq!(snap.windows[1].label, "Custo API");
        assert!(snap.windows[1].amount.as_deref().unwrap().contains("2,50"));

        let unlimited = parse_openrouter_current_key(&json!({
            "structuredContent": {
                "data": {
                    "limit": null,
                    "limit_remaining": null,
                    "usage": 3.45,
                    "free_model_daily_requests": { "limit": 1000, "remaining": 900, "used": 100 }
                }
            }
        }))
        .unwrap();
        assert_eq!(unlimited.windows[0].used_percent, 0.0);
        assert_eq!(
            unlimited.windows[0].amount.as_deref(),
            Some("Sem limite definido")
        );
        assert!(
            unlimited.windows[1]
                .amount
                .as_deref()
                .unwrap()
                .contains("3,45")
        );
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
