use crate::api::models::AuthStatus;
use crate::api::session::{McpOAuthSession, SessionData, SessionManager, WebCookieSession};
use crate::api::transport::HttpTransport;
use crate::config::{AppConfig, BackendKind};
use crate::error::{DashError, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chrono::{Duration, Utc};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{self, BufRead, Write};
use std::process::Command;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use url::Url;

pub const DEFAULT_MCP_CLIENT_ID: &str = "1862661064320741379";
pub const DEFAULT_MCP_SCOPE: &str = "mcp:consumer:write consumer:addresses:read";
pub const ALLOWED_OAUTH_PORTS: [u16; 5] = [4180, 4181, 4182, 4183, 4184];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginMethod {
    Auto,
    Browser,
    OAuthPkce,
    Cookies,
    PasteUrl,
}

#[derive(Debug, Deserialize)]
struct OAuthTokenResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<i64>,
    #[serde(default)]
    scope: Option<String>,
}

#[derive(Debug, Serialize)]
struct AuthCodeExchangeBody<'a> {
    grant_type: &'a str,
    client_id: &'a str,
    code: &'a str,
    redirect_uri: &'a str,
    code_verifier: &'a str,
}

#[derive(Debug, Serialize)]
struct RefreshTokenBody<'a> {
    grant_type: &'a str,
    client_id: &'a str,
    refresh_token: &'a str,
}

pub struct AuthService<'a> {
    cfg: &'a AppConfig,
    transport: &'a HttpTransport,
    sessions: &'a SessionManager,
}

impl<'a> AuthService<'a> {
    pub fn new(
        cfg: &'a AppConfig,
        transport: &'a HttpTransport,
        sessions: &'a SessionManager,
    ) -> Self {
        Self {
            cfg,
            transport,
            sessions,
        }
    }

    pub fn status(&self) -> Result<AuthStatus> {
        let storage_kind = self.sessions.storage_kind().to_string();
        if self.cfg.general.backend == BackendKind::Mock {
            let loaded = self.sessions.load()?;
            let active = loaded.as_ref().map(|s| s.mock_active).unwrap_or(false);
            return Ok(AuthStatus {
                authenticated: active,
                backend: BackendKind::Mock,
                storage_kind,
                account_hint: loaded.and_then(|s| s.account_hint),
                expires_at: None,
                detail: if active {
                    "Mock test session active (no real DoorDash account connected).".into()
                } else {
                    "Mock backend active, not logged in. Run `dashctl auth login`.".into()
                },
            });
        }

        let Some(sess) = self.sessions.load()? else {
            return Ok(AuthStatus {
                authenticated: false,
                backend: self.cfg.general.backend,
                storage_kind,
                account_hint: None,
                expires_at: None,
                detail: "No stored session. Run `dashctl auth login`.".into(),
            });
        };

        match sess.backend {
            BackendKind::Mcp => {
                if let Some(oauth) = &sess.mcp_oauth {
                    let expired = oauth
                        .expires_at
                        .map(|exp| exp <= Utc::now())
                        .unwrap_or(false);
                    let detail = if expired && oauth.refresh_token.is_none() {
                        "OAuth access token expired and no refresh token is available.".into()
                    } else if expired {
                        "OAuth access token expired (refresh token available; will refresh on demand)."
                            .into()
                    } else {
                        "Authenticated via DoorDash OAuth 2.0 PKCE (MCP gateway).".into()
                    };
                    Ok(AuthStatus {
                        authenticated: !expired || oauth.refresh_token.is_some(),
                        backend: BackendKind::Mcp,
                        storage_kind,
                        account_hint: sess.account_hint,
                        expires_at: oauth.expires_at.map(|d| d.to_rfc3339()),
                        detail,
                    })
                } else {
                    Ok(AuthStatus {
                        authenticated: false,
                        backend: BackendKind::Mcp,
                        storage_kind,
                        account_hint: sess.account_hint,
                        expires_at: None,
                        detail: "Missing OAuth token material. Run `dashctl auth login`.".into(),
                    })
                }
            }
            BackendKind::WebGraphql => {
                if let Some(web) = &sess.web_cookies {
                    let authed = web.is_authenticated();
                    let detail = if authed {
                        format!(
                            "Authenticated via DoorDash web session ({} cookies, CSRF {}).",
                            web.cookies.len(),
                            if web.csrf_token.is_some() {
                                "present"
                            } else {
                                "missing"
                            }
                        )
                    } else {
                        "Stored web session lacks required authentication cookies.".into()
                    };
                    Ok(AuthStatus {
                        authenticated: authed,
                        backend: BackendKind::WebGraphql,
                        storage_kind,
                        account_hint: sess.account_hint.or_else(|| web.consumer_id.clone()),
                        expires_at: None,
                        detail,
                    })
                } else {
                    Ok(AuthStatus {
                        authenticated: false,
                        backend: BackendKind::WebGraphql,
                        storage_kind,
                        account_hint: None,
                        expires_at: None,
                        detail: "No web session cookies stored. Run `dashctl auth login`.".into(),
                    })
                }
            }
            BackendKind::Mock => Ok(AuthStatus {
                authenticated: sess.mock_active,
                backend: BackendKind::Mock,
                storage_kind,
                account_hint: sess.account_hint,
                expires_at: None,
                detail: "Mock session stored.".into(),
            }),
        }
    }

