pub mod error;
pub mod openai;
pub mod anthropic_compatible;
pub mod gemini;
pub mod registry;
pub mod streaming;
pub mod state;
pub mod selection;

use async_trait::async_trait;
use crate::models::{AnthropicRequest, CountTokensRequest, CountTokensResponse, ContentBlock};
use error::ProviderError;
use serde::{Deserialize, Serialize};
use bytes::Bytes;
use futures::stream::Stream;
use std::pin::Pin;
use std::collections::HashMap;
use std::sync::Mutex;
use chrono::{DateTime, Utc};
use once_cell::sync::Lazy;

/// Provider response that maintains Anthropic API compatibility
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderResponse {
    pub id: String,
    pub r#type: String,
    pub role: String,
    pub content: Vec<ContentBlock>,
    pub model: String,
    pub stop_reason: Option<String>,
    pub stop_sequence: Option<String>,
    pub usage: Usage,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Usage {
    pub input_tokens: u32,
    pub output_tokens: u32,
}

/// Main provider trait - all providers must implement this
/// Maintains Anthropic Messages API compatibility
#[async_trait]
pub trait AnthropicProvider: Send + Sync {
    /// Send a message request to the provider
    /// Must transform to/from Anthropic format as needed
    async fn send_message(&self, request: AnthropicRequest) -> Result<ProviderResponse, ProviderError>;

    /// Send a streaming message request to the provider
    /// Returns a stream of raw bytes (SSE format)
    async fn send_message_stream(
        &self,
        request: AnthropicRequest
    ) -> Result<Pin<Box<dyn Stream<Item = Result<Bytes, ProviderError>> + Send>>, ProviderError>;

    /// Count tokens for a request
    /// Provider-specific implementation (tiktoken for OpenAI, etc.)
    async fn count_tokens(&self, request: CountTokensRequest) -> Result<CountTokensResponse, ProviderError>;

    /// Check if provider supports a specific model
    fn supports_model(&self, model: &str) -> bool;
}

/// Authentication type for providers
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum AuthType {
    /// API key authentication
    ApiKey,
    /// OAuth 2.0 authentication
    OAuth,
}

impl Default for AuthType {
    fn default() -> Self {
        AuthType::ApiKey
    }
}

/// Load balancing strategy for selecting among multiple accounts
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LoadBalanceStrategy {
    /// Round-robin: cycle through accounts in deterministic order
    #[serde(rename = "round_robin")]
    RoundRobin,
    /// Least used: select account with lowest token usage
    #[serde(rename = "least_used")]
    LeastUsed,
    /// Sequential: try each account in order until success
    #[serde(rename = "sequential")]
    Sequential,
    /// Failover: try in order, fallback on failure (original behavior)
    #[serde(rename = "failover")]
    Failover,
}

impl Default for LoadBalanceStrategy {
    fn default() -> Self {
        LoadBalanceStrategy::RoundRobin
    }
}

/// Health status of a provider account or model
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HealthStatus {
    /// Account is healthy and ready to use
    #[serde(rename = "healthy")]
    Healthy,
    /// Account is degraded but may still work
    #[serde(rename = "degraded")]
    Degraded(String),
    /// Account is unavailable
    #[serde(rename = "unavailable")]
    Unavailable(String),
    /// Authentication failed (401) - 30 min cooldown
    #[serde(rename = "auth_failed")]
    AuthFailed,
    /// Payment failed (402-403) - 30 min cooldown
    #[serde(rename = "payment_failed")]
    PaymentFailed,
    /// Model not found (404) - 12 hours
    #[serde(rename = "not_found")]
    NotFound,
    /// Rate limited (429) - exponential backoff
    #[serde(rename = "rate_limited")]
    RateLimited,
    /// Server error (5xx) - 1 min cooldown
    #[serde(rename = "server_error")]
    ServerError,
}

impl Default for HealthStatus {
    fn default() -> Self {
        HealthStatus::Healthy
    }
}

/// Per-model state tracking (from CLIProxyAPI pattern)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelState {
    pub model_name: String,
    pub status: HealthStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    pub unavailable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_retry_after: Option<DateTime<Utc>>,
}

