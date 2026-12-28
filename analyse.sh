#!/bin/bash

LOG="log-cargo.txt"

# Vytvoření nového logu
echo "Cargo kontrola - $(date)" > "$LOG"

# Přesměrování výstupu do terminálu i logu
exec > >(tee -a "$LOG") 2>&1

echo "=== cargo fmt ==="
cargo fmt --all -- --check

echo "=== cargo check ==="
cargo check --workspace --all-targets

echo "=== cargo clippy ==="
cargo clippy --workspace --all-targets -- -D warnings

echo "=== cargo test ==="
cargo test --workspace

echo "=== cargo build ==="
cargo build --release

echo "=== Dokončeno: $(date) ==="