    pub fn logout(&self) -> Result<()> {
        self.sessions.clear()
    }

    pub async fn login(
        &self,
        method: LoginMethod,
        cookie_header: Option<String>,
        callback_url: Option<String>,
        no_browser: bool,
    ) -> Result<AuthStatus> {
        match self.cfg.general.backend {
            BackendKind::Mock => {
                let sess = SessionData {
                    backend: BackendKind::Mock,
                    mock_active: true,
                    account_hint: Some("mock-consumer@example.invalid".into()),
                    ..Default::default()
                };
                self.sessions.save(&sess)?;
                self.status()
            }
            BackendKind::Mcp => {
                let effective = match method {
                    LoginMethod::Auto | LoginMethod::Browser | LoginMethod::OAuthPkce => {
                        LoginMethod::OAuthPkce
                    }
                    LoginMethod::PasteUrl => LoginMethod::PasteUrl,
                    LoginMethod::Cookies => {
                        return Err(DashError::Validation(
                            "`--method cookies` applies to the `web-graphql` backend; for `mcp`, use OAuth PKCE."
                                .into(),
                        ));
                    }
                };
                self.login_mcp_oauth(effective, callback_url, no_browser)
                    .await
            }
            BackendKind::WebGraphql => {
                if let Some(header) = cookie_header {
                    return self.save_web_cookies(&header, None);
                }
                match method {
                    LoginMethod::OAuthPkce | LoginMethod::PasteUrl => Err(DashError::Validation(
                        "OAuth PKCE (`localhost:4180`) is used by the `mcp` backend. For `web-graphql`, use browser session login.".into(),
                    )),
                    LoginMethod::Auto | LoginMethod::Browser | LoginMethod::Cookies => {
                        self.login_web_browser(no_browser)
                    }
                }
            }
        }
    }

    fn save_web_cookies(&self, cookie_header: &str, hint: Option<String>) -> Result<AuthStatus> {
        let (web, account_hint) = WebCookieSession::from_cookie_header(cookie_header, hint)?;
        let sess = SessionData {
            backend: BackendKind::WebGraphql,
            web_cookies: Some(web),
            account_hint,
            ..Default::default()
        };
        self.sessions.save(&sess)?;
        self.status()
    }

