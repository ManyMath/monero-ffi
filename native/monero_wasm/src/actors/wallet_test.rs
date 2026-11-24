#![cfg(test)]

use super::*;
use crate::actors::wallet::{RestoreOutputs, hydration_seq, restored_response};
use crate::messages::*;
use messages::prelude::*;
use zeroize::Zeroizing;

const BIP39_SEED: &str =
    "color ranch color remove subway public water embrace before begin liberty fault";

#[test]
fn a_wallet_load_answer_echoes_the_request_id() {
    let response = restored_response("load-17".to_string(), Ok(()));
    assert_eq!(response.request_id, "load-17");
    assert!(response.success);
}

fn make_test_output(
    tx_hash: &str,
    output_index: u64,
    amount: u64,
    block_height: u64,
) -> monero_rust::WalletOutput {
    monero_rust::WalletOutput {
        tx_hash: tx_hash.to_string(),
        output_index,
        amount,
        key: format!("key_{}", tx_hash),
        key_offset: format!("offset_{}", tx_hash),
        commitment_mask: format!("mask_{}", tx_hash),
        subaddress_index: None,
        payment_id: None,
        received_output_bytes: String::new(),
        global_index: None,
        ring: None,
        block_height,
        spent: false,
        spent_height: None,
        key_image: format!("ki_{}", tx_hash),
        is_coinbase: false,
        frozen: false,
        export_height: None,
    }
}

/// A block id that spells out `label`, so a failing assertion still names the block.
fn block_id(label: &str) -> monero_rust::BlockId {
    let mut id = [0u8; 32];
    id[..label.len()].copy_from_slice(label.as_bytes());
    id
}

fn block_id_hex(label: &str) -> String {
    hex::encode(block_id(label))
}

#[tokio::test]
async fn test_wallet_actor_can_be_created() {
    let ctx = Context::new();
    let addr = ctx.address();
    let _wallet = WalletActor::new(addr);
}

#[tokio::test]
async fn test_store_outputs_message() {
    let ctx = Context::new();
    let addr = ctx.address();
    let mut wallet = WalletActor::new(addr.clone());

    let msg = StoreOutputs {
        seed: "test seed".to_string(),
        network: "stagenet".to_string(),
        outputs: vec![make_test_output("test_hash", 0, 1_000_000_000_000, 1000)],
        daemon_height: 1100,
        block_hashes: vec![(1000, block_id("hash_1000"))],
        spent_rings: Vec::new(),
        hydration_seq: 0,
    };

    let test_ctx = Context::new();
    wallet.notify(msg, &test_ctx).await;
}

#[tokio::test]
async fn test_update_scan_state_message() {
    let ctx = Context::new();
    let addr = ctx.address();
    let mut wallet = WalletActor::new(addr.clone());

    let msg = UpdateScanState {
        is_scanning: true,
        current_height: 1050,
        target_height: 1100,
        node_url: "http://localhost:38081".to_string(),
        seed: "test seed".to_string().into(),
        passphrase: String::new().into(),
        network: "stagenet".to_string(),
        account_lookahead: 50,
        subaddress_lookahead: 0,
        accounts_to_scan: None,
    };

    let test_ctx = Context::new();
    wallet.notify(msg, &test_ctx).await;
}

#[tokio::test]
async fn test_stop_scan_message() {
    let ctx = Context::new();
    let addr = ctx.address();
    let mut wallet = WalletActor::new(addr.clone());

    let start_msg = UpdateScanState {
        is_scanning: true,
        current_height: 1000,
        target_height: 1100,
        node_url: "http://localhost:38081".to_string(),
        seed: "test seed".to_string().into(),
        passphrase: String::new().into(),
        network: "stagenet".to_string(),
        account_lookahead: 50,
        subaddress_lookahead: 0,
        accounts_to_scan: None,
    };

    let test_ctx = Context::new();
    wallet.notify(start_msg, &test_ctx).await;
    wallet.notify(StopScan, &test_ctx).await;
}

#[tokio::test]
async fn test_multiple_output_batches() {
    let ctx = Context::new();
    let addr = ctx.address();
    let mut wallet = WalletActor::new(addr.clone());
    let test_ctx = Context::new();

    wallet
        .notify(
            StoreOutputs {
                seed: "test seed".to_string(),
                network: "stagenet".to_string(),
                outputs: vec![make_test_output("hash1", 0, 1_000_000_000_000, 1000)],
                daemon_height: 1100,
                block_hashes: vec![(1000, block_id("bh_1000"))],
                spent_rings: Vec::new(),
                hydration_seq: 0,
            },
            &test_ctx,
        )
        .await;

    wallet
        .notify(
            StoreOutputs {
                seed: "test seed".to_string(),
                network: "stagenet".to_string(),
                outputs: vec![make_test_output("hash2", 1, 2_000_000_000_000, 1050)],
                daemon_height: 1100,
                block_hashes: vec![(1050, block_id("bh_1050"))],
                spent_rings: Vec::new(),
                hydration_seq: 0,
            },
            &test_ctx,
        )
        .await;
}

#[tokio::test]
async fn test_scan_state_transitions() {
    let ctx = Context::new();
    let addr = ctx.address();
    let mut wallet = WalletActor::new(addr.clone());
    let test_ctx = Context::new();

    for height in [1000u64, 1050, 1100] {
        wallet
            .notify(
                UpdateScanState {
                    is_scanning: true,
                    current_height: height,
                    target_height: 1100,
                    node_url: "http://localhost:38081".to_string(),
                    seed: "test seed".to_string().into(),
                    passphrase: String::new().into(),
                    network: "stagenet".to_string(),
                    account_lookahead: 50,
                    subaddress_lookahead: 0,
                    accounts_to_scan: None,
                },
                &test_ctx,
            )
            .await;
    }

    wallet.notify(StopScan, &test_ctx).await;
}

// ---------------------------------------------------------------------------
// BIP39 actor-level tests
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_store_outputs_with_bip39_seed() {
    let ctx = Context::new();
    let addr = ctx.address();
    let mut wallet = WalletActor::new(addr.clone());
    let test_ctx = Context::new();

    wallet
        .notify(
            StoreOutputs {
                seed: BIP39_SEED.to_string(),
                network: "mainnet".to_string(),
                outputs: vec![make_test_output("bip39_tx", 0, 500_000_000_000, 3_100_000)],
                daemon_height: 3_200_000,
                block_hashes: vec![(3_100_000, block_id("bh_3100000"))],
                spent_rings: Vec::new(),
                hydration_seq: 0,
            },
            &test_ctx,
        )
        .await;
}

#[tokio::test]
async fn test_update_scan_state_with_bip39_seed() {
    let ctx = Context::new();
    let addr = ctx.address();
    let mut wallet = WalletActor::new(addr.clone());
    let test_ctx = Context::new();

    wallet
        .notify(
            UpdateScanState {
                is_scanning: true,
                current_height: 3_000_000,
                target_height: 3_200_000,
                node_url: "http://localhost:18081".to_string(),
                seed: BIP39_SEED.to_string().into(),
                passphrase: String::new().into(),
                network: "mainnet".to_string(),
                account_lookahead: 50,
                subaddress_lookahead: 0,
                accounts_to_scan: None,
            },
            &test_ctx,
        )
        .await;

    wallet.notify(StopScan, &test_ctx).await;
}

#[tokio::test]
async fn test_full_scan_lifecycle_with_bip39_seed() {
    let ctx = Context::new();
    let addr = ctx.address();
    let mut wallet = WalletActor::new(addr.clone());
    let test_ctx = Context::new();

    // Start scan with BIP39 seed
    wallet
        .notify(
            UpdateScanState {
                is_scanning: true,
                current_height: 3_000_000,
                target_height: 3_200_000,
                node_url: "http://localhost:18081".to_string(),
                seed: BIP39_SEED.to_string().into(),
                passphrase: String::new().into(),
                network: "mainnet".to_string(),
                account_lookahead: 50,
                subaddress_lookahead: 0,
                accounts_to_scan: None,
            },
            &test_ctx,
        )
        .await;

    // Receive outputs
    wallet
        .notify(
            StoreOutputs {
                seed: BIP39_SEED.to_string(),
                network: "mainnet".to_string(),
                outputs: vec![
                    make_test_output("bip39_tx_1", 0, 1_000_000_000_000, 3_050_000),
                    make_test_output("bip39_tx_2", 0, 2_500_000_000_000, 3_100_000),
                ],
                daemon_height: 3_200_000,
                block_hashes: vec![
                    (3_050_000, block_id("bh_3050000")),
                    (3_100_000, block_id("bh_3100000")),
                ],
                spent_rings: Vec::new(),
                hydration_seq: 0,
            },
            &test_ctx,
        )
        .await;

    // Update progress
    wallet
        .notify(
            UpdateScanState {
                is_scanning: true,
                current_height: 3_200_000,
                target_height: 3_200_000,
                node_url: "http://localhost:18081".to_string(),
                seed: BIP39_SEED.to_string().into(),
                passphrase: String::new().into(),
                network: "mainnet".to_string(),
                account_lookahead: 50,
                subaddress_lookahead: 0,
                accounts_to_scan: None,
            },
            &test_ctx,
        )
        .await;

    // Stop
    wallet.notify(StopScan, &test_ctx).await;
}

