# Troubleshooting

## `Your session has expired`
Re-authenticate using:
```bash
dashctl auth login
```

## `Blocked by Cloudflare bot protection (HTTP 403)`
DoorDash's `www.doordash.com/graphql` endpoint uses Cloudflare TLS/JA3 fingerprinting and bot cookies (`__cf_bm`, `cf_clearance`). Standard HTTP clients on Linux can be challenged if cookies are stale or the network IP is flagged:
1. Open `https://www.doordash.com/` in your browser, ensure menus load normally, and re-import fresh cookies via `dashctl auth login --method cookies`.
2. Ensure `network.user_agent` in `~/.config/dashctl/config.toml` matches the browser you copied cookies from.
3. Alternatively, if your account is enrolled in DoorDash's official Consumer MCP private beta, switch with `dashctl config set-backend mcp` (no Cloudflare challenge on `openapi.doordash.com`).

## `DoorDash account is not enrolled in the Consumer MCP private beta`
The `mcp` backend (`openapi.doordash.com/mcp/consumer`) requires waitlist approval. Switch back to `web-graphql`:
```bash
dashctl config set-backend web-graphql
```

## `OS keyring write failed` on Headless Linux / SSH
If no D-Bus Secret Service (`gnome-keyring` / `kwallet`) is running, `dashctl` automatically falls back to `$XDG_DATA_HOME/dashctl/session.secret.json` with `0600` permissions. Check `dashctl auth status` to verify which secret backend is active.

## `Order submission status is ambiguous`
A network timeout or connection drop occurred after sending the order submission request. **Do not immediately re-submit.** Check whether the order went through first:
```bash
dashctl orders active
```