    fn login_web_browser(&self, no_browser: bool) -> Result<AuthStatus> {
        let login_url = format!("{}/consumer/login/", self.cfg.network.web_base_url);
        eprintln!("DoorDash Web Authentication (web-graphql backend)");
        eprintln!("------------------------------------------------");
        if !no_browser {
            eprintln!("Opening DoorDash login page in your default browser:");
            eprintln!("  {login_url}");
            if let Err(e) = open_system_browser(&login_url) {
                eprintln!(
                    "Could not open browser automatically ({e}). Open the URL above manually."
                );
            }
        } else {
            eprintln!("Open this URL in your browser and sign in:");
            eprintln!("  {login_url}");
        }

        eprintln!();
        eprintln!(
            "After completing login (including any MFA/passkey prompts) on www.doordash.com:"
        );
        eprintln!("  1. Open Browser DevTools (F12) -> Network tab -> click any request to www.doordash.com");
        eprintln!("  2. Copy the `Cookie` request header value (must include `ddweb_token` or `ddweb_session_id`)");
        eprintln!("  3. Paste the Cookie header below and press Enter (input is stored securely in keyring):");
        eprint!("> ");
        io::stderr().flush().ok();

        let mut line = String::new();
        io::stdin()
            .lock()
            .read_line(&mut line)
            .map_err(|e| DashError::Validation(format!("Failed reading cookie input: {e}")))?;

        let trimmed = line.trim();
        if trimmed.is_empty() {
            return Err(DashError::UserCancelled);
        }
        // Strip optional leading `Cookie:` prefix if user copied the whole header line
        let cleaned = trimmed
            .strip_prefix("Cookie:")
            .or_else(|| trimmed.strip_prefix("cookie:"))
            .unwrap_or(trimmed)
            .trim();

        self.save_web_cookies(cleaned, None)
    }

    async fn login_mcp_oauth(
        &self,
        method: LoginMethod,
        callback_url: Option<String>,
        no_browser: bool,
    ) -> Result<AuthStatus> {
        let (verifier, challenge) = generate_pkce_pair();
        let state = random_b64_url(24);

        let listener = if method != LoginMethod::PasteUrl && callback_url.is_none() {
            bind_oauth_listener().await
        } else {
            None
        };

        let port = listener
            .as_ref()
            .and_then(|(l, _)| l.local_addr().ok().map(|a| a.port()))
            .unwrap_or(ALLOWED_OAUTH_PORTS[0]);
        let redirect_uri = format!("http://localhost:{port}/oauth2/callback");

        let authorize_url = build_authorize_url(
            &self.cfg.network.identity_base_url,
            DEFAULT_MCP_CLIENT_ID,
            DEFAULT_MCP_SCOPE,
            &redirect_uri,
            &state,
            &challenge,
        )?;

        eprintln!("DoorDash OAuth 2.0 + PKCE Authentication (mcp backend)");
        eprintln!("------------------------------------------------------");
        if !no_browser {
            eprintln!("Opening browser for DoorDash authorization:");
            eprintln!("  {authorize_url}");
            if let Err(e) = open_system_browser(&authorize_url) {
                eprintln!(
                    "Could not open browser automatically ({e}). Open the URL above manually."
                );
            }
        } else {
            eprintln!("Open this authorization URL in a browser:");
            eprintln!("  {authorize_url}");
        }

        let (code, returned_state) = if let Some(raw_cb) = callback_url {
            parse_oauth_callback_url(&raw_cb)?
        } else if let Some((tcp_listener, _)) = listener {
            eprintln!("Waiting for OAuth callback on {redirect_uri} (or Ctrl+C to abort)...");
            wait_for_loopback_callback(tcp_listener).await?
        } else {
            eprintln!();
            eprintln!("After authorizing, paste the full redirected URL (http://localhost:4180/oauth2/callback?code=...&state=...):");
            eprint!("> ");
            io::stderr().flush().ok();
            let mut line = String::new();
            io::stdin()
                .lock()
                .read_line(&mut line)
                .map_err(|e| DashError::Validation(format!("Failed reading callback URL: {e}")))?;
            parse_oauth_callback_url(&line)?
        };

        if returned_state != state {
            return Err(DashError::Validation(
                "OAuth `state` mismatch — aborting to protect against CSRF".into(),
            ));
        }

        let token_url = format!(
            "{}/identity-bff/v1/oauth2/token",
            self.cfg.network.token_base_url.trim_end_matches('/')
        );
        let resp = self
            .transport
            .post_json_once(
                &token_url,
                &[("Accept", "application/json")],
                &AuthCodeExchangeBody {
                    grant_type: "authorization_code",
                    client_id: DEFAULT_MCP_CLIENT_ID,
                    code: &code,
                    redirect_uri: &redirect_uri,
                    code_verifier: &verifier,
                },
            )
            .await?;

        if resp.status >= 400 {
            return Err(DashError::Upstream {
                code: format!("oauth_http_{}", resp.status),
                message: "DoorDash rejected the authorization code exchange.".into(),
            });
        }

        let token: OAuthTokenResponse =
            serde_json::from_str(&resp.body).map_err(|e| DashError::SchemaMismatch {
                operation: "oauth2/token".into(),
                detail: e.to_string(),
            })?;

        let expires_at = token
            .expires_in
            .map(|secs| Utc::now() + Duration::seconds(secs));

        let sess = SessionData {
            backend: BackendKind::Mcp,
            mcp_oauth: Some(McpOAuthSession {
                access_token: token.access_token,
                refresh_token: token.refresh_token,
                expires_at,
                scope: token.scope,
            }),
            account_hint: Some("oauth-pkce".into()),
            ..Default::default()
        };
        self.sessions.save(&sess)?;
        self.status()
    }

