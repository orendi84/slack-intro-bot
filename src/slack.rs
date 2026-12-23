//! Minimal Slack Web API client: message search and user profiles.

use std::{collections::HashMap, sync::LazyLock, time::Duration};

use chrono::DateTime;
use regex::Regex;
use reqwest::{StatusCode, header};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;

use crate::{config::Config, intro::Message, rate_limit::RateLimiter};

pub const API_BASE: &str = "https://slack.com/api";
const PAGE_SIZE: usize = 100;
const MAX_RETRIES: u32 = 3;
const MAX_RETRY_AFTER_SECS: u64 = 120;

#[derive(Debug, thiserror::Error)]
pub enum SlackError {
    #[error("the Slack token contains characters that are not allowed in a header")]
    InvalidToken,
    #[error("Slack request failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("Slack {method} returned error `{code}`")]
    Api { method: &'static str, code: String },
    #[error("Slack {method} returned HTTP {status}")]
    Status {
        method: &'static str,
        status: StatusCode,
    },
    #[error("unexpected response from Slack {method}: {reason}")]
    Malformed {
        method: &'static str,
        reason: String,
    },
}

#[derive(Deserialize)]
struct SearchResponse {
    messages: SearchMessages,
}

#[derive(Deserialize)]
struct SearchMessages {
    matches: Vec<Match>,
    paging: Paging,
}

#[derive(Deserialize)]
struct Paging {
    pages: usize,
}

#[derive(Deserialize)]
struct Match {
    /// Absent on bot and integration posts.
    user: Option<String>,
    #[serde(default)]
    username: String,
    text: String,
    ts: String,
    #[serde(default)]
    permalink: String,
}

#[derive(Deserialize)]
struct UserResponse {
    user: User,
}

#[derive(Deserialize, Clone)]
struct User {
    name: String,
    #[serde(default)]
    real_name: String,
}

/// Turn Slack markup back into plain text: `<url|label>` keeps only the URL.
pub fn plain_text(text: &str) -> String {
    static LABELLED_LINK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"<(https?://[^<>|]+)\|[^<>]*>").expect("static pattern"));
    LABELLED_LINK
        .replace_all(text, "<$1>")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// Slack `ts` (seconds since the epoch) as `YYYY-MM-DDTHH:MM:SS.mmmZ`.
fn iso_timestamp(ts: &str) -> Option<String> {
    let (secs, fraction) = ts.split_once('.').unwrap_or((ts, ""));
    let millis: u32 = format!("{fraction:0<3}").get(..3)?.parse().ok()?;
    let time = DateTime::from_timestamp(secs.parse().ok()?, millis * 1_000_000)?;
    Some(time.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string())
}

/// Messages matched by a search, newest first.
pub struct Search {
    pub messages: Vec<Message>,
    /// Slack had more matches than the limit, so the oldest ones are missing.
    pub truncated: bool,
}

pub struct SlackClient {
    http: reqwest::Client,
    base: String,
    limiter: RateLimiter,
}

impl SlackClient {
    pub fn new(token: &str, base: &str, config: &Config) -> Result<Self, SlackError> {
        let mut auth = header::HeaderValue::from_str(&format!("Bearer {token}"))
            .map_err(|_| SlackError::InvalidToken)?;
        auth.set_sensitive(true);
        let http = reqwest::Client::builder()
            .default_headers(header::HeaderMap::from_iter([(
                header::AUTHORIZATION,
                auth,
            )]))
            .timeout(config.request_timeout)
            .build()?;
        Ok(Self {
            http,
            base: base.trim_end_matches('/').to_string(),
            limiter: RateLimiter::new(config.calls_per_minute, config.burst_limit),
        })
    }