// ---------------------------------------------------------------------------
// A scan belongs to the wallet it was scanned for
// ---------------------------------------------------------------------------
//
// The actor holds one wallet at a time, and a scan runs in a task that outlives the
// request that started it. Loading or switching a wallet - which the UI allows while a
// scan is running, and which the send path does before every transaction - replaces that
// state underneath the running scan. Nothing in a finished batch said which wallet it was
// scanned for, so it was applied to whichever wallet happened to be loaded when it
// arrived.

const OTHER_SEED: &str = "hemlock jubilee eden hacksaw boil superior inroads epoxy exhale orders cavernous \
     second brunt saved richly lower upgrade hitched launching deepest mostly playful \
     layout lower eden";

fn restore(seed: &str, outputs: Vec<monero_rust::WalletOutput>) -> RestoreOutputs {
    RestoreOutputs {
        request_id: "test-load".to_string(),
        seed: seed.to_string(),
        network: "stagenet".to_string(),
        outputs,
        daemon_height: 2000,
        current_height: 1500,
        block_hashes_json: None,
        pending_state_json: None,
        ring_storage: None,
    }
}

fn store(seed: &str, outputs: Vec<monero_rust::WalletOutput>, hydration_seq: u64) -> StoreOutputs {
    StoreOutputs {
        seed: seed.to_string(),
        network: "stagenet".to_string(),
        outputs,
        daemon_height: 9_000,
        block_hashes: vec![(8_000, block_id("bh_8000"))],
        spent_rings: Vec::new(),
        hydration_seq,
    }
}

/// The batch that finishes after another wallet was loaded must not be credited to it.
#[tokio::test]
async fn a_batch_from_the_previous_wallet_is_not_applied_to_the_one_just_loaded() {
    let ctx = Context::new();
    let mut wallet = WalletActor::new(ctx.address());
    let test_ctx = Context::new();

    // Wallet A is loaded and a scan starts for it.
    wallet
        .notify(
            restore(BIP39_SEED, vec![make_test_output("a_out", 0, 1_000, 100)]),
            &test_ctx,
        )
        .await;
    let scan_seq = hydration_seq();

    // The user switches to wallet B before that scan's batch comes back.
    wallet
        .notify(
            restore(OTHER_SEED, vec![make_test_output("b_out", 0, 2_000, 200)]),
            &test_ctx,
        )
        .await;

    // A's batch arrives.
    wallet
        .notify(
            store(
                BIP39_SEED,
                vec![make_test_output("a_late", 0, 7_000, 900)],
                scan_seq,
            ),
            &test_ctx,
        )
        .await;

    let data = wallet.handle(GetWalletData, &test_ctx).await;
    let hashes: Vec<&str> = data.outputs.iter().map(|o| o.tx_hash.as_str()).collect();
    assert_eq!(
        hashes,
        vec!["b_out"],
        "wallet B must hold only its own outputs"
    );
    assert_eq!(
        wallet.seed_for_test(),
        Some(OTHER_SEED),
        "a stale batch must not put the other wallet's seed back on the actor"
    );
    assert_eq!(
        wallet.daemon_height_for_test().await,
        2000,
        "wallet B must not be moved to the chain position of another wallet's scan"
    );
}

/// The negative control. A guard on this path that rejected everything would leave
/// every wallet permanently empty, which is worse than the bug - and would still pass the
/// test above.
#[tokio::test]
async fn a_batch_for_the_wallet_still_loaded_is_applied() {
    let ctx = Context::new();
    let mut wallet = WalletActor::new(ctx.address());
    let test_ctx = Context::new();

    wallet
        .notify(
            restore(BIP39_SEED, vec![make_test_output("a_out", 0, 1_000, 100)]),
            &test_ctx,
        )
        .await;
    let scan_seq = hydration_seq();

    wallet
        .notify(
            store(
                BIP39_SEED,
                vec![make_test_output("a_late", 0, 7_000, 900)],
                scan_seq,
            ),
            &test_ctx,
        )
        .await;

    let data = wallet.handle(GetWalletData, &test_ctx).await;
    let mut hashes: Vec<&str> = data.outputs.iter().map(|o| o.tx_hash.as_str()).collect();
    hashes.sort();
    assert_eq!(hashes, vec!["a_late", "a_out"]);
}

/// The send path re-hydrates the actor with the wallet it is already scanning before every
/// transaction. That must not cancel the scan's own results - it is why this guard is a
/// separate counter from the one that cancels a scan, rather than a `bump_generation()`
/// in the restore handler.
#[tokio::test]
async fn re_hydrating_the_same_wallet_mid_scan_does_not_discard_its_batches() {
    let ctx = Context::new();
    let mut wallet = WalletActor::new(ctx.address());
    let test_ctx = Context::new();

    wallet
        .notify(
            restore(BIP39_SEED, vec![make_test_output("a_out", 0, 1_000, 100)]),
            &test_ctx,
        )
        .await;
    let scan_seq = hydration_seq();

    // A scan started, then the send path re-hydrated the *same* wallet, then the batch
    // came back. Its outputs are this wallet's and belong in it.
    wallet
        .notify(
            restore(BIP39_SEED, vec![make_test_output("a_out", 0, 1_000, 100)]),
            &test_ctx,
        )
        .await;
    wallet
        .notify(
            store(
                BIP39_SEED,
                vec![make_test_output("a_late", 0, 7_000, 900)],
                scan_seq,
            ),
            &test_ctx,
        )
        .await;

    let data = wallet.handle(GetWalletData, &test_ctx).await;
    let hashes: Vec<&str> = data.outputs.iter().map(|o| o.tx_hash.as_str()).collect();
    assert!(
        hashes.contains(&"a_late"),
        "the wallet's own scan results were dropped: {hashes:?}"
    );
}

// ---------------------------------------------------------------------------
// The reorg path is the other half of the same batch
// ---------------------------------------------------------------------------
//
// When a batch comes back the scan task takes one of two exits: `StoreOutputs`, or -
// if its block hashes disagree with what the wallet has recorded - `HandleReorg`. Only
// the first was bound to the wallet the scan was started for. `HandleReorg` writes to
// `core_state` directly (a rollback, then this batch's outputs, hashes and key images),
// so the guard above never covered it. Its rollback *removes* outputs, so applying
// another wallet's reorg does not just credit the wrong wallet: it deletes from it.

/// The wallet's stored chain: block 8000 with the id the orphaned chain gave it.
fn b_chain_json() -> String {
    format!(
        r#"{{"hashes":{{"8000":"{}"}},"genesis_hash":null}}"#,
        block_id_hex("old_hash_8000")
    )
}

fn restore_at_height(
    seed: &str,
    outputs: Vec<monero_rust::WalletOutput>,
    current_height: u64,
) -> RestoreOutputs {
    RestoreOutputs {
        request_id: "test-load".to_string(),
        seed: seed.to_string(),
        network: "stagenet".to_string(),
        outputs,
        daemon_height: 8_100,
        current_height,
        block_hashes_json: Some(b_chain_json()),
        pending_state_json: None,
        ring_storage: None,
    }
}

/// A batch whose block 8000 does not hash to what the wallet recorded there: a reorg.
fn reorg_batch(output_tx_hash: &str) -> Vec<monero_rust::BlockScanResult> {
    vec![monero_rust::BlockScanResult {
        block_height: 8_000,
        block_hash: block_id_hex("new_hash_8000"),
        previous_block_hash: String::new(),
        block_timestamp: 1_700_000_000,
        tx_count: 1,
        outputs: vec![make_test_output(output_tx_hash, 0, 7_000, 8_000)],
        daemon_height: 8_100,
        spent_key_images: Vec::new(),
        spent_key_image_tx_hashes: Vec::new(),
        spent_key_image_rings: Vec::new(),
    }]
}

