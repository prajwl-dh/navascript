#!/usr/bin/env sh
# Build every workspace package.
set -eu

cd "$(dirname "$0")/.."
cargo build --workspace "$@"
