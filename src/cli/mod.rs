use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use anyhow::{Context, Result};
use crate::providers::{ProviderConfig, ProviderAccount};

/// Application configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AppConfig {
    #[serde(default)]
    pub server: ServerConfig,
    pub router: RouterConfig,
    #[serde(default)]
    pub providers: Vec<ProviderConfig>,
    #[serde(default)]
    pub models: Vec<ModelConfig>,
}

/// Server configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ServerConfig {
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default = "default_host")]
    pub host: String,
    pub api_key: Option<String>,
    #[serde(default = "default_log_level")]
    pub log_level: String,
    #[serde(default)]
    pub timeouts: TimeoutConfig,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            port: default_port(),
            host: default_host(),
            api_key: None,
            log_level: default_log_level(),
            timeouts: TimeoutConfig::default(),
        }
    }
}

fn default_port() -> u16 {
    3456
}

fn default_host() -> String {
    "127.0.0.1".to_string()
}

fn default_log_level() -> String {
    "info".to_string()
}

/// Timeout configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TimeoutConfig {
    #[serde(default = "default_api_timeout")]
    pub api_timeout_ms: u64,
    #[serde(default = "default_connect_timeout")]
    pub connect_timeout_ms: u64,
}

impl Default for TimeoutConfig {
    fn default() -> Self {
        Self {
            api_timeout_ms: default_api_timeout(),
            connect_timeout_ms: default_connect_timeout(),
        }
    }
}

fn default_api_timeout() -> u64 {
    600_000 // 10 minutes
}

fn default_connect_timeout() -> u64 {
    10_000 // 10 seconds
}

/// Router configuration
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RouterConfig {
    pub default: String,
    pub background: Option<String>,
    pub think: Option<String>,
    pub websearch: Option<String>,
    /// Regex pattern for auto-mapping models (e.g., "^claude-").
    /// If empty/null, defaults to Claude models only.
    pub auto_map_regex: Option<String>,
    /// Regex pattern for detecting background tasks (e.g., "(?i)claude.*haiku").
    /// If empty/null, defaults to claude-haiku pattern.
    pub background_regex: Option<String>,
}

/// Model configuration with 1:N provider mappings
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ModelConfig {
    /// External model name (used in API requests)
    pub name: String,
    /// List of provider mappings with priorities (fallback support)
    pub mappings: Vec<ModelMapping>,
}

/// Model mapping to a specific provider
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ModelMapping {
    /// Priority for this mapping (1 = highest priority)
    pub priority: u32,
    /// Provider name
    pub provider: String,
    /// Actual model name to use with the provider
    pub actual_model: String,
    /// Optional: Override provider-level load balance strategy for this mapping
    #[serde(skip_serializing_if = "Option::is_none")]
    pub load_balance_strategy: Option<crate::providers::LoadBalanceStrategy>,
}

impl ModelConfig {}

impl AppConfig {
    /// Get default config file path
    /// Returns ~/.claude-code-mux/config.toml (cross-platform)
    pub fn default_path() -> Result<PathBuf> {
        let home = dirs::home_dir()
            .context("Failed to get home directory")?;
        let config_dir = home.join(".claude-code-mux");
        std::fs::create_dir_all(&config_dir)
            .with_context(|| format!("Failed to create config directory: {}", config_dir.display()))?;
        Ok(config_dir.join("config.toml"))
    }

    /// Load configuration from a TOML file
    pub fn from_file(path: &PathBuf) -> Result<Self> {
        // Check if file exists, if not create a default one
        if !path.exists() {
            Self::create_default_config(path)?;
        }

        let content = std::fs::read_to_string(path)
            .with_context(|| format!("Failed to read config file: {}", path.display()))?;

        let mut config: AppConfig = toml::from_str(&content)
            .with_context(|| format!("Failed to parse config file: {}", path.display()))?;

        // Resolve environment variables
        config.resolve_env_vars()?;

        // Normalize providers for multi-account support
        config.normalize_providers()?;

        Ok(config)
    }

