#!/usr/bin/env bash
set -euo pipefail

cargo build --release
mkdir -p "${HOME}/.local/bin"
install -Dm755 target/release/dashctl "${HOME}/.local/bin/dashctl"
install -Dm755 target/release/doordash "${HOME}/.local/bin/doordash"
echo "Installed dashctl and doordash to ${HOME}/.local/bin"
echo "Make sure ~/.local/bin is in your PATH, then run: doordash"
