#!/usr/bin/env sh
# Cross-platform development dispatcher (POSIX shell wrapper around `tcmd`).
set -e
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"
exec cargo run --quiet -p tcmd -- "$@"