fn handle_reorg(
    seed: &str,
    batch_results: Vec<monero_rust::BlockScanResult>,
    hydration_seq: u64,
) -> HandleReorg {
    HandleReorg {
        batch_results,
        accounts_to_scan: None,
        target_height: 8_100,
        batch_start_height: 8_000,
        node_url: "http://127.0.0.1:1".to_string(),
        seed: Zeroizing::new(seed.to_string()),
        passphrase: Zeroizing::new(String::new()),
        network: "stagenet".to_string(),
        account_lookahead: 0,
        subaddress_lookahead: 0,
        hydration_seq,
    }
}

/// A reorg found by the previous wallet's scan must not roll back the one just loaded.
#[tokio::test]
async fn a_reorg_from_the_previous_wallet_is_not_applied_to_the_one_just_loaded() {
    let ctx = Context::new();
    let mut wallet = WalletActor::new(ctx.address());
    let test_ctx = Context::new();

    // Wallet A is loaded and a scan starts for it.
    wallet
        .notify(
            restore_at_height(
                BIP39_SEED,
                vec![make_test_output("a_out", 0, 1_000, 100)],
                8_010,
            ),
            &test_ctx,
        )
        .await;
    let scan_seq = hydration_seq();

    // The user switches to wallet B before that scan's batch comes back. B holds an
    // output above the fork height, and its own record of what block 8000 hashes to.
    wallet
        .notify(
            restore_at_height(
                OTHER_SEED,
                vec![make_test_output("b_out", 0, 2_000, 8_005)],
                8_010,
            ),
            &test_ctx,
        )
        .await;

    // A's batch comes back carrying a reorg.
    wallet
        .notify(
            handle_reorg(BIP39_SEED, reorg_batch("a_late"), scan_seq),
            &test_ctx,
        )
        .await;

    let data = wallet.handle(GetWalletData, &test_ctx).await;
    let hashes: Vec<&str> = data.outputs.iter().map(|o| o.tx_hash.as_str()).collect();
    assert!(
        hashes.contains(&"b_out"),
        "wallet B's own output was deleted by another wallet's reorg: {hashes:?}"
    );
    assert!(
        !hashes.contains(&"a_late"),
        "wallet B was credited with the other wallet's outputs: {hashes:?}"
    );
    assert_eq!(
        wallet.current_height_for_test().await,
        8_010,
        "wallet B was rewound to a fork point it never saw"
    );
    assert_eq!(
        wallet.block_hash_for_test(8_000).await.as_deref(),
        Some(block_id_hex("old_hash_8000").as_str()),
        "wallet B's chain record was overwritten from another wallet's batch"
    );
}

/// The negative control, and it carries as much weight as the test above: a guard that
/// rejected every reorg would leave a wallet permanently on an orphaned chain, crediting
/// it with outputs that no longer exist. The reorg the loaded wallet's *own* scan found
/// must still be applied in full.
#[tokio::test]
async fn a_reorg_for_the_wallet_still_loaded_is_applied() {
    let ctx = Context::new();
    let mut wallet = WalletActor::new(ctx.address());
    let test_ctx = Context::new();

    wallet
        .notify(
            restore_at_height(
                BIP39_SEED,
                vec![
                    make_test_output("kept_below_fork", 0, 1_000, 7_900),
                    make_test_output("orphaned", 0, 2_000, 8_005),
                ],
                8_010,
            ),
            &test_ctx,
        )
        .await;
    let scan_seq = hydration_seq();

    wallet
        .notify(
            handle_reorg(BIP39_SEED, reorg_batch("on_new_chain"), scan_seq),
            &test_ctx,
        )
        .await;

    let data = wallet.handle(GetWalletData, &test_ctx).await;
    let mut hashes: Vec<&str> = data.outputs.iter().map(|o| o.tx_hash.as_str()).collect();
    hashes.sort();
    assert_eq!(
        hashes,
        vec!["kept_below_fork", "on_new_chain"],
        "the loaded wallet's own reorg must drop the orphaned output and take the new chain's"
    );
    assert_eq!(
        wallet.block_hash_for_test(8_000).await.as_deref(),
        Some(block_id_hex("new_hash_8000").as_str()),
        "the new chain's block hash must replace the orphaned one"
    );
}

/// The second control, for the same reason `re_hydrating_the_same_wallet_mid_scan_does_not
/// _discard_its_batches` exists: the send path re-hydrates the actor with the wallet it is
/// already scanning before every transaction, and that must not turn its own reorg stale.
#[tokio::test]
async fn re_hydrating_the_same_wallet_mid_scan_does_not_discard_its_reorg() {
    let ctx = Context::new();
    let mut wallet = WalletActor::new(ctx.address());
    let test_ctx = Context::new();

    wallet
        .notify(
            restore_at_height(
                BIP39_SEED,
                vec![make_test_output("orphaned", 0, 2_000, 8_005)],
                8_010,
            ),
            &test_ctx,
        )
        .await;
    let scan_seq = hydration_seq();

    wallet
        .notify(
            restore_at_height(
                BIP39_SEED,
                vec![make_test_output("orphaned", 0, 2_000, 8_005)],
                8_010,
            ),
            &test_ctx,
        )
        .await;
    wallet
        .notify(
            handle_reorg(BIP39_SEED, reorg_batch("on_new_chain"), scan_seq),
            &test_ctx,
        )
        .await;

    let data = wallet.handle(GetWalletData, &test_ctx).await;
    let hashes: Vec<&str> = data.outputs.iter().map(|o| o.tx_hash.as_str()).collect();
    assert!(
        hashes.contains(&"on_new_chain"),
        "the wallet's own reorg was dropped: {hashes:?}"
    );
}

// ---------------------------------------------------------------------------
// The ring database stays with its wallet, and is stored before it is relied on
// ---------------------------------------------------------------------------
//
// The core will not build or relay unless a changed ring database has been stored, and
// storage is on the Dart side: the actor asks with `StoreRingDatabaseUpdate` and waits
// for the answer. These tests stand in for Dart by taking the requests off the outbox.

use crate::signals::{RingStorage, StoreRingDatabaseUpdate};
use monero_rust::native::{DecoySelection, InputRing};

fn ring(offsets: &[u64]) -> DecoySelection {
    DecoySelection {
        real_index: 0,
        offsets: offsets.to_vec(),
        ring: Vec::new(),
    }
}

/// The ring key most of these wallets are loaded with, and another one.
const KEY: (&str, &str) = (
    "1111111111111111111111111111111111111111111111111111111111111111",
    "22222222222222222222222222222222",
);
const OTHER_KEY: (&str, &str) = (
    "3333333333333333333333333333333333333333333333333333333333333333",
    "44444444444444444444444444444444",
);

/// The ring storage of `wallet_id` under `key`, as the persister keeps it.
fn ring_store(wallet_id: &str, key: (&str, &str)) -> crate::ring_storage::SignalRingPersister {
    crate::ring_storage::SignalRingPersister::new(
        wallet_id,
        key.0,
        key.1,
        crate::ring_storage::dart_outbox(),
    )
    .expect("a ring store")
}

/// A ring database sealed under `key`, as Dart would hold it.
fn sealed(rings: &monero_rust::RingDatabase, key: (&str, &str)) -> String {
    let key_bytes: [u8; 32] = hex::decode(key.0)
        .expect("hex")
        .try_into()
        .expect("32 bytes");
    let salt: [u8; 16] = hex::decode(key.1)
        .expect("hex")
        .try_into()
        .expect("16 bytes");
    let json = serde_json::to_vec(rings).expect("ring JSON");
    let blob = monero_rust::encrypt_with_key(&json, &key_bytes, &salt).expect("a sealed blob");
    base64::Engine::encode(&base64::engine::general_purpose::STANDARD, blob)
}

fn ring_storage_with(wallet_id: &str, key: (&str, &str), blob: Option<String>) -> RingStorage {
    RingStorage {
        wallet_id: wallet_id.to_string(),
        key_hex: key.0.to_string(),
        salt_hex: key.1.to_string(),
        encrypted_data: blob,
    }
}

fn ring_storage(wallet_id: &str, stored: Option<&monero_rust::RingDatabase>) -> RingStorage {
    ring_storage_with(wallet_id, KEY, stored.map(|rings| sealed(rings, KEY)))
}

fn restore_with_rings(
    seed: &str,
    outputs: Vec<monero_rust::WalletOutput>,
    storage: Option<RingStorage>,
) -> RestoreOutputs {
    RestoreOutputs {
        ring_storage: storage,
        ..restore(seed, outputs)
    }
}

/// A wallet actor whose ring store requests arrive on the returned channel.
fn wallet_with_ring_outbox() -> (
    WalletActor,
    std::sync::mpsc::Receiver<StoreRingDatabaseUpdate>,
) {
    let ctx = Context::new();
    let mut wallet = WalletActor::new(ctx.address());
    let (sender, updates) = std::sync::mpsc::channel();
    let sender = std::sync::Mutex::new(sender);
    wallet.set_ring_outbox_for_test(std::sync::Arc::new(move |update| {
        let _ = sender
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .send(update);
    }));
    (wallet, updates)
}

