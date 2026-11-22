//! A real send through the crate's own boundary, against a private regtest daemon.
//!
//! The test stands where Dart stands on a native host: it starts the hub with
//! `hub_init`, sends requests with `hub_send_dart_signal` as numeric ids and JSON, and
//! reads what comes back through the callback. Nothing reaches into the actors or calls
//! the core's wallet functions; the core is used only to mine blocks and to read the
//! rings out of a signed transaction.
//!
//! It also plays the Dart half of ring storage: it keeps the sealed blob of each
//! `StoreRingDatabaseUpdate` under the wallet's id, answers with
//! `RingDatabaseStoredRequest`, and hands the blob back when the wallet is loaded.
//!
//!     export MONERO_REGTEST_DIR=...            # a directory of this run's own
//!     eval "$(../monero-rust/scripts/regtest-node.sh start)"
//!     cargo test -p monero_wasm --test regtest_e2e_test -- --nocapture
//!     ../monero-rust/scripts/regtest-node.sh stop
//!
//! Without `MONERO_REGTEST_RPC` the test says so and passes; `scripts/test-all.sh`
//! runs it as its own tier.

#![cfg(not(target_arch = "wasm32"))]
// The crate denies `unwrap` and `expect`; in a test a failed expectation should panic.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use monero_wasm::ffi_native::{
    HubHandle, hub_free_bytes, hub_init, hub_send_dart_signal, hub_shutdown,
};
use monero_wasm::signal_ids as id;
use serde_json::{Value, json};

/// Regtest uses mainnet address encoding.
const NETWORK: &str = "mainnet";
const PASSWORD: &str = "correct horse battery staple";
const WALLET_ID: &str = "regtest-wallet";

/// Decoy selection needs a chain with enough outputs behind it.
const MIN_HEIGHT_TO_SPEND: u64 = 750;
const XMR: u64 = 1_000_000_000_000;

/// A wallet that only receives: where blocks are mined once ours has its outputs, and
/// where the sweep goes.
const OTHER_SEED: &str = "hemlock jubilee eden hacksaw boil superior inroads epoxy exhale orders cavernous \
     second brunt saved richly lower upgrade hitched launching deepest mostly playful \
     layout lower eden";

/// What the callback receives, for whichever hub is running. One test, one hub at a
/// time.
static INBOX: Mutex<Option<mpsc::Sender<RustSignal>>> = Mutex::new(None);

/// A signal as the callback receives it: its numeric id and its JSON bytes.
type RustSignal = (u32, Vec<u8>);

extern "C" fn on_rust_signal(
    signal_id: u32,
    data_ptr: *const u8,
    data_len: usize,
    _user_data: *mut c_void,
) {
    // SAFETY: the hub hands over `data_len` bytes it allocated for this call, and wants
    // them back through `hub_free_bytes` once copied.
    let bytes = unsafe { std::slice::from_raw_parts(data_ptr, data_len) }.to_vec();
    unsafe { hub_free_bytes(data_ptr.cast_mut(), data_len) };
    if let Some(inbox) = INBOX.lock().unwrap().as_ref() {
        let _ = inbox.send((signal_id, bytes));
    }
}

/// The Dart side of a native host: the hub, the signals that came back, and storage.
struct Dart {
    handle: *mut HubHandle,
    inbox: mpsc::Receiver<RustSignal>,
    /// Signals read while waiting for another one.
    waiting: VecDeque<(u32, Value)>,
    /// Durable storage: the sealed ring database of each wallet, by wallet id. It
    /// outlives the hub; everything else here does not.
    stored_rings: HashMap<String, String>,
    /// Every store request answered since the hub started.
    store_requests: Vec<Value>,
}

impl Dart {
    fn start(stored_rings: HashMap<String, String>) -> Self {
        let (sender, inbox) = mpsc::channel();
        *INBOX.lock().unwrap() = Some(sender);
        let handle = hub_init(on_rust_signal, std::ptr::null_mut());
        assert!(!handle.is_null(), "the hub starts");
        // The actors register their receivers as their tasks start.
        std::thread::sleep(Duration::from_millis(300));
        Dart {
            handle,
            inbox,
            waiting: VecDeque::new(),
            stored_rings,
            store_requests: Vec::new(),
        }
    }

