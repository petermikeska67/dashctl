#!/usr/bin/env bash
set -euo pipefail

cargo build --release
mkdir -p "${HOME}/.local/bin"
install -Dm755 target/release/dashctl "${HOME}/.local/bin/dashctl"
echo "Installed dashctl to ${HOME}/.local/bin/dashctl"
echo "Make sure ~/.local/bin is in your PATH, then run: dashctl"