    async fn call<T: DeserializeOwned>(
        &self,
        method: &'static str,
        query: &[(&str, &str)],
    ) -> Result<T, SlackError> {
        let url = format!("{}/{method}", self.base);
        let mut retries = 0;
        let response = loop {
            self.limiter.acquire().await;
            let response = self.http.get(&url).query(query).send().await?;
            if response.status() != StatusCode::TOO_MANY_REQUESTS || retries == MAX_RETRIES {
                break response;
            }
            retries += 1;
            let secs = response
                .headers()
                .get(header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
                .unwrap_or(1)
                .min(MAX_RETRY_AFTER_SECS);
            tracing::warn!(method, secs, "Slack asked us to slow down");
            tokio::time::sleep(Duration::from_secs(secs)).await;
        };

        let status = response.status();
        if !status.is_success() {
            return Err(SlackError::Status { method, status });
        }
        let body: Value = response.json().await?;
        if body["ok"] != Value::Bool(true) {
            let code = body["error"].as_str().unwrap_or("unknown").to_string();
            return Err(SlackError::Api { method, code });
        }
        serde_json::from_value(body).map_err(|e| SlackError::Malformed {
            method,
            reason: e.to_string(),
        })
    }

    async fn user(&self, id: &str, fallback_name: &str) -> Result<User, SlackError> {
        match self
            .call::<UserResponse>("users.info", &[("user", id)])
            .await
        {
            Ok(response) => Ok(response.user),
            // External members can be invisible to the token; anything else is a real failure.
            Err(SlackError::Api { code, .. })
                if code == "user_not_found" || code == "user_not_visible" =>
            {
                tracing::warn!(user = id, code, "author details unavailable");
                Ok(User {
                    name: fallback_name.to_string(),
                    real_name: String::new(),
                })
            }
            Err(error) => Err(error),
        }
    }

    /// Search messages, newest first, up to `limit`.
    pub async fn search_messages(&self, query: &str, limit: usize) -> Result<Search, SlackError> {
        // Page size stays fixed across pages so that page offsets line up.
        let count = limit.min(PAGE_SIZE).to_string();
        let mut matches = Vec::new();
        let mut more_pages = false;
        for page in 1.. {
            let page_number = page.to_string();
            let response: SearchResponse = self
                .call(
                    "search.messages",
                    &[
                        ("query", query),
                        ("sort", "timestamp"),
                        ("sort_dir", "desc"),
                        ("count", &count),
                        ("page", &page_number),
                    ],
                )
                .await?;
            matches.extend(response.messages.matches);
            if matches.len() >= limit || page >= response.messages.paging.pages {
                more_pages = page < response.messages.paging.pages;
                break;
            }
        }
        let truncated = more_pages || matches.len() > limit;
        matches.truncate(limit);

        let mut users: HashMap<String, User> = HashMap::new();
        let mut messages = Vec::new();
        for found in matches {
            let Some(id) = found.user else {
                continue;
            };
            let user = match users.get(&id) {
                Some(user) => user.clone(),
                None => {
                    let user = self.user(&id, &found.username).await?;
                    users.insert(id.clone(), user.clone());
                    user
                }
            };
            let timestamp = iso_timestamp(&found.ts).ok_or_else(|| SlackError::Malformed {
                method: "search.messages",
                reason: format!("bad message timestamp `{}`", found.ts),
            })?;
            messages.push(Message {
                user_id: id,
                real_name: user.real_name,
                username: user.name,
                text: plain_text(&found.text),
                timestamp,
                permalink: found.permalink,
            });
        }
        Ok(Search {
            messages,
            truncated,
        })
    }

    /// The user's profile as `{"profile": {...}}`, including custom fields.
    pub async fn user_profile(&self, id: &str) -> Result<Value, SlackError> {
        match self.call("users.profile.get", &[("user", id)]).await {
            Ok(profile) => Ok(profile),
            Err(error) => {
                // `users.info` carries the standard fields if `users.profile:read` is missing.
                tracing::warn!(user = id, %error, "falling back to users.info");
                let mut body: Value = self.call("users.info", &[("user", id)]).await?;
                Ok(serde_json::json!({ "profile": body["user"]["profile"].take() }))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markup_and_timestamps() {
        assert_eq!(
            plain_text("<https://linkedin.com/in/a|my profile> R&amp;D"),
            "<https://linkedin.com/in/a> R&D"
        );
        assert_eq!(
            iso_timestamp("1700000000.123456").unwrap(),
            "2023-11-14T22:13:20.123Z"
        );
        assert_eq!(iso_timestamp("soon"), None);
    }
}