    /// Refresh an expired MCP OAuth access token, immediately persisting the rotated refresh token.
    pub async fn refresh_mcp_token(&self, current: &SessionData) -> Result<SessionData> {
        let oauth = current
            .mcp_oauth
            .as_ref()
            .ok_or(DashError::NotAuthenticated)?;
        let refresh = oauth
            .refresh_token
            .as_deref()
            .ok_or(DashError::SessionExpired)?;

        let token_url = format!(
            "{}/identity-bff/v1/oauth2/token",
            self.cfg.network.token_base_url.trim_end_matches('/')
        );

        let resp = self
            .transport
            .post_json_once(
                &token_url,
                &[("Accept", "application/json")],
                &RefreshTokenBody {
                    grant_type: "refresh_token",
                    client_id: DEFAULT_MCP_CLIENT_ID,
                    refresh_token: refresh,
                },
            )
            .await?;

        if resp.status == 400 || resp.status == 401 {
            return Err(DashError::SessionExpired);
        }
        if resp.status >= 400 {
            return Err(DashError::Upstream {
                code: format!("oauth_refresh_{}", resp.status),
                message: "Failed to refresh DoorDash OAuth session".into(),
            });
        }

        let token: OAuthTokenResponse =
            serde_json::from_str(&resp.body).map_err(|e| DashError::SchemaMismatch {
                operation: "oauth2/refresh".into(),
                detail: e.to_string(),
            })?;

        let mut updated = current.clone();
        updated.mcp_oauth = Some(McpOAuthSession {
            access_token: token.access_token,
            refresh_token: token.refresh_token.or_else(|| oauth.refresh_token.clone()),
            expires_at: token
                .expires_in
                .map(|secs| Utc::now() + Duration::seconds(secs)),
            scope: token.scope.or_else(|| oauth.scope.clone()),
        });
        // Persist BEFORE returning so the rotated single-use refresh token is never lost.
        self.sessions.save(&updated)?;
        Ok(updated)
    }
}

pub fn generate_pkce_pair() -> (String, String) {
    let verifier = random_b64_url(32);
    let digest = Sha256::digest(verifier.as_bytes());
    let challenge = URL_SAFE_NO_PAD.encode(digest);
    (verifier, challenge)
}

fn random_b64_url(num_bytes: usize) -> String {
    let mut buf = vec![0u8; num_bytes];
    rand::thread_rng().fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(buf)
}