    /// Stop the hub and drop everything it held. Storage is what is left.
    fn shut_down(self) -> HashMap<String, String> {
        unsafe { hub_shutdown(self.handle) };
        *INBOX.lock().unwrap() = None;
        self.stored_rings
    }

    fn send(&self, signal_id: u32, request: Value) {
        let bytes = serde_json::to_vec(&request).unwrap();
        unsafe { hub_send_dart_signal(self.handle, signal_id, bytes.as_ptr(), bytes.len()) };
    }

    /// The Dart half of ring storage: write the blob under the wallet it names, keep
    /// it for the next load, and say so. Nothing else is awaited first.
    fn store_rings(&mut self, update: Value) {
        let wallet_id = update["wallet_id"].as_str().unwrap().to_string();
        let blob = update["encrypted_data"].as_str().unwrap().to_string();
        assert_eq!(
            update.as_object().unwrap().len(),
            3,
            "a store request carries its id, the wallet and the sealed blob: {update}"
        );
        assert!(
            !blob.contains("offsets") && !blob.contains("rings"),
            "the blob is sealed"
        );
        self.stored_rings.insert(wallet_id, blob);
        self.send(
            id::RING_DATABASE_STORED_REQUEST,
            json!({ "request_id": update["request_id"], "success": true }),
        );
        self.store_requests.push(update);
    }

    /// The next signal, with store requests answered as they come.
    fn next(&mut self) -> (u32, Value) {
        let deadline = Instant::now() + Duration::from_secs(300);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let (signal_id, bytes) = self
                .inbox
                .recv_timeout(left)
                .expect("the hub answers within five minutes");
            let signal: Value = serde_json::from_slice(&bytes).expect("signals are JSON");
            if signal_id == id::STORE_RING_DATABASE_UPDATE {
                self.store_rings(signal);
                continue;
            }
            return (signal_id, signal);
        }
    }

    /// Wait for the answer with this id; other signals are kept for later.
    fn wait_for(&mut self, signal_id: u32) -> Value {
        if let Some(at) = self
            .waiting
            .iter()
            .position(|(other, _)| *other == signal_id)
        {
            return self.waiting.remove(at).unwrap().1;
        }
        loop {
            let (other, signal) = self.next();
            if other == signal_id {
                return signal;
            }
            self.waiting.push_back((other, signal));
        }
    }

    fn request(&mut self, request_id: u32, request: Value, response_id: u32) -> Value {
        self.send(request_id, request);
        self.wait_for(response_id)
    }
}

/// What Dart keeps of a wallet: its seed, its outputs as the scan reported them, and
/// how far it has scanned.
struct Wallet {
    seed: String,
    /// `OwnedOutput` objects by key image.
    outputs: HashMap<String, Value>,
    /// Where scanning resumes: `SyncProgressResponse.current_height`.
    scanned_to: u64,
    daemon_height: u64,
}

impl Wallet {
    fn unspent(&self) -> Vec<&Value> {
        self.outputs
            .values()
            .filter(|output| !output["spent"].as_bool().unwrap())
            .collect()
    }

    fn output_key(output: &Value) -> String {
        format!(
            "{}:{}",
            output["tx_hash"].as_str().unwrap(),
            output["output_index"]
        )
    }

    fn mark_spent(&mut self, key_images: &Value) {
        for key_image in key_images.as_array().unwrap() {
            if let Some(output) = self.outputs.get_mut(key_image.as_str().unwrap()) {
                output["spent"] = json!(true);
            }
        }
    }
}