/// Provider account configuration for multi-account support
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderAccount {
    pub name: String,
    /// UUID for deterministic ordering
    #[serde(default)]
    pub id: String,
    /// API key for this account (if using API key auth)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// OAuth provider ID for this account (if using OAuth)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub oauth_provider: Option<String>,
    /// Whether this account is enabled
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Priority for weighted round-robin (1-10, higher = more traffic)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<u32>,
}

fn default_true() -> bool {
    true
}

/// Static cache for UUIDs of legacy single-account configs
/// Ensures consistent UUIDs across application restarts for backward compatibility
static LEGACY_ACCOUNT_UUID_CACHE: Lazy<Mutex<HashMap<String, String>>> =
    Lazy::new(|| Mutex::new(HashMap::new()));

/// Provider configuration from TOML
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderConfig {
    pub name: String,
    pub provider_type: String,

    /// Authentication type (default: api_key)
    #[serde(default)]
    pub auth_type: AuthType,

    /// API key (required for auth_type = "apikey")
    /// Kept for backward compatibility with single-account configs
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,

    /// OAuth provider ID (required for auth_type = "oauth")
    /// References a token stored in TokenStore
    /// Kept for backward compatibility with single-account configs
    #[serde(skip_serializing_if = "Option::is_none")]
    pub oauth_provider: Option<String>,

    /// Multiple accounts for this provider (new multi-account support)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accounts: Option<Vec<ProviderAccount>>,

    /// Load balancing strategy for account selection
    #[serde(skip_serializing_if = "Option::is_none")]
    pub load_balance_strategy: Option<LoadBalanceStrategy>,

    /// Google Cloud Project ID (for Vertex AI provider)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,

    /// Location/Region (for Vertex AI provider)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,

    pub base_url: Option<String>,
    pub models: Vec<String>,
    pub enabled: Option<bool>,
}

impl ProviderConfig {
    pub fn is_enabled(&self) -> bool {
        self.enabled.unwrap_or(true)
    }

    /// Get the API key or OAuth provider ID (for backward compatibility with single-account)
    pub fn get_auth_credential(&self) -> Option<String> {
        match self.auth_type {
            AuthType::ApiKey => self.api_key.clone(),
            AuthType::OAuth => self.oauth_provider.clone(),
        }
    }

    /// Check if this provider has multiple accounts configured
    pub fn has_multiple_accounts(&self) -> bool {
        self.accounts.as_ref().map(|a| a.len() > 1).unwrap_or(false)
    }

    /// Get the effective load balance strategy for this provider
    pub fn get_load_balance_strategy(&self) -> LoadBalanceStrategy {
        self.load_balance_strategy.unwrap_or_default()
    }

    /// Get or create accounts from the config
    /// If multiple accounts are configured, returns them
    /// If single account (old format), creates an account from the api_key/oauth_provider
    ///
    /// For single-account configs, uses a cached UUID to ensure consistent IDs
    /// across application restarts (important for state persistence).
    pub fn get_or_create_accounts(&self) -> Vec<ProviderAccount> {
        if let Some(accounts) = &self.accounts {
            if !accounts.is_empty() {
                return accounts.clone();
            }
        }

        // Fallback to single-account format (for backward compatibility)
        // Use cached UUID for deterministic state recovery
        let cache_key = format!("{}-{}", self.name, self.provider_type);
        let id = {
            let mut cache = LEGACY_ACCOUNT_UUID_CACHE
                .lock()
                .expect("Failed to lock UUID cache");
            cache
                .entry(cache_key)
                .or_insert_with(|| uuid::Uuid::new_v4().to_string())
                .clone()
        };

        vec![ProviderAccount {
            name: format!("{}-default", self.name),
            id,
            api_key: self.api_key.clone(),
            oauth_provider: self.oauth_provider.clone(),
            enabled: true,
            priority: Some(1),
        }]
    }
}

// Re-export provider implementations
pub use openai::OpenAIProvider;
pub use anthropic_compatible::AnthropicCompatibleProvider;
pub use registry::ProviderRegistry;
