use crate::config::NetworkConfig;
use crate::error::{DashError, Result};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use reqwest::Client;
use serde::Serialize;
use std::time::Duration;
use url::Url;

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: HeaderMap,
    pub body: String,
}

#[derive(Clone)]
pub struct HttpTransport {
    client: Client,
    retry_attempts: u32,
    user_agent: String,
}

impl HttpTransport {
    pub fn new(cfg: &NetworkConfig) -> Result<Self> {
        let client = Client::builder()
            .timeout(Duration::from_secs(cfg.timeout_seconds))
            .user_agent(&cfg.user_agent)
            .https_only(false) // validated per-URL so loopback HTTP works in tests while remote HTTP is rejected
            .redirect(reqwest::redirect::Policy::limited(5))
            .build()
            .map_err(|e| DashError::Network(format!("Failed to build HTTP client: {e}")))?;

        Ok(Self {
            client,
            retry_attempts: cfg.retry_attempts,
            user_agent: cfg.user_agent.clone(),
        })
    }

    pub fn user_agent(&self) -> &str {
        &self.user_agent
    }

    /// Perform an idempotent GET with exponential backoff on 429 / transient 5xx.
    pub async fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<HttpResponse> {
        self.send_with_retry(reqwest::Method::GET, url, headers, None, true)
            .await
    }

    /// Perform an idempotent POST (such as GraphQL read queries or MCP read tools) with backoff.
    pub async fn post_json_idempotent<T: Serialize>(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        body: &T,
    ) -> Result<HttpResponse> {
        let json = serde_json::to_string(body)
            .map_err(|e| DashError::Network(format!("Serialize request failed: {e}")))?;
        self.send_with_retry(reqwest::Method::POST, url, headers, Some(json), true)
            .await
    }

    /// Perform a non-idempotent POST (such as order submission!) — NEVER retried blindly!
    pub async fn post_json_once<T: Serialize>(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        body: &T,
    ) -> Result<HttpResponse> {
        let json = serde_json::to_string(body)
            .map_err(|e| DashError::Network(format!("Serialize request failed: {e}")))?;
        self.send_with_retry(reqwest::Method::POST, url, headers, Some(json), false)
            .await
    }

    async fn send_with_retry(
        &self,
        method: reqwest::Method,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<String>,
        allow_retry: bool,
    ) -> Result<HttpResponse> {
        enforce_https_unless_loopback(url)?;

        let max_attempts = if allow_retry {
            self.retry_attempts.max(1)
        } else {
            1
        };

        let mut attempt = 0u32;
        loop {
            attempt += 1;
            let mut req = self.client.request(method.clone(), url);

            for (k, v) in headers {
                let name = HeaderName::from_bytes(k.as_bytes())
                    .map_err(|e| DashError::Network(format!("Invalid header name `{k}`: {e}")))?;
                let val = HeaderValue::from_str(v).map_err(|e| {
                    DashError::Network(format!("Invalid header value for `{k}`: {e}"))
                })?;
                req = req.header(name, val);
            }

            if let Some(ref b) = body {
                req = req
                    .header(reqwest::header::CONTENT_TYPE, "application/json")
                    .body(b.clone());
            }

            // Never log headers or body values that may contain cookies/tokens.
            tracing::debug!(method = %method, url = %url, attempt, "sending HTTP request");

            match req.send().await {
                Ok(resp) => {
                    let status = resp.status().as_u16();
                    let resp_headers = resp.headers().clone();
                    let text = resp.text().await.map_err(|e| {
                        DashError::Network(format!("Failed reading response body: {e}"))
                    })?;

                    if status == 429 {
                        let retry_after = parse_retry_after(
                            resp_headers
                                .get(reqwest::header::RETRY_AFTER)
                                .and_then(|v| v.to_str().ok()),
                        );
                        if allow_retry && attempt < max_attempts {
                            let delay =
                                retry_after.unwrap_or_else(|| backoff_secs(attempt)).min(30);
                            tracing::warn!(status, delay_secs = delay, "rate limited, backing off");
                            tokio::time::sleep(Duration::from_secs(delay)).await;
                            continue;
                        }
                        return Err(DashError::rate_limited(retry_after));
                    }

                    if allow_retry && (500..=599).contains(&status) && attempt < max_attempts {
                        let delay = backoff_secs(attempt);
                        tracing::warn!(
                            status,
                            delay_secs = delay,
                            "transient server error, retrying"
                        );
                        tokio::time::sleep(Duration::from_secs(delay)).await;
                        continue;
                    }

                    return Ok(HttpResponse {
                        status,
                        headers: resp_headers,
                        body: text,
                    });
                }
                Err(e) => {
                    if allow_retry && attempt < max_attempts && (e.is_timeout() || e.is_connect()) {
                        let delay = backoff_secs(attempt);
                        tracing::warn!(
                            delay_secs = delay,
                            "transient network error, retrying: {e}"
                        );
                        tokio::time::sleep(Duration::from_secs(delay)).await;
                        continue;
                    }
                    return Err(DashError::Network(e.to_string()));
                }
            }
        }
    }
}

fn backoff_secs(attempt: u32) -> u64 {
    2u64.saturating_pow(attempt.saturating_sub(1)).min(16)
}

pub fn parse_retry_after(raw: Option<&str>) -> Option<u64> {
    let val = raw?.trim();
    if val.is_empty() {
        return None;
    }
    if let Ok(secs) = val.parse::<u64>() {
        return Some(secs.max(1));
    }
    None
}

fn enforce_https_unless_loopback(raw_url: &str) -> Result<()> {
    let parsed = Url::parse(raw_url)
        .map_err(|e| DashError::Network(format!("Invalid URL `{raw_url}`: {e}")))?;
    let host = parsed.host_str().unwrap_or("");
    let is_loopback = matches!(host, "127.0.0.1" | "localhost" | "::1");
    if parsed.scheme() != "https" && !is_loopback {
        return Err(DashError::Network(format!(
            "Refusing insecure non-HTTPS request to `{host}`"
        )));
    }
    Ok(())
}