/// Wait for the next store request, as Dart would receive it.
async fn next_store_request(
    updates: &std::sync::mpsc::Receiver<StoreRingDatabaseUpdate>,
) -> StoreRingDatabaseUpdate {
    for _ in 0..10_000 {
        if let Ok(update) = updates.try_recv() {
            return update;
        }
        tokio::task::yield_now().await;
    }
    panic!("no ring store request was sent");
}

/// What a store request holds, opened with the key the wallet was loaded with.
fn stored_rings(update: &StoreRingDatabaseUpdate) -> monero_rust::RingDatabase {
    ring_store(&update.wallet_id, KEY)
        .open(&update.encrypted_data)
        .expect("the store request opens with the wallet's ring key")
}

/// Record a ring for `output` and store it, answering the store request as Dart would.
/// Returns the blob Dart now holds.
async fn spend_and_store(
    wallet: &WalletActor,
    updates: &std::sync::mpsc::Receiver<StoreRingDatabaseUpdate>,
    output: &monero_rust::WalletOutput,
    offsets: &[u64],
) -> String {
    let state = wallet.shared_state();
    state
        .lock()
        .await
        .record_input_rings(&[InputRing {
            key_image: output.key_image.clone(),
            ring: ring(offsets),
        }])
        .expect("a ring");
    let storing = {
        let state = state.clone();
        tokio::spawn(async move { state.lock().await.store_rings().await })
    };
    let update = next_store_request(updates).await;
    assert!(crate::ring_storage::confirm_stored(
        &update.request_id,
        Ok(())
    ));
    storing.await.expect("store task").expect("stored");
    update.encrypted_data
}

/// Let the tasks a handler spawned run, and say whether a store request was sent.
async fn store_request_after_settling(
    updates: &std::sync::mpsc::Receiver<StoreRingDatabaseUpdate>,
) -> Option<StoreRingDatabaseUpdate> {
    for _ in 0..200 {
        if let Ok(update) = updates.try_recv() {
            return Some(update);
        }
        tokio::task::yield_now().await;
    }
    None
}

/// The rings a wallet stored are in its state again once it is loaded, attached to the
/// outputs they belong to, before anything can be built.
#[tokio::test]
async fn loading_a_wallet_restores_its_stored_rings() {
    let (mut wallet, _updates) = wallet_with_ring_outbox();
    let test_ctx = Context::new();
    let output = make_test_output("spent_before", 0, 1_000, 100);

    let mut earlier = monero_rust::WalletState::new();
    earlier
        .restore_ring_database(monero_rust::RingDatabase::default())
        .expect("an empty database");
    earlier.add_outputs(vec![output.clone()]);
    earlier
        .record_input_rings(&[InputRing {
            key_image: output.key_image.clone(),
            ring: ring(&[5, 2, 9]),
        }])
        .expect("a ring");
    let stored = earlier.ring_database().clone();

    wallet
        .notify(
            restore_with_rings(
                BIP39_SEED,
                vec![output.clone()],
                Some(ring_storage("wallet-a", Some(&stored))),
            ),
            &test_ctx,
        )
        .await;

    let state = wallet.shared_state();
    let state = state.lock().await;
    assert_eq!(state.ring_database(), &stored);
    assert_eq!(state.outputs()[0].ring, Some(ring(&[5, 2, 9])));
    assert!(!state.has_unsaved_rings());
}

/// A changed ring database goes to Dart encrypted, under the id of the wallet it belongs
/// to, and counts as stored only once Dart has said so.
#[tokio::test]
async fn a_new_ring_is_stored_under_its_wallet_before_it_counts_as_saved() {
    let (mut wallet, updates) = wallet_with_ring_outbox();
    let test_ctx = Context::new();
    let output = make_test_output("to_spend", 0, 1_000, 100);
    wallet
        .notify(
            restore_with_rings(
                BIP39_SEED,
                vec![output.clone()],
                Some(ring_storage("wallet-a", None)),
            ),
            &test_ctx,
        )
        .await;

    let state = wallet.shared_state();
    state
        .lock()
        .await
        .record_input_rings(&[InputRing {
            key_image: output.key_image.clone(),
            ring: ring(&[7, 1, 3]),
        }])
        .expect("a ring");

    let persisting = {
        let state = state.clone();
        tokio::spawn(async move { state.lock().await.persist_rings().await })
    };
    let update = next_store_request(&updates).await;
    assert_eq!(update.wallet_id, "wallet-a");
    assert!(!update.encrypted_data.contains(&output.key_image));
    assert_eq!(
        stored_rings(&update).ring(&output.key_image),
        Some(&ring(&[7, 1, 3]))
    );
    assert!(
        !persisting.is_finished(),
        "the rings counted as stored before Dart confirmed the write"
    );

    assert!(crate::ring_storage::confirm_stored(
        &update.request_id,
        Ok(())
    ));
    persisting
        .await
        .expect("persist task")
        .expect("the confirmed write stores the rings");
    assert!(!state.lock().await.has_unsaved_rings());
}

/// If Dart cannot store the rings, they stay unsaved, and the core will not send.
#[tokio::test]
async fn a_failed_write_leaves_the_rings_unsaved() {
    let (mut wallet, updates) = wallet_with_ring_outbox();
    let test_ctx = Context::new();
    let output = make_test_output("to_spend", 0, 1_000, 100);
    wallet
        .notify(
            restore_with_rings(
                BIP39_SEED,
                vec![output.clone()],
                Some(ring_storage("wallet-a", None)),
            ),
            &test_ctx,
        )
        .await;

    let state = wallet.shared_state();
    state
        .lock()
        .await
        .record_input_rings(&[InputRing {
            key_image: output.key_image.clone(),
            ring: ring(&[7, 1, 3]),
        }])
        .expect("a ring");
    let persisting = {
        let state = state.clone();
        tokio::spawn(async move { state.lock().await.persist_rings().await })
    };
    let update = next_store_request(&updates).await;
    crate::ring_storage::confirm_stored(&update.request_id, Err("storage is full".to_string()));

    let error = persisting
        .await
        .expect("persist task")
        .expect_err("a refused write is not a stored ring database");
    assert!(error.contains("storage is full"), "{error}");
    assert!(state.lock().await.has_unsaved_rings());
}

/// A wallet loaded without ring storage can be scanned and shown, but a ring chosen for
/// it has nowhere to go, so the core refuses at the point it would have to be stored.
#[tokio::test]
async fn a_wallet_loaded_without_ring_storage_cannot_store_a_ring() {
    let (mut wallet, _updates) = wallet_with_ring_outbox();
    let test_ctx = Context::new();
    let output = make_test_output("to_spend", 0, 1_000, 100);
    wallet
        .notify(
            restore_with_rings(BIP39_SEED, vec![output.clone()], None),
            &test_ctx,
        )
        .await;

    let state = wallet.shared_state();
    let mut state = state.lock().await;
    state
        .record_input_rings(&[InputRing {
            key_image: output.key_image.clone(),
            ring: ring(&[7, 1, 3]),
        }])
        .expect("a ring");
    let error = state
        .persist_rings()
        .await
        .expect_err("no storage, no stored rings");
    assert!(error.contains("no ring persister"), "{error}");
}

/// Stored rings that cannot be opened are not replaced by an empty database: the wallet is
/// left unable to store rings, and so unable to send, until they load. That goes for a
/// blob that is damaged and for one sealed under a key other than the one given.
#[tokio::test]
async fn stored_rings_that_do_not_open_are_not_overwritten() {
    let output = make_test_output("to_spend", 0, 1_000, 100);
    let mut earlier = monero_rust::WalletState::new();
    earlier
        .restore_ring_database(monero_rust::RingDatabase::default())
        .expect("an empty database");
    earlier.add_outputs(vec![output.clone()]);
    earlier
        .record_input_rings(&[InputRing {
            key_image: output.key_image.clone(),
            ring: ring(&[5, 2, 9]),
        }])
        .expect("a ring");
    let under_another_key = sealed(earlier.ring_database(), OTHER_KEY);
    let mut damaged = sealed(earlier.ring_database(), KEY);
    damaged.replace_range(40..44, "AAAA");

    for blob in [
        under_another_key,
        damaged,
        "{ not a ring database".to_string(),
    ] {
        let (mut wallet, updates) = wallet_with_ring_outbox();
        let test_ctx = Context::new();
        wallet
            .notify(
                restore_with_rings(
                    BIP39_SEED,
                    vec![output.clone()],
                    Some(ring_storage_with("wallet-a", KEY, Some(blob))),
                ),
                &test_ctx,
            )
            .await;

        let state = wallet.shared_state();
        let mut state = state.lock().await;
        assert_eq!(
            state.outputs().len(),
            1,
            "the wallet itself is still loaded"
        );
        assert!(state.ring_database().is_empty());
        state
            .record_input_rings(&[InputRing {
                key_image: output.key_image.clone(),
                ring: ring(&[7, 1, 3]),
            }])
            .expect("a ring");
        assert!(
            state.store_rings().await.is_err(),
            "a build or relay must be refused"
        );
        assert!(
            updates.try_recv().is_err(),
            "nothing may be written over the stored rings"
        );
    }
}

