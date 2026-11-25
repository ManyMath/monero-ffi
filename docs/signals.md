# The signal contract for a host

This page is for whoever writes the other side of the signals: the Dart package here, the
browser extension, or a native host. It covers what the generated types cannot say: the
order things have to happen in, and what the wallet actor refuses to do until they have.

The signals themselves are declared, with their fields documented, in
[`native/monero_wasm/src/signals/mod.rs`](../native/monero_wasm/src/signals/mod.rs). The
Dart classes and the numeric ids are generated from that file; see
[`native/README.md`](../native/README.md). On the web a signal is addressed by name. On
native it is addressed by the numeric id in `monero_wasm::signal_ids`.

## Loading a wallet

The wallet actor holds one wallet at a time. `RestoreWalletDataRequest` loads it: the
seed, the network, the outputs Dart has stored, the chain position and the ring storage.
The answer is `WalletDataRestoredResponse` with the same `request_id`. A host should
still load one wallet at a time because each load mutates the one wallet actor, but the
id lets it ignore a late answer after a timeout instead of assigning it to a later load.

Load the wallet at unlock, and again before every send. Loading the same wallet again is
cheap and loses nothing. Loading another seed, another network or another
`ring_storage.wallet_id` starts a new state, as does a scan batch for another wallet.

`current_height` is the height the wallet has scanned to: where scanning resumes, one
past the last block scanned. It is the value `SyncProgressResponse.current_height`
reports. Outputs unlock for spending by this height and by the blocks scanned since. The
height the node claims (`daemon_height`) is used for progress only and unlocks nothing.

Every `OwnedOutput` has to be stored and handed back whole, `global_index` and
`export_height` included. An output without a `global_index` cannot be spent. Change
that Dart records from `TransactionCreatedResponse.change_outputs` has none; the scan
that later reports the same output (same `key_image`) carries it, and that report
replaces the record.

## Ring storage

Every spend has a ring: the real output among decoys. If an output is ever spent again
with a different ring, anyone can intersect the two and find the real one. So the ring
chosen for each output is kept, and the core refuses to ask a node for decoys, hand back
a transaction or relay one unless a changed ring database has been stored first.

Storage belongs to the host. The wallet actor seals the ring database and the host
writes the blob. The host never holds the rings in the clear.

| Signal | Direction | Fields |
| --- | --- | --- |
| `RestoreWalletDataRequest` | host to Rust | `request_id`, wallet data and optional `ring_storage` |
| `RingStorage` in `RestoreWalletDataRequest.ring_storage` | host to Rust | `wallet_id`, `key_hex`, `salt_hex`, `encrypted_data` (optional) |
| `StoreRingDatabaseUpdate` | Rust to host | `request_id`, `wallet_id`, `encrypted_data` |
| `RingDatabaseStoredRequest` | host to Rust | `request_id`, `success`, `error` (optional) |
| `WalletDataRestoredResponse` | Rust to host | `request_id`, `success`, `error`, `error_code`, `error_hint`, `error_transient` |
| `DeriveEncryptionKeyRequest` | host to Rust | `request_id`, `password`, `for_encrypted_data` (optional) |

A blob opens only with the key it was sealed under, and the key's salt is part of the
blob. A key derived without `for_encrypted_data` gets a new salt every time, so it does
not open a blob from an earlier session. That is what `for_encrypted_data` is for.

### At unlock

1. Read the wallet's rings blob from storage. Call it B. It is absent only for a wallet
   that has never stored rings.
2. Send `DeriveEncryptionKeyRequest` with the password, and with `for_encrypted_data: B`
   if there is a B. The answer is the key that opens B, derived with B's own salt, and
   it is a success only if the key does open B. A failure (code 1104) means a wrong
   password or a damaged blob: do not send from the wallet, and do not delete B.
3. Keep that `key_hex` and `salt_hex` as the wallet's ring key for the session. It is
   separate from any key derived later for saving wallet data.
4. Send `RestoreWalletDataRequest` with a unique `request_id` and `ring_storage: {
   wallet_id, key_hex, salt_hex, encrypted_data: B }`, then wait for the
   `WalletDataRestoredResponse` carrying that id.
