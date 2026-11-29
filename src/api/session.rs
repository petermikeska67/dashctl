use crate::config::BackendKind;
use crate::error::{DashError, Result};
use crate::storage::secure_storage::{SecretStorageKind, SecureStorage};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// Persisted session material. Stored ONLY in `SecureStorage` (OS keyring or 0600 secret store),
/// NEVER in config.toml or logs.
#[derive(Clone, Serialize, Deserialize, Default)]
pub struct SessionData {
    pub backend: BackendKind,
    pub mcp_oauth: Option<McpOAuthSession>,
    pub web_cookies: Option<WebCookieSession>,
    pub mock_active: bool,
    pub account_hint: Option<String>,
}

impl fmt::Debug for SessionData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionData")
            .field("backend", &self.backend)
            .field("has_mcp_oauth", &self.mcp_oauth.is_some())
            .field("has_web_cookies", &self.web_cookies.is_some())
            .field("mock_active", &self.mock_active)
            .field("account_hint", &self.account_hint)
            .finish()
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct McpOAuthSession {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at: Option<DateTime<Utc>>,
    pub scope: Option<String>,
}

impl fmt::Debug for McpOAuthSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("McpOAuthSession")
            .field("access_token", &"[REDACTED]")
            .field("has_refresh_token", &self.refresh_token.is_some())
            .field("expires_at", &self.expires_at)
            .field("scope", &self.scope)
            .finish()
    }
}

#[derive(Clone, Serialize, Deserialize, Default)]
pub struct WebCookieSession {
    /// Cookie name -> value pairs for `.doordash.com`
    pub cookies: BTreeMap<String, String>,
    pub csrf_token: Option<String>,
    pub consumer_id: Option<String>,
    pub updated_at: Option<DateTime<Utc>>,
}

impl fmt::Debug for WebCookieSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<&String> = self.cookies.keys().collect();
        f.debug_struct("WebCookieSession")
            .field("cookie_names", &names)
            .field("has_csrf_token", &self.csrf_token.is_some())
            .field("consumer_id", &self.consumer_id)
            .field("updated_at", &self.updated_at)
            .finish()
    }
}

impl WebCookieSession {
    pub fn from_cookie_header(
        header: &str,
        account_hint: Option<String>,
    ) -> Result<(Self, Option<String>)> {
        let mut cookies = BTreeMap::new();
        for part in header.split(';') {
            let trimmed = part.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some((k, v)) = trimmed.split_once('=') {
                let name = k.trim().to_string();
                let val = v.trim().to_string();
                if !name.is_empty() && !val.is_empty() {
                    cookies.insert(name, val);
                }
            }
        }

        if cookies.is_empty() {
            return Err(DashError::Validation(
                "No valid `name=value` cookies found in input".into(),
            ));
        }

        let has_auth_cookie = cookies.contains_key("ddweb_token")
            || cookies.contains_key("ddweb_session_id")
            || cookies.contains_key("dd_session_id");
        if !has_auth_cookie {
            return Err(DashError::Validation(
                "Missing expected DoorDash auth cookie (`ddweb_token`, `ddweb_session_id`, or `dd_session_id`). Make sure you copied cookies while logged into www.doordash.com."
                    .into(),
            ));
        }

        let csrf_token = cookies.get("csrf_token").cloned();
        let consumer_id = cookies
            .get("ajs_user_id")
            .or_else(|| cookies.get("consumerId"))
            .map(|s| s.trim_matches('"').to_string())
            .filter(|s| !s.is_empty() && s != "null");

        Ok((
            Self {
                cookies,
                csrf_token,
                consumer_id,
                updated_at: Some(Utc::now()),
            },
            account_hint,
        ))
    }

    pub fn cookie_header(&self) -> String {
        self.cookies
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("; ")
    }

    pub fn is_authenticated(&self) -> bool {
        self.cookies.contains_key("ddweb_token")
            || self.cookies.contains_key("ddweb_session_id")
            || self.cookies.contains_key("dd_session_id")
    }
}

pub struct SessionManager {
    storage: SecureStorage,
}

impl SessionManager {
    pub fn new(storage: SecureStorage) -> Self {
        Self { storage }
    }

    pub fn storage_kind(&self) -> SecretStorageKind {
        self.storage.kind()
    }

    pub fn load(&self) -> Result<Option<SessionData>> {
        match self.storage.load_session_json()? {
            Some(raw) => {
                let data = serde_json::from_str::<SessionData>(&raw).map_err(|e| {
                    DashError::SecureStorage(format!("Stored session is corrupted: {e}"))
                })?;
                Ok(Some(data))
            }
            None => Ok(None),
        }
    }

    pub fn save(&self, session: &SessionData) -> Result<()> {
        let json = serde_json::to_string(session)
            .map_err(|e| DashError::SecureStorage(format!("Failed to serialize session: {e}")))?;
        self.storage.save_session_json(&json)
    }

    pub fn clear(&self) -> Result<()> {
        self.storage.clear_session()
    }
}