    /// Create a default configuration file or migrate existing one
    fn create_default_config(path: &PathBuf) -> Result<()> {
        // Create parent directory if it doesn't exist
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("Failed to create config directory: {}", parent.display()))?;
        }

        // Check for existing config in old location (config/default.toml)
        let old_config_path = PathBuf::from("config/default.toml");
        if old_config_path.exists() {
            // Migrate existing config
            eprintln!("📦 Migrating existing config from {} to {}",
                old_config_path.display(), path.display());

            std::fs::copy(&old_config_path, path)
                .with_context(|| format!("Failed to migrate config from {} to {}",
                    old_config_path.display(), path.display()))?;

            eprintln!("✅ Migration complete! Your existing configuration has been preserved.");
            eprintln!("   Old location: {}", old_config_path.display());
            eprintln!("   New location: {}", path.display());
            eprintln!();
            eprintln!("💡 You can safely delete the old config file if you want:");
            eprintln!("   rm {}", old_config_path.display());
        } else {
            // Generate default config content
            let default_config = Self::default_config_content();

            // Write to file
            std::fs::write(path, default_config)
                .with_context(|| format!("Failed to write default config file: {}", path.display()))?;

            eprintln!("Created default config file at: {}", path.display());
            eprintln!("Please edit the config file to add your providers and models.");
            eprintln!("You can also configure via the web UI at http://127.0.0.1:13456");
        }

        Ok(())
    }

    /// Generate default configuration content as TOML string
    fn default_config_content() -> String {
        r#"# Claude Code Mux Configuration
#
# This is a minimal default configuration.
# Configure your providers and models via the web UI at http://127.0.0.1:13456
# or edit this file directly.

[server]
host = "127.0.0.1"
port = 13456
log_level = "info"

[server.timeouts]
api_timeout_ms = 600000      # 10 minutes
connect_timeout_ms = 10000   # 10 seconds

[router]
# Default model to use when no routing conditions are met
# You MUST configure at least one provider and model before using CCM
default = "placeholder-model"

# Optional: Model for background tasks (e.g., "glm-4.5-air")
# background = ""

# Optional: Model for thinking/reasoning tasks (e.g., "claude-opus-4-1")
# think = ""

# Optional: Model for web search tasks (e.g., "glm-4.6")
# websearch = ""

# Optional: Regex pattern for auto-mapping models (e.g., "^claude-")
# auto_map_regex = ""

# Optional: Regex pattern for detecting background tasks (e.g., "(?i)claude.*haiku")
# background_regex = ""

# Providers configuration
# Add providers via the web UI or edit this section
# Example:
# [[providers]]
# name = "my-provider"
# provider_type = "anthropic"  # or "openai", "openrouter", etc.
# auth_type = "api_key"        # or "oauth"
# api_key = "your-api-key-here"
# enabled = true
# models = []

# Models configuration
# Add models via the web UI or edit this section
# Example:
# [[models]]
# name = "my-model"
#
# [[models.mappings]]
# provider = "my-provider"
# actual_model = "claude-sonnet-4-5"
# priority = 1
"#.to_string()
    }

    /// Resolve environment variables in configuration
    fn resolve_env_vars(&mut self) -> Result<()> {
        // Resolve server API key
        if let Some(ref key) = self.server.api_key {
            if key.starts_with('$') {
                let env_var = &key[1..];
                self.server.api_key = std::env::var(env_var).ok();
            }
        }

        // Resolve provider API keys (only for enabled providers)
        for provider in &mut self.providers {
            // Skip disabled providers
            if !provider.is_enabled() {
                continue;
            }

            // Only resolve env vars for API key auth
            if let Some(ref api_key) = provider.api_key {
                if api_key.starts_with('$') {
                    let env_var = &api_key[1..];
                    if let Ok(value) = std::env::var(env_var) {
                        provider.api_key = Some(value);
                    } else {
                        anyhow::bail!("Environment variable {} not found for provider {}", env_var, provider.name);
                    }
                }
            }

            // Also resolve env vars in accounts if they exist
            if let Some(ref mut accounts) = provider.accounts {
                for account in accounts {
                    if let Some(ref api_key) = account.api_key {
                        if api_key.starts_with('$') {
                            let env_var = &api_key[1..];
                            if let Ok(value) = std::env::var(env_var) {
                                account.api_key = Some(value);
                            } else {
                                anyhow::bail!("Environment variable {} not found for account {} in provider {}",
                                    env_var, account.name, provider.name);
                            }
                        }
                    }
                }
            }
        }

        Ok(())
    }

    /// Normalize provider configurations for multi-account support
    /// - Ensures all providers have accounts (converts single-account format if needed)
    /// - Generates UUIDs for accounts that don't have them
    /// - Validates account configurations
    fn normalize_providers(&mut self) -> Result<()> {
        for provider in &mut self.providers {
            // Skip disabled providers
            if !provider.is_enabled() {
                continue;
            }

            // If no accounts are configured, create one from the old single-account format
            if provider.accounts.is_none() || provider.accounts.as_ref().unwrap().is_empty() {
                let id = uuid::Uuid::new_v4().to_string();
                let account = ProviderAccount {
                    name: format!("{}-default", provider.name),
                    id,
                    api_key: provider.api_key.clone(),
                    oauth_provider: provider.oauth_provider.clone(),
                    enabled: true,
                    priority: Some(1),
                };
                provider.accounts = Some(vec![account]);
            } else {
                // Ensure all accounts have IDs (for deterministic ordering)
                if let Some(ref mut accounts) = provider.accounts {
                    for account in accounts {
                        if account.id.is_empty() {
                            account.id = uuid::Uuid::new_v4().to_string();
                        }
                    }
                }
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_single_account_backward_compat() {
        let config_content = r#"
[server]
port = 3456
host = "127.0.0.1"

[router]
default = "claude-default"

[[providers]]
name = "openai"
provider_type = "openai"
auth_type = "apikey"
api_key = "sk-test-key-123"
models = []

[[models]]
name = "gpt-4"

[[models.mappings]]
priority = 1
provider = "openai"
actual_model = "gpt-4"
"#;

        let config: AppConfig = toml::from_str(config_content).unwrap();
        assert_eq!(config.providers.len(), 1);
        assert_eq!(config.providers[0].name, "openai");
        assert_eq!(config.providers[0].api_key.as_ref().unwrap(), "sk-test-key-123");
        assert!(config.providers[0].accounts.is_none());
    }

    #[test]
    fn test_parse_multi_account_config() {
        let config_content = r#"
[server]
port = 3456

[router]
default = "claude-default"

[[providers]]
name = "openai-multi"
provider_type = "openai"
models = []
load_balance_strategy = "round_robin"

[[providers.accounts]]
name = "account-1"
id = "uuid-123-account-1"
api_key = "sk-test-1"
enabled = true
priority = 1

[[providers.accounts]]
name = "account-2"
id = "uuid-123-account-2"
api_key = "sk-test-2"
enabled = true
priority = 2

[[models]]
name = "gpt-4-multi"

[[models.mappings]]
priority = 1
provider = "openai-multi"
actual_model = "gpt-4"
"#;

        let config: AppConfig = toml::from_str(config_content).unwrap();
        assert_eq!(config.providers.len(), 1);

        let provider = &config.providers[0];
        assert_eq!(provider.name, "openai-multi");
        assert_eq!(provider.load_balance_strategy, Some(crate::providers::LoadBalanceStrategy::RoundRobin));

        let accounts = provider.accounts.as_ref().unwrap();
        assert_eq!(accounts.len(), 2);
        assert_eq!(accounts[0].name, "account-1");
        assert_eq!(accounts[0].id, "uuid-123-account-1");
        assert_eq!(accounts[0].priority, Some(1));
        assert_eq!(accounts[1].name, "account-2");
        assert_eq!(accounts[1].priority, Some(2));
    }

    #[test]
    fn test_normalize_providers_backward_compat() {
        let config_content = r#"
[router]
default = "default"

[[providers]]
name = "openai"
provider_type = "openai"
api_key = "sk-test"
models = []
"#;

        let mut config: AppConfig = toml::from_str(config_content).unwrap();
        config.normalize_providers().unwrap();

        // After normalization, single-account provider should have accounts created
        let provider = &config.providers[0];
        let accounts = provider.accounts.as_ref().unwrap();
        assert_eq!(accounts.len(), 1);
        assert_eq!(accounts[0].name, "openai-default");
        assert_eq!(accounts[0].api_key.as_ref().unwrap(), "sk-test");
        assert!(!accounts[0].id.is_empty()); // UUID should be generated
    }

    #[test]
    fn test_normalize_providers_with_accounts() {
        let config_content = r#"
[router]
default = "default"

[[providers]]
name = "openai-multi"
provider_type = "openai"
models = []

[[providers.accounts]]
name = "account-1"
api_key = "sk-test-1"

[[providers.accounts]]
name = "account-2"
api_key = "sk-test-2"
"#;

        let mut config: AppConfig = toml::from_str(config_content).unwrap();
        config.normalize_providers().unwrap();

        let provider = &config.providers[0];
        let accounts = provider.accounts.as_ref().unwrap();
        assert_eq!(accounts.len(), 2);

        // All accounts should have IDs after normalization
        for account in accounts {
            assert!(!account.id.is_empty());
        }
    }

    #[test]
    fn test_model_mapping_with_strategy_override() {
        let config_content = r#"
[router]
default = "default"

[[models]]
name = "gpt-4"

[[models.mappings]]
priority = 1
provider = "openai"
actual_model = "gpt-4"
load_balance_strategy = "least_used"
"#;

        let config: AppConfig = toml::from_str(config_content).unwrap();
        let model = &config.models[0];
        let mapping = &model.mappings[0];
        assert_eq!(mapping.load_balance_strategy, Some(crate::providers::LoadBalanceStrategy::LeastUsed));
    }
}
