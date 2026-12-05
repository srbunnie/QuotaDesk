use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{
    sync::{Mutex, MutexGuard},
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::State;
use zeroize::{Zeroize, Zeroizing};

#[derive(Clone)]
pub struct LocalDatabase {
    connection: std::sync::Arc<Mutex<Connection>>,
    secret_store: std::sync::Arc<dyn crate::credential_store::SecretStore>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionInput {
    id: String,
    provider_id: String,
    option_id: String,
    display_name: String,
    billing_mode: String,
    enabled: bool,
    account_label: Option<String>,
    workspace_id: Option<String>,
    endpoint: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderConnection {
    pub(crate) id: String,
    pub(crate) provider_id: String,
    pub(crate) option_id: String,
    pub(crate) display_name: String,
    pub(crate) billing_mode: String,
    pub(crate) enabled: bool,
    pub(crate) created_at: i64,
    pub(crate) account_label: Option<String>,
    pub(crate) workspace_id: Option<String>,
    pub(crate) endpoint: Option<String>,
    pub(crate) has_secret: bool,
}

pub(crate) struct SecretValue(Vec<u8>);

impl SecretValue {
    pub(crate) fn expose(&self) -> &[u8] {
        &self.0
    }

    pub(crate) fn clear(&mut self) {
        self.0.zeroize();
    }
}

impl Drop for SecretValue {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionOption {
    id: &'static str,
    label: &'static str,
    billing_mode: &'static str,
    data: &'static str,
    requires_credential: bool,
}

impl ConnectionOption {
    pub(crate) fn new(
        id: &'static str,
        label: &'static str,
        billing_mode: &'static str,
        data: &'static str,
        requires_credential: bool,
    ) -> Self {
        Self {
            id,
            label,
            billing_mode,
            data,
            requires_credential,
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionProvider {
    pub(crate) id: &'static str,
    label: &'static str,
    options: Vec<ConnectionOption>,
}

impl ConnectionProvider {
    pub(crate) fn new(
        id: &'static str,
        label: &'static str,
        options: Vec<ConnectionOption>,
    ) -> Self {
        Self { id, label, options }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionVerification {
    connected: bool,
    message: String,
}

impl LocalDatabase {
    pub fn open(path: std::path::PathBuf) -> Result<Self, rusqlite::Error> {
        Self::open_with_store(path, crate::credential_store::platform_secret_store())
    }

    pub fn open_with_store(
        path: std::path::PathBuf,
        secret_store: std::sync::Arc<dyn crate::credential_store::SecretStore>,
    ) -> Result<Self, rusqlite::Error> {
        let connection = Connection::open(path)?;
        connection.busy_timeout(std::time::Duration::from_secs(3))?;
        connection.execute_batch(
            "PRAGMA foreign_keys = ON;
            CREATE TABLE IF NOT EXISTS app_metadata (
                key TEXT PRIMARY KEY NOT NULL,
                value TEXT NOT NULL
            );
            INSERT OR IGNORE INTO app_metadata (key, value) VALUES ('profile', 'opensource-dev');
            CREATE TABLE IF NOT EXISTS provider_connections (
                id TEXT PRIMARY KEY NOT NULL,
                provider_id TEXT NOT NULL,
                option_id TEXT NOT NULL,
                display_name TEXT NOT NULL,
                billing_mode TEXT NOT NULL,
                enabled INTEGER NOT NULL CHECK (enabled IN (0, 1)),
                created_at INTEGER NOT NULL,
                account_label TEXT,
                workspace_id TEXT,
                endpoint TEXT,
                protected_secret BLOB,
                CHECK (length(id) = 32),
                CHECK (length(display_name) BETWEEN 1 AND 80)
            );
            CREATE INDEX IF NOT EXISTS provider_connections_order
                ON provider_connections(provider_id, created_at);
            CREATE TABLE IF NOT EXISTS usage_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                ts INTEGER NOT NULL,
                provider_id TEXT NOT NULL,
                connection_id TEXT,
                window_label TEXT NOT NULL,
                window_group TEXT,
                used_percent REAL NOT NULL,
                amount TEXT,
                resets_at INTEGER,
                stale INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS usage_history_lookup
                ON usage_history(provider_id, ts DESC);
            CREATE INDEX IF NOT EXISTS usage_history_ts
                ON usage_history(ts);
            INSERT INTO app_metadata (key, value) VALUES ('schema_version', '3')
                ON CONFLICT(key) DO UPDATE SET value = '3';",
        )?;
        Ok(Self {
            connection: std::sync::Arc::new(Mutex::new(connection)),
            secret_store,
        })
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, Connection> {
        self.connection
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn list(&self) -> Result<Vec<ProviderConnection>, String> {
        let connection = self.lock();
        list_from(&connection)
    }

    pub fn has_enabled_connection(&self, provider_id: &str, option_id: &str) -> bool {
        self.lock()
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM provider_connections
                 WHERE provider_id = ?1 AND option_id = ?2 AND enabled = 1)",
                params![provider_id, option_id],
                |row| row.get(0),
            )
            .unwrap_or(false)
    }

    pub fn save(
        &self,
        input: ConnectionInput,
        secret: Option<String>,
    ) -> Result<ProviderConnection, String> {
        let secret = secret.map(Zeroizing::new);
        let input = normalize(input)?;
        let option = find_option(&input.provider_id, &input.option_id)
            .ok_or_else(|| "Método de conexão não suportado".to_owned())?;
        if option.billing_mode != input.billing_mode {
            return Err("O método selecionado não corresponde ao tipo de cobrança".into());
        }
        if secret
            .as_ref()
            .is_some_and(|value| !value.trim().is_empty())
            && !option.requires_credential
        {
            return Err("Este método não aceita credencial".into());
        }

        let mut protected_secret = None;
        if let Some(secret) = secret.filter(|value| !value.trim().is_empty()) {
            let mut plaintext = secret.as_bytes().to_vec();
            if plaintext.len() > 16_384 {
                plaintext.zeroize();
                return Err("A chave excede o limite local de 16 KiB".into());
            }
            let result = self.secret_store.protect(&input.id, &plaintext);
            plaintext.zeroize();
            protected_secret = Some(result?);
        }

        let mut connection = self.lock();
        let transaction = connection.transaction().map_err(db_error)?;
        let created_at: Option<i64> = transaction
            .query_row(
                "SELECT created_at FROM provider_connections WHERE id = ?1",
                [&input.id],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_error)?;
        let has_secret: bool = transaction
            .query_row(
                "SELECT protected_secret IS NOT NULL FROM provider_connections WHERE id = ?1",
                [&input.id],
                |row| row.get::<_, bool>(0),
            )
            .optional()
            .map_err(db_error)?
            .unwrap_or(false);
        if option.requires_credential && protected_secret.is_none() && !has_secret {
            return Err("Informe a chave necessária para este método".into());
        }

        let candidate = ProviderConnection {
            id: input.id.clone(),
            provider_id: input.provider_id.clone(),
            option_id: input.option_id.clone(),
            display_name: input.display_name.clone(),
            billing_mode: input.billing_mode.clone(),
            enabled: input.enabled,
            created_at: created_at.unwrap_or_else(unix_now),
            account_label: input.account_label.clone(),
            workspace_id: input.workspace_id.clone(),
            endpoint: input.endpoint.clone(),
            has_secret: protected_secret.is_some() || has_secret,
        };
        let mut all = list_from(&transaction)?;
        all.retain(|item| item.id != candidate.id);
        all.push(candidate.clone());
        if all.len() > 100 {
            return Err("O limite local de 100 conexões foi excedido".into());
        }
        validate_active_connections(&all)?;

        transaction
            .execute(
                "INSERT INTO provider_connections
                    (id, provider_id, option_id, display_name, billing_mode, enabled, created_at,
                     account_label, workspace_id, endpoint, protected_secret)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                 ON CONFLICT(id) DO UPDATE SET
                    provider_id = excluded.provider_id,
                    option_id = excluded.option_id,
                    display_name = excluded.display_name,
                    billing_mode = excluded.billing_mode,
                    enabled = excluded.enabled,
                    account_label = excluded.account_label,
                    workspace_id = excluded.workspace_id,
                    endpoint = excluded.endpoint,
                    protected_secret = COALESCE(excluded.protected_secret, provider_connections.protected_secret)",
                params![
                    input.id,
                    input.provider_id,
                    input.option_id,
                    input.display_name,
                    input.billing_mode,
                    input.enabled,
                    candidate.created_at,
                    input.account_label,
                    input.workspace_id,
                    input.endpoint,
                    protected_secret,
                ],
            )
            .map_err(db_error)?;
        transaction.commit().map_err(db_error)?;
        Ok(candidate)
    }

    pub fn set_enabled(&self, id: String, enabled: bool) -> Result<(), String> {
        let mut connection = self.lock();
        let transaction = connection.transaction().map_err(db_error)?;
        let changed = transaction
            .execute(
                "UPDATE provider_connections SET enabled = ?2 WHERE id = ?1",
                params![id, enabled],
            )
            .map_err(db_error)?;
        if changed == 0 {
            return Err("Conexão local não encontrada".into());
        }
        validate_active_connections(&list_from(&transaction)?)?;
        transaction.commit().map_err(db_error)
    }

    pub fn remove(&self, id: String) -> Result<(), String> {
        let connection = self.lock();
        connection
            .execute("DELETE FROM provider_connections WHERE id = ?1", [id])
            .map_err(db_error)?;
        Ok(())
    }

    pub(crate) fn credential(&self, id: &str) -> Result<Option<SecretValue>, String> {
        let encrypted: Option<Vec<u8>> = self
            .lock()
            .query_row(
                "SELECT protected_secret FROM provider_connections WHERE id = ?1",
                [id],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_error)?
            .flatten();
        encrypted
            .map(|bytes| self.secret_store.unprotect(id, &bytes).map(SecretValue))
            .transpose()
    }

    pub(crate) fn store_credential(&self, id: &str, plaintext: &[u8]) -> Result<(), String> {
        if plaintext.len() > 64 * 1024 {
            return Err("A credencial local excede 64 KiB".into());
        }
        let protected = self.secret_store.protect(id, plaintext)?;
        let changed = self
            .lock()
            .execute(
                "UPDATE provider_connections SET protected_secret = ?2 WHERE id = ?1",
                params![id, protected],
            )
            .map_err(db_error)?;
        if changed == 0 {
            return Err("Conexão local não encontrada".into());
        }
        Ok(())
    }

    pub(crate) fn clear_credential(&self, id: &str) -> Result<(), String> {
        self.lock()
            .execute(
                "UPDATE provider_connections SET protected_secret = NULL WHERE id = ?1",
                [id],
            )
            .map_err(db_error)?;
        Ok(())
    }
}

#[tauri::command]
pub fn connection_catalog() -> Vec<ConnectionProvider> {
    crate::provider_core::ProviderRegistry::builtin().catalog()
}

#[tauri::command]
pub fn provider_connections(
    db: State<'_, LocalDatabase>,
) -> Result<Vec<ProviderConnection>, String> {
    db.list()
}

#[tauri::command]
pub fn save_provider_connection(
    connection: ConnectionInput,
    secret: Option<String>,
    db: State<'_, LocalDatabase>,
) -> Result<ProviderConnection, String> {
    db.save(connection, secret)
}

#[tauri::command]
pub fn set_provider_connection_enabled(
    id: String,
    enabled: bool,
    db: State<'_, LocalDatabase>,
) -> Result<(), String> {
    db.set_enabled(id, enabled)
}

#[tauri::command]
pub fn remove_provider_connection(id: String, db: State<'_, LocalDatabase>) -> Result<(), String> {
    db.remove(id)
}

#[tauri::command]
pub async fn verify_provider_connection(
    id: String,
    db: State<'_, LocalDatabase>,
    mcp_cache: State<'_, crate::mcp::McpQuotaCache>,
) -> Result<ConnectionVerification, String> {
    let connection = db
        .list()?
        .into_iter()
        .find(|item| item.id == id)
        .ok_or_else(|| "Conexão local não encontrada".to_owned())?;
    if !connection.enabled {
        return Ok(ConnectionVerification {
            connected: false,
            message: "Ative esta conexÃ£o antes de verificÃ¡-la".into(),
        });
    }
    if !verification_is_implemented(&connection.provider_id, &connection.option_id) {
        return Ok(ConnectionVerification {
            connected: false,
            message: "Verificador local não disponível para este método".into(),
        });
    }
    match (
        connection.provider_id.as_str(),
        connection.option_id.as_str(),
    ) {
        ("codex", "subscription") => {
            return Ok(match crate::codex::read_quota().await {
                Ok(windows) if !windows.is_empty() => ConnectionVerification {
                    connected: true,
                    message: format!(
                        "Codex local respondeu com {} janela(s) de cota",
                        windows.len()
                    ),
                },
                Ok(_) => ConnectionVerification {
                    connected: false,
                    message: "Codex respondeu sem janelas de cota".into(),
                },
                Err(message) => ConnectionVerification {
                    connected: false,
                    message,
                },
            });
        }
        ("claude", "subscription") => {
            let snapshot = crate::claude::read_plan_history();
            return Ok(if !snapshot.windows.is_empty() {
                ConnectionVerification {
                    connected: true,
                    message: if snapshot.stale {
                        "HistÃ³rico local encontrado, mas a amostra estÃ¡ desatualizada".into()
                    } else {
                        format!(
                            "HistÃ³rico local do Claude encontrado com {} janela(s)",
                            snapshot.windows.len()
                        )
                    },
                }
            } else {
                ConnectionVerification {
                    connected: false,
                    message: snapshot
                        .error
                        .unwrap_or_else(|| "HistÃ³rico local do Claude sem dados de cota".into()),
                }
            });
        }
        ("antigravity", "subscription") => {
            return Ok(match crate::antigravity::read_local_status().await {
                Ok(snapshot) if !snapshot.quota.windows.is_empty() => ConnectionVerification {
                    connected: true,
                    message: format!(
                        "Servidor local do Antigravity respondeu com {} janela(s) de cota",
                        snapshot.quota.windows.len()
                    ),
                },
                Ok(_) => ConnectionVerification {
                    connected: false,
                    message: "Servidor local do Antigravity respondeu sem janelas de cota".into(),
                },
                Err(error) => ConnectionVerification {
                    connected: false,
                    message: error.message(),
                },
            });
        }
        ("magnific", "credits") | ("openrouter", "credits") => {
            return Ok(match mcp_cache.verify_connection(&db, &connection).await {
                Ok(snapshot) if !snapshot.windows.is_empty() => ConnectionVerification {
                    connected: true,
                    message: format!(
                        "Saldo MCP confirmado em {} janela(s)",
                        snapshot.windows.len()
                    ),
                },
                Ok(_) => ConnectionVerification {
                    connected: false,
                    message: "O provider respondeu sem dados de saldo reconhecidos".into(),
                },
                Err(message) => ConnectionVerification {
                    connected: false,
                    message,
                },
            });
        }
        ("cursor", "subscription") => {
            return Ok(match crate::cursor::read_quota().await {
                Ok(windows) => ConnectionVerification {
                    connected: true,
                    message: format!("Cursor respondeu com {} janela(s) de cota", windows.len()),
                },
                Err(message) => ConnectionVerification {
                    connected: false,
                    message,
                },
            });
        }
        ("kimi", "subscription") => {
            return Ok(match crate::kimi::read_quota().await {
                Ok(windows) => ConnectionVerification {
                    connected: true,
                    message: format!("Kimi respondeu com {} janela(s) de cota", windows.len()),
                },
                Err(message) => ConnectionVerification {
                    connected: false,
                    message,
                },
            });
        }
        ("opencode", "subscription") => {
            return Ok(match crate::opencode::read_quota().await {
                Ok(windows) => ConnectionVerification {
                    connected: true,
                    message: format!("OpenCode respondeu com {} janela(s) de cota", windows.len()),
                },
                Err(message) => ConnectionVerification {
                    connected: false,
                    message,
                },
            });
        }
        _ => {}
    }
    if connection.provider_id != "claude" || connection.option_id != "api" {
        return Ok(ConnectionVerification {
            connected: false,
            message: "O verificador deste método ainda está sendo migrado".into(),
        });
    }
    let Some(secret) = db.credential(&id)? else {
        return Ok(ConnectionVerification {
            connected: false,
            message: "Chave Admin/Analytics não configurada".into(),
        });
    };
    let api_key = reqwest::header::HeaderValue::from_bytes(secret.expose())
        .map_err(|_| "A chave armazenada não é válida para o cabeçalho Anthropic".to_owned())?;
    let now = time::OffsetDateTime::now_utc();
    let end = now.date().with_time(time::Time::MIDNIGHT).assume_utc();
    let earliest = time::Date::from_calendar_date(2026, time::Month::January, 1)
        .map_err(|_| "Data local inválida".to_owned())?;
    let mut start_date = end.date().previous_day().unwrap_or_else(|| end.date());
    if start_date < earliest {
        start_date = earliest;
    }
    let start = start_date
        .with_time(time::Time::MIDNIGHT)
        .assume_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .map_err(|_| "Não foi possível preparar a consulta Analytics".to_owned())?;
    let end = end
        .format(&time::format_description::well_known::Rfc3339)
        .map_err(|_| "Não foi possível preparar a consulta Analytics".to_owned())?;

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(25))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "Não foi possível preparar a conexão HTTPS".to_owned())?;
    let mut request = client
        .get("https://api.anthropic.com/v1/organizations/analytics/usage")
        .header("x-api-key", api_key)
        .header("anthropic-version", "2026-10-21")
        .header("anthropic-beta", "analytics-usage-cost-2026-08-24")
        .query(&[
            ("starting_at", start.as_str()),
            ("ending_at", end.as_str()),
            ("time_bucket_width", "1d"),
            ("group_by[]", "model"),
            ("order_by", "time"),
            ("order", "asc"),
            ("limit", "1000"),
        ]);
    if let Some(workspace) = connection.workspace_id.as_deref() {
        request = request.query(&[("workspace_ids[]", workspace)]);
    }
    let response = match request.send().await {
        Ok(response) => response,
        Err(_) => {
            return Ok(ConnectionVerification {
                connected: false,
                message: "Não foi possível alcançar a Anthropic Analytics API".into(),
            });
        }
    };
    let status = response.status();
    if !status.is_success() {
        let message = match status.as_u16() {
            401 | 403 => "Chave recusada ou sem escopo de Analytics".to_owned(),
            429 => "Anthropic limitou temporariamente as consultas".to_owned(),
            code => format!("Anthropic respondeu HTTP {code}"),
        };
        return Ok(ConnectionVerification {
            connected: false,
            message,
        });
    }
    if response
        .content_length()
        .is_some_and(|size| size > 2_000_000)
    {
        return Ok(ConnectionVerification {
            connected: false,
            message: "A resposta ultrapassou o limite de segurança local".into(),
        });
    }
    let body = match response.bytes().await {
        Ok(body) if body.len() <= 2_000_000 => body,
        _ => {
            return Ok(ConnectionVerification {
                connected: false,
                message: "Resposta da Anthropic inválida ou acima do limite local".into(),
            });
        }
    };
    let valid = serde_json::from_slice::<serde_json::Value>(&body)
        .ok()
        .and_then(|document| {
            document
                .get("data")
                .and_then(|data| data.as_array())
                .map(|_| ())
        })
        .is_some();
    Ok(ConnectionVerification {
        connected: valid,
        message: if valid {
            "Analytics API acessível; os dados podem ter até 24 h de atraso".into()
        } else {
            "A Anthropic respondeu em formato inesperado".into()
        },
    })
}

const ANTHROPIC_COST_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(30 * 60);

#[derive(Default)]
pub struct AnthropicCostCache {
    entries:
        Mutex<std::collections::HashMap<String, (std::time::Instant, crate::codex::QuotaSnapshot)>>,
}

impl AnthropicCostCache {
    pub async fn read_enabled(
        &self,
        db: &LocalDatabase,
        force: bool,
    ) -> Option<crate::codex::QuotaSnapshot> {
        let connections = db
            .list()
            .ok()?
            .into_iter()
            .filter(|item| item.enabled && item.provider_id == "claude" && item.option_id == "api")
            .collect::<Vec<_>>();
        if connections.is_empty() {
            return None;
        }
        let mut combined = crate::codex::QuotaSnapshot::default();
        for connection in connections {
            let cached = self
                .entries
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .get(&connection.id)
                .cloned();
            let snapshot = if let Some((at, snap)) = cached.as_ref() {
                if !force && at.elapsed() < ANTHROPIC_COST_CACHE_TTL {
                    snap.clone()
                } else {
                    match fetch_anthropic_cost(db, &connection).await {
                        Ok(fresh) => {
                            self.entries
                                .lock()
                                .unwrap_or_else(|poisoned| poisoned.into_inner())
                                .insert(
                                    connection.id.clone(),
                                    (std::time::Instant::now(), fresh.clone()),
                                );
                            fresh
                        }
                        Err(err) => {
                            let mut stale_snap = snap.clone();
                            stale_snap.stale = !stale_snap.windows.is_empty();
                            stale_snap.error = Some(err);
                            stale_snap
                        }
                    }
                }
            } else {
                match fetch_anthropic_cost(db, &connection).await {
                    Ok(fresh) => {
                        self.entries
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                            .insert(
                                connection.id.clone(),
                                (std::time::Instant::now(), fresh.clone()),
                            );
                        fresh
                    }
                    Err(err) => crate::codex::QuotaSnapshot {
                        error: Some(err),
                        last_attempt_at: Some(unix_now()),
                        ..crate::codex::QuotaSnapshot::default()
                    },
                }
            };
            combined.windows.extend(snapshot.windows);
            combined.checked_at = combined.checked_at.max(snapshot.checked_at);
            combined.last_attempt_at = combined.last_attempt_at.max(snapshot.last_attempt_at);
            combined.source_updated_at = combined.source_updated_at.max(snapshot.source_updated_at);
            combined.stale |= snapshot.stale;
            if combined.error.is_none() {
                combined.error = snapshot.error;
            }
        }
        Some(combined)
    }
}

async fn fetch_anthropic_cost(
    db: &LocalDatabase,
    connection: &ProviderConnection,
) -> Result<crate::codex::QuotaSnapshot, String> {
    let Some(secret) = db.credential(&connection.id)? else {
        return Err("Chave Admin/Analytics não configurada".into());
    };
    let api_key = reqwest::header::HeaderValue::from_bytes(secret.expose())
        .map_err(|_| "A chave armazenada não é válida para o cabeçalho Anthropic".to_owned())?;
    drop(secret);
    let now = time::OffsetDateTime::now_utc();
    let end = now.date().with_time(time::Time::MIDNIGHT).assume_utc();
    let earliest = time::Date::from_calendar_date(2026, time::Month::January, 1)
        .map_err(|_| "Data local inválida".to_owned())?;
    let mut start_date = end.date();
    for _ in 0..30 {
        start_date = start_date.previous_day().unwrap_or(start_date);
    }
    if start_date < earliest {
        start_date = earliest;
    }
    let start = start_date
        .with_time(time::Time::MIDNIGHT)
        .assume_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .map_err(|_| "Não foi possível preparar a consulta Analytics".to_owned())?;
    let end = end
        .format(&time::format_description::well_known::Rfc3339)
        .map_err(|_| "Não foi possível preparar a consulta Analytics".to_owned())?;

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(25))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "Não foi possível preparar a conexão HTTPS".to_owned())?;
    let mut request = client
        .get("https://api.anthropic.com/v1/organizations/analytics/cost")
        .header("x-api-key", api_key)
        .header("anthropic-version", "2026-10-21")
        .header("anthropic-beta", "analytics-usage-cost-2026-08-24")
        .query(&[
            ("starting_at", start.as_str()),
            ("ending_at", end.as_str()),
            ("time_bucket_width", "1d"),
            ("group_by[]", "model"),
            ("order_by", "time"),
            ("order", "asc"),
            ("limit", "1000"),
        ]);
    if let Some(workspace) = connection.workspace_id.as_deref() {
        request = request.query(&[("workspace_ids[]", workspace)]);
    }
    let response = request
        .send()
        .await
        .map_err(|_| "Não foi possível alcançar a Anthropic Analytics API".to_owned())?;
    let status = response.status();
    if !status.is_success() {
        return Err(match status.as_u16() {
            401 | 403 => "Chave recusada ou sem escopo de Analytics".to_owned(),
            429 => "Anthropic limitou temporariamente as consultas".to_owned(),
            code => format!("Anthropic respondeu HTTP {code}"),
        });
    }
    if response
        .content_length()
        .is_some_and(|size| size > 2_000_000)
    {
        return Err("A resposta ultrapassou o limite de segurança local".to_owned());
    }
    let body = response
        .bytes()
        .await
        .ok()
        .filter(|bytes| bytes.len() <= 2_000_000)
        .ok_or_else(|| "Resposta da Anthropic inválida ou acima do limite local".to_owned())?;
    let total_usd = parse_anthropic_cost_usd(&body)
        .ok_or_else(|| "A Anthropic respondeu em formato inesperado".to_owned())?;
    let now_ts = unix_now();
    let label = if connection.display_name.trim().is_empty()
        || connection
            .display_name
            .eq_ignore_ascii_case("Anthropic API")
    {
        "Custo API (30d)".to_owned()
    } else {
        format!("Custo API · {}", connection.display_name)
    };
    Ok(crate::codex::QuotaSnapshot {
        windows: vec![crate::codex::QuotaWindow {
            label,
            group: Some("Anthropic API".into()),
            amount: Some(format!("US$ {:.2} gastos", total_usd).replace('.', ",")),
            used_percent: 0.0,
            resets_at: None,
        }],
        checked_at: Some(now_ts),
        resets: None,
        last_attempt_at: Some(now_ts),
        source_updated_at: Some(now_ts),
        stale: false,
        error: None,
    })
}

fn parse_anthropic_cost_usd(body: &[u8]) -> Option<f64> {
    let document: serde_json::Value = serde_json::from_slice(body).ok()?;
    let data = document.get("data")?.as_array()?;
    let mut total_cents = 0.0;
    for row in data {
        let Some(amount) = row.get("cost").and_then(|cost| cost.get("amount")) else {
            continue;
        };
        let cents = amount
            .as_f64()
            .or_else(|| amount.as_str().and_then(|s| s.parse::<f64>().ok()));
        if let Some(cents) = cents.filter(|v| v.is_finite() && *v >= 0.0) {
            total_cents += cents;
        }
    }
    Some(total_cents / 100.0)
}

fn verification_is_implemented(provider_id: &str, option_id: &str) -> bool {
    matches!(
        (provider_id, option_id),
        ("codex", "subscription")
            | ("claude", "subscription")
            | ("claude", "api")
            | ("antigravity", "subscription")
            | ("cursor", "subscription")
            | ("kimi", "subscription")
            | ("opencode", "subscription")
            | ("magnific", "credits")
            | ("openrouter", "credits")
    )
}

fn normalize(mut input: ConnectionInput) -> Result<ConnectionInput, String> {
    if input.id.len() != 32 || !input.id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("ID da conexão inválido".into());
    }
    input.id.make_ascii_lowercase();
    input.display_name = input.display_name.trim().to_owned();
    if input.display_name.is_empty() || input.display_name.chars().count() > 80 {
        return Err("O nome deve ter entre 1 e 80 caracteres".into());
    }
    input.account_label = trim_optional(input.account_label, 120, "Conta")?;
    input.workspace_id = trim_optional(input.workspace_id, 120, "Workspace")?;
    input.endpoint = trim_optional(input.endpoint, 2048, "Endpoint")?;
    if let Some(endpoint) = &input.endpoint {
        let url = url::Url::parse(endpoint).map_err(|_| "Endpoint inválido".to_owned())?;
        let secure = url.scheme() == "https";
        let local = url.scheme() == "http"
            && matches!(
                url.host_str(),
                Some("localhost" | "127.0.0.1" | "[::1]" | "::1")
            );
        if !secure && !local {
            return Err("O endpoint precisa usar HTTPS ou loopback local".into());
        }
    }
    input.provider_id = input.provider_id.trim().to_ascii_lowercase();
    input.option_id = input.option_id.trim().to_ascii_lowercase();
    Ok(input)
}

fn trim_optional(value: Option<String>, max: usize, label: &str) -> Result<Option<String>, String> {
    let value = value
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty());
    if value
        .as_ref()
        .is_some_and(|text| text.chars().count() > max)
    {
        return Err(format!("{label} excede o limite de {max} caracteres"));
    }
    Ok(value)
}

fn find_option(provider_id: &str, option_id: &str) -> Option<ConnectionOption> {
    connection_catalog()
        .into_iter()
        .find(|provider| provider.id == provider_id)?
        .options
        .into_iter()
        .find(|option| option.id == option_id)
}

fn validate_active_connections(items: &[ProviderConnection]) -> Result<(), String> {
    for provider_id in ["claude", "codex", "antigravity"] {
        if items
            .iter()
            .filter(|item| {
                item.enabled && item.provider_id == provider_id && item.option_id == "subscription"
            })
            .count()
            > 1
        {
            return Err("Esta fonte local permite somente uma conexão ativa por provider".into());
        }
    }
    let analytics: Vec<_> = items
        .iter()
        .filter(|item| item.enabled && item.provider_id == "claude" && item.option_id == "api")
        .collect();
    if analytics.len() > 1 && analytics.iter().any(|item| item.workspace_id.is_none()) {
        return Err("Conexões Anthropic ativas em paralelo precisam informar o workspace".into());
    }
    Ok(())
}

fn list_from(connection: &Connection) -> Result<Vec<ProviderConnection>, String> {
    let mut statement = connection
        .prepare(
            "SELECT id, provider_id, option_id, display_name, billing_mode, enabled, created_at,
                    account_label, workspace_id, endpoint, protected_secret IS NOT NULL
             FROM provider_connections ORDER BY created_at, provider_id, display_name",
        )
        .map_err(db_error)?;
    let rows = statement
        .query_map([], |row| {
            Ok(ProviderConnection {
                id: row.get(0)?,
                provider_id: row.get(1)?,
                option_id: row.get(2)?,
                display_name: row.get(3)?,
                billing_mode: row.get(4)?,
                enabled: row.get(5)?,
                created_at: row.get(6)?,
                account_label: row.get(7)?,
                workspace_id: row.get(8)?,
                endpoint: row.get(9)?,
                has_secret: row.get(10)?,
            })
        })
        .map_err(db_error)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(db_error)
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

fn db_error(error: rusqlite::Error) -> String {
    format!("Falha ao acessar o banco local: {error}")
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::{fs, time::SystemTime};

    fn temporary_database() -> (LocalDatabase, std::path::PathBuf) {
        let folder = std::env::temp_dir().join(format!(
            "quotadesk-tauri-connections-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        fs::create_dir_all(&folder).unwrap();
        let db = LocalDatabase::open(folder.join("isolated.sqlite3")).unwrap();
        (db, folder)
    }

    fn input(
        id: char,
        option_id: &str,
        billing_mode: &str,
        workspace_id: Option<&str>,
    ) -> ConnectionInput {
        ConnectionInput {
            id: id.to_string().repeat(32),
            provider_id: "claude".into(),
            option_id: option_id.into(),
            display_name: option_id.into(),
            billing_mode: billing_mode.into(),
            enabled: true,
            account_label: None,
            workspace_id: workspace_id.map(str::to_owned),
            endpoint: None,
        }
    }

    #[test]
    fn every_catalog_connection_method_has_a_verifier() {
        for provider in connection_catalog() {
            for option in provider.options {
                assert!(
                    verification_is_implemented(provider.id, option.id),
                    "missing verifier for {}/{}",
                    provider.id,
                    option.id
                );
            }
        }
        assert!(!verification_is_implemented("figma", "credits"));
        assert!(!verification_is_implemented("claude", "unknown"));
    }

    #[test]
    fn same_provider_keeps_subscription_and_api_connection_independent() {
        let (db, folder) = temporary_database();
        db.save(input('a', "subscription", "subscription", None), None)
            .unwrap();
        db.save(
            input('b', "api", "token_metered", Some("workspace-dev")),
            Some("test-key-that-must-not-appear-plaintext".into()),
        )
        .unwrap();

        let items = db.list().unwrap();
        assert_eq!(items.len(), 2);
        assert!(items.iter().any(|item| item.billing_mode == "subscription"));
        assert!(
            items
                .iter()
                .any(|item| item.billing_mode == "token_metered")
        );
        assert!(
            items
                .iter()
                .find(|item| item.id == "b".repeat(32))
                .unwrap()
                .has_secret
        );

        let secret = db.credential(&"b".repeat(32)).unwrap().unwrap();
        assert_eq!(secret.expose(), b"test-key-that-must-not-appear-plaintext");
        let encrypted = db
            .lock()
            .query_row(
                "SELECT protected_secret FROM provider_connections WHERE id = ?1",
                ["b".repeat(32)],
                |row| row.get::<_, Vec<u8>>(0),
            )
            .unwrap();
        assert!(
            !encrypted
                .windows(b"test-key-that-must-not-appear-plaintext".len())
                .any(|window| window == b"test-key-that-must-not-appear-plaintext")
        );

        drop(secret);
        drop(db);
        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn duplicate_active_local_subscription_is_rejected_without_partial_write() {
        let (db, folder) = temporary_database();
        db.save(input('a', "subscription", "subscription", None), None)
            .unwrap();
        assert!(
            db.save(input('c', "subscription", "subscription", None), None)
                .is_err()
        );
        assert_eq!(db.list().unwrap().len(), 1);
        drop(db);
        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn oauth_credentials_are_encrypted_on_the_connection_row_and_can_be_cleared() {
        let (db, folder) = temporary_database();
        let mut connection = input('d', "credits", "credits", None);
        connection.provider_id = "openrouter".into();
        db.save(connection, None).unwrap();
        let id = "d".repeat(32);
        let oauth = br#"{"client_id":"local-client","access_token":"fixture-token"}"#; // leak-scan:allow
        db.store_credential(&id, oauth).unwrap();
        let protected = db
            .lock()
            .query_row(
                "SELECT protected_secret FROM provider_connections WHERE id = ?1",
                [&id],
                |row| row.get::<_, Vec<u8>>(0),
            )
            .unwrap();
        assert!(
            !protected
                .windows(13)
                .any(|window| window == b"fixture-token")
        );
        let credential = db.credential(&id).unwrap().unwrap();
        assert_eq!(credential.expose(), oauth);
        drop(credential);
        db.clear_credential(&id).unwrap();
        assert!(db.credential(&id).unwrap().is_none());
        drop(db);
        let _ = fs::remove_dir_all(folder);
    }
}

#[cfg(test)]
mod cross_platform_tests {
    use super::*;
    use crate::credential_store::{SecretStore, TestXorSecretStore};
    use std::{fs, sync::Arc, time::SystemTime};

    #[test]
    fn custom_secret_store_isolates_credentials_across_connections() {
        let folder = std::env::temp_dir().join(format!(
            "quotadesk-tauri-secret-store-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        fs::create_dir_all(&folder).unwrap();
        let db = LocalDatabase::open_with_store(
            folder.join("isolated.sqlite3"),
            Arc::new(TestXorSecretStore),
        )
        .unwrap();

        let id = "e".repeat(32);
        let input = ConnectionInput {
            id: id.clone(),
            provider_id: "claude".into(),
            option_id: "api".into(),
            display_name: "Anthropic API".into(),
            billing_mode: "token_metered".into(),
            enabled: true,
            account_label: None,
            workspace_id: None,
            endpoint: None,
        };
        db.save(input, Some("sk-ant-fixture-secret".into())) // leak-scan:allow
            .unwrap();

        let loaded = db.credential(&id).unwrap().unwrap();
        assert_eq!(loaded.expose(), b"sk-ant-fixture-secret"); // leak-scan:allow
        drop(loaded);

        let wrong_id = "f".repeat(32);
        let store = TestXorSecretStore;
        let encrypted = store.protect(&id, b"token").unwrap();
        assert!(store.unprotect(&wrong_id, &encrypted).is_err());

        drop(db);
        let _ = fs::remove_dir_all(folder);
    }
}
