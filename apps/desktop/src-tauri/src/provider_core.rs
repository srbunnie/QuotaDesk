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
                                "Cotas via comando oficial do Claude Code",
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
                            "Cotas via comando oficial do Antigravity CLI",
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
/// After an attempt that ran out of time, counted from its end.
pub const SLOW_FAILURE_REST: std::time::Duration = std::time::Duration::from_secs(5);
const BACKOFF_STEPS_SECS: [u64; 4] = [120, 300, 900, 1800];
const MIN_BACKOFF: std::time::Duration = std::time::Duration::from_secs(30);
const MAX_BACKOFF: std::time::Duration = std::time::Duration::from_secs(1800);

#[derive(Default)]
struct GateState {
    in_flight: bool,
    /// Goes up when the account behind the readings may have changed.
    generation: u64,
    last_attempt: Option<std::time::Instant>,
    /// When an attempt that may take long failed.
    slow_failure: Option<std::time::Instant>,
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

    /// Waits for a reading already in flight, so that whoever asked to check a connection
    /// sees its result instead of the numbers from before it.
    pub async fn settled(&self, limit: std::time::Duration) -> bool {
        let deadline = std::time::Instant::now() + limit;
        while self.lock().in_flight {
            if std::time::Instant::now() >= deadline {
                return false;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        true
    }

    pub(crate) fn try_acquire_at(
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
        let too_soon = |since: Option<std::time::Instant>, wait| {
            since.is_some_and(|at| now.saturating_duration_since(at) < wait)
        };
        let min_wait = if force { FORCE_COOLDOWN } else { interval };
        if too_soon(state.last_attempt, min_wait) || too_soon(state.slow_failure, SLOW_FAILURE_REST)
        {
            return None;
        }
        state.in_flight = true;
        state.last_attempt = Some(now);
        Some(RefreshPermit {
            gate: self,
            generation: state.generation,
            finished: false,
        })
    }

    /// The next reading does not wait for the usual interval. A pause after a failure stays.
    pub fn make_due(&self) {
        self.lock().last_attempt = None;
    }

    /// The account may be another one: the reading in flight no longer counts, and the next one
    /// is due as soon as that one ends.
    pub fn forget(&self) {
        let mut state = self.lock();
        *state = GateState {
            in_flight: state.in_flight,
            generation: state.generation + 1,
            ..GateState::default()
        };
    }
}

pub struct RefreshPermit<'a> {
    gate: &'a RefreshGate,
    generation: u64,
    finished: bool,
}

impl RefreshPermit<'_> {
    /// False when the account changed after this reading started: its result is thrown away.
    pub fn is_current(&self) -> bool {
        self.gate.lock().generation == self.generation
    }

    pub fn mark_success(mut self) {
        let mut state = self.gate.lock();
        state.in_flight = false;
        state.slow_failure = None;
        state.backoff_until = None;
        state.consecutive_rate_limits = 0;
        self.finished = true;
    }

    pub fn mark_error(mut self) {
        let mut state = self.gate.lock();
        state.in_flight = false;
        self.finished = true;
    }

    /// There is a rest, even after `make_due`: a reading that failed by running out of time must
    /// not be due again the moment it ends.
    pub fn mark_slow_error(self) {
        self.gate.lock().slow_failure = Some(std::time::Instant::now());
        self.mark_error();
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

/// For the paused Cursor, Kimi and OpenCode readers.
#[allow(dead_code)]
pub enum QuotaFetch {
    Windows(Vec<crate::codex::QuotaWindow>),
    RateLimited {
        message: String,
        retry_after: Option<std::time::Duration>,
    },
    Error(String),
}

/// For the paused Cursor, Kimi and OpenCode readers.
#[allow(dead_code)]
pub fn parse_retry_after(headers: &reqwest::header::HeaderMap) -> Option<std::time::Duration> {
    let raw = headers.get(reqwest::header::RETRY_AFTER)?.to_str().ok()?;
    let secs = raw.trim().parse::<u64>().ok()?;
    Some(std::time::Duration::from_secs(secs.clamp(1, 1800)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_waits_for_the_reading_in_flight_up_to_its_limit() {
        use std::time::Duration;
        let gate = RefreshGate::default();
        let wait = |limit| tauri::async_runtime::block_on(gate.settled(limit));
        assert!(wait(Duration::ZERO));
        let permit = gate.try_acquire(Duration::ZERO, false).unwrap();
        assert!(!wait(Duration::from_millis(150)));
        drop(permit);
        assert!(wait(Duration::ZERO));
    }

    #[test]
    fn builtin_registry_exposes_only_supported_connection_providers() {
        let registry = ProviderRegistry::builtin();
        let catalog = registry.catalog();
        let ids: Vec<&str> = catalog.iter().map(|entry| entry.id).collect();
        assert_eq!(ids, vec!["claude", "codex", "antigravity", "openrouter"]);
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
    fn a_reading_that_ran_out_of_time_is_not_due_the_moment_it_ends() {
        use std::time::{Duration, Instant};
        let interval = Duration::from_secs(30);
        let started = Instant::now();
        // As if the reading had started 45 s ago, longer than the interval itself.
        let Some(began) = started.checked_sub(Duration::from_secs(45)) else {
            return;
        };
        let gate = RefreshGate::default();
        let reading = gate.try_acquire_at(began, interval, false).expect("first");
        reading.mark_slow_error();
        for force in [false, true] {
            assert!(gate.try_acquire_at(started, interval, force).is_none());
        }
        gate.make_due();
        assert!(gate.try_acquire_at(started, interval, false).is_none());
        let later = started + SLOW_FAILURE_REST + Duration::from_secs(1);
        let reading = gate.try_acquire_at(later, interval, false);
        // One that worked leaves no pause, only its turn.
        reading.expect("after the pause").mark_success();
        assert!(gate.try_acquire_at(later, interval, false).is_none());
        gate.make_due();
        assert!(gate.try_acquire_at(later, interval, false).is_some());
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