/// Scan from where the wallet left off to the tip, keeping what Dart would keep.
fn scan(dart: &mut Dart, node: &str, wallet: &mut Wallet) {
    dart.waiting.clear();
    dart.send(
        id::START_CONTINUOUS_SCAN_REQUEST,
        json!({
            "node_url": node,
            "start_height": wallet.scanned_to,
            "seed": wallet.seed,
            "network": NETWORK,
            "account_lookahead": 0,
            "allow_insecure_http": true,
        }),
    );
    loop {
        let (signal_id, signal) = dart.next();
        if signal_id == id::BLOCK_SCAN_RESPONSE {
            assert!(
                signal["success"].as_bool().unwrap(),
                "scan failed: {signal}"
            );
            for output in signal["outputs"].as_array().unwrap() {
                // A later report of the same output replaces the earlier one: that is
                // how change recorded at send time gets its global index.
                let key_image = output["key_image"].as_str().unwrap().to_string();
                wallet.outputs.insert(key_image, output.clone());
            }
            wallet.mark_spent(&signal["spent_key_images"]);
        } else if signal_id == id::SPENT_STATUS_UPDATED_RESPONSE {
            wallet.mark_spent(&signal["spent_key_images"]);
        } else if signal_id == id::SYNC_PROGRESS_RESPONSE {
            wallet.scanned_to = signal["current_height"].as_u64().unwrap();
            wallet.daemon_height = signal["daemon_height"].as_u64().unwrap();
            if signal["is_synced"].as_bool().unwrap() && !signal["is_scanning"].as_bool().unwrap() {
                break;
            }
        }
    }
    // The scan reports that it is synced before the wallet actor has gone through the
    // last batch, so the spends of that batch can still be on their way. A request the
    // actor answers in turn marks the point where they have all arrived.
    dart.send(id::GET_PENDING_STATE_REQUEST, json!({}));
    loop {
        let (signal_id, signal) = dart.next();
        if signal_id == id::SPENT_STATUS_UPDATED_RESPONSE {
            wallet.mark_spent(&signal["spent_key_images"]);
        } else if signal_id == id::PENDING_STATE_RESPONSE {
            return;
        }
    }
}

/// Load the wallet into the actor with its ring storage, as Dart does at unlock and
/// before every send: the key that opens the stored blob, and the blob.
fn hydrate(dart: &mut Dart, wallet: &Wallet, wallet_id: &str) -> Value {
    let blob = dart.stored_rings.get(wallet_id).cloned();
    let mut derive = json!({ "request_id": format!("key-{wallet_id}"), "password": PASSWORD });
    if let Some(blob) = &blob {
        derive["for_encrypted_data"] = json!(blob);
    }
    let key = dart.request(
        id::DERIVE_ENCRYPTION_KEY_REQUEST,
        derive,
        id::ENCRYPTION_KEY_DERIVED_RESPONSE,
    );
    assert!(key["success"].as_bool().unwrap(), "{key}");

    let mut ring_storage = json!({
        "wallet_id": wallet_id,
        "key_hex": key["key_hex"],
        "salt_hex": key["salt_hex"],
    });
    if let Some(blob) = blob {
        ring_storage["encrypted_data"] = json!(blob);
    }
    dart.request(
        id::RESTORE_WALLET_DATA_REQUEST,
        json!({
            "request_id": "regtest-load",
            "seed": wallet.seed,
            "network": NETWORK,
            "outputs": wallet.outputs.values().collect::<Vec<_>>(),
            "daemon_height": wallet.daemon_height,
            "current_height": wallet.scanned_to,
            "ring_storage": ring_storage,
        }),
        id::WALLET_DATA_RESTORED_RESPONSE,
    )
}

fn send_request(
    node: &str,
    wallet: &Wallet,
    to: &str,
    amount: u64,
    selected: Option<&str>,
) -> Value {
    json!({
        "node_url": node,
        "seed": wallet.seed,
        "network": NETWORK,
        "recipients": [{ "address": to, "amount": amount }],
        "selected_outputs": selected.map(|key| vec![key]),
    })
}

