# monero-ffi

Language and ABI adapters for `monero-rust`.

This repository currently preserves the API used by the Monero Flutter extension on native
and WebAssembly targets. Its long-term stable boundary is a small versioned command/event
dispatcher with explicit host ports for RPC, storage, and hardware integrations. The current
signal API and future wallet2-compatible APIs are compatibility facades over that boundary.

The typed Monero implementation belongs in the adjacent `monero-rust` repository. Application
UI and browser-extension behavior belong in `monero-extension`.

## Current source layout

- `native/monero_wasm`: existing native C and WebAssembly signal runtime
- `native/monero_ffi_protocol`: versioned CBOR envelopes and host-port identifiers
- `native/codegen`: generator for the Rust/Dart signal surface
- `lib/src/ffi`: existing Dart signal facade
- `lib/monero_ffi.dart`: platform-neutral Dart package entry point
- `lib/monero_ffi_web.dart`: Web Worker transport entry point
- `web/pkg/monero_wasm_worker.js`: Web Worker transport for the WASM runtime

The language-neutral envelope, native/WASM entry points, and currently mounted
wallet2 operations are specified in [`docs/protocol.md`](docs/protocol.md).

What a host has to do around the signals is in [`docs/signals.md`](docs/signals.md):
loading a wallet, storing its ring database, sending, offline signing and the relay
check, seeds (classic, Polyseed and BIP39) and the error codes. Read it before writing
the Dart side of anything that sends.

The extraction preserved the source history from `monero-extension`. Reorganization behind the
compatibility surface will happen incrementally so existing Flutter consumers remain usable.

## What the runtime guarantees

- A ring is chosen once per output and kept. The runtime will not ask a node for decoys,
  hand back a transaction or relay one until the ring database is stored, sealed with
  the wallet's key, by the host.
- An output unlocks by the height the wallet itself has scanned to, not by a height a
  node claims.
- An offline signer signs only the review the user approved, within the limits they
  set, and the online wallet relays the signer's answer only if it is the transaction
  it asked for.
- Seeds, keys and passwords are not logged.

## Development

The repositories are expected to be adjacent during development:

```text
workspace/
  monero-rust/      Cargo.toml at its root
  monero-ffi/
  monero-cli/
```

`native/monero_wasm` depends on the core by path, `../../../monero-rust`, and
`scripts/test-all.sh` uses the core's `scripts/regtest-node.sh` from the same place.

### Tools

| Tool | Needed for |
| --- | --- |
| Rust with `rustfmt`, `clippy` and the `wasm32-unknown-unknown` target | everything |
| `dart` (the Flutter SDK's will do) | generating and checking the signal surface, the Dart tests |
| `wasm-bindgen` CLI | making the browser bundle from the wasm32 build |
| `monerod`, `python3`, `curl` | the regtest tier |

The `wasm-bindgen` CLI has to be the same version as the `wasm-bindgen` crate the build
linked. `Cargo.lock` is the one place that version is set (0.2.126 now, the version the
core's lockfile uses); install the CLI to match it, and `scripts/test-all.sh` fails if
the two differ.

### Tests

Use the fast Rust adapter loop during routine development. It checks formatting, builds
every target, runs clippy with warnings denied, and runs the protocol and library tests:

```sh
scripts/test-fast.sh
```

Run the whole matrix before merging:

```sh
scripts/test-all.sh
```

Its tiers, in order. A tier whose tool is missing says so and is skipped; any failure
fails the run.

| Tier | What it runs |
| --- | --- |
| core checkout | the adjacent `monero-rust` is there |
| Rust workspace tests | `cargo test --workspace` |
| clippy | native targets, wasm32 and the signal generator, warnings denied |
| wasm32 workspace build | `cargo check --workspace --target wasm32-unknown-unknown` |
| wasm-bindgen CLI | the CLI on PATH against `Cargo.lock` |
| regtest end-to-end | a send, a sweep, a restart and an offline-signed relay through the native transport, against a private `monerod` |
| signal generator tests | `cargo test` in `native/codegen` |
| generated signal surface | the committed generated files against the generator |
| Dart | `dart analyze` and `dart test` |

The regtest tier starts its own daemon on free ports with the core's
`regtest-node.sh`, keeps its chain in `$MONERO_REGTEST_DIR` (by default
`monero-ffi-regtest` under the temporary directory), and stops only the daemon it
started. To run that test alone:

```sh
export MONERO_REGTEST_DIR="${TMPDIR:-/tmp}/monero-ffi-regtest"
eval "$(../monero-rust/scripts/regtest-node.sh start)"
cargo test -p monero_wasm --test regtest_e2e_test -- --nocapture
../monero-rust/scripts/regtest-node.sh stop
```

Without `MONERO_REGTEST_RPC` set, that test says so and passes.
