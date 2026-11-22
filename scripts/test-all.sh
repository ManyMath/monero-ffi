#!/bin/sh
# Run every repository-owned Rust, WASM, code-generation, and Dart tier.
set -eu

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
FAILED=""

step() {
    echo
    echo "=== $1 ==="
}

record_failure() {
    FAILED="$FAILED
  - $1"
}

step "monero-rust dependency is checked out"
if [ ! -f "$ROOT/../monero-rust/Cargo.toml" ]; then
    echo "The adjacent monero-rust checkout is missing." >&2
    record_failure "monero-rust dependency missing"
else
    echo "ok: $(git -C "$ROOT/../monero-rust" rev-parse --short HEAD)"
fi

step "Rust workspace tests"
if ! (cd "$ROOT" && cargo test --workspace --no-fail-fast); then
    record_failure "Rust workspace tests"
fi

step "clippy (native, wasm32, signal generator)"
if ! cargo clippy --version >/dev/null 2>&1; then
    echo "cargo clippy not installed - skipping the lint tier" >&2
else
    # The crates deny unwrap, expect and wildcard imports; every other lint is held at
    # zero warnings so that a new one stands out.
    if ! (cd "$ROOT" && cargo clippy --workspace --all-targets -- -D warnings); then
        record_failure "clippy (native)"
    fi
    if ! (cd "$ROOT" && cargo clippy --workspace --target wasm32-unknown-unknown -- -D warnings); then
        record_failure "clippy (wasm32)"
    fi
    if ! (cd "$ROOT/native/codegen" && cargo clippy --all-targets -- -D warnings); then
        record_failure "clippy (signal generator)"
    fi
fi

step "wasm32 workspace build"
if ! (cd "$ROOT" && cargo check --workspace --target wasm32-unknown-unknown); then
    record_failure "wasm32 workspace build"
fi

step "wasm-bindgen CLI matches the lockfile"
# The CLI that turns the wasm32 build into the browser bundle has to be the very version
# of the wasm-bindgen crate the build linked. Cargo.lock is where that version is set.
WASM_BINDGEN_LOCKED="$(awk '/^name = "wasm-bindgen"$/ { getline; gsub(/[^0-9.]/, ""); print; exit }' "$ROOT/Cargo.lock")"
if ! command -v wasm-bindgen >/dev/null 2>&1; then
    echo "wasm-bindgen CLI not on PATH - skipping (Cargo.lock wants $WASM_BINDGEN_LOCKED)" >&2
else
    WASM_BINDGEN_CLI="$(wasm-bindgen --version | awk '{ print $2 }')"
    if [ "$WASM_BINDGEN_CLI" = "$WASM_BINDGEN_LOCKED" ]; then
        echo "ok: wasm-bindgen $WASM_BINDGEN_CLI"
    else
        echo "wasm-bindgen CLI is $WASM_BINDGEN_CLI but Cargo.lock pins $WASM_BINDGEN_LOCKED" >&2
        record_failure "wasm-bindgen CLI version"
    fi
fi

step "signal generator tests"
if ! (cd "$ROOT/native/codegen" && cargo test); then
    record_failure "signal generator tests"
fi

step "generated signal surface is current"
if ! command -v dart >/dev/null 2>&1; then
    echo "dart not on PATH - skipping the generated-surface check" >&2
elif ! command -v rustfmt >/dev/null 2>&1; then
    echo "rustfmt not on PATH - skipping the generated-surface check" >&2
elif ! (cd "$ROOT/native/codegen" && cargo run -- --check); then
    record_failure "generated signal surface"
fi

step "Dart analysis and tests"
if ! command -v dart >/dev/null 2>&1; then
    echo "dart not on PATH - skipping Dart analysis and tests" >&2
else
    if ! (cd "$ROOT" && dart pub get && dart analyze --no-fatal-warnings); then
        record_failure "Dart analysis"
    fi
    if ! (cd "$ROOT" && dart test); then
        record_failure "Dart tests"
    fi
fi

echo
if [ -n "$FAILED" ]; then
    echo "FAILED:$FAILED"
    exit 1
fi
echo "all tiers passed"