/// Relay a transaction the hub built, the way Dart does with the response in hand.
fn relay(dart: &mut Dart, node: &str, wallet: &Wallet, built: &Value) {
    let spent_output_hashes = built["spent_output_hashes"].as_array().unwrap();
    let spent_key_images: Vec<&str> = spent_output_hashes
        .iter()
        .map(|key| {
            wallet
                .outputs
                .values()
                .find(|output| Wallet::output_key(output) == key.as_str().unwrap())
                .expect("the transaction spends outputs Dart holds")["key_image"]
                .as_str()
                .unwrap()
        })
        .collect();
    let relayed = dart.request(
        id::BROADCAST_TRANSACTION_REQUEST,
        json!({
            "node_url": node,
            "tx_blob": built["tx_blob"],
            "spent_output_hashes": spent_output_hashes,
            "tx_id": built["tx_id"],
            "spent_key_images": spent_key_images,
        }),
        id::TRANSACTION_BROADCAST_RESPONSE,
    );
    assert!(
        relayed["success"].as_bool().unwrap(),
        "relay failed: {relayed}"
    );
}

/// The ring a signed transaction spends `key_image` with, as relative offsets.
fn ring_of(built: &Value, key_image: &str) -> Vec<u64> {
    let blob = hex::decode(built["tx_blob"].as_str().unwrap()).unwrap();
    monero_rust::scanner::extract_spent_rings_from_raw_tx(&blob)
        .into_iter()
        .find(|(spent, _)| spent.eq_ignore_ascii_case(key_image))
        .expect("the transaction spends the output")
        .1
}

/// The regtest node of this run, if one was started for it.
fn regtest_node() -> Option<String> {
    match std::env::var("MONERO_REGTEST_RPC") {
        Ok(url) => Some(url.trim_end_matches('/').to_string()),
        Err(_) => {
            eprintln!("Skipping the regtest end-to-end test: MONERO_REGTEST_RPC is unset");
            None
        }
    }
}

