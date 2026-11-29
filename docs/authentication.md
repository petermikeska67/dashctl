# Authentication Guide

`dashctl` never asks you to store plaintext passwords or cookies in `config.toml`.

## 1. Web GraphQL Backend (Default, Works for All Consumer Accounts)

DoorDash's web consumer API authenticates via browser session cookies (`ddweb_token`, `ddweb_session_id`, `csrf_token`). Because DoorDash login commonly requires email/SMS OTP, passkeys, or Cloudflare verification, the recommended flow uses your real Linux browser:

```bash
dashctl auth login
```

1. `dashctl` opens `https://www.doordash.com/consumer/login/` in your default browser (`xdg-open`).
2. Sign in normally (email, password, OTP/MFA, Apple/Google SSO).
3. In Browser DevTools (**F12** -> **Network** -> any `www.doordash.com` request), copy the `Cookie` request header.
4. Paste it into the `dashctl` prompt.

For scripted or stdin-based import (avoiding shell history):

```bash
dashctl auth login --cookie-stdin < /path/to/secure-cookie-header.txt
```

## 2. Official Consumer MCP Backend (OAuth 2.0 + PKCE)

If your DoorDash account has been approved for the **DoorDash Consumer MCP private beta** (same waitlist as `dd-cli`):

```bash
dashctl config set-backend mcp
dashctl auth login
```

`dashctl`:
1. Generates a cryptographic PKCE verifier & `S256` challenge.
2. Starts a temporary loopback listener on `http://127.0.0.1:4180/oauth2/callback` (trying ports `4180`–`4184`).
3. Opens `https://identity.doordash.com/authorize` in your browser.
4. Exchanges the authorization code at `https://unified-gateway.doordash.com/identity-bff/v1/oauth2/token`.
5. Persists rotated refresh tokens atomically in the OS keyring.

For headless/SSH Linux machines with no local browser:

```bash
dashctl auth login --method paste-url --no-browser
```

Open the printed URL on another device, sign in, and paste the `http://localhost:4180/oauth2/callback?code=...&state=...` address bar URL back into `dashctl`.

## 3. Session Inspection & Logout

```bash
dashctl auth status
dashctl auth logout
```

`dashctl auth logout` deletes all session tokens/cookies from the system keyring and any restricted local fallback store.
