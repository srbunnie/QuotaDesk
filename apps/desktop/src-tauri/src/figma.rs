use serde::Serialize;
use serde_json::Value;
use std::{
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::time::timeout;

const STATUS_URL: &str = "https://status.figma.com/api/v2/summary.json";
const POLL_INTERVAL: Duration = Duration::from_secs(60 * 60);
const RETRY_INTERVAL: Duration = Duration::from_secs(5 * 60);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_RESPONSE_BYTES: usize = 1024 * 1024;
const QUOTA_NOTICE: &str =
    "Saldo individual não disponível por API pública; consulte AI balance no Figma";

#[derive(Clone, Serialize)]
pub struct FigmaHealthSnapshot {
    pub service_state: String,
    pub label: String,
    pub detail: String,
    pub checked_at: Option<i64>,
    pub stale: bool,
    pub quota_notice: String,
}

impl Default for FigmaHealthSnapshot {
    fn default() -> Self {
        Self {
            service_state: "unknown".into(),
            label: "Consultando status".into(),
            detail: "Aguardando a primeira consulta à página pública de status do Figma".into(),
            checked_at: None,
            stale: false,
            quota_notice: QUOTA_NOTICE.into(),
        }
    }
}

#[derive(Default)]
pub struct FigmaHealthCache {
    snapshot: Mutex<FigmaHealthSnapshot>,
    last_attempt: Mutex<Option<Instant>>,
}

impl FigmaHealthCache {
    fn lock(&self) -> MutexGuard<'_, FigmaHealthSnapshot> {
        self.snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn snapshot(&self) -> FigmaHealthSnapshot {
        self.lock().clone()
    }

    pub async fn refresh_if_due(&self) {
        let retry = self.lock().stale || self.lock().service_state == "unknown";
        let interval = if retry { RETRY_INTERVAL } else { POLL_INTERVAL };
        let due = self
            .last_attempt
            .lock()
            .map(|mut last| {
                if last.is_some_and(|attempt| attempt.elapsed() < interval) {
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
        match timeout(REQUEST_TIMEOUT, fetch_status()).await {
            Ok(Ok(snapshot)) => *self.lock() = snapshot,
            Ok(Err(message)) => {
                let mut snapshot = self.lock();
                mark_failed(&mut snapshot, message);
            }
            Err(_) => {
                let mut snapshot = self.lock();
                mark_failed(
                    &mut snapshot,
                    "A consulta pública do Figma excedeu 15 segundos".into(),
                );
            }
        }
    }
}

fn mark_failed(snapshot: &mut FigmaHealthSnapshot, failure: String) {
    if snapshot.service_state == "unknown" {
        snapshot.label = "Status indisponível".into();
        snapshot.detail = failure;
        snapshot.checked_at = Some(unix_now());
        snapshot.stale = false;
    } else {
        snapshot.detail =
            "Não foi possível atualizar; exibindo o último estado público conhecido".into();
        snapshot.stale = true;
    }
}

async fn fetch_status() -> Result<FigmaHealthSnapshot, String> {
    let client = reqwest::Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "Não foi possível preparar a consulta pública do Figma".to_owned())?;
    let mut response =
        client.get(STATUS_URL).send().await.map_err(|_| {
            "Não foi possível consultar a página pública de status do Figma".to_owned()
        })?;
    if !response.status().is_success()
        || response
            .content_length()
            .is_some_and(|length| length > MAX_RESPONSE_BYTES as u64)
    {
        return Err("A página pública de status do Figma respondeu em formato inesperado".into());
    }
    let mut body = Vec::new();
    loop {
        let chunk = response
            .chunk()
            .await
            .map_err(|_| "Não foi possível ler a resposta de status do Figma".to_owned())?;
        let Some(chunk) = chunk else { break };
        if body.len().saturating_add(chunk.len()) > MAX_RESPONSE_BYTES {
            return Err("A resposta de status do Figma excedeu o limite local".into());
        }
        body.extend_from_slice(&chunk);
    }
    let document = serde_json::from_slice::<Value>(&body)
        .map_err(|_| "A página pública de status do Figma retornou JSON inválido".to_owned())?;
    Ok(parse_health(&document, unix_now()))
}

pub fn parse_health(root: &Value, checked_at: i64) -> FigmaHealthSnapshot {
    let Some(components) = root.get("components").and_then(Value::as_array) else {
        return unknown(
            "A resposta pública do Figma não contém componentes de status",
            checked_at,
        );
    };
    for component in components {
        if !component
            .get("name")
            .and_then(Value::as_str)
            .is_some_and(|name| name.eq_ignore_ascii_case("Figma agent"))
        {
            continue;
        }
        let state = component
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let label = match state.as_str() {
            "operational" => "Serviço OK",
            "degraded_performance" => "Degradado",
            "partial_outage" => "Falha parcial",
            "major_outage" => "Fora do ar",
            "under_maintenance" => "Em manutenção",
            _ => {
                return unknown(
                    "O Figma não informou um estado conhecido para o Agent",
                    checked_at,
                );
            }
        };
        return FigmaHealthSnapshot {
            service_state: state.clone(),
            label: label.into(),
            detail: format!(
                "Status global do Figma Agent: {label}. Isso não verifica créditos ou tarefas da sua conta."
            ),
            checked_at: Some(checked_at),
            stale: false,
            quota_notice: QUOTA_NOTICE.into(),
        };
    }
    unknown(
        "O componente Figma Agent não foi encontrado na página oficial",
        checked_at,
    )
}

fn unknown(message: &str, checked_at: i64) -> FigmaHealthSnapshot {
    FigmaHealthSnapshot {
        service_state: "unknown".into(),
        label: "Sem sinal".into(),
        detail: message.into(),
        checked_at: Some(checked_at),
        stale: false,
        quota_notice: QUOTA_NOTICE.into(),
    }
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_only_figma_agent_component_and_keeps_account_credits_unavailable() {
        let health = parse_health(
            &json!({ "components": [
                { "name": "Figma", "status": "major_outage" },
                { "name": "Figma agent", "status": "operational" }
            ]}),
            1_800_000_000,
        );
        assert_eq!(health.service_state, "operational");
        assert_eq!(health.checked_at, Some(1_800_000_000));
        assert!(health.detail.contains("não verifica créditos"));
        assert!(health.quota_notice.contains("não disponível"));
    }

    #[test]
    fn treats_unknown_status_and_missing_component_honestly() {
        assert_eq!(
            parse_health(
                &json!({"components": [{"name": "Figma agent", "status": "new_state"}]}),
                1
            )
            .service_state,
            "unknown"
        );
        assert_eq!(
            parse_health(&json!({"components": []}), 1).service_state,
            "unknown"
        );
    }

    #[test]
    fn keeps_last_known_health_when_refresh_fails() {
        let mut health = parse_health(
            &json!({"components": [{"name": "Figma agent", "status": "operational"}]}),
            1,
        );
        mark_failed(&mut health, "offline".into());
        assert_eq!(health.service_state, "operational");
        assert!(health.stale);
        assert!(health.detail.contains("último estado"));
    }
}
