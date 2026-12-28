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
    /// The account works, but what it shows was measured some time ago.
    stale: bool,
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
            // One transaction: an interrupted first run leaves an empty file, never half a profile.
            "PRAGMA foreign_keys = ON;
            BEGIN IMMEDIATE;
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
                ON CONFLICT(key) DO UPDATE SET value = '3';
            COMMIT;",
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
        let existing = transaction
            .query_row(
                "SELECT provider_id, option_id, created_at, protected_secret IS NOT NULL, enabled
                 FROM provider_connections WHERE id = ?1",
                [&input.id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, bool>(3)?,
                        row.get::<_, bool>(4)?,
                    ))
                },
            )
            .optional()
            .map_err(db_error)?;
        if existing.as_ref().is_some_and(|(provider, option, ..)| {
            provider != &input.provider_id || option != &input.option_id
        }) {
            return Err("Crie outra conexão para usar um provedor ou método diferente".into());
        }
        let was_enabled = existing.as_ref().map(|(.., enabled)| *enabled);
        let (created_at, has_secret) = existing
            .map(|(_, _, created, has_secret, _)| (created, has_secret))
            .unwrap_or_else(|| (unix_now(), false));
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
            created_at,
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
        // A new name alone is not another account.
        if was_enabled != Some(candidate.enabled) {
            record_account_change(
                &transaction,
                &candidate.provider_id,
                &candidate.option_id,
                was_enabled.is_none(),
            )?;
        }
        transaction.commit().map_err(db_error)?;
        Ok(candidate)
    }

    pub fn set_enabled(&self, id: String, enabled: bool) -> Result<(), String> {
        let mut connection = self.lock();
        let transaction = connection.transaction().map_err(db_error)?;
        let (provider, option) = method_of(&transaction, &id)?
            .ok_or_else(|| "Conexão local não encontrada".to_owned())?;
        if enabled && find_option(&provider, &option).is_none() {
            return Err("Esta integração está pausada".into());
        }
        transaction
            .execute(
                "UPDATE provider_connections SET enabled = ?2 WHERE id = ?1",
                params![id, enabled],
            )
            .map_err(db_error)?;
        record_account_change(&transaction, &provider, &option, false)?;
        validate_active_connections(&list_from(&transaction)?)?;
        transaction.commit().map_err(db_error)
    }

    pub fn remove(&self, id: String) -> Result<(), String> {
        let mut connection = self.lock();
        let transaction = connection.transaction().map_err(db_error)?;
        if let Some((provider, option)) = method_of(&transaction, &id)? {
            transaction
                .execute("DELETE FROM provider_connections WHERE id = ?1", [id])
                .map_err(db_error)?;
            record_account_change(&transaction, &provider, &option, false)?;
        }
        transaction.commit().map_err(db_error)
    }

    /// When the Claude account was last turned on or off, or removed. If the database does not
    /// say, everything measured until now may be from before it.
    pub fn claude_account_since(&self) -> Option<i64> {
        self.lock()
            .query_row(
                "SELECT value FROM app_metadata WHERE key = ?1",
                [CLAUDE_ACCOUNT_SINCE],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_or_else(
                |_| Some(unix_now()),
                |value| value.map(|since| since.parse().unwrap_or_else(|_| unix_now())),
            )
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

const CLAUDE_ACCOUNT_SINCE: &str = "claude_account_since";

fn method_of(connection: &Connection, id: &str) -> Result<Option<(String, String)>, String> {
    connection
        .query_row(
            "SELECT provider_id, option_id FROM provider_connections WHERE id = ?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(db_error)
}

/// The local files of Claude do not say whose numbers they are, so the moment of the change has
/// to survive a restart: it is saved together with the change, or neither is. A connection just
/// `added` matters only after one of the others.
fn record_account_change(
    transaction: &Connection,
    provider: &str,
    option: &str,
    added: bool,
) -> Result<(), String> {
    if (provider, option) != ("claude", "subscription") {
        return Ok(());
    }
    let statement = if added {
        "UPDATE app_metadata SET value = ?2 WHERE key = ?1"
    } else {
        "INSERT INTO app_metadata (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value"
    };
    transaction
        .execute(
            statement,
            params![CLAUDE_ACCOUNT_SINCE, unix_now().to_string()],
        )
        .map(drop)
        .map_err(db_error)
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

/// Turned on or off, added or removed: whoever is signed in to the tool now may be someone else,
/// so nothing read until here is reused.
async fn forget_readings(
    db: &LocalDatabase,
    connection: &ProviderConnection,
    codex: &crate::codex::CodexQuotaCache,
    antigravity: &crate::antigravity::AntigravityQuotaCache,
    mcp: &crate::mcp::McpQuotaCache,
    export: &crate::quota_export::QuotaExport,
) {
    use quotadesk_quota_reader::Provider;
    let provider = match (
        connection.provider_id.as_str(),
        connection.option_id.as_str(),
    ) {
        ("codex", "subscription") => Provider::Codex,
        ("claude", "subscription") => Provider::Claude,
        ("antigravity", "subscription") => Provider::Antigravity,
        ("openrouter", "credits") => Provider::OpenRouter,
        _ => return,
    };
    let _changing = export.connection_changed(db, provider);
    match (
        connection.provider_id.as_str(),
        connection.option_id.as_str(),
    ) {
        ("codex", "subscription") => codex.forget(),
        ("antigravity", "subscription") => antigravity.forget(),
        ("openrouter", "credits") => mcp.forget(&connection.id),
        ("claude", "subscription") => {
            let since = db.claude_account_since();
            // Waits for a file being read.
            let _ =
                tauri::async_runtime::spawn_blocking(move || crate::claude::account_changed(since))
                    .await;
        }
        _ => {}
    }
}

fn find_connection(db: &LocalDatabase, id: &str) -> Option<ProviderConnection> {
    db.list().ok()?.into_iter().find(|item| item.id == id)
}

#[tauri::command]
pub async fn save_provider_connection(
    connection: ConnectionInput,
    secret: Option<String>,
    db: State<'_, LocalDatabase>,
    codex_cache: State<'_, crate::codex::CodexQuotaCache>,
    antigravity_cache: State<'_, crate::antigravity::AntigravityQuotaCache>,
    api_cost: State<'_, AnthropicCostCache>,
    mcp_cache: State<'_, crate::mcp::McpQuotaCache>,
    export: State<'_, std::sync::Arc<crate::quota_export::QuotaExport>>,
) -> Result<ProviderConnection, String> {
    let before = find_connection(&db, &connection.id);
    let connection = db.save(connection, secret)?;
    api_cost.forget(&connection.id);
    // A new name alone keeps the readings.
    if before
        .as_ref()
        .is_none_or(|before| before.enabled != connection.enabled)
    {
        forget_readings(
            &db,
            &connection,
            &codex_cache,
            &antigravity_cache,
            &mcp_cache,
            &export,
        )
        .await;
    }
    Ok(connection)
}

#[tauri::command]
pub async fn set_provider_connection_enabled(
    id: String,
    enabled: bool,
    db: State<'_, LocalDatabase>,
    codex_cache: State<'_, crate::codex::CodexQuotaCache>,
    antigravity_cache: State<'_, crate::antigravity::AntigravityQuotaCache>,
    api_cost: State<'_, AnthropicCostCache>,
    mcp_cache: State<'_, crate::mcp::McpQuotaCache>,
    export: State<'_, std::sync::Arc<crate::quota_export::QuotaExport>>,
) -> Result<(), String> {
    db.set_enabled(id.clone(), enabled)?;
    api_cost.forget(&id);
    if let Some(connection) = find_connection(&db, &id) {
        forget_readings(
            &db,
            &connection,
            &codex_cache,
            &antigravity_cache,
            &mcp_cache,
            &export,
        )
        .await;
    }
    Ok(())
}

#[tauri::command]
pub async fn remove_provider_connection(
    id: String,
    db: State<'_, LocalDatabase>,
    codex_cache: State<'_, crate::codex::CodexQuotaCache>,
    antigravity_cache: State<'_, crate::antigravity::AntigravityQuotaCache>,
    api_cost: State<'_, AnthropicCostCache>,
    mcp_cache: State<'_, crate::mcp::McpQuotaCache>,
    export: State<'_, std::sync::Arc<crate::quota_export::QuotaExport>>,
) -> Result<(), String> {
    let removed = find_connection(&db, &id);
    db.remove(id.clone())?;
    api_cost.forget(&id);
    if let Some(connection) = removed {
        forget_readings(
            &db,
            &connection,
            &codex_cache,
            &antigravity_cache,
            &mcp_cache,
            &export,
        )
        .await;
    }
    Ok(())
}

#[tauri::command]
pub async fn verify_provider_connection(
    id: String,
    db: State<'_, LocalDatabase>,
    mcp_cache: State<'_, crate::mcp::McpQuotaCache>,
    codex_cache: State<'_, crate::codex::CodexQuotaCache>,
    antigravity_cache: State<'_, crate::antigravity::AntigravityQuotaCache>,
    api_cost: State<'_, AnthropicCostCache>,
    export: State<'_, std::sync::Arc<crate::quota_export::QuotaExport>>,
) -> Result<ConnectionVerification, String> {
    // Before the list, as in `read_enabled`.
    let started = api_cost.lock().generation;
    let connection = db
        .list()?
        .into_iter()
        .find(|item| item.id == id)
        .ok_or_else(|| "Conexão local não encontrada".to_owned())?;
    if !connection.enabled {
        return Ok(ConnectionVerification {
            connected: false,
            stale: false,
            message: "Ative esta conexão antes de verificá-la".into(),
        });
    }
    if !verification_is_implemented(&connection.provider_id, &connection.option_id) {
        return Ok(ConnectionVerification {
            connected: false,
            stale: false,
            message: "Consulta indisponível para esta integração. As preferências e a opção de remover foram preservadas.".into(),
        });
    }
    let result = match (
        connection.provider_id.as_str(),
        connection.option_id.as_str(),
    ) {
        ("codex", "subscription") => {
            codex_cache
                .refresh_if_due(true, || db.has_enabled_connection("codex", "subscription"))
                .await;
            settled_reading(codex_cache.settled().await, codex_cache.snapshot())
        }
        ("claude", "subscription") => {
            quota_for_verification(crate::read_claude_plan(true, &export).await)
        }
        ("antigravity", "subscription") => {
            let request = export.start(quotadesk_quota_reader::Provider::Antigravity);
            antigravity_cache
                .refresh_if_due(true, || {
                    db.has_enabled_connection("antigravity", "subscription")
                })
                .await;
            let settled = antigravity_cache.settled().await;
            let snapshot = antigravity_cache.snapshot().quota;
            if settled && let Some(request) = request {
                export.snapshot(request, &snapshot);
            }
            settled_reading(settled, snapshot)
        }
        ("openrouter", "credits") => {
            let request = export.start(quotadesk_quota_reader::Provider::OpenRouter);
            let result = mcp_cache.verify_connection(&db, &connection).await;
            if let (Some(request), Ok(snapshot)) = (request, &result) {
                export.balance(&request, &connection.id, snapshot);
            }
            result.and_then(quota_for_verification)
        }
        ("claude", "api") => {
            let snapshot = api_cost.read_one(&db, &connection, true, started).await;
            quota_for_verification(snapshot)
        }
        _ => Err("O verificador deste método ainda está sendo migrado".into()),
    };
    Ok(match result {
        Ok((windows, stale)) if !windows.is_empty() => {
            let readings = windows
                .iter()
                .take(8)
                .map(|window| {
                    let label = match &window.group {
                        Some(group) => format!("{group} · {}", window.label),
                        None => window.label.clone(),
                    };
                    let value = window
                        .amount
                        .clone()
                        .unwrap_or_else(|| format!("{:.0}% usado", window.used_percent));
                    format!("{label}: {value}")
                })
                .collect::<Vec<_>>()
                .join(" · ");
            ConnectionVerification {
                connected: !stale,
                stale,
                message: if stale {
                    format!("Leitura desatualizada · {readings}")
                } else {
                    readings
                },
            }
        }
        Ok(_) => ConnectionVerification {
            connected: false,
            stale: false,
            message: "Ainda não há dados de consumo disponíveis.".into(),
        },
        Err(message) => ConnectionVerification {
            connected: false,
            stale: false,
            message,
        },
    })
}

fn settled_reading(
    settled: bool,
    snapshot: crate::codex::QuotaSnapshot,
) -> Result<(Vec<crate::codex::QuotaWindow>, bool), String> {
    if !settled {
        return Err("A consulta ainda está em andamento. Tente de novo em instantes.".into());
    }
    quota_for_verification(snapshot)
}

fn quota_for_verification(
    snapshot: crate::codex::QuotaSnapshot,
) -> Result<(Vec<crate::codex::QuotaWindow>, bool), String> {
    match snapshot.error {
        Some(error) if snapshot.windows.is_empty() => Err(error),
        _ => Ok((snapshot.windows, snapshot.stale)),
    }
}

const ANTHROPIC_COST_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(30 * 60);

/// After a failure, so that an expired entry is not asked for again on every panel refresh.
const ANTHROPIC_COST_RETRY: std::time::Duration = std::time::Duration::from_secs(5 * 60);

struct CostEntry {
    ended: std::time::Instant,
    next_attempt: std::time::Instant,
    snapshot: crate::codex::QuotaSnapshot,
}

#[derive(Default)]
struct CostEntries {
    /// Goes up when a connection is edited, turned on or off, or removed: a reading that
    /// started before that is thrown away.
    generation: u64,
    /// Goes up with each reading kept.
    readings: u64,
    by_connection: std::collections::HashMap<String, CostEntry>,
}

#[derive(Default)]
pub struct AnthropicCostCache {
    entries: Mutex<CostEntries>,
    /// One request at a time, so an older answer never lands on top of a newer one.
    reading: tokio::sync::Mutex<()>,
}

fn changed_during_reading() -> crate::codex::QuotaSnapshot {
    crate::codex::QuotaSnapshot {
        error: Some("A conexão mudou durante a consulta; aguardando nova leitura".into()),
        last_attempt_at: Some(unix_now()),
        ..Default::default()
    }
}

impl AnthropicCostCache {
    fn lock(&self) -> MutexGuard<'_, CostEntries> {
        self.entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn forget(&self, id: &str) {
        let mut entries = self.lock();
        entries.generation += 1;
        entries.by_connection.remove(id);
    }

    fn current(&self, id: &str) -> Option<crate::codex::QuotaSnapshot> {
        self.lock()
            .by_connection
            .get(id)
            .filter(|entry| std::time::Instant::now() < entry.next_attempt)
            .map(|entry| entry.snapshot.clone())
    }

    fn store(
        &self,
        id: &str,
        generation: u64,
        result: Result<crate::codex::QuotaSnapshot, String>,
    ) -> crate::codex::QuotaSnapshot {
        let mut entries = self.lock();
        if entries.generation != generation {
            return changed_during_reading();
        }
        let (snapshot, wait) = match result {
            Ok(fresh) => (fresh, ANTHROPIC_COST_CACHE_TTL),
            Err(error) => {
                let mut last = entries
                    .by_connection
                    .get(id)
                    .map(|entry| entry.snapshot.clone())
                    .unwrap_or_default();
                last.stale = !last.windows.is_empty();
                last.error = Some(error);
                last.last_attempt_at = Some(unix_now());
                (last, ANTHROPIC_COST_RETRY)
            }
        };
        entries.readings += 1;
        entries.by_connection.insert(
            id.to_owned(),
            CostEntry {
                ended: std::time::Instant::now(),
                next_attempt: std::time::Instant::now() + wait,
                snapshot: snapshot.clone(),
            },
        );
        snapshot
    }

    async fn read_one(
        &self,
        db: &LocalDatabase,
        connection: &ProviderConnection,
        force: bool,
        started: u64,
    ) -> crate::codex::QuotaSnapshot {
        if !force && let Some(snapshot) = self.current(&connection.id) {
            return snapshot;
        }
        self.share(
            &connection.id,
            started,
            fetch_anthropic_cost(db, connection),
        )
        .await
    }

    /// Makes the request, unless one for the same connection ended while this was waiting or
    /// the connection changed meanwhile.
    async fn share(
        &self,
        id: &str,
        started: u64,
        request: impl Future<Output = Result<crate::codex::QuotaSnapshot, String>>,
    ) -> crate::codex::QuotaSnapshot {
        let asked = std::time::Instant::now();
        let _reading = self.reading.lock().await;
        {
            let entries = self.lock();
            if entries.generation != started {
                return changed_during_reading();
            }
            let shared = entries.by_connection.get(id);
            if let Some(entry) = shared.filter(|entry| entry.ended >= asked) {
                return entry.snapshot.clone();
            }
        }
        self.store(id, started, request.await)
    }

    /// The total mixes connections read at different moments: if one of them was edited or
    /// removed meanwhile, none of it is shown.
    fn finish(
        &self,
        started: u64,
        combined: crate::codex::QuotaByAccount,
    ) -> crate::codex::QuotaByAccount {
        if self.lock().generation == started {
            combined
        } else {
            crate::codex::QuotaByAccount {
                card: changed_during_reading(),
                ..Default::default()
            }
        }
    }

    /// Changes whenever what `read_enabled` would answer from here may have changed.
    pub fn version(&self) -> (u64, u64) {
        let entries = self.lock();
        (entries.generation, entries.readings)
    }

    pub async fn read_enabled(
        &self,
        db: &LocalDatabase,
        force: bool,
    ) -> Option<crate::codex::QuotaByAccount> {
        // Before the list: an edit made after this point discards the reading below.
        let started = self.lock().generation;
        let connections = db
            .list()
            .ok()?
            .into_iter()
            .filter(|item| item.enabled && item.provider_id == "claude" && item.option_id == "api")
            .collect::<Vec<_>>();
        if connections.is_empty() {
            return None;
        }
        let mut accounts = std::collections::BTreeMap::new();
        let mut combined = crate::codex::QuotaSnapshot::default();
        for connection in connections {
            let snapshot = self.read_one(db, &connection, force, started).await;
            accounts.insert(connection.id, snapshot.clone());
            combined.windows.extend(snapshot.windows);
            combined.checked_at = crate::codex::older(combined.checked_at, snapshot.checked_at);
            combined.last_attempt_at = combined.last_attempt_at.max(snapshot.last_attempt_at);
            combined.source_updated_at =
                crate::codex::older(combined.source_updated_at, snapshot.source_updated_at);
            combined.stale |= snapshot.stale;
            if combined.error.is_none() {
                combined.error = snapshot.error;
            }
        }
        let combined = crate::codex::QuotaByAccount {
            card: combined,
            accounts,
        };
        Some(self.finish(started, combined))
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
        ..Default::default()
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

    #[test]
    fn api_cost_of_a_previous_workspace_never_returns_after_an_edit() {
        let cost = |amount: &str| crate::codex::QuotaSnapshot {
            windows: vec![crate::codex::QuotaWindow {
                label: "Custo API".into(),
                group: None,
                amount: Some(amount.into()),
                used_percent: 0.0,
                resets_at: None,
            }],
            ..Default::default()
        };
        let cache = AnthropicCostCache::default();
        let generation = |cache: &AnthropicCostCache| cache.lock().generation;
        let started = generation(&cache);
        cache.store("api", started, Ok(cost("A")));
        // A failure keeps the same workspace's number, out of date, also on the next reading.
        let failed = cache.store("api", started, Err("falha".into()));
        assert!(failed.stale && cache.current("api").unwrap().stale);

        cache.forget("api");
        assert!(cache.current("api").is_none());
        // A reading of workspace A that ends after the edit is discarded.
        let late = cache.store("api", started, Ok(cost("A")));
        assert!(late.windows.is_empty() && cache.current("api").is_none());
        // Nor does a total that had already taken A in while waiting for another connection.
        let of = |amount: &str| crate::codex::QuotaByAccount {
            accounts: [("api".to_owned(), cost(amount))].into(),
            card: cost(amount),
        };
        let gone = cache.finish(started, of("A"));
        assert!(gone.card.windows.is_empty() && gone.accounts.is_empty());
        let kept = cache.finish(generation(&cache), of("B"));
        assert_eq!((kept.card.windows.len(), kept.accounts.len()), (1, 1));
        let failed = cache.store("api", generation(&cache), Err("falha".into()));
        assert!(failed.windows.is_empty() && failed.error.is_some());
    }

    #[test]
    fn api_cost_requests_are_shared_and_dropped_when_the_connection_changes() {
        for failing in [false, true] {
            let cache = AnthropicCostCache::default();
            let requests = std::cell::Cell::new(0);
            let read = || {
                let request = async {
                    requests.set(requests.get() + 1);
                    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
                    if failing {
                        Err("falha".to_owned())
                    } else {
                        Ok(crate::codex::QuotaSnapshot::default())
                    }
                };
                let started = cache.lock().generation;
                cache.share("api", started, request)
            };
            tauri::async_runtime::block_on(async {
                // A manual check asked for while the automatic reading runs.
                let (first, second) = tokio::join!(read(), read());
                assert_eq!(requests.get(), 1);
                assert_eq!(first.error.is_some(), failing);
                assert_eq!(second.error.is_some(), failing);
                read().await;
                assert_eq!(requests.get(), 2);

                // Turned off during the first request: its answer is thrown away and the
                // one waiting does not even ask.
                let turn_off = async {
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                    cache.forget("api");
                };
                let (first, second, ()) = tokio::join!(read(), read(), turn_off);
                assert_eq!(requests.get(), 3);
                assert_eq!(first.error, changed_during_reading().error);
                assert_eq!(second.error, changed_during_reading().error);
                assert!(cache.current("api").is_none());
            });
        }
    }

    #[test]
    fn verification_does_not_confirm_a_reading_still_running() {
        let snapshot = crate::codex::QuotaSnapshot::default();
        assert!(settled_reading(false, snapshot.clone()).is_err());
        assert!(settled_reading(true, snapshot).is_ok());
    }

    #[test]
    fn quota_verification_keeps_a_stale_reading_and_distinguishes_an_empty_cache() {
        use crate::codex::{QuotaSnapshot, QuotaWindow};

        let error = "Consulta interrompida";
        let failed = QuotaSnapshot {
            error: Some(error.into()),
            ..QuotaSnapshot::default()
        };
        assert_eq!(quota_for_verification(failed.clone()).unwrap_err(), error);

        let stale = QuotaSnapshot {
            windows: vec![QuotaWindow {
                label: "5 horas".into(),
                group: Some("Gemini".into()),
                amount: None,
                used_percent: 100.0,
                resets_at: None,
            }],
            stale: true,
            ..failed
        };
        let (windows, is_stale) = quota_for_verification(stale).unwrap();
        assert!(is_stale);
        assert_eq!(windows[0].used_percent, 100.0);

        let (windows, is_stale) = quota_for_verification(QuotaSnapshot::default()).unwrap();
        assert!(windows.is_empty());
        assert!(!is_stale);
    }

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
    fn the_change_of_a_claude_account_is_saved_with_the_change() {
        let (db, folder) = temporary_database();
        // Something recognizable, to see whether it was written again.
        let mark = |value: &str| {
            db.lock()
                .execute(
                    "UPDATE app_metadata SET value = ?2 WHERE key = ?1",
                    params![CLAUDE_ACCOUNT_SINCE, value],
                )
                .unwrap()
        };
        let plan = || input('a', "subscription", "subscription", None);
        let id = plan().id;
        // The first connection and a new name say nothing about whose numbers the files have.
        db.save(plan(), None).unwrap();
        db.save(plan(), None).unwrap();
        assert_eq!(db.claude_account_since(), None);

        let off = |enabled| ConnectionInput { enabled, ..plan() };
        db.save(off(false), None).unwrap();
        assert!(db.claude_account_since().is_some());
        mark("5");
        db.save(off(false), None).unwrap();
        assert_eq!(db.claude_account_since(), Some(5));
        db.set_enabled(id.clone(), true).unwrap();
        assert!(db.claude_account_since() > Some(5));
        mark("5");
        db.remove(id.clone()).unwrap();
        assert!(db.claude_account_since() > Some(5));
        // Added after a removal: it may be of someone else.
        mark("5");
        db.save(plan(), None).unwrap();
        assert!(db.claude_account_since() > Some(5));

        // A change that is refused leaves no trace, and one that cannot be recorded is refused.
        mark("5");
        assert!(db.set_enabled("f".repeat(32), false).is_err());
        assert_eq!(db.claude_account_since(), Some(5));
        db.lock()
            .execute_batch(
                "CREATE TRIGGER refuse BEFORE UPDATE ON app_metadata
                 BEGIN SELECT RAISE(ABORT, 'refused'); END;",
            )
            .unwrap();
        assert!(db.set_enabled(id.clone(), false).is_err());
        assert!(db.remove(id).is_err());
        assert!(db.list().unwrap()[0].enabled);
        db.lock().execute_batch("DROP TRIGGER refuse").unwrap();

        // Damaged: nothing measured until now is called current.
        mark("?");
        assert!(db.claude_account_since() > Some(5));
        drop(db);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn legacy_paused_connections_can_be_disabled_and_removed_but_not_reactivated() {
        let (db, folder) = temporary_database();
        let id = "e".repeat(32);
        db.lock()
            .execute(
                "INSERT INTO provider_connections
                 (id, provider_id, option_id, display_name, billing_mode, enabled, created_at)
                 VALUES (?1, 'magnific', 'credits', 'Magnific', 'credits', 1, 0)",
                [&id],
            )
            .unwrap();
        assert_eq!(db.list().unwrap().len(), 1);
        db.set_enabled(id.clone(), false).unwrap();
        assert!(db.set_enabled(id.clone(), true).is_err());
        let mut other_provider = input('e', "credits", "credits", None);
        other_provider.provider_id = "openrouter".into();
        assert!(db.save(other_provider, None).is_err());
        let remaining = db.list().unwrap().pop().unwrap();
        assert_eq!(remaining.provider_id, "magnific");
        assert!(!remaining.enabled);
        db.remove(id).unwrap();
        assert!(db.list().unwrap().is_empty());
        drop(db);
        fs::remove_dir_all(folder).unwrap();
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