pub fn build_authorize_url(
    identity_base: &str,
    client_id: &str,
    scope: &str,
    redirect_uri: &str,
    state: &str,
    code_challenge: &str,
) -> Result<String> {
    let mut url = Url::parse(&format!(
        "{}/authorize",
        identity_base.trim_end_matches('/')
    ))
    .map_err(|e| DashError::Config(format!("Invalid identity_base_url: {e}")))?;
    url.query_pairs_mut()
        .append_pair("client_id", client_id)
        .append_pair("response_type", "code")
        .append_pair("scope", scope)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("state", state)
        .append_pair("code_challenge", code_challenge)
        .append_pair("code_challenge_method", "S256");
    Ok(url.to_string())
}

pub fn parse_oauth_callback_url(raw: &str) -> Result<(String, String)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(DashError::Validation("Callback URL cannot be empty".into()));
    }
    let parsed = Url::parse(trimmed).map_err(|e| {
        DashError::Validation(format!("Invalid OAuth callback URL `{trimmed}`: {e}"))
    })?;

    let mut code = None;
    let mut state = None;
    let mut error = None;
    let mut error_desc = None;

    for (k, v) in parsed.query_pairs() {
        match k.as_ref() {
            "code" => code = Some(v.into_owned()),
            "state" => state = Some(v.into_owned()),
            "error" => error = Some(v.into_owned()),
            "error_description" => error_desc = Some(v.into_owned()),
            _ => {}
        }
    }

    if let Some(err) = error {
        return Err(DashError::Upstream {
            code: err,
            message: error_desc.unwrap_or_else(|| "DoorDash refused authorization".into()),
        });
    }

    let code = code.ok_or_else(|| {
        DashError::Validation("OAuth callback URL is missing `code` parameter".into())
    })?;
    let state = state.ok_or_else(|| {
        DashError::Validation("OAuth callback URL is missing `state` parameter".into())
    })?;
    Ok((code, state))
}

async fn bind_oauth_listener() -> Option<(TcpListener, u16)> {
    for port in ALLOWED_OAUTH_PORTS {
        if let Ok(listener) = TcpListener::bind(("127.0.0.1", port)).await {
            return Some((listener, port));
        }
    }
    None
}

async fn wait_for_loopback_callback(listener: TcpListener) -> Result<(String, String)> {
    let accept_fut = listener.accept();
    let (mut stream, _) = tokio::time::timeout(std::time::Duration::from_secs(300), accept_fut)
        .await
        .map_err(|_| DashError::Network("Timed out waiting for browser OAuth callback".into()))?
        .map_err(|e| DashError::Network(format!("Loopback callback accept failed: {e}")))?;

    let mut buf = [0u8; 4096];
    let n = stream
        .read(&mut buf)
        .await
        .map_err(|e| DashError::Network(format!("Failed reading callback request: {e}")))?;
    let req_str = String::from_utf8_lossy(&buf[..n]);
    let first_line = req_str.lines().next().unwrap_or("");
    let path_and_query = first_line.split_whitespace().nth(1).unwrap_or("/");
    let full_url = format!("http://localhost:4180{path_and_query}");

    let parsed = parse_oauth_callback_url(&full_url);

    let html = match &parsed {
        Ok(_) => "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\n\r\n<html><body><h2>dashctl authentication complete</h2><p>You may close this tab and return to your terminal.</p></body></html>",
        Err(_) => "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html\r\nConnection: close\r\n\r\n<html><body><h2>dashctl authentication error</h2><p>Check your terminal for details.</p></body></html>",
    };
    let _ = stream.write_all(html.as_bytes()).await;
    let _ = stream.shutdown().await;

    parsed
}

/// Safely open a URL in the OS default browser without invoking a shell.
fn open_system_browser(url: &str) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        Command::new("xdg-open").arg(url).spawn().map(|_| ())
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open").arg(url).spawn().map(|_| ())
    }
    #[cfg(target_os = "windows")]
    {
        Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn()
            .map(|_| ())
    }
}
