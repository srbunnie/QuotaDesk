use crate::codex::QuotaSnapshot;
use crate::connections::{ConnectionOption, ConnectionProvider};
use serde::Serialize;

/// Capability flags declared by a read-only quota provider (inspired by T3 Code & OpenBot).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderCapabilities {
    pub supports_multiple_instances: bool,
    pub supports_quota_windows: bool,
    pub supports_live_activity: bool,
    pub supports_oauth_mcp: bool,
    pub experimental_local_probe: bool,
}

/// Normalized reason why a provider quota could not be read.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum QuotaUnavailableReason {
    Unsupported,
    ProbeFailed,
    Disabled,
    AuthRequired,
}

/// Normalized quota snapshot paired with an optional structured unavailability reason.
#[allow(dead_code)]
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NormalizedQuotaResult {
    pub snapshot: QuotaSnapshot,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unavailable_reason: Option<QuotaUnavailableReason>,
}

/// Metadata and connection options exposed by each quota-monitoring provider.
pub trait QuotaProvider: Send + Sync {
    fn id(&self) -> &'static str;
    fn display_name(&self) -> &'static str;
    fn capabilities(&self) -> ProviderCapabilities;
    fn connection_options(&self) -> Vec<ConnectionOption>;

    fn to_catalog_entry(&self) -> ConnectionProvider {
        ConnectionProvider::new(self.id(), self.display_name(), self.connection_options())
    }
}

struct BuiltinQuotaProvider {
    id: &'static str,
    display_name: &'static str,
    capabilities: ProviderCapabilities,
    options: fn() -> Vec<ConnectionOption>,
}

impl QuotaProvider for BuiltinQuotaProvider {
    fn id(&self) -> &'static str {
        self.id
    }

    fn display_name(&self) -> &'static str {
        self.display_name
    }

    fn capabilities(&self) -> ProviderCapabilities {
        self.capabilities
    }

    fn connection_options(&self) -> Vec<ConnectionOption> {
        (self.options)()
    }
}

/// Registry of all built-in quota providers supported by QuotaDesk.
pub struct ProviderRegistry {
    providers: Vec<Box<dyn QuotaProvider>>,
}

impl ProviderRegistry {
    pub fn builtin() -> Self {
        Self {
            providers: vec![
                Box::new(BuiltinQuotaProvider {
                    id: "claude",
                    display_name: "Claude / Anthropic",
                    capabilities: ProviderCapabilities {
                        supports_multiple_instances: true,
                        supports_quota_windows: true,
                        supports_live_activity: true,
                        supports_oauth_mcp: false,
                        experimental_local_probe: false,
                    },
                    options: || {
                        vec![
                            ConnectionOption::new(
                                "subscription",
                                "Assinatura Claude",
                                "subscription",
                                "Amostras locais do app Claude",
                                false,
                            ),
                            ConnectionOption::new(
                                "api",
                                "Anthropic API",
                                "token_metered",
                                "Tokens e custo reportados pela Anthropic",
                                true,
                            ),
                        ]
                    },
                }),
                Box::new(BuiltinQuotaProvider {
                    id: "codex",
                    display_name: "Codex",
                    capabilities: ProviderCapabilities {
                        supports_multiple_instances: false,
                        supports_quota_windows: true,
                        supports_live_activity: true,
                        supports_oauth_mcp: false,
                        experimental_local_probe: false,
                    },
                    options: || {
                        vec![ConnectionOption::new(
                            "subscription",
                            "Assinatura ChatGPT",
                            "subscription",
                            "Cotas da conta via Codex app-server",
                            false,
                        )]
                    },
                }),
                Box::new(BuiltinQuotaProvider {
                    id: "antigravity",
                    display_name: "Google Antigravity",
                    capabilities: ProviderCapabilities {
                        supports_multiple_instances: false,
                        supports_quota_windows: true,
                        supports_live_activity: true,
                        supports_oauth_mcp: false,
                        experimental_local_probe: true,
                    },
                    options: || {
                        vec![ConnectionOption::new(
                            "subscription",
                            "Conta Google",
                            "subscription",
                            "Cotas via servidor local do Antigravity",
                            false,
                        )]
                    },
                }),
                Box::new(BuiltinQuotaProvider {
                    id: "cursor",
                    display_name: "Cursor",
                    capabilities: ProviderCapabilities {
                        supports_multiple_instances: false,
                        supports_quota_windows: true,
                        supports_live_activity: false,
                        supports_oauth_mcp: false,
                        experimental_local_probe: false,
                    },
                    options: || {
                        vec![ConnectionOption::new(
                            "subscription",
                            "Assinatura Cursor",
                            "subscription",
                            "Cotas do período via sessão local do Cursor",
                            false,
                        )]
                    },
                }),
                Box::new(BuiltinQuotaProvider {
                    id: "kimi",
                    display_name: "Kimi Code",
                    capabilities: ProviderCapabilities {
                        supports_multiple_instances: false,
                        supports_quota_windows: true,
                        supports_live_activity: false,
                        supports_oauth_mcp: false,
                        experimental_local_probe: false,
                    },
                    options: || {
                        vec![ConnectionOption::new(
                            "subscription",
                            "Assinatura Kimi",
                            "subscription",
                            "Cotas rolling/semanal via sessão local do Kimi CLI",
                            false,
                        )]
                    },
                }),
                Box::new(BuiltinQuotaProvider {
                    id: "opencode",
                    display_name: "OpenCode",
                    capabilities: ProviderCapabilities {
                        supports_multiple_instances: false,
                        supports_quota_windows: true,
                        supports_live_activity: false,
                        supports_oauth_mcp: false,
                        experimental_local_probe: false,
                    },
                    options: || {
                        vec![ConnectionOption::new(
                            "subscription",
                            "Assinatura OpenCode Go",
                            "subscription",
                            "Cotas rolling, semanal e mensal via sessão local do OpenCode",
                            false,
                        )]
                    },
                }),
                Box::new(BuiltinQuotaProvider {
                    id: "openrouter",
                    display_name: "OpenRouter",
                    capabilities: ProviderCapabilities {
                        supports_multiple_instances: false,
                        supports_quota_windows: false,
                        supports_live_activity: false,
                        supports_oauth_mcp: true,
                        experimental_local_probe: false,
                    },
                    options: || {
                        vec![ConnectionOption::new(
                            "credits",
                            "Créditos",
                            "credits",
                            "Saldo via MCP oficial, após conexão OAuth explícita",
                            false,
                        )]
                    },
                }),
                Box::new(BuiltinQuotaProvider {
                    id: "magnific",
                    display_name: "Magnific",
                    capabilities: ProviderCapabilities {
                        supports_multiple_instances: false,
                        supports_quota_windows: false,
                        supports_live_activity: false,
                        supports_oauth_mcp: true,
                        experimental_local_probe: false,
                    },
                    options: || {
                        vec![ConnectionOption::new(
                            "credits",
                            "Créditos",
                            "credits",
                            "Saldo via MCP oficial, após conexão OAuth explícita",
                            false,
                        )]
                    },
                }),
            ],
        }
    }