/// A wallet with nothing stored yet is a different matter: it is loaded without a blob,
/// starts from an empty ring database, and can store the first ring chosen for it.
#[tokio::test]
async fn a_wallet_with_nothing_stored_starts_empty_and_can_store() {
    let (mut wallet, updates) = wallet_with_ring_outbox();
    let test_ctx = Context::new();
    let output = make_test_output("to_spend", 0, 1_000, 100);
    wallet
        .notify(
            restore_with_rings(
                BIP39_SEED,
                vec![output.clone()],
                Some(ring_storage("wallet-a", None)),
            ),
            &test_ctx,
        )
        .await;
    assert!(
        store_request_after_settling(&updates).await.is_none(),
        "an empty database is not written"
    );
    assert!(
        wallet
            .shared_state()
            .lock()
            .await
            .ring_database()
            .is_empty()
    );

    let blob = spend_and_store(&wallet, &updates, &output, &[7, 1, 3]).await;
    assert_eq!(
        ring_store("wallet-a", KEY)
            .open(&blob)
            .expect("opens")
            .ring(&output.key_image),
        Some(&ring(&[7, 1, 3]))
    );
}

/// Loading the same wallet again - the send path does it before every transaction - with
/// an older blob than the newest must not lose the rings recorded since. The blob is
/// merged into the rings held, never swapped in for them, and because what Dart handed
/// back is behind, the rings are stored again before the load is answered.
#[tokio::test]
async fn an_older_blob_never_replaces_newer_rings_and_is_stored_over() {
    let (mut wallet, updates) = wallet_with_ring_outbox();
    let test_ctx = Context::new();
    let first = make_test_output("first", 0, 1_000, 100);
    let second = make_test_output("second", 0, 2_000, 101);
    let hydrate = |blob: Option<String>| {
        restore_with_rings(
            BIP39_SEED,
            vec![first.clone(), second.clone()],
            Some(ring_storage_with("wallet-a", KEY, blob)),
        )
    };
    wallet.notify(hydrate(None), &test_ctx).await;
    let older = spend_and_store(&wallet, &updates, &first, &[7, 1, 3]).await;
    let newest = spend_and_store(&wallet, &updates, &second, &[9, 4, 2]).await;
    assert_ne!(older, newest);

    wallet.notify(hydrate(Some(older)), &test_ctx).await;

    let update = store_request_after_settling(&updates)
        .await
        .expect("the rings the older blob lacks are stored again");
    let stored = stored_rings(&update);
    assert_eq!(stored.ring(&first.key_image), Some(&ring(&[7, 1, 3])));
    assert_eq!(stored.ring(&second.key_image), Some(&ring(&[9, 4, 2])));
    crate::ring_storage::confirm_stored(&update.request_id, Ok(()));

    let state = wallet.shared_state();
    let state = state.lock().await;
    assert_eq!(
        state.ring_database().ring(&second.key_image),
        Some(&ring(&[9, 4, 2])),
        "the newer ring was replaced by the older blob"
    );
}

/// The ordinary case: Dart hands back the newest blob. Nothing changes and nothing is
/// written.
#[tokio::test]
async fn handing_back_the_newest_blob_asks_for_no_write() {
    let (mut wallet, updates) = wallet_with_ring_outbox();
    let test_ctx = Context::new();
    let output = make_test_output("to_spend", 0, 1_000, 100);
    let hydrate = |blob: Option<String>| {
        restore_with_rings(
            BIP39_SEED,
            vec![output.clone()],
            Some(ring_storage_with("wallet-a", KEY, blob)),
        )
    };
    wallet.notify(hydrate(None), &test_ctx).await;
    let newest = spend_and_store(&wallet, &updates, &output, &[7, 1, 3]).await;

    for _ in 0..3 {
        wallet
            .notify(hydrate(Some(newest.clone())), &test_ctx)
            .await;
        assert!(store_request_after_settling(&updates).await.is_none());
    }
    let state = wallet.shared_state();
    let mut state = state.lock().await;
    assert_eq!(
        state.ring_database().ring(&output.key_image),
        Some(&ring(&[7, 1, 3]))
    );
    state.store_rings().await.expect("nothing left to store");
    assert!(updates.try_recv().is_err());
}

/// A wallet that holds rings and is told nothing is stored for it does not start over:
/// it keeps its rings and stores them.
#[tokio::test]
async fn a_held_wallet_told_nothing_is_stored_keeps_and_stores_its_rings() {
    let (mut wallet, updates) = wallet_with_ring_outbox();
    let test_ctx = Context::new();
    let output = make_test_output("to_spend", 0, 1_000, 100);
    let hydrate = || {
        restore_with_rings(
            BIP39_SEED,
            vec![output.clone()],
            Some(ring_storage("wallet-a", None)),
        )
    };
    wallet.notify(hydrate(), &test_ctx).await;
    spend_and_store(&wallet, &updates, &output, &[7, 1, 3]).await;

    wallet.notify(hydrate(), &test_ctx).await;

    let update = store_request_after_settling(&updates)
        .await
        .expect("the rings held are stored");
    assert_eq!(
        stored_rings(&update).ring(&output.key_image),
        Some(&ring(&[7, 1, 3]))
    );
    crate::ring_storage::confirm_stored(&update.request_id, Ok(()));
    let state = wallet.shared_state();
    let state = state.lock().await;
    assert_eq!(
        state.ring_database().ring(&output.key_image),
        Some(&ring(&[7, 1, 3]))
    );
}

/// The key can change while the wallet is held, as after a change of password. The blob
/// Dart holds is sealed under the old key and does not open with the new one, but it is
/// a blob this process wrote, so its rings are the ones held: they are stored again
/// under the new key, and nothing is sent until that write is confirmed.
#[tokio::test]
async fn changing_the_key_of_a_held_wallet_stores_its_rings_under_the_new_key() {
    let (mut wallet, updates) = wallet_with_ring_outbox();
    let test_ctx = Context::new();
    let output = make_test_output("to_spend", 0, 1_000, 100);
    let hydrate = |key: (&str, &str), blob: &str| {
        restore_with_rings(
            BIP39_SEED,
            vec![output.clone()],
            Some(ring_storage_with("wallet-a", key, Some(blob.to_string()))),
        )
    };
    wallet
        .notify(
            restore_with_rings(
                BIP39_SEED,
                vec![output.clone()],
                Some(ring_storage("wallet-a", None)),
            ),
            &test_ctx,
        )
        .await;
    let under_old_key = spend_and_store(&wallet, &updates, &output, &[7, 1, 3]).await;

    wallet
        .notify(hydrate(OTHER_KEY, &under_old_key), &test_ctx)
        .await;

    let update = store_request_after_settling(&updates)
        .await
        .expect("the rings are stored again under the new key");
    assert_ne!(update.encrypted_data, under_old_key);
    assert!(
        ring_store("wallet-a", KEY)
            .open(&update.encrypted_data)
            .is_err(),
        "the old key must no longer open what is stored"
    );
    assert_eq!(
        ring_store("wallet-a", OTHER_KEY)
            .open(&update.encrypted_data)
            .expect("the new key opens it")
            .ring(&output.key_image),
        Some(&ring(&[7, 1, 3]))
    );
    assert!(
        wallet.shared_state().try_lock().is_err(),
        "the state is held until the write under the new key is answered, so no build \
         can go on before it"
    );
    crate::ring_storage::confirm_stored(&update.request_id, Ok(()));

    // From here the new blob and the new key are the pair Dart hands back.
    wallet
        .notify(hydrate(OTHER_KEY, &update.encrypted_data), &test_ctx)
        .await;
    assert!(store_request_after_settling(&updates).await.is_none());
    let state = wallet.shared_state();
    let mut state = state.lock().await;
    state.store_rings().await.expect("nothing left to store");
    assert_eq!(
        state.ring_database().ring(&output.key_image),
        Some(&ring(&[7, 1, 3]))
    );
}