#[test]
fn a_wallet_sends_sweeps_and_keeps_its_rings_across_a_restart() {
    let Some(node) = regtest_node() else {
        return;
    };
    let chain = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let rpc = monero_rust::monero_rpc::HttpRpc::new(node.clone()).expect("regtest RPC");
    let mine = |address: &str, blocks: u64| {
        chain
            .block_on(rpc.generate_blocks(address, blocks as usize))
            .expect("generateblocks on the regtest daemon");
    };
    let height = || chain.block_on(rpc.get_height()).expect("get_height") as u64;
    // Blocks are about to be mined: only ever on a regtest chain.
    let info: Value = chain
        .block_on(rpc.rpc_call::<Option<()>, Value>("get_info", None))
        .expect("MONERO_REGTEST_RPC is set, so a daemon must answer there");
    assert_eq!(
        info["nettype"], "fakechain",
        "MONERO_REGTEST_RPC must point at a regtest daemon"
    );
    // A relayed transaction is not always in the next block's template; mine until the
    // pool no longer holds it.
    let mine_transaction = |address: &str, tx_id: &Value| {
        let tx_id = tx_id.as_str().unwrap();
        for _ in 0..20 {
            mine(address, 1);
            let pool: Value = chain
                .block_on(rpc.rpc_call::<Option<()>, Value>("get_transaction_pool_hashes", None))
                .expect("get_transaction_pool_hashes");
            let waiting = pool["tx_hashes"]
                .as_array()
                .is_some_and(|hashes| hashes.iter().any(|hash| hash == tx_id));
            if !waiting {
                return;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        panic!("{tx_id} is still in the pool after 20 blocks");
    };

    let mut dart = Dart::start(HashMap::new());

    // --- Create a wallet: a new Polyseed, through the signals. ---
    let generated = dart.request(
        id::GENERATE_SEED_REQUEST,
        json!({ "seed_type": "polyseed" }),
        id::SEED_GENERATED_RESPONSE,
    );
    assert!(generated["success"].as_bool().unwrap(), "{generated}");
    let seed = generated["seed"].as_str().unwrap().to_string();
    assert_eq!(seed.split_whitespace().count(), 16);
    let mut wallet = Wallet {
        seed,
        outputs: HashMap::new(),
        scanned_to: 0,
        daemon_height: 0,
    };

    let derive_address = |dart: &mut Dart, seed: &str| {
        let derived = dart.request(
            id::DERIVE_ADDRESS_REQUEST,
            json!({ "seed": seed, "network": NETWORK }),
            id::ADDRESS_DERIVED_RESPONSE,
        );
        assert!(derived["success"].as_bool().unwrap(), "{derived}");
        derived["address"].as_str().unwrap().to_string()
    };
    let address = derive_address(&mut dart, &wallet.seed);
    let elsewhere = derive_address(&mut dart, OTHER_SEED);
    let subaddress = dart.request(
        id::DERIVE_SUBADDRESS_REQUEST,
        json!({ "seed": wallet.seed, "network": NETWORK, "account": 0, "address_index": 1 }),
        id::SUBADDRESS_DERIVED_RESPONSE,
    );
    let subaddress = subaddress["address"].as_str().unwrap().to_string();

    // --- Mine to it, far enough for decoys and for the coinbase to unlock. ---
    let start = height();
    mine(&address, 100);
    let tip = height();
    if tip < MIN_HEIGHT_TO_SPEND {
        mine(&elsewhere, MIN_HEIGHT_TO_SPEND - tip);
    } else {
        mine(&elsewhere, 60);
    }

    // --- Scan the mined outputs. ---
    wallet.scanned_to = start;
    scan(&mut dart, &node, &mut wallet);
    assert_eq!(wallet.scanned_to, height(), "scanned to the tip");
    assert_eq!(
        wallet.outputs.len(),
        100,
        "one coinbase output per block mined to it"
    );
    assert!(
        wallet
            .outputs
            .values()
            .all(|output| output["global_index"].is_u64() && output["is_coinbase"] == true),
        "every scanned output carries its global index"
    );

    // --- Load it with ring storage, then build, sign and relay a send. ---
    let loaded = hydrate(&mut dart, &wallet, WALLET_ID);
    assert!(loaded["success"].as_bool().unwrap(), "{loaded}");
    assert!(
        dart.store_requests.is_empty(),
        "an empty ring database is not written"
    );

    let sent = dart.request(
        id::CREATE_TRANSACTION_REQUEST,
        send_request(&node, &wallet, &subaddress, XMR, None),
        id::TRANSACTION_CREATED_RESPONSE,
    );
    assert!(sent["success"].as_bool().unwrap(), "build failed: {sent}");
    assert!(sent["fee"].as_u64().unwrap() > 0);
    assert!(
        !dart.store_requests.is_empty(),
        "the rings of the send were stored before the transaction was handed back"
    );
    assert!(
        dart.store_requests
            .iter()
            .all(|update| update["wallet_id"] == WALLET_ID),
        "under the wallet's own id"
    );
    let spent_by_send: Vec<String> = sent["spent_output_hashes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|key| key.as_str().unwrap().to_string())
        .collect();
    assert!(!spent_by_send.is_empty());
    let change_key_image = sent["change_outputs"][0]["key_image"]
        .as_str()
        .expect("a send of one XMR from a coinbase output has change")
        .to_string();
    relay(&mut dart, &node, &wallet, &sent);

    // --- Mine it, past the ten blocks the payment needs to unlock, and see it. ---
    mine_transaction(&elsewhere, &sent["tx_id"]);
    mine(&elsewhere, 12);
    scan(&mut dart, &node, &mut wallet);
    for key in &spent_by_send {
        let input = wallet
            .outputs
            .values()
            .find(|output| &Wallet::output_key(output) == key)
            .unwrap();
        assert_eq!(input["spent"], true, "the input is seen spent on chain");
    }
    let received: Vec<&Value> = wallet
        .outputs
        .values()
        .filter(|output| output["subaddress_index"] == json!([0, 1]))
        .collect();
    assert_eq!(received.len(), 1, "the payment arrived at the subaddress");
    assert_eq!(received[0]["amount"].as_u64(), Some(XMR));
    assert_eq!(received[0]["tx_hash"], sent["tx_id"]);
    let received_key_image = received[0]["key_image"].as_str().unwrap().to_string();
    let change = &wallet.outputs[&change_key_image];
    assert_eq!(change["tx_hash"], sent["tx_id"], "the change came back");
    assert!(change["global_index"].is_u64(), "with its global index");

    // --- A sweep: the subaddress the payment went to, and nothing else. ---
    let loaded = hydrate(&mut dart, &wallet, WALLET_ID);
    assert!(loaded["success"].as_bool().unwrap(), "{loaded}");
    let stores_before_sweep = dart.store_requests.len();
    let swept = dart.request(
        id::SWEEP_ALL_REQUEST,
        json!({
            "node_url": node,
            "seed": wallet.seed,
            "network": NETWORK,
            "destination_address": elsewhere,
            "selected_outputs": null,
            "subaddress_indices": [1],
        }),
        id::TRANSACTION_CREATED_RESPONSE,
    );
    assert!(swept["success"].as_bool().unwrap(), "sweep failed: {swept}");
    assert_eq!(
        swept["spent_output_hashes"],
        json!([Wallet::output_key(&wallet.outputs[&received_key_image])]),
        "the sweep spends the subaddress's one output"
    );
    assert!(dart.store_requests.len() > stores_before_sweep);
    relay(&mut dart, &node, &wallet, &swept);
    mine_transaction(&elsewhere, &swept["tx_id"]);
    scan(&mut dart, &node, &mut wallet);
    assert_eq!(
        wallet.outputs[&received_key_image]["spent"], true,
        "the swept output is seen spent on chain"
    );

    // --- A spend that is built and not relayed leaves its ring behind. ---
    let loaded = hydrate(&mut dart, &wallet, WALLET_ID);
    assert!(loaded["success"].as_bool().unwrap(), "{loaded}");
    let tip = wallet.scanned_to;
    let reused = wallet
        .unspent()
        .into_iter()
        .filter(|output| {
            output["is_coinbase"] == true && output["block_height"].as_u64().unwrap() + 60 < tip
        })
        .min_by_key(|output| output["block_height"].as_u64().unwrap())
        .expect("an unlocked coinbase output")
        .clone();
    let reused_key = Wallet::output_key(&reused);
    let reused_key_image = reused["key_image"].as_str().unwrap().to_string();
    let first = dart.request(
        id::CREATE_TRANSACTION_REQUEST,
        send_request(&node, &wallet, &elsewhere, XMR, Some(&reused_key)),
        id::TRANSACTION_CREATED_RESPONSE,
    );
    assert!(first["success"].as_bool().unwrap(), "build failed: {first}");
    let first_ring = ring_of(&first, &reused_key_image);
    assert_eq!(first_ring.len(), 16);

    // --- Restart: everything the hub held is gone; storage is what is left. ---
    let storage = dart.shut_down();
    assert!(storage.contains_key(WALLET_ID));
    let mut dart = Dart::start(storage);

    let loaded = hydrate(&mut dart, &wallet, WALLET_ID);
    assert!(loaded["success"].as_bool().unwrap(), "{loaded}");
    assert!(
        dart.store_requests.is_empty(),
        "the stored blob is the rings; loading it writes nothing"
    );

    // A conflicting spend of the same output, to another address for another amount,
    // must use the ring already recorded for it.
    let second = dart.request(
        id::CREATE_TRANSACTION_REQUEST,
        send_request(&node, &wallet, &subaddress, 2 * XMR, Some(&reused_key)),
        id::TRANSACTION_CREATED_RESPONSE,
    );
    assert!(
        second["success"].as_bool().unwrap(),
        "build failed: {second}"
    );
    assert_ne!(second["tx_id"], first["tx_id"]);
    assert_eq!(
        ring_of(&second, &reused_key_image),
        first_ring,
        "the rebuilt spend reuses the ring recorded before the restart"
    );

    // The control: the same wallet loaded as one with nothing stored has no ring to
    // reuse, and chooses another. It is what the stored blob prevents.
    let control = hydrate(&mut dart, &wallet, "regtest-wallet-without-its-rings");
    assert!(control["success"].as_bool().unwrap(), "{control}");
    let third = dart.request(
        id::CREATE_TRANSACTION_REQUEST,
        send_request(&node, &wallet, &subaddress, 2 * XMR, Some(&reused_key)),
        id::TRANSACTION_CREATED_RESPONSE,
    );
    assert!(third["success"].as_bool().unwrap(), "build failed: {third}");
    assert_ne!(
        ring_of(&third, &reused_key_image),
        first_ring,
        "without the stored rings the same spend gets a new ring"
    );

    // --- The offline path: build unsigned, review, sign, and relay with the check. ---
    let loaded = hydrate(&mut dart, &wallet, WALLET_ID);
    assert!(loaded["success"].as_bool().unwrap(), "{loaded}");
    let keys = dart.request(
        id::DERIVE_KEYS_REQUEST,
        json!({ "seed": wallet.seed, "network": NETWORK }),
        id::KEYS_DERIVED_RESPONSE,
    );
    assert!(keys["success"].as_bool().unwrap());
    let unsigned = dart.request(
        id::CREATE_UNSIGNED_TRANSACTION_REQUEST,
        json!({
            "node_url": node,
            "view_key_hex": keys["secret_view_key"],
            "pub_spend_key_hex": keys["public_spend_key"],
            "network": NETWORK,
            "recipients": [{ "address": subaddress, "amount": XMR / 2 }],
            "selected_outputs": null,
        }),
        id::UNSIGNED_TRANSACTION_CREATED_RESPONSE,
    );
    assert!(
        unsigned["success"].as_bool().unwrap(),
        "unsigned build failed: {unsigned}"
    );
    let unsigned_tx_hex = unsigned["unsigned_tx_hex"].as_str().unwrap();

    let preview = dart.request(
        id::PREVIEW_UNSIGNED_TRANSACTION_REQUEST,
        json!({ "seed": wallet.seed, "unsigned_tx_hex": unsigned_tx_hex, "network": NETWORK }),
        id::UNSIGNED_TRANSACTION_PREVIEWED_RESPONSE,
    );
    assert!(preview["success"].as_bool().unwrap(), "{preview}");
    assert_eq!(preview["transaction_count"], 1);
    // The payment is to the wallet's own subaddress, so only the fee leaves it.
    assert_eq!(preview["wallet_debit"], preview["fee"]);

    let signed = dart.request(
        id::SIGN_UNSIGNED_TRANSACTION_REQUEST,
        json!({
            "seed": wallet.seed,
            "unsigned_tx_hex": unsigned_tx_hex,
            "network": NETWORK,
            "review": preview["review"],
            "max_total_fee": preview["fee"],
            "max_wallet_debit": preview["wallet_debit"],
        }),
        id::TRANSACTION_SIGNED_OFFLINE_RESPONSE,
    );
    assert!(
        signed["success"].as_bool().unwrap(),
        "signing failed: {signed}"
    );
    assert_eq!(signed["transactions"].as_array().unwrap().len(), 1);

    let offline_relay = |signed_transaction: Value| {
        json!({
            "node_url": node,
            "unsigned_tx_hex": unsigned_tx_hex,
            "signed": signed_transaction,
            "view_key_hex": keys["secret_view_key"],
            "pub_spend_key_hex": keys["public_spend_key"],
        })
    };
    // A signer's answer that misstates its fee is refused, and nothing is sent.
    let mut misstated = signed["transactions"][0].clone();
    misstated["fee"] = json!(misstated["fee"].as_u64().unwrap() + 1);
    let refused = dart.request(
        id::BROADCAST_SIGNED_OFFLINE_TRANSACTION_REQUEST,
        offline_relay(misstated),
        id::TRANSACTION_BROADCAST_RESPONSE,
    );
    assert_eq!(refused["success"], false);
    assert_eq!(refused["error_code"], 1203, "{refused}");

    let relayed = dart.request(
        id::BROADCAST_SIGNED_OFFLINE_TRANSACTION_REQUEST,
        offline_relay(signed["transactions"][0].clone()),
        id::TRANSACTION_BROADCAST_RESPONSE,
    );
    assert!(
        relayed["success"].as_bool().unwrap(),
        "offline relay failed: {relayed}"
    );
    mine_transaction(&elsewhere, &signed["tx_id"]);
    scan(&mut dart, &node, &mut wallet);
    assert!(
        wallet
            .outputs
            .values()
            .any(|output| output["tx_hash"] == signed["tx_id"] && output["amount"] == XMR / 2),
        "the offline-signed payment arrived"
    );

    dart.shut_down();
}
