#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"
OUT=${OUT:-muse}

cargo build --release --locked
cp -f target/release/muse "$OUT"
echo "built $OUT"