/// If the write under the new key fails, the change of key is given up: the rings must
/// not end up sealed under a key Dart did not keep, where the wallet's password would no
/// longer open them. The old key stays in use, and the next ring goes out under it.
#[tokio::test]
async fn a_key_change_whose_write_fails_is_given_up() {
    let (mut wallet, updates) = wallet_with_ring_outbox();
    let test_ctx = Context::new();
    let first = make_test_output("first", 0, 1_000, 100);
    let second = make_test_output("second", 0, 2_000, 101);
    let hydrate = |key: (&str, &str), blob: &str| {
        restore_with_rings(
            BIP39_SEED,
            vec![first.clone(), second.clone()],
            Some(ring_storage_with("wallet-a", key, Some(blob.to_string()))),
        )
    };
    wallet
        .notify(
            restore_with_rings(
                BIP39_SEED,
                vec![first.clone(), second.clone()],
                Some(ring_storage("wallet-a", None)),
            ),
            &test_ctx,
        )
        .await;
    let under_old_key = spend_and_store(&wallet, &updates, &first, &[7, 1, 3]).await;

    wallet
        .notify(hydrate(OTHER_KEY, &under_old_key), &test_ctx)
        .await;
    let refused = store_request_after_settling(&updates)
        .await
        .expect("a write under the new key");
    assert!(
        ring_store("wallet-a", OTHER_KEY)
            .open(&refused.encrypted_data)
            .is_ok()
    );
    crate::ring_storage::confirm_stored(&refused.request_id, Err("storage is full".to_string()));
    for _ in 0..200 {
        tokio::task::yield_now().await;
    }

    // The blob Dart holds is still the one under the old key, and it is current: there
    // is nothing to store, and the next ring is sealed under the old key.
    let state = wallet.shared_state();
    state
        .lock()
        .await
        .store_rings()
        .await
        .expect("nothing to store");
    assert!(updates.try_recv().is_err());
    let next = spend_and_store(&wallet, &updates, &second, &[9, 4, 2]).await;
    let stored = ring_store("wallet-a", KEY)
        .open(&next)
        .expect("the next write is under the old key");
    assert_eq!(stored.ring(&first.key_image), Some(&ring(&[7, 1, 3])));
    assert_eq!(stored.ring(&second.key_image), Some(&ring(&[9, 4, 2])));

    // The refused write may have happened all the same. If Dart hands that blob back
    // with the old key, it is recognised as this wallet's own and stored over.
    wallet
        .notify(hydrate(KEY, &refused.encrypted_data), &test_ctx)
        .await;
    let again = store_request_after_settling(&updates)
        .await
        .expect("the blob under the abandoned key is stored over");
    let stored = stored_rings(&again);
    assert_eq!(stored.ring(&first.key_image), Some(&ring(&[7, 1, 3])));
    assert_eq!(stored.ring(&second.key_image), Some(&ring(&[9, 4, 2])));
    crate::ring_storage::confirm_stored(&again.request_id, Ok(()));
    for _ in 0..200 {
        tokio::task::yield_now().await;
    }
    assert_eq!(
        state.lock().await.ring_database().ring(&second.key_image),
        Some(&ring(&[9, 4, 2]))
    );
}

/// Only its own blob lets a held wallet change key. A blob that does not open and that
/// this process never wrote could hold anything, so it is refused like any other.
#[tokio::test]
async fn an_unknown_blob_that_does_not_open_is_refused_even_for_a_held_wallet() {
    let (mut wallet, updates) = wallet_with_ring_outbox();
    let test_ctx = Context::new();
    let output = make_test_output("to_spend", 0, 1_000, 100);
    wallet
        .notify(
            restore_with_rings(
                BIP39_SEED,
                vec![output.clone()],
                Some(ring_storage("wallet-a", None)),
            ),
            &test_ctx,
        )
        .await;
    spend_and_store(&wallet, &updates, &output, &[7, 1, 3]).await;

    let someone_elses = sealed(&monero_rust::RingDatabase::default(), KEY);
    wallet
        .notify(
            restore_with_rings(
                BIP39_SEED,
                vec![output.clone()],
                Some(ring_storage_with(
                    "wallet-a",
                    OTHER_KEY,
                    Some(someone_elses),
                )),
            ),
            &test_ctx,
        )
        .await;

    assert!(store_request_after_settling(&updates).await.is_none());
    let state = wallet.shared_state();
    let mut state = state.lock().await;
    assert!(state.ring_database().is_empty());
    state
        .record_input_rings(&[InputRing {
            key_image: output.key_image.clone(),
            ring: ring(&[9, 9, 9]),
        }])
        .expect("a ring");
    assert!(state.store_rings().await.is_err());
}

/// Across sessions. The key Dart caches is derived with a new salt each time, so the
/// one from this session does not open a blob written in the last. The key for the blob
/// itself, derived from the password and the blob's own salt, does.
#[tokio::test]
async fn a_blob_from_an_earlier_session_opens_with_the_key_derived_for_it() {
    const PASSWORD: &str = "correct horse battery staple";
    let output = make_test_output("to_spend", 0, 1_000, 100);
    let key_hex = |key: &zeroize::Zeroizing<[u8; 32]>| hex::encode(**key);

    // The first session: nothing stored, a key with a new salt, one spend.
    let (first_key, first_salt) =
        crate::actors::storage::derive_key_for(PASSWORD, None).expect("a key");
    let first_key = (key_hex(&first_key), hex::encode(first_salt));
    let (mut wallet, updates) = wallet_with_ring_outbox();
    let test_ctx = Context::new();
    wallet
        .notify(
            restore_with_rings(
                BIP39_SEED,
                vec![output.clone()],
                Some(ring_storage_with(
                    "wallet-a",
                    (&first_key.0, &first_key.1),
                    None,
                )),
            ),
            &test_ctx,
        )
        .await;
    let blob = spend_and_store(&wallet, &updates, &output, &[7, 1, 3]).await;
    drop(wallet);

    // The next session, a new process. A key with a new salt does not open the blob.
    let (fresh_key, fresh_salt) =
        crate::actors::storage::derive_key_for(PASSWORD, None).expect("a key");
    let (mut wallet, updates) = wallet_with_ring_outbox();
    wallet
        .notify(
            restore_with_rings(
                BIP39_SEED,
                vec![output.clone()],
                Some(ring_storage_with(
                    "wallet-a",
                    (&key_hex(&fresh_key), &hex::encode(fresh_salt)),
                    Some(blob.clone()),
                )),
            ),
            &test_ctx,
        )
        .await;
    assert!(
        wallet
            .shared_state()
            .lock()
            .await
            .ring_database()
            .is_empty(),
        "a key with another salt must not open the blob"
    );
    drop(wallet);

    // The key derived for the blob does, and the wallet goes on where it left off.
    let (blob_key, blob_salt) =
        crate::actors::storage::derive_key_for(PASSWORD, Some(&blob)).expect("the blob's key");
    assert_eq!(hex::encode(blob_salt), first_key.1);
    let (mut wallet, updates_again) = wallet_with_ring_outbox();
    wallet
        .notify(
            restore_with_rings(
                BIP39_SEED,
                vec![output.clone()],
                Some(ring_storage_with(
                    "wallet-a",
                    (&key_hex(&blob_key), &hex::encode(blob_salt)),
                    Some(blob),
                )),
            ),
            &test_ctx,
        )
        .await;
    assert!(store_request_after_settling(&updates_again).await.is_none());
    let state = wallet.shared_state();
    let state = state.lock().await;
    assert_eq!(
        state.ring_database().ring(&output.key_image),
        Some(&ring(&[7, 1, 3]))
    );
    assert_eq!(state.outputs()[0].ring, Some(ring(&[7, 1, 3])));
    drop(updates);
}

/// A stored ring that differs from the one held for the same output is a conflict the
/// core refuses to settle by picking one. The wallet is then left unable to send.
#[tokio::test]
async fn stored_rings_that_conflict_with_the_held_ones_block_sending() {
    let (mut wallet, updates) = wallet_with_ring_outbox();
    let test_ctx = Context::new();
    let output = make_test_output("to_spend", 0, 1_000, 100);
    wallet
        .notify(
            restore_with_rings(
                BIP39_SEED,
                vec![output.clone()],
                Some(ring_storage("wallet-a", None)),
            ),
            &test_ctx,
        )
        .await;
    wallet
        .shared_state()
        .lock()
        .await
        .record_input_rings(&[InputRing {
            key_image: output.key_image.clone(),
            ring: ring(&[7, 1, 3]),
        }])
        .expect("a ring");

    let mut other = monero_rust::WalletState::new();
    other
        .restore_ring_database(monero_rust::RingDatabase::default())
        .expect("an empty database");
    other.add_outputs(vec![output.clone()]);
    other
        .record_input_rings(&[InputRing {
            key_image: output.key_image.clone(),
            ring: ring(&[40, 2, 8]),
        }])
        .expect("another ring");
    let conflicting = other.ring_database().clone();

    wallet
        .notify(
            restore_with_rings(
                BIP39_SEED,
                vec![output.clone()],
                Some(ring_storage("wallet-a", Some(&conflicting))),
            ),
            &test_ctx,
        )
        .await;

    let state = wallet.shared_state();
    let mut state = state.lock().await;
    assert!(state.ring_database().is_empty());
    state
        .record_input_rings(&[InputRing {
            key_image: output.key_image.clone(),
            ring: ring(&[9, 9, 9]),
        }])
        .expect("a ring");
    assert!(state.persist_rings().await.is_err());
    assert!(updates.try_recv().is_err());
}

