# Security Model

`dashctl` handles sensitive consumer account sessions and real-money order placement.

## Implemented Controls

1. **Secure Secret Storage (`src/storage/secure_storage.rs`)**
   - Uses the Linux system keyring (`secret-service` via D-Bus or kernel `keyutils`) through `keyring`.
   - On headless Linux environments without a keyring daemon, falls back to a local file (`session.secret.json`) inside a `0700` directory with strict `0600` file permissions.
   - `config.toml` never stores passwords, cookies, CSRF tokens, or OAuth tokens.

2. **No Secrets in Logs or Errors (`src/logging.rs`, `src/api/session.rs`)**
   - `SessionData`, `McpOAuthSession`, and `WebCookieSession` implement custom `fmt::Debug` that redact all tokens and cookie values.
   - HTTP transport logs only method, URL, and attempt count — never `Cookie`, `Authorization`, or `x-csrftoken` headers.

3. **HTTPS Enforcement (`src/api/transport.rs`, `src/config.rs`)**
   - Both config validation and HTTP transport reject plain `http://` URLs for any non-loopback host (`127.0.0.1`, `localhost`, `::1` are allowed solely for local OAuth callbacks and `wiremock` tests).
   - Uses `rustls-tls` (pure Rust TLS stack).

4. **Order Placement Safety (`src/api/checkout.rs`, `src/commands/checkout.rs`, `src/tui/screens/checkout.rs`)**
   - Orders are **never** placed automatically, in `--json` mode, or without interactive confirmation.
   - The confirmation prompt defaults to **No** (`[y/N]` in CLI; `[ No ]` selected by default in TUI).
   - Authoritative server pricing is re-fetched immediately before submission; any price drift aborts submission (`PriceChanged`) and forces re-confirmation.
   - Non-idempotent order submission (`post_json_once`) is never retried blindly on network errors or rate limits; ambiguous outcomes are marked in SQLite (`idempotency_records`) and surface `OrderAmbiguous` instructing the user to verify `dashctl orders` before retrying.

5. **Restricted Local Database Permissions (`src/storage/database.rs`)**
   - SQLite database directory is `0700` and `dashctl.db` is `0600` on Unix.

6. **No Shell Execution or Telemetry**
   - Browser launch uses direct `Command::new("xdg-open").arg(url)` without invoking `/bin/sh`.
   - Zero telemetry, zero analytics, and zero remote code execution features.
