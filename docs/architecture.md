# `dashctl` Architecture

```text
CLI (clap) / TUI (ratatui)
        │
        ▼
  commands/*  &  tui/*        <-- User interaction, confirmation prompts, table/JSON output
        │
        ▼
    api/{restaurant,search,menu,cart,checkout,orders,tracking}.rs
        │                     <-- Validation, single-cart guard, price-change guard, idempotency
        ▼
   api/client.rs (DoorDashBackend trait)
   ├── WebGraphqlBackend      <-- www.doordash.com/graphql (cookie + CSRF auth)
   ├── McpGatewayBackend      <-- openapi.doordash.com/mcp/consumer (OAuth 2.0 PKCE)
   └── MockBackend            <-- Explicit offline test transport (`--mock`)
        │
        ├──► api/transport.rs <-- reqwest (rustls-tls), HTTPS check, 429/5xx backoff (reads only)
        └──► storage/
             ├── secure_storage.rs <-- OS keyring (`keyring`) with 0600 fallback
             ├── database.rs       <-- SQLite (`rusqlite` bundled): cache, addresses, orders, idempotency
             └── cache.rs          <-- TTL JSON cache wrapper
```

## Design Principles

1. **Strict separation of concerns:** API transport, domain validation, local storage, CLI formatting, and TUI rendering live in separate modules.
2. **Safety by construction:** Order submission is isolated behind `submit_confirmed_order`, which requires a verified `CheckoutPreview`, checks SQLite idempotency, re-fetches server pricing immediately before submission, aborts on any price drift, and **never** retries non-idempotent submission requests blindly.
3. **Zero secrets in config or logs:** `config.toml` holds only non-secret settings; tokens and cookies live exclusively in `SecureStorage`.