/// Another wallet starts with its own rings and its own storage, not the last wallet's.
#[tokio::test]
async fn another_wallet_does_not_inherit_rings_or_storage() {
    let (mut wallet, updates) = wallet_with_ring_outbox();
    let test_ctx = Context::new();
    let a_output = make_test_output("a_out", 0, 1_000, 100);
    wallet
        .notify(
            restore_with_rings(
                BIP39_SEED,
                vec![a_output.clone()],
                Some(ring_storage("wallet-a", None)),
            ),
            &test_ctx,
        )
        .await;
    wallet
        .shared_state()
        .lock()
        .await
        .record_input_rings(&[InputRing {
            key_image: a_output.key_image.clone(),
            ring: ring(&[7, 1, 3]),
        }])
        .expect("a ring");

    let b_output = make_test_output("b_out", 0, 2_000, 200);
    wallet
        .notify(
            restore_with_rings(
                OTHER_SEED,
                vec![b_output.clone()],
                Some(ring_storage("wallet-b", None)),
            ),
            &test_ctx,
        )
        .await;

    let state = wallet.shared_state();
    assert!(
        state.lock().await.ring_database().is_empty(),
        "wallet B was loaded with wallet A's rings"
    );
    state
        .lock()
        .await
        .record_input_rings(&[InputRing {
            key_image: b_output.key_image.clone(),
            ring: ring(&[4, 4, 4]),
        }])
        .expect("a ring");
    let persisting = {
        let state = state.clone();
        tokio::spawn(async move { state.lock().await.persist_rings().await })
    };
    let update = next_store_request(&updates).await;
    assert_eq!(update.wallet_id, "wallet-b");
    let stored = stored_rings(&update);
    assert!(stored.ring(&a_output.key_image).is_none());
    assert!(stored.ring(&b_output.key_image).is_some());
    crate::ring_storage::confirm_stored(&update.request_id, Ok(()));
    persisting.await.expect("persist task").expect("stored");
}

/// The same seed stored as a second wallet is a different wallet as far as rings go.
#[tokio::test]
async fn the_same_seed_under_another_wallet_id_starts_its_own_rings() {
    let (mut wallet, _updates) = wallet_with_ring_outbox();
    let test_ctx = Context::new();
    let output = make_test_output("out", 0, 1_000, 100);
    wallet
        .notify(
            restore_with_rings(
                BIP39_SEED,
                vec![output.clone()],
                Some(ring_storage("wallet-a", None)),
            ),
            &test_ctx,
        )
        .await;
    wallet
        .shared_state()
        .lock()
        .await
        .record_input_rings(&[InputRing {
            key_image: output.key_image.clone(),
            ring: ring(&[7, 1, 3]),
        }])
        .expect("a ring");

    wallet
        .notify(
            restore_with_rings(
                BIP39_SEED,
                vec![output.clone()],
                Some(ring_storage("wallet-a-copy", None)),
            ),
            &test_ctx,
        )
        .await;

    assert!(
        wallet
            .shared_state()
            .lock()
            .await
            .ring_database()
            .is_empty()
    );
}

