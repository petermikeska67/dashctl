# `dashctl`

An **unofficial**, Linux-native DoorDash consumer CLI and terminal UI (`ratatui`) written in Rust.

> **Disclaimer:** `dashctl` is an independent, unofficial personal-use project and is **not** affiliated with, endorsed by, sponsored by, or supported by DoorDash, Inc. DoorDash is a registered trademark of DoorDash, Inc. This project is unrelated to DoorDash's official [`doordash-oss/doordash-cli`](https://github.com/doordash-oss/doordash-cli) repository. Use of your DoorDash account remains subject to DoorDash's Consumer Terms of Service.

Browse restaurants, inspect menus, customize items, manage a cart, review authoritative checkout totals, place explicitly confirmed orders, track active deliveries, view order history, and reorder from Linux without keeping the DoorDash mobile app or browser open for everyday use.

## Features

- **Dual Consumer Backends + Explicit Mock Transport:**
  - `web-graphql`: DoorDash consumer web GraphQL API (`www.doordash.com/graphql`) with browser-based session authentication.
  - `mcp`: DoorDash's official Consumer MCP Gateway (`openapi.doordash.com/mcp/consumer`) with OAuth 2.0 + PKCE (`S256`) and rotating refresh token persistence (for waitlist-approved accounts).
  - `--mock`: Explicit offline mock backend for testing and safe exploration without touching real DoorDash accounts or money.
- **Discovery & Menus:** Search restaurants, inspect store details, browse categories/items, view required/optional/nested modifier groups.
- **Cart & Validation:** Single-restaurant cart conflict detection, required modifier validation, quantity limits, special instructions, server-side sync.
- **Safe Checkout:** Fetches authoritative server fee/tax/credit totals before checkout, prints a full order confirmation summary defaulting to **No** (`[y/N]`), aborts on price changes, and enforces SQLite-backed idempotency.
- **Orders & Reordering:** View active orders, order history, tracking links, respectful backoff polling (`--watch`), and safe reorder preparation (validates availability without auto-submitting).
- **Interactive TUI:** Full `ratatui` terminal UI (`dashctl ui`).
- **Linux Security:** System keyring storage (`secret-service` / `keyutils`) with `0600` fallback, `0600` SQLite database, HTTPS enforcement, zero credentials in logs or `config.toml`.

## Supported Linux Distributions

- Arch Linux
- Debian / Ubuntu
- Fedora / RHEL
- Any modern Linux x86-64 or ARM64 (`aarch64`) distribution with `glibc` (or `musl`)

## Build & Installation

### Prerequisites (Linux)

- Rust toolchain (`rustc` / `cargo` >= 1.75 via `rustup`)
- No `pkg-config`, `libdbus-1-dev`, `libsqlite3-dev`, or OpenSSL development headers are required (`reqwest` uses `rustls`, `rusqlite` bundles SQLite, and `keyring` uses pure-Rust D-Bus/keyutils).

### Quick Install & Run (Linux)

Clone the repository and install `dashctl` into your `PATH`:

```bash
git clone https://github.com/petermikeska67/dashctl.git
cd dashctl
cargo install --path .
```

Then run directly from anywhere:

```bash
dashctl auth login      # sign in
dashctl                 # launch interactive terminal UI
dashctl search "pizza"  # or use CLI subcommands
```

Or install the release binary into `~/.local/bin`:

```bash
git clone https://github.com/petermikeska67/dashctl.git
cd dashctl
./scripts/install-linux.sh
```

## Authentication

```bash
dashctl auth login
dashctl auth status
dashctl auth logout
```

See [docs/authentication.md](docs/authentication.md) for browser cookie login (`web-graphql`), OAuth 2.0 PKCE (`mcp`), and headless setup.

## Usage Examples

```bash
# Search & browse
dashctl search "pizza"
dashctl restaurants nearby
dashctl restaurants search "McDonald's"
dashctl restaurants info 1001
dashctl restaurants addresses

# Menu & item options
dashctl menu 1001
dashctl menu 1001 --search "chicken"
dashctl menu 1001 --category "Burgers"
dashctl menu 1001 --item item-cheeseburger

# Cart management
dashctl cart add 1001 item-cheeseburger --option opt-crispy --quantity 2
dashctl cart
dashctl cart update item-cheeseburger --quantity 3
dashctl cart remove item-cheeseburger
dashctl cart clear

# Checkout (NEVER places orders automatically)
dashctl checkout preview
dashctl checkout

# Orders, tracking & reorder
dashctl orders
dashctl orders active
dashctl orders history
dashctl orders show <order-id>
dashctl orders track <order-id>
dashctl orders track <order-id> --watch
dashctl reorder last

# Interactive TUI
dashctl ui

# Try safely offline with the explicit mock backend
dashctl --mock search "burger"
dashctl --mock ui
```

## Global Flags

- `--json` — Stable JSON output for scripting
- `--verbose` — Diagnostic logging to stderr (credentials always redacted)
- `--quiet` — Suppress informational output
- `--config <path>` — Custom TOML configuration path
- `--mock` — Explicitly run against the local mock backend

## TUI Controls

| Key | Action |
|---|---|
| `↑` / `↓` | Navigate list |
| `Enter` | Select / Open / Proceed |
| `Esc` | Go back / Close modal |
| `/` | Search restaurants or menu items |
| `c` | Open Cart |
| `o` | Open Orders & Tracking |
| `Space` | Toggle item modifier option |
| `+` / `-` | Adjust quantity (or tip on Checkout) |
| `x` | Clear cart |
| `r` | Reorder selected order (or replace conflicting cart) |
| `?` | Toggle keyboard help |
| `q` | Quit |

## Configuration

Default location: `~/.config/dashctl/config.toml`

```toml
[general]
default_output = "table"
use_tui = false
backend = "web-graphql"
currency = "USD"

[location]
default_address_id = ""

[network]
timeout_seconds = 30
retry_attempts = 3

[tracking]
poll_interval_seconds = 30
max_poll_interval_seconds = 120
```

## Known API Limitations

- **Cloudflare Bot Protection (`web-graphql`):** `www.doordash.com/graphql` enforces Cloudflare TLS/JA3 checks; stale cookies or mismatched User-Agent may trigger HTTP 403 challenges.
- **Waitlist Gating (`mcp`):** `openapi.doordash.com/mcp/consumer` requires an account enrolled in DoorDash's Consumer MCP private beta (HTTP 403 otherwise).
- **Order Cancellation & Live Dasher GPS:** Not reliably exposed via documented consumer APIs; `dashctl` provides the web tracking URL (`https://www.doordash.com/orders/<id>`) and refuses to guess private cancellation endpoints.

See [docs/api-research.md](docs/api-research.md), [docs/endpoint-reference.md](docs/endpoint-reference.md), [docs/troubleshooting.md](docs/troubleshooting.md), and [docs/security.md](docs/security.md).
