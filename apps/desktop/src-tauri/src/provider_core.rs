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
}