    pub fn catalog(&self) -> Vec<ConnectionProvider> {
        self.providers
            .iter()
            .map(|provider| provider.to_catalog_entry())
            .collect()
    }

    pub fn get(&self, provider_id: &str) -> Option<&dyn QuotaProvider> {
        self.providers
            .iter()
            .find(|provider| provider.id() == provider_id)
            .map(|provider| provider.as_ref())
    }
}

pub const FORCE_COOLDOWN: std::time::Duration = std::time::Duration::from_secs(15);
const BACKOFF_STEPS_SECS: [u64; 4] = [120, 300, 900, 1800];
const MIN_BACKOFF: std::time::Duration = std::time::Duration::from_secs(30);
const MAX_BACKOFF: std::time::Duration = std::time::Duration::from_secs(1800);

#[derive(Default)]
struct GateState {
    in_flight: bool,
    last_attempt: Option<std::time::Instant>,
    backoff_until: Option<std::time::Instant>,
    consecutive_rate_limits: u32,
}

/// Coordinates provider refreshes: prevents concurrent in-flight calls, enforces a minimum
/// cooldown even on forced refreshes, and applies exponential backoff on HTTP 429/5xx.
#[derive(Default)]
pub struct RefreshGate {
    state: std::sync::Mutex<GateState>,
}

impl RefreshGate {
    fn lock(&self) -> std::sync::MutexGuard<'_, GateState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn try_acquire(
        &self,
        interval: std::time::Duration,
        force: bool,
    ) -> Option<RefreshPermit<'_>> {
        self.try_acquire_at(std::time::Instant::now(), interval, force)
    }

    fn try_acquire_at(
        &self,
        now: std::time::Instant,
        interval: std::time::Duration,
        force: bool,
    ) -> Option<RefreshPermit<'_>> {
        let mut state = self.lock();
        if state.in_flight {
            return None;
        }
        if state.backoff_until.is_some_and(|until| now < until) {
            return None;
        }
        let min_wait = if force { FORCE_COOLDOWN } else { interval };
        if state
            .last_attempt
            .is_some_and(|at| now.saturating_duration_since(at) < min_wait)
        {
            return None;
        }
        state.in_flight = true;
        state.last_attempt = Some(now);
        Some(RefreshPermit {
            gate: self,
            finished: false,
        })
    }
}

