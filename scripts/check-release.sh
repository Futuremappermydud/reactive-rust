#!/bin/sh
# Run from anywhere in the checkout. CI uses --desktop on hosts without an NDK.
set -eu
cd "$(dirname "$0")/.."
case "$*" in
  ""|--desktop) ;;
  *) echo "Usage: $0 [--desktop]" >&2; exit 2 ;;
esac

cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo test --workspace --release --locked
RUSTDOCFLAGS="${RUSTDOCFLAGS:-} -D warnings" cargo doc --workspace --no-deps --locked

# Verify the archives locally while the preview macros are not on crates.io.
cargo package --locked --allow-dirty -p reactive_quest_macros
cargo package --locked --allow-dirty -p reactive_quest_core \
    --config "patch.crates-io.reactive_quest_macros.path=\"$PWD/crates/reactive_quest_macros\""

if [ "$#" -eq 0 ]; then
    cargo ndk -t arm64-v8a -p 29 clippy --locked --release -p counter -- -D warnings
    cargo ndk -t arm64-v8a -p 29 build --locked --release -p counter
fi
