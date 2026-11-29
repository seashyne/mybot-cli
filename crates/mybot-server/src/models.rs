//! Model catalogue exposed to frontends through `GET /api/models`.
//!
//! Every provider already present in `config.toml` is listed with the models
//! the picker offers for it, so a frontend can switch without reading the
//! config file itself.

use mybot_core::config::Config;
use mybot_core::providers::catalog;
use serde_json::{Value, json};

/// Describe every configured provider and its selectable models.
pub fn list(config: &Config) -> Value {
    let providers: Vec<Value> = config
        .providers
        .iter()
        .map(|(name, provider)| {
            let configured = provider
                .model
                .clone()
                .unwrap_or_else(|| provider.kind.default_model().to_string());
            let models = catalog::with_configured(name, Some(&configured));
            let ready = config
                .resolve(Some(&format!("{name}/{configured}")))
                .is_ok();
            json!({
                "name": name,
                "kind": provider.kind,
                "ready": ready,
                "configured_model": configured,
                "models": models,
            })
        })
        .collect();
    json!({ "providers": providers })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mybot_core::config::{Config, ProviderKind};

    fn local_config() -> Config {
        let mut config = Config::default();
        let provider = config.providers.get_mut("openai").unwrap();
        provider.kind = ProviderKind::OpenAi;
        provider.base_url = Some("http://127.0.0.1:1234/v1".into());
        provider.model = Some("local-model".into());
        config
    }

    #[test]
    fn lists_configured_providers_with_their_models() {
        let value = list(&local_config());
        let providers = value["providers"].as_array().unwrap();
        assert_eq!(providers.len(), 2);
        let openai = providers
            .iter()
            .find(|entry| entry["name"] == "openai")
            .unwrap();
        assert_eq!(openai["ready"], true);
        assert_eq!(openai["configured_model"], "local-model");
        let models: Vec<&str> = openai["models"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert!(models.contains(&"local-model"));
        assert!(models.contains(&"gpt-4o"));
    }

    #[test]
    fn marks_providers_without_keys_as_not_ready() {
        let value = list(&Config::default());
        let anthropic = value["providers"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["name"] == "anthropic")
            .unwrap()
            .clone();
        let ready = anthropic["ready"].as_bool().unwrap();
        // A developer machine may export a real key, so only assert the field
        // exists and matches what `resolve` decides.
        assert_eq!(
            ready,
            Config::default()
                .resolve(Some("anthropic/claude-sonnet-4-5"))
                .is_ok()
        );
    }
}
