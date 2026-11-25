# Rust crates

- **`monero_wasm`** - the wallet crate the app runs. It builds to wasm32 for the browser
  (loaded by the Web Worker) and to a cdylib/staticlib for native, where `ffi_native.rs`
  exposes a C surface. Rinf is gone; the Dart side talks to it through manual
  bindings in `lib/src/ffi/`.
- **`monero_ffi_protocol`** - the versioned CBOR envelope and the dispatcher the facades
  mount on; see `docs/protocol.md`.
- **`codegen`** - generates the signal surface. It is not a dependency of anything; it is
  run by hand and by `scripts/test-all.sh`.

`monero_wasm` depends on the core by path: `../../../monero-rust`, the adjacent checkout,
which has its `Cargo.toml` at its root. What a host has to do around the signals, ring
storage above all, is in `docs/signals.md`.

## Inside `monero_wasm`

- `signals/mod.rs` - the signal structs: the source of truth for the surface.
- `actors/wallet.rs` - the wallet actor: one wallet's core state, scanning, loading.
- `actors/tx_builder.rs` - building, signing and relaying. It works on the wallet
  actor's core state, behind one lock, because the core records rings in that state.
- `actors/storage.rs` - sealing and opening wallet data, and deriving keys.
- `ring_storage.rs` - the ring persister: seals the ring database and has the host
  store it.
- `core_rpc.rs` - the calls into the core that need a node.
- `error_codes.rs` - the numeric code, hint and transience of every error.
- `ffi_native.rs` - the C entry points. `ffi_web.rs` and `signal_ids.rs` are generated.

The crate denies `unwrap`, `expect` and wildcard imports, and is kept free of other
clippy warnings on native and on wasm32. Test code may unwrap and expect.

On native, the actors' spawned work has to run on the thread the actors run on, because
the scan keeps its caches in thread-locals. `hub_init` builds a single-threaded runtime
for that reason; a host that drives the actors itself must do the same.

## The signal surface is generated

`monero_wasm/src/signals/mod.rs` is the source of truth. Every signal struct there is a
message crossing the Dart/Rust boundary, and `codegen` derives three files from it:

| generated file | what it is |
|---|---|
| `lib/src/ffi/signal_types.dart` | the Dart classes, with `sendSignalToRust()` and `stream` |
| `monero_wasm/src/ffi_web.rs` | the `dart_signal!` channels and the wasm-bindgen exports |
| `monero_wasm/src/signal_ids.rs` | numeric IDs and the native FFI routing |

```sh
cd native/codegen
cargo run              # regenerate
cargo run -- --check   # fail if the committed copies are stale
cargo test             # the generator's own tests
```

The Dart output is formatted with the `dart` on PATH and the Rust output with `rustfmt`,
so `--check` compares like with like only when they are the versions the committed
copies were generated with. After a Dart upgrade changes the formatter, regenerate and
commit the result on its own.

`cargo test` is a separate invocation because this crate has its own `[workspace]`, so the
root workspace's `cargo test --workspace` never reaches it. `scripts/test-all.sh` runs both.

### What the generator rejects

Dart's `fromJson` casts a required field straight out of the map - `json['outputs'] as List`
- so a key that isn't there throws, in a Web Worker, when the signal arrives. That
strictness is deliberate: a response missing a field is a bug and defaulting it would bury it. It holds only while Rust never omits a field, so the generator enforces that
directly and rejects `#[serde(skip)]`, `#[serde(skip_serializing)]` and
`#[serde(skip_serializing_if = ...)]` on anything Dart deserialises.

That covers the `Rust2Dart` signals and every sub-struct reachable from one. A shared struct
nested only inside a `Request` travels the other way - Dart writes it, Rust reads it - so a
skip there is harmless and allowed. `Option` fields are allowed everywhere, since Dart reads
them as nullable; making the field `Option<T>` is the fix the error message suggests.

**Edit `signals/mod.rs` and regenerate - never edit the three outputs by hand.** They were
hand-edited for six months while nothing ran the check, and by the end running the
generator would have reverted shipping code. `test-all.sh` runs `--check` now so that
cannot happen again; the tool needs `dart` and `rustfmt` on PATH, because it
formats its output before comparing.

Direction is inferred from the struct: `Serialize` + a `Response`/`Update` suffix is
Rust->Dart, `Deserialize` + a `Request` suffix is Dart->Rust, and anything else is a shared
sub-struct. `TxSet` is intentionally one word in snake_case (`extract_signed_txset_request`),
matching the JSON keys and the export names the actors call.