5. Every later load passes the same ring key and the current B.

### On a store request

`StoreRingDatabaseUpdate` can arrive at any time: during a build, a relay, a scan or a
load.

1. Write `encrypted_data` under the rings key of `wallet_id`, atomically, replacing what
   is there. Use `wallet_id` from the request, not the wallet on screen.
2. Remember it as the current B for that wallet.
3. Answer `RingDatabaseStoredRequest` with the same `request_id`: `success: true` once
   the write is durable, or `success: false` and an `error`.

Answer every request. Do not wait for any answer from the wallet actor before
answering: the build that asked holds the wallet state, and the actor cannot answer
anything else until the store is answered. A request not answered within 30 seconds
fails, and the build or relay with it.

### What a load does with the blob

- No blob: nothing is stored yet. A wallet not yet held starts with an empty ring
  database. A wallet already held keeps its rings and stores them.
- A blob that opens with the key given is merged into the rings held. It never replaces
  them. If the rings held are then more than the blob had (an older blob was handed
  back, or something replaced the newest one), they are stored again before the load is
  answered.
- A blob that does not open, but that this process itself sealed or loaded for the
  wallet, means the key has changed. The rings are stored again under the new key. The
  previous key stays in use until that write is confirmed.
- Any other blob that does not open, an unusable key, or stored rings that disagree with
  the rings held: the wallet is left with no rings and no ring storage, and nothing can
  be sent from it until a load succeeds.

`WalletDataRestoredResponse` is sent after any store request the load caused has been
answered. A success means B is the rings held, under the key given.

| Failure | `error_code` | `error_transient` | Meaning |
| --- | --- | --- | --- |
| The blob did not open, the key is unusable, or the rings conflict | 1105 | false | Nothing can be sent until a load succeeds. The hint says which. |
| The rings could not be stored again | 1105 | true | Keep the previous key. The next load, build or relay tries again, and nothing is sent until it works. |

A wallet loaded without `ring_storage` can be scanned and shown but not sent from.

### Changing the password

1. Derive a key with the new password, without `for_encrypted_data`.
2. Load the wallet with the new key and the current B. A `StoreRingDatabaseUpdate`
   arrives with the rings under the new key; store and answer it as always.
3. Wait for `WalletDataRestoredResponse`. On success, keep the new ring key and save the
   wallet data under the new password. On failure, keep the old password and key.

Do it in this order. If the wallet data moves to the new password and the rings do not,
nothing opens the rings blob at the next unlock.

### Deleting and renaming a wallet

- Delete: remove the rings blob together with the wallet's data.
- Rename: copy the rings blob to the new wallet's rings key before removing the old
  one, and keep the ring key. Then load the wallet with the new `wallet_id`. Do not
  rename while a build or relay is in flight: its store request still names the old id.

## Sending

`CreateTransactionRequest`, `SweepAllRequest` and `CreateUnsignedTransactionRequest`
build from the wallet that is loaded.

- All inputs of a transaction come from one account, and change returns to it.
  `source_account` names it. Without it, it is the account of `selected_outputs`, or
  account 0. A selection across accounts is refused.
- With `selected_outputs`, exactly those outputs are spent. Without, the inputs are
  chosen as wallet2 chooses them, at the fee the node quotes. Outputs not worth their
  own fee are left out. A payment that needs more inputs than one transaction holds is
  an error.
- `subtract_fee` with one recipient sends everything the account or the selection
  holds and ignores the amount given.
- A sweep without `selected_outputs` takes every unlocked output of the account that is
  worth its fee, from all its subaddresses, or from those in `subaddress_indices`.
  Sweeping several subaddresses together links them on chain. A sweep too large for one
  transaction is refused.
- `TransactionCreatedResponse.spent_output_hashes` lists the inputs the transaction ends
  up with, which can be more than a first choice would have been.

Relay a transaction built here with `BroadcastTransactionRequest`. The relay records the
rings the transaction carries, refuses a ring that differs from the recorded one, and
stores before it sends.

`SyncProgressResponse` can report a scan as synced before the wallet actor has gone
through the last batch. The spends of that batch (`SpentStatusUpdatedResponse`) can
arrive after it. A request the actor answers in turn, such as
`GetPendingStateRequest`, marks the point where they have all arrived.