/// A scan that sees one of the wallet's own spends records the ring it was spent in and
/// stores the database, without waiting for the next send.
#[tokio::test]
async fn a_scan_that_sees_the_wallets_own_spend_stores_its_ring() {
    let (mut wallet, updates) = wallet_with_ring_outbox();
    let test_ctx = Context::new();
    let output = make_test_output("spent_on_chain", 0, 1_000, 100);
    wallet
        .notify(
            restore_with_rings(
                BIP39_SEED,
                vec![output.clone()],
                Some(ring_storage("wallet-a", None)),
            ),
            &test_ctx,
        )
        .await;

    wallet
        .notify(
            StoreOutputs {
                spent_rings: vec![
                    (output.key_image.clone(), vec![10, 30, 5]),
                    ("somebody_elses_key_image".to_string(), vec![1, 2, 3]),
                ],
                ..store(BIP39_SEED, vec![], hydration_seq())
            },
            &test_ctx,
        )
        .await;

    let update = next_store_request(&updates).await;
    assert_eq!(update.wallet_id, "wallet-a");
    let stored = stored_rings(&update);
    assert_eq!(stored.len(), 1, "only the wallet's own spend is kept");
    assert_eq!(
        stored
            .ring(&output.key_image)
            .map(|ring| ring.offsets.clone()),
        Some(vec![10, 30, 5])
    );
    crate::ring_storage::confirm_stored(&update.request_id, Ok(()));
    for _ in 0..10_000 {
        if !wallet.shared_state().lock().await.has_unsaved_rings() {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("the confirmed write did not mark the rings stored");
}

/// A scan batch for a wallet other than the one held starts that wallet's state; it is
/// not added to the wallet in hand or to that wallet's ring storage.
#[tokio::test]
async fn a_batch_for_another_wallet_does_not_join_the_held_wallets_state() {
    let (mut wallet, updates) = wallet_with_ring_outbox();
    let test_ctx = Context::new();
    let a_output = make_test_output("a_out", 0, 1_000, 100);
    wallet
        .notify(
            restore_with_rings(
                BIP39_SEED,
                vec![a_output.clone()],
                Some(ring_storage("wallet-a", None)),
            ),
            &test_ctx,
        )
        .await;

    let b_output = make_test_output("b_out", 0, 2_000, 8_000);
    wallet
        .notify(
            StoreOutputs {
                spent_rings: vec![(b_output.key_image.clone(), vec![10, 30, 5])],
                ..store(OTHER_SEED, vec![b_output.clone()], hydration_seq())
            },
            &test_ctx,
        )
        .await;

    let data = wallet.handle(GetWalletData, &test_ctx).await;
    let hashes: Vec<&str> = data.outputs.iter().map(|o| o.tx_hash.as_str()).collect();
    assert_eq!(hashes, vec!["b_out"]);
    for _ in 0..100 {
        tokio::task::yield_now().await;
    }
    assert!(
        updates.try_recv().is_err(),
        "wallet B's ring was sent to wallet A's storage"
    );
}

// ---------------------------------------------------------------------------
// The wallet's own height
// ---------------------------------------------------------------------------
//
// An output unlocks by the height the wallet itself has scanned to, never by a height
// the node claims. So that height has to be right: it is what a load says it is, and it
// moves with every block scanned, whether or not the block paid the wallet.

/// A load hands over where scanning resumes, one past the last block scanned, which is
/// the wallet's chain height.
#[tokio::test]
async fn a_load_sets_the_height_the_wallet_has_scanned_to() {
    let ctx = Context::new();
    let mut wallet = WalletActor::new(ctx.address());
    let test_ctx = Context::new();
    wallet
        .notify(restore_at_height(BIP39_SEED, vec![], 8_010), &test_ctx)
        .await;
    let state = wallet.shared_state();
    let state = state.lock().await;
    assert_eq!(state.chain_height(), 8_010);
    assert_eq!(state.current_height, 8_009, "the last block scanned");
}

/// Blocks that held nothing for the wallet still move its height, or an output would
/// never unlock while the wallet scans empty blocks.
#[tokio::test]
async fn scanning_blocks_without_outputs_moves_the_wallets_height() {
    let ctx = Context::new();
    let mut wallet = WalletActor::new(ctx.address());
    let test_ctx = Context::new();
    let output = make_test_output("old", 0, 1_000, 100);
    wallet
        .notify(restore_at_height(BIP39_SEED, vec![output], 101), &test_ctx)
        .await;
    {
        let state = wallet.shared_state();
        let state = state.lock().await;
        assert!(
            state.spendable_outputs().is_empty(),
            "an output one block deep is locked"
        );
    }

    wallet
        .notify(
            StoreOutputs {
                block_hashes: (101..=120)
                    .map(|height| (height, block_id(&format!("bh_{height}"))))
                    .collect(),
                // The node's claim is far ahead and must not count.
                daemon_height: 9_000,
                ..store(BIP39_SEED, vec![], hydration_seq())
            },
            &test_ctx,
        )
        .await;

    let state = wallet.shared_state();
    let state = state.lock().await;
    assert_eq!(state.current_height, 120);
    assert_eq!(
        state.spendable_outputs().len(),
        1,
        "twenty blocks on, the output is unlocked by the wallet's own height"
    );
}

/// The other direction: a node claiming a great height does not unlock anything.
#[tokio::test]
async fn the_nodes_claimed_height_unlocks_nothing() {
    let ctx = Context::new();
    let mut wallet = WalletActor::new(ctx.address());
    let test_ctx = Context::new();
    let output = make_test_output("young", 0, 1_000, 100);
    let mut load = restore_at_height(BIP39_SEED, vec![output], 101);
    load.daemon_height = 1_000_000;
    wallet.notify(load, &test_ctx).await;
    wallet
        .notify(SetDaemonHeight { height: 2_000_000 }, &test_ctx)
        .await;

    let state = wallet.shared_state();
    let state = state.lock().await;
    assert!(state.spendable_outputs().is_empty());
}

// ---------------------------------------------------------------------------
// A ring on chain that is not the recorded one is reported
// ---------------------------------------------------------------------------

/// A scan that sees one of the wallet's outputs spent with a ring other than the one
/// recorded for it keeps the recorded ring and says which key image, with both rings.
#[tokio::test]
async fn a_ring_on_chain_that_differs_from_the_recorded_one_is_reported() {
    let (mut wallet, updates) = wallet_with_ring_outbox();
    let test_ctx = Context::new();
    let output = make_test_output("spent_twice", 0, 1_000, 100);
    wallet
        .notify(
            restore_with_rings(
                BIP39_SEED,
                vec![output.clone()],
                Some(ring_storage("wallet-a", None)),
            ),
            &test_ctx,
        )
        .await;
    spend_and_store(&wallet, &updates, &output, &[5, 2, 9]).await;

    let state = wallet.shared_state();
    {
        let mut state = state.lock().await;
        assert!(
            crate::actors::wallet::ring_conflicts_seen(&mut state).is_none(),
            "nothing to report yet"
        );
        // What a batch does with the spends it saw: the same ring, then another one.
        state.learn_spent_rings(std::slice::from_ref(&output.key_image), &[vec![5, 2, 9]]);
        assert!(crate::actors::wallet::ring_conflicts_seen(&mut state).is_none());
        state.learn_spent_rings(std::slice::from_ref(&output.key_image), &[vec![10, 30, 5]]);

        let report = crate::actors::wallet::ring_conflicts_seen(&mut state)
            .expect("the other ring is reported");
        assert_eq!(report.conflicts.len(), 1);
        let conflict = &report.conflicts[0];
        assert_eq!(conflict.key_image, output.key_image);
        assert_eq!(conflict.recorded_ring, vec![5, 7, 16]);
        assert_eq!(conflict.seen_ring, vec![10, 40, 45]);

        assert_eq!(
            state.ring_database().ring(&output.key_image),
            Some(&ring(&[5, 2, 9])),
            "the recorded ring is kept"
        );
        assert!(
            crate::actors::wallet::ring_conflicts_seen(&mut state).is_none(),
            "a conflict is reported once"
        );
    }
}

// ---------------------------------------------------------------------------
// A seed's birthday, and a seed that cannot be imported
// ---------------------------------------------------------------------------

const CLASSIC_SEED: &str = OTHER_SEED;
const PLAIN_POLYSEED: &str = "unaware yard donate shallow slot sing oil oxygen loyal bench near \
     hill surround forum execute lamp";
const ENCRYPTED_POLYSEED: &str = "arm dutch crystal reduce elephant mix squeeze garlic slam brand \
     tent seed rubber fame summer sample";
const AMBIGUOUS_POLYSEED: &str =
    "util ener vita ante ranc eleg indi tale acti circ sist famo fals eter abus admi";

fn birthday(seed: &str) -> crate::signals::SeedBirthdayResponse {
    crate::actors::wallet::seed_birthday_response(seed, "", 0)
}

#[test]
fn a_polyseed_answers_with_its_birthday() {
    let response = birthday(PLAIN_POLYSEED);
    assert!(response.success);
    assert!(
        response
            .birthday
            .is_some_and(|birthday| birthday > 1_600_000_000)
    );

    let generated =
        monero_rust::generate_seed(monero_rust::SeedFormat::Polyseed).expect("a Polyseed");
    let response = birthday(&generated);
    assert!(response.success);
    assert!(response.birthday.is_some());
}

/// Valid seeds of the kinds that carry no birthday are a success with none.
#[test]
fn a_valid_seed_without_a_birthday_answers_success_with_none() {
    for seed in [CLASSIC_SEED, BIP39_SEED] {
        let response = birthday(seed);
        assert!(response.success, "{seed}: {:?}", response.error);
        assert_eq!(response.birthday, None);
        assert_eq!(response.error_code, None);
    }
    let keys =
        monero_rust::derive_keys(CLASSIC_SEED, monero_rust::Network::Mainnet, "").expect("keys");
    let view_only = format!(
        "viewonly:{}:{}",
        hex::encode(*keys.secret_view_key),
        hex::encode(keys.public_spend_key)
    );
    let response = birthday(&view_only);
    assert!(response.success, "{:?}", response.error);
    assert_eq!(response.birthday, None);
}

/// A seed that cannot be imported is not a seed without a birthday.
#[test]
fn a_seed_that_cannot_be_imported_answers_failure_with_its_reason() {
    for (seed, code, hint) in [
        (
            ENCRYPTED_POLYSEED,
            crate::error_codes::ERR_SEED_ENCRYPTED_POLYSEED,
            "password",
        ),
        (
            AMBIGUOUS_POLYSEED,
            crate::error_codes::ERR_SEED_AMBIGUOUS_POLYSEED_LANGUAGE,
            "language",
        ),
        (
            "unaware yard donate",
            crate::error_codes::ERR_SEED_INVALID_LENGTH,
            "16 words",
        ),
        (
            "yard unaware donate shallow slot sing oil oxygen loyal bench near hill surround \
             forum execute lamp",
            crate::error_codes::ERR_SEED_INVALID,
            "typos",
        ),
        (
            "viewonly:not-keys",
            crate::error_codes::ERR_SEED_INVALID,
            "typos",
        ),
    ] {
        let response = birthday(seed);
        assert!(!response.success, "{seed}");
        assert_eq!(response.birthday, None, "{seed}");
        assert_eq!(
            response.error_code,
            Some(code),
            "{seed}: {:?}",
            response.error
        );
        assert!(
            response
                .error_hint
                .as_deref()
                .is_some_and(|h| h.contains(hint)),
            "{seed}: {:?}",
            response.error_hint
        );
        assert_eq!(response.error_transient, Some(false));
    }
}

/// A BIP39 phrase that is not valid fails as before, at conversion.
#[test]
fn an_invalid_bip39_seed_answers_failure() {
    let response =
        birthday("color ranch color remove subway public water embrace before begin liberty color");
    assert!(!response.success);
    assert!(response.error_code.is_some());
}

// ---------------------------------------------------------------------------
// Handlers that spawn their work
// ---------------------------------------------------------------------------

/// A handler that hands its work to a task must be able to on the native runtime, the
/// one `hub_init` builds. It used to call tokio's `spawn_local`, which needs a
/// `LocalSet` the actors never ran in, so the first scan or send on native panicked the
/// actor's task. The node here does not exist: the work fails, but it is spawned and
/// the actor carries on.
#[tokio::test]
async fn a_handler_spawns_its_work_on_the_native_runtime() {
    let ctx = Context::new();
    let mut wallet = WalletActor::new(ctx.address());
    let test_ctx = Context::new();

    wallet
        .notify(
            StartContinuousScan {
                node_url: "http://127.0.0.1:1".to_string(),
                start_height: 0,
                seed: Zeroizing::new(BIP39_SEED.to_string()),
                passphrase: Zeroizing::new(String::new()),
                network: "stagenet".to_string(),
                account_lookahead: 0,
                subaddress_lookahead: 0,
                accounts_to_scan: None,
                allow_insecure_http: true,
            },
            &test_ctx,
        )
        .await;
    for _ in 0..50 {
        tokio::task::yield_now().await;
    }

    // Still answering.
    wallet.notify(restore(BIP39_SEED, vec![]), &test_ctx).await;
    assert_eq!(wallet.current_height_for_test().await, 1500);
}
