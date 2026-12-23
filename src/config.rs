//! Settings read from environment variables.

use std::{path::PathBuf, time::Duration};

pub const DEFAULT_TEMPLATE: &str =
    "Aloha {first_name}!\n\nWelcome to Lenny's podcast community!\n\nHave a wonderful day!";

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{name} must be a whole number between 1 and {max}")]
    OutOfRange { name: &'static str, max: u64 },
    #[error("welcome message template cannot be empty")]
    EmptyTemplate,
    #[error("welcome message template must contain the {{first_name}} placeholder")]
    MissingPlaceholder,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub channel: String,
    pub search_limit: usize,
    /// Timeout of a single Slack HTTP request.
    pub request_timeout: Duration,
    /// Upper bound for one user's whole profile lookup.
    pub profile_timeout: Duration,
    pub output_dir: PathBuf,
    pub welcome_template: String,
    pub calls_per_minute: usize,
    pub burst_limit: usize,
    pub log_level: String,
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let number = |name: &'static str, default: u64, max: u64| {
            let value = match get(name) {
                Some(raw) => raw.trim().parse().ok(),
                None => Some(default),
            };
            value
                .filter(|v| (1..=max).contains(v))
                .ok_or(ConfigError::OutOfRange { name, max })
        };

        let welcome_template =
            get("WELCOME_MESSAGE_TEMPLATE").unwrap_or_else(|| DEFAULT_TEMPLATE.to_string());
        if welcome_template.trim().is_empty() {
            return Err(ConfigError::EmptyTemplate);
        }
        if !welcome_template.contains("{first_name}") {
            return Err(ConfigError::MissingPlaceholder);
        }

        Ok(Self {
            channel: get("SLACK_CHANNEL").unwrap_or_else(|| "intros".into()),
            search_limit: number("SLACK_SEARCH_LIMIT", 100, 1000)? as usize,
            request_timeout: Duration::from_secs(number("SLACK_PROFILE_TIMEOUT", 30, 300)?),
            profile_timeout: Duration::from_secs(number("SLACK_SAFE_TIMEOUT", 60, 600)?),
            output_dir: get("OUTPUT_DIRECTORY")
                .unwrap_or_else(|| "welcome_messages".into())
                .into(),
            welcome_template,
            calls_per_minute: number("SLACK_API_RATE_LIMIT", 20, 1000)? as usize,
            burst_limit: number("SLACK_API_BURST_LIMIT", 5, 1000)? as usize,
            log_level: get("LOG_LEVEL").unwrap_or_else(|| "info".into()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(pairs: &[(&str, &str)]) -> Result<Config, ConfigError> {
        Config::from_lookup(|name| {
            pairs
                .iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| v.to_string())
        })
    }

    #[test]
    fn defaults() {
        let c = with(&[]).unwrap();
        assert_eq!(c.channel, "intros");
        assert_eq!(c.search_limit, 100);
        assert_eq!(c.request_timeout, Duration::from_secs(30));
        assert_eq!(c.profile_timeout, Duration::from_secs(60));
        assert_eq!(c.output_dir, PathBuf::from("welcome_messages"));
        assert_eq!((c.calls_per_minute, c.burst_limit), (20, 5));
    }

    #[test]
    fn environment_overrides() {
        let c = with(&[
            ("SLACK_CHANNEL", "test-channel"),
            ("SLACK_SEARCH_LIMIT", "50"),
            ("SLACK_PROFILE_TIMEOUT", "60"),
            ("WELCOME_MESSAGE_TEMPLATE", "Hello {first_name}!"),
        ])
        .unwrap();
        assert_eq!(c.channel, "test-channel");
        assert_eq!(c.search_limit, 50);
        assert_eq!(c.request_timeout, Duration::from_secs(60));
        assert_eq!(c.welcome_template, "Hello {first_name}!");
    }

    #[test]
    fn rejects_invalid_values() {
        for pair in [
            ("SLACK_PROFILE_TIMEOUT", "999"),
            ("SLACK_SEARCH_LIMIT", "9999"),
            ("SLACK_SEARCH_LIMIT", "lots"),
            ("SLACK_API_RATE_LIMIT", "0"),
            ("WELCOME_MESSAGE_TEMPLATE", ""),
            ("WELCOME_MESSAGE_TEMPLATE", "Hello!"),
        ] {
            assert!(with(&[pair]).is_err(), "{pair:?}");
        }
    }
}