## Offline signing

The signer is the trusted half of a cold setup. The unsigned transaction comes from the
online half, which the signer does not trust.

1. `PreviewUnsignedTransactionRequest` answers with
   `UnsignedTransactionPreviewedResponse`: every transaction in the container with its
   destinations, input total, fee and wallet debit, the totals, and `review`, an opaque
   record of that review.
2. Show all of it to the user. `is_ours` on a change destination that is false is the
   redirection the signer exists to catch.
3. `SignUnsignedTransactionRequest` takes `review` back unchanged, with `max_total_fee`
   and `max_wallet_debit`: the user's limits, from what they confirmed or from a wallet
   policy, never from the unsigned transaction's own claims. The signer previews the
   bytes again and refuses unless that gives the same review and the totals are within
   the limits.

Back on the online wallet, relay the signer's answer with
`BroadcastSignedOfflineTransactionRequest`: the `unsigned_tx_hex` this wallet built (its
own copy, not one that came back from the signer), the one entry of
`TransactionSignedOfflineResponse.transactions`, and the wallet's view key and public
spend key. The transaction is checked against the request before anything is sent: it
must spend the request's inputs with the request's rings, pay its destinations their
amounts, return the change to this wallet and pay the fee the request allows. Anything
else is refused with code 1203 and is never reported as worth retrying.

A wallet2 signed txset has no request in this crate's format to be checked against. Its
transactions are extracted with `ExtractSignedTxSetRequest` and relayed with
`BroadcastTransactionRequest`.

## Seeds

`GenerateSeedRequest.seed_type` is `classic` (25 words), `polyseed` (16 words) or
`bip39` (12 words). Every request that takes a seed takes any of the three, and
view-only keys as `viewonly:<view key hex>:<public spend key hex>`.

A Polyseed is imported in any of the ten languages the format defines, and carries a
birthday. `GetSeedBirthdayRequest` answers with it. A valid seed of another kind answers
success with no birthday. A seed that cannot be imported answers failure, like every
other request that takes it.

| `error_code` | Meaning |
| --- | --- |
| 3000 | Wrong number of words |
| 3001 | Bad checksum |
| 3002 | Words from no known language |
| 3003 | Invalid seed |
| 3006 | A Polyseed protected with a password. It has to be decrypted in the wallet that made it, or with another Polyseed tool, before it is imported. The seed offset passphrase does not decrypt it. |
| 3007 | A Polyseed that is valid in more than one language, each a different wallet. The language cannot be guessed. |

## Other error codes

Every failure carries `error`, `error_code`, `error_hint` and `error_transient`.

| `error_code` | Meaning |
| --- | --- |
| 1000 - 1004 | An empty field, or an invalid network, address or node URL |
| 1101, 1102 | No outputs to spend; insufficient funds |
| 1103, 1104 | Encryption failed; decryption failed (wrong password or damaged data) |
| 1105 | The ring database is not loaded or could not be stored |
| 1200 | The transaction could not be built |
| 1202 | Double spend |
| 1203 | An offline-signed transaction is not what was asked for |
| 2000, 2008 | The node could not be reached; mainnet over plain HTTP was refused |
| 3005 | An invalid key |
| 9000, 9001 | Internal; serialization |

## Signals nobody asked for

These arrive without a request, as the scan or the relay finds something.

- `ReorgDetectedResponse`: the chain was reorganised under the wallet.
- `DoubleSpendDetectedResponse`: a key image was seen spent twice.
- `RingConflictDetectedResponse`: the chain shows a ring for one of the wallet's own
  spends that differs from the recorded one. Each `RingConflict` has the `key_image`,
  the `recorded_ring` the wallet keeps and the `seen_ring`, as global output indexes.
  It means the output was spent with a ring this wallet did not choose: by another copy
  of the wallet that does not share its rings, or in blocks a node made up.
- `TransactionStatusUpdate`, `BalanceResponse`, `SpentStatusUpdatedResponse`: the
  wallet's view of its own transactions and outputs moved.
- `StoreRingDatabaseUpdate`: see ring storage above. This one must be answered.
