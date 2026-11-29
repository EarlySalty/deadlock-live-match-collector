#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
for tool in x86_64-w64-mingw32-gcc x86_64-w64-mingw32-windres; do
  if ! command -v "$tool" >/dev/null; then
    echo "missing $tool: install gcc-mingw-w64-x86-64 and binutils-mingw-w64-x86-64" >&2
    exit 1
  fi
done
mkdir -p dist
python3 -B -m unittest discover -s packaging -p 'test_*.py'
python3 -B packaging/dependency_evidence.py dist
python3 -B packaging/dependency_evidence.py dist --verify
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo test --locked --workspace --all-targets
cargo test --locked --workspace --all-targets --all-features
cargo test --locked --workspace --doc
cargo test --locked --workspace --doc --all-features
cargo clippy --locked --workspace --all-targets --target x86_64-pc-windows-gnu -- -D warnings
cargo clippy --locked --workspace --all-targets --target x86_64-pc-windows-gnu --all-features -- -D warnings
bash packaging/repro-win64.sh
archive=$(realpath -e dist/live-match-collector-*-win64.zip)
bash packaging/scan-win64.sh "$archive"
bash packaging/verify-package.sh "$archive"