pub struct RefreshPermit<'a> {
    gate: &'a RefreshGate,
    finished: bool,
}

impl RefreshPermit<'_> {
    pub fn mark_success(mut self) {
        let mut state = self.gate.lock();
        state.in_flight = false;
        state.backoff_until = None;
        state.consecutive_rate_limits = 0;
        self.finished = true;
    }

    pub fn mark_error(mut self) {
        let mut state = self.gate.lock();
        state.in_flight = false;
        self.finished = true;
    }

    pub fn mark_rate_limited(self, retry_after: Option<std::time::Duration>) {
        self.mark_rate_limited_at(std::time::Instant::now(), retry_after);
    }

    fn mark_rate_limited_at(
        mut self,
        now: std::time::Instant,
        retry_after: Option<std::time::Duration>,
    ) {
        let mut state = self.gate.lock();
        state.in_flight = false;
        let idx = (state.consecutive_rate_limits as usize).min(BACKOFF_STEPS_SECS.len() - 1);
        state.consecutive_rate_limits = state.consecutive_rate_limits.saturating_add(1);
        let delay = retry_after
            .unwrap_or_else(|| std::time::Duration::from_secs(BACKOFF_STEPS_SECS[idx]))
            .clamp(MIN_BACKOFF, MAX_BACKOFF);
        state.backoff_until = Some(now + delay);
        self.finished = true;
    }
}

impl Drop for RefreshPermit<'_> {
    fn drop(&mut self) {
        if !self.finished {
            let mut state = self.gate.lock();
            state.in_flight = false;
        }
    }
}

pub enum QuotaFetch {
    Windows(Vec<crate::codex::QuotaWindow>),
    RateLimited {
        message: String,
        retry_after: Option<std::time::Duration>,
    },
    Error(String),
}

pub fn parse_retry_after(headers: &reqwest::header::HeaderMap) -> Option<std::time::Duration> {
    let raw = headers.get(reqwest::header::RETRY_AFTER)?.to_str().ok()?;
    let secs = raw.trim().parse::<u64>().ok()?;
    Some(std::time::Duration::from_secs(secs.clamp(1, 1800)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_registry_exposes_all_five_connection_providers() {
        let registry = ProviderRegistry::builtin();
        let catalog = registry.catalog();
        let ids: Vec<&str> = catalog.iter().map(|entry| entry.id).collect();
        assert_eq!(
            ids,
            vec![
                "claude",
                "codex",
                "antigravity",
                "cursor",
                "kimi",
                "opencode",
                "openrouter",
                "magnific"
            ]
        );
        assert!(
            registry
                .get("antigravity")
                .is_some_and(|p| p.capabilities().experimental_local_probe)
        );
        assert!(
            registry
                .get("openrouter")
                .is_some_and(|p| p.capabilities().supports_oauth_mcp)
        );
    }

    #[test]
    fn refresh_gate_blocks_concurrent_forced_and_rate_limited_calls() {
        let gate = RefreshGate::default();
        let interval = std::time::Duration::from_secs(180);
        let t0 = std::time::Instant::now();

        let p1 = gate.try_acquire_at(t0, interval, false).expect("first");
        assert!(
            gate.try_acquire_at(t0, interval, true).is_none(),
            "concurrent call blocked while in-flight"
        );
        p1.mark_success();

        // Within FORCE_COOLDOWN (15s), even force=true is blocked.
        assert!(
            gate.try_acquire_at(t0 + std::time::Duration::from_secs(5), interval, true)
                .is_none()
        );
        // After FORCE_COOLDOWN, force=true is allowed while !force still waits for interval.
        assert!(
            gate.try_acquire_at(t0 + std::time::Duration::from_secs(20), interval, false)
                .is_none()
        );
        let p2 = gate
            .try_acquire_at(t0 + std::time::Duration::from_secs(20), interval, true)
            .expect("force after cooldown");
        p2.mark_rate_limited_at(
            t0 + std::time::Duration::from_secs(20),
            Some(std::time::Duration::from_secs(90)),
        );

        // During 90s rate-limit backoff, even force=true is blocked.
        assert!(
            gate.try_acquire_at(t0 + std::time::Duration::from_secs(60), interval, true)
                .is_none()
        );
        // After backoff expires (t0 + 110s), force=true succeeds while !force still waits for interval.
        assert!(
            gate.try_acquire_at(t0 + std::time::Duration::from_secs(115), interval, false)
                .is_none()
        );
        assert!(
            gate.try_acquire_at(t0 + std::time::Duration::from_secs(115), interval, true)
                .is_some()
        );
    }
}
