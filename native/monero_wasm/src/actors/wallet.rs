use crate::ffi_web::SendToDart;
use crate::messages::{
    AddMempoolPendingSpends, AddPendingSpends, CheckMempoolConflicts, ContinueMultiWalletScan,
    ContinueScan, GetWalletData, HandleReorg, MarkOutputsSpent, RecordBlockHashes, SetDaemonHeight,
    StartContinuousScan, StopScan, StoreOutputs, TrackTransaction, UpdateBalance,
    UpdateMultiWalletScanState, UpdateOutputKeyImages, UpdateScanState, UpdateSpentStatus,
    WalletData,
};
use crate::signals::{
    AddressDerivedResponse, BalanceResponse, Bip39LegacySeedResponse, BlockHashesResponse,
    BlockHeightFromTimestampResponse, BlockScanResponse, CreateWalletRequest, DaemonHeightResponse,
    DoubleSpendConflict, DoubleSpendDetectedResponse, ExportKeysFileResponse, FreezeOutputRequest,
    FreezeThawResponse, GetBalanceRequest, ImportKeysFileResponse, KeysDerivedResponse,
    MempoolScanResponse, MoneroTestResponse, MultiWalletScanResponse, OwnedOutput,
    PendingStateResponse, ReorgDetectedResponse, RingConflict, RingConflictDetectedResponse,
    RingStorage, SeedBirthdayResponse, SeedGeneratedResponse, SpentStatusUpdatedResponse,
    SubaddressDerivedResponse, SyncProgressResponse, ThawOutputRequest, TransactionStatusUpdate,
    WalletConfig, WalletCreatedResponse, WalletDataRestoredResponse, WalletScanResult,
};
use async_trait::async_trait;
use messages::prelude::{Actor, Address, Context, Handler, Notifiable};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use tokio::task::JoinSet;
use tokio_with_wasm::alias as tokio;
use zeroize::Zeroizing;

/// Run a handler's long work (node requests, scanning, building) as a task of its own,
/// so the actor goes on to its next message.
///
/// On wasm32 the futures are not `Send` and there is one thread: `spawn_local`. On
/// native they are `Send` and run as ordinary tasks. They must still share a thread
/// with the actor, because the scan's prefetch slot, scanner cache and generation
/// counter are thread-locals: the runtime `hub_init` builds is single-threaded, and so
/// is the default test runtime. Tokio's own `spawn_local` is not usable here: it needs
/// a `LocalSet`, which the actors do not run in, and panics without one.
#[cfg(target_arch = "wasm32")]
fn spawn_local<F: std::future::Future<Output = ()> + 'static>(f: F) {
    wasm_bindgen_futures::spawn_local(f);
}

#[cfg(not(target_arch = "wasm32"))]
fn spawn_local<F: std::future::Future<Output = ()> + Send + 'static>(f: F) {
    tokio::spawn(f);
}

/// Get current time in seconds (WASM-safe).
pub(crate) fn current_time_secs() -> u64 {
    #[cfg(target_arch = "wasm32")]
    {
        (js_sys::Date::now() / 1000.0) as u64
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }
}

fn fill_random_bytes(bytes: &mut [u8]) -> Result<(), String> {
    #[cfg(target_arch = "wasm32")]
    {
        let window = web_sys::window().ok_or_else(|| "window is unavailable".to_string())?;
        let crypto = window
            .crypto()
            .map_err(|_| "window.crypto is unavailable".to_string())?;
        crypto
            .get_random_values_with_u8_array(bytes)
            .map_err(|_| "window.crypto.getRandomValues failed".to_string())?;
        Ok(())
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        getrandom::getrandom(bytes).map_err(|e| format!("random bytes: {e}"))
    }
}

/// Pre-convert BIP39 12-word seeds to legacy format using the given passphrase
/// and account index. Non-BIP39 seeds pass through unchanged.
/// View-only seeds (prefixed with `viewonly:`) pass through unchanged.
pub(crate) fn pre_resolve_bip39(
    seed: &str,
    passphrase: &str,
    account_index: u32,
) -> Result<String, String> {
    if seed.starts_with("viewonly:") {
        return Ok(seed.to_string());
    }
    if seed.split_whitespace().count() == 12 {
        monero_rust::bip39_to_legacy_mnemonic(seed, passphrase, account_index)
    } else {
        Ok(seed.to_string())
    }
}

/// The id of the block at `height`, for the wallet's record of the chain. The core keeps
/// block ids as 32 bytes; a scan result carries them as hex. A hash that is not a block
/// id is left out, as the core's own batch processing does.
fn block_id(height: u64, hash_hex: &str) -> Option<(u64, monero_rust::BlockId)> {
    monero_rust::block_id_from_hex(hash_hex)
        .ok()
        .map(|id| (height, id))
}

/// The birthday a seed carries, for choosing where to start scanning.
///
/// Only a Polyseed carries one; a classic or BIP39 seed, or view-only keys, answer
/// success with none. A seed that cannot be imported is a failure with the reason
/// classified, not a seed without a birthday: answering success for it would send the
/// user on to restore a wallet that will not open.
pub(crate) fn seed_birthday_response(
    seed: &str,
    passphrase: &str,
    bip39_account_index: u32,
) -> SeedBirthdayResponse {
    let resolved = pre_resolve_bip39(seed, passphrase, bip39_account_index)
        .map(Zeroizing::new)
        .and_then(|resolved| {
            if resolved.starts_with("viewonly:") {
                monero_rust::parse_view_only_keys(&resolved)
                    .map(|_| ())
                    .ok_or_else(|| "Invalid seed phrase: invalid view-only keys".to_string())?;
            } else {
                monero_rust::validate_seed(&resolved)?;
            }
            Ok(resolved)
        });
    match resolved {
        Ok(resolved) => SeedBirthdayResponse {
            birthday: monero_rust::seed_birthday(&resolved),
            success: true,
            error: None,
            error_code: None,
            error_hint: None,
            error_transient: None,
        },
        Err(e) => {
            let err = crate::error_codes::ErrorResponse::from_string(&e);
            SeedBirthdayResponse {
                birthday: None,
                success: false,
                error: Some(e),
                error_code: Some(err.code),
                error_hint: err.hint,
                error_transient: Some(err.transient),
            }
        }
    }
}

/// The rings the chain showed for the wallet's own spends that differ from the ones
/// recorded for them, since this was last asked, as the signal that tells Dart.
///
/// The core keeps the recorded ring, since a node can make blocks up; this keeps the
/// disagreement from passing unnoticed. The log gets the count and no key images.
pub(crate) fn ring_conflicts_seen(
    core_state: &mut monero_rust::WalletState,
) -> Option<RingConflictDetectedResponse> {
    let conflicts = core_state.take_ring_conflicts();
    if conflicts.is_empty() {
        return None;
    }
    log::warn!(
        "[Rings] {} ring(s) seen on chain differ from the ones recorded for the same \
         spends; the recorded rings are kept",
        conflicts.len()
    );
    Some(RingConflictDetectedResponse {
        conflicts: conflicts
            .into_iter()
            .map(|conflict| RingConflict {
                key_image: conflict.key_image,
                recorded_ring: conflict.recorded,
                seen_ring: conflict.seen,
            })
            .collect(),
    })
}

/// Tell Dart about ring conflicts, if a scan or a load found any.
fn report_ring_conflicts(core_state: &mut monero_rust::WalletState) {
    if let Some(conflicts) = ring_conflicts_seen(core_state) {
        conflicts.send_signal_to_dart();
    }
}

/// The wallet's own spends a batch saw, each with the ring it was spent in, for the ring
/// database. The key images are every key image the blocks spent; the core keeps the
/// rings of those that are this wallet's.
fn spent_rings_of(results: &[monero_rust::BlockScanResult]) -> Vec<(String, Vec<u64>)> {
    results
        .iter()
        .flat_map(|result| {
            result
                .spent_key_images
                .iter()
                .cloned()
                .zip(result.spent_key_image_rings.iter().cloned())
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Double-buffered prefetch infrastructure
// ---------------------------------------------------------------------------

struct PrefetchSlot {
    generation: u64,
    height: u64,
    data: monero_rust::FetchedBlocks,
}

thread_local! {
    static PREFETCH_SLOT: RefCell<Option<PrefetchSlot>> = const { RefCell::new(None) };
    static PREFETCH_GENERATION: Cell<u64> = const { Cell::new(0) };
    static SCANNER_CACHE: RefCell<Option<(u64, monero_rust::CachedScanner)>> = const { RefCell::new(None) };
    static MULTI_SCANNER_CACHE: RefCell<Option<(u64, monero_rust::CachedScanners)>> = const { RefCell::new(None) };
}

thread_local! {
    /// How many times a wallet has been loaded into this actor.
    ///
    /// A scan runs in a spawned task that outlives the request that started it, and it
    /// reports what it found by notifying the actor. Nothing in that report says which
    /// wallet it was scanned for, so a batch that finishes after the user has switched or
    /// loaded another wallet is credited to whichever wallet the actor now holds: its
    /// outputs, its block hashes and its scanned height all land on a wallet that never
    /// saw those blocks. That wallet then believes it has scanned them, so it skips its
    /// own outputs and reports itself synced - the harm finding 10 describes, arrived at
    /// from inside rather than from a lying node.
    ///
    /// Deliberately separate from PREFETCH_GENERATION. That counter *cancels* a scan, and
    /// loading a wallet is not always a reason to: the send path re-hydrates the actor
    /// with the wallet it is already scanning before every transaction, and cancelling
    /// there would stop the scan every time a user sends. This counter only decides
    /// whether a batch that has already been scanned still belongs to the wallet in hand.
    static HYDRATION_SEQ: Cell<u64> = const { Cell::new(0) };
}

/// The current hydration sequence. A scan captures this when it starts.
pub(crate) fn hydration_seq() -> u64 {
    HYDRATION_SEQ.with(|c| c.get())
}

/// Record that a wallet has been loaded, invalidating scans started before now.
fn bump_hydration_seq() {
    HYDRATION_SEQ.with(|c| c.set(c.get().saturating_add(1)));
}

/// Increment the generation counter and clear any buffered prefetch.
/// Returns the new generation value.
fn bump_generation() -> u64 {
    PREFETCH_GENERATION.with(|g| {
        let next = g.get() + 1;
        g.set(next);
        next
    });
    PREFETCH_SLOT.with(|s| {
        s.borrow_mut().take();
    });
    // SCANNER_CACHE and MULTI_SCANNER_CACHE are not cleared here; fingerprint-based
    // lookup handles wallet change detection. The prefetch slot is height-specific
    // and always stale after a generation bump.
    PREFETCH_GENERATION.with(|g| g.get())
}

/// Take prefetched data if it matches the current generation and expected height.
fn take_prefetch(generation: u64, height: u64) -> Option<monero_rust::FetchedBlocks> {
    PREFETCH_SLOT.with(|s| {
        let matches = {
            let slot = s.borrow();
            matches!(&*slot, Some(ps) if ps.generation == generation && ps.height == height)
        };
        if matches {
            s.borrow_mut().take().map(|ps| ps.data)
        } else {
            None
        }
    })
}

/// Store prefetched data, but only if the generation hasn't been bumped since
/// the fetch was launched.
fn store_prefetch(generation: u64, height: u64, data: monero_rust::FetchedBlocks) {
    PREFETCH_GENERATION.with(|g| {
        if g.get() == generation {
            PREFETCH_SLOT.with(|s| {
                *s.borrow_mut() = Some(PrefetchSlot {
                    generation,
                    height,
                    data,
                });
            });
        }
    });
}

// ---------------------------------------------------------------------------
// Scanner cache infrastructure (keyed by fingerprint)
// ---------------------------------------------------------------------------

/// Takes the scanner cache entry whose fingerprint matches `fingerprint`.
fn take_scanner_cache_by_fingerprint(fingerprint: &[u8; 32]) -> Option<monero_rust::CachedScanner> {
    SCANNER_CACHE.with(|s| {
        let matches = {
            let slot = s.borrow();
            matches!(&*slot, Some((_, cached)) if &cached.fingerprint() == fingerprint)
        };
        if matches {
            s.borrow_mut().take().map(|(_, cached)| cached)
        } else {
            None
        }
    })
}

fn store_scanner_cache(generation: u64, cached: monero_rust::CachedScanner) {
    PREFETCH_GENERATION.with(|g| {
        if g.get() == generation {
            SCANNER_CACHE.with(|s| {
                *s.borrow_mut() = Some((generation, cached));
            });
        }
    });
}

fn take_multi_scanner_cache(generation: u64) -> Option<monero_rust::CachedScanners> {
    MULTI_SCANNER_CACHE.with(|s| {
        let matches = {
            let slot = s.borrow();
            matches!(&*slot, Some((g, _)) if *g == generation)
        };
        if matches {
            s.borrow_mut().take().map(|(_, cached)| cached)
        } else {
            None
        }
    })
}

fn store_multi_scanner_cache(generation: u64, cached: monero_rust::CachedScanners) {
    PREFETCH_GENERATION.with(|g| {
        if g.get() == generation {
            MULTI_SCANNER_CACHE.with(|s| {
                *s.borrow_mut() = Some((generation, cached));
            });
        }
    });
}

// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScanType {
    None,
    SingleWallet,
    MultiWallet,
}

/// The wallet's core state: its outputs, chain position, pending spends and ring database.
///
/// The transaction builder shares it with the wallet actor, because the core's builders
/// and its relay take the state itself: they record the ring of every input in it and
/// store the ring database through its persister before anything goes to a daemon. A
/// build runs in a task of its own and holds the lock for as long as it takes, so the
/// state cannot change under it and two builds cannot choose rings for the same output
/// at once; the actor's handlers wait their turn.
pub(crate) type SharedWalletState = std::sync::Arc<::tokio::sync::Mutex<WalletCore>>;

/// What the lock holds: the core state of the wallet in hand and the storage of its
/// rings. It stands in for the core state wherever one is read or changed.
pub(crate) struct WalletCore {
    state: monero_rust::WalletState,
    /// The ring storage of the wallet held, once a `RestoreWalletDataRequest` has named
    /// one: a copy of the persister set on `state`, kept to open the blob a later load
    /// hands back.
    ring_store: Option<crate::ring_storage::SignalRingPersister>,
    /// The ring storage a load asked to change to, under another key, until the rings
    /// have been stored with it. Only then does it replace `ring_store` and the
    /// persister on `state`: if the write fails the previous key stays in use, so the
    /// rings are never sealed under a key Dart did not end up keeping.
    ring_store_under_new_key: Option<crate::ring_storage::SignalRingPersister>,
}

impl WalletCore {
    fn new() -> Self {
        Self {
            state: monero_rust::WalletState::new(),
            ring_store: None,
            ring_store_under_new_key: None,
        }
    }

    /// Bring ring storage up to date: carry out a change of key a load asked for, then
    /// store whatever the core holds that is not stored. The core does the second part
    /// itself before a build or a relay; this is for a load, which answers once it is
    /// done, and for changes in between.
    pub(crate) async fn store_rings(&mut self) -> Result<(), String> {
        use monero_rust::RingPersister;

        if let Some(mut under_new_key) = self.ring_store_under_new_key.take() {
            under_new_key
                .persist(self.state.ring_database())
                .await
                .map_err(|e| format!("Failed to persist the ring database: {e}"))?;
            self.state
                .set_ring_persister(Box::new(under_new_key.clone()));
            self.ring_store = Some(under_new_key);
        }
        self.state.persist_rings().await
    }

    /// Whether `store_rings` has anything to store and somewhere to store it.
    fn has_rings_to_store(&self) -> bool {
        self.ring_store.is_some()
            && (self.ring_store_under_new_key.is_some() || self.state.has_unsaved_rings())
    }
}

impl std::ops::Deref for WalletCore {
    type Target = monero_rust::WalletState;

    fn deref(&self) -> &Self::Target {
        &self.state
    }
}

impl std::ops::DerefMut for WalletCore {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.state
    }
}

pub struct WalletActor {
    core_state: SharedWalletState,
    /// Where the ring persister sends its store requests: Dart, except in tests.
    ring_outbox: crate::ring_storage::RingOutbox,
    address: String,
    seed: Option<Zeroizing<String>>,
    network: Option<String>,
    _owned_tasks: JoinSet<()>,
    // Shared scan state
    is_scanning: bool,
    active_scan_type: ScanType,
    // Single-wallet scan state
    scan_current_height: u64,
    scan_target_height: u64,
    scan_node_url: String,
    scan_seed: Zeroizing<String>,
    scan_passphrase: Zeroizing<String>,
    scan_network: String,
    scan_account_lookahead: u32,
    scan_subaddress_lookahead: u32,
    scan_accounts_to_scan: Option<Vec<u32>>,
    // Multi-wallet scan state
    multi_wallet_scan_current_height: u64,
    multi_wallet_scan_target_height: u64,
    multi_wallet_scan_node_url: String,
    multi_wallet_scan_wallets: Vec<WalletConfig>,
}

impl Actor for WalletActor {}

#[cfg(test)]
impl WalletActor {
    /// The chain height this wallet believes it has seen. Test-only: the harm a batch
    /// from another wallet does is not only the outputs it adds but the chain position it
    /// moves this wallet to, together with the block hashes it records there.
    pub(crate) async fn daemon_height_for_test(&self) -> u64 {
        self.core_state.lock().await.daemon_height
    }

    /// How far this wallet believes it has scanned. A reorg rolls it back, so applying one
    /// wallet's reorg to another rewinds a wallet that never saw that fork.
    pub(crate) async fn current_height_for_test(&self) -> u64 {
        self.core_state.lock().await.chain_height()
    }

    pub(crate) async fn block_hash_for_test(&self, height: u64) -> Option<String> {
        self.core_state
            .lock()
            .await
            .block_hashes
            .get_hash(height)
            .map(hex::encode)
    }

    /// Send the ring persister's store requests to `outbox` instead of to Dart.
    pub(crate) fn set_ring_outbox_for_test(&mut self, outbox: crate::ring_storage::RingOutbox) {
        self.ring_outbox = outbox;
    }
}

impl WalletActor {
    pub fn new(self_addr: Address<Self>) -> Self {
        let mut _owned_tasks = JoinSet::new();
        _owned_tasks.spawn(Self::listen_to_create_wallet(self_addr.clone()));
        _owned_tasks.spawn(Self::listen_to_balance_requests(self_addr.clone()));
        _owned_tasks.spawn(Self::listen_to_test(self_addr.clone()));
        _owned_tasks.spawn(Self::listen_to_generate_seed(self_addr.clone()));
        _owned_tasks.spawn(Self::listen_to_get_seed_birthday(self_addr.clone()));
        _owned_tasks.spawn(Self::listen_to_get_block_height_from_timestamp(
            self_addr.clone(),
        ));
        _owned_tasks.spawn(Self::listen_to_derive_address(self_addr.clone()));
        _owned_tasks.spawn(Self::listen_to_derive_subaddress(self_addr.clone()));
        _owned_tasks.spawn(Self::listen_to_derive_keys(self_addr.clone()));
        _owned_tasks.spawn(Self::listen_to_scan_block(self_addr.clone()));
        _owned_tasks.spawn(Self::listen_to_query_daemon_height(self_addr.clone()));
        _owned_tasks.spawn(Self::listen_to_start_continuous_scan(self_addr.clone()));
        _owned_tasks.spawn(Self::listen_to_stop_scan(self_addr.clone()));
        _owned_tasks.spawn(Self::listen_to_mempool_scan(self_addr.clone()));
        _owned_tasks.spawn(Self::listen_to_scan_block_multi_wallet());
        _owned_tasks.spawn(Self::listen_to_start_multi_wallet_scan(self_addr.clone()));
        _owned_tasks.spawn(Self::listen_to_restore_wallet_data(self_addr.clone()));
        _owned_tasks.spawn(Self::listen_to_get_block_hashes(self_addr.clone()));
        _owned_tasks.spawn(Self::listen_to_get_pending_state(self_addr.clone()));
        _owned_tasks.spawn(Self::listen_to_convert_bip39_to_legacy(self_addr.clone()));
        _owned_tasks.spawn(Self::listen_to_freeze_output(self_addr.clone()));
        _owned_tasks.spawn(Self::listen_to_thaw_output(self_addr.clone()));
        _owned_tasks.spawn(Self::listen_to_import_keys_file());
        _owned_tasks.spawn(Self::listen_to_export_keys_file());

        WalletActor {
            core_state: std::sync::Arc::new(::tokio::sync::Mutex::new(WalletCore::new())),
            ring_outbox: crate::ring_storage::dart_outbox(),
            address: String::new(),
            seed: None,
            network: None,
            _owned_tasks,
            is_scanning: false,
            active_scan_type: ScanType::None,
            scan_current_height: 0,
            scan_target_height: 0,
            scan_node_url: String::new(),
            scan_seed: Zeroizing::new(String::new()),
            scan_passphrase: Zeroizing::new(String::new()),
            scan_network: String::new(),
            scan_account_lookahead: 0,
            scan_subaddress_lookahead: 0,
            scan_accounts_to_scan: None,
            multi_wallet_scan_current_height: 0,
            multi_wallet_scan_target_height: 0,
            multi_wallet_scan_node_url: String::new(),
            multi_wallet_scan_wallets: Vec::new(),
        }
    }

    /// The core state, for the transaction builder to build and relay with.
    pub(crate) fn shared_state(&self) -> SharedWalletState {
        self.core_state.clone()
    }

    /// Whether `seed` on `network` is a wallet other than the one this actor holds.
    fn holds_a_different_wallet(&self, seed: &str, network: &str) -> bool {
        self.seed.as_deref().is_some_and(|held| held != seed)
            || self.network.as_deref().is_some_and(|held| held != network)
    }

    /// Start over for another wallet. The state belongs to one wallet: its ring database
    /// and the persister that stores it must not carry over to the next, or one wallet's
    /// rings end up in another's storage.
    fn start_another_wallet(&mut self, core_state: &mut WalletCore) {
        *core_state = WalletCore::new();
    }

    /// Load the wallet's stored ring database and set where changes to it are stored.
    ///
    /// The stored blob is opened with the key given and merged into the rings already
    /// held, which is what makes hydrating the same wallet again safe: a load never
    /// replaces the rings held with the blob's. If the merge leaves more than the blob
    /// held, the rings are marked as not stored, and the core stores them before the
    /// next build or relay; if the key has changed, they are to be stored under it.
    ///
    /// If the blob does not open, the two disagree or the key is unusable, the state is
    /// left with no rings loaded and no persister, and the core refuses to build or relay
    /// from it.
    fn restore_rings(
        &mut self,
        core_state: &mut WalletCore,
        storage: RingStorage,
    ) -> Result<(), String> {
        let restored = self.merge_stored_rings(core_state, storage);
        if restored.is_err() {
            self.start_another_wallet(core_state);
        }
        restored
    }

    fn merge_stored_rings(
        &mut self,
        core_state: &mut WalletCore,
        storage: RingStorage,
    ) -> Result<(), String> {
        let mut store = crate::ring_storage::SignalRingPersister::new(
            &storage.wallet_id,
            &storage.key_hex,
            &storage.salt_hex,
            self.ring_outbox.clone(),
        )?;
        // The storage of this same wallet from an earlier load. Another wallet's was
        // dropped with its state before this.
        let held = core_state.ring_store.clone();
        if let Some(held) = &held {
            store.continue_from(held);
        }

        let behind = match storage.encrypted_data.as_deref() {
            // Nothing has been stored for this wallet yet. A wallet not held so far starts
            // from an empty database; one that is held keeps its rings, and they are
            // stored if there are any.
            None => {
                if held.is_none() {
                    core_state
                        .state
                        .restore_ring_database(monero_rust::RingDatabase::default())?;
                }
                !core_state.state.ring_database().is_empty()
            }
            Some(blob) => match store.open(blob) {
                // Merged, never swapped in. Rings held that the blob lacks mean Dart
                // handed back an older blob than the newest, or another writer replaced
                // it; either way what it holds is behind.
                Ok(stored) => {
                    core_state.state.restore_ring_database(stored.clone())?;
                    store.remember(blob);
                    core_state.state.ring_database() != &stored
                }
                // It does not open with this key, but it is a blob this process sealed
                // or loaded for the wallet, under the key in use until now: its contents
                // are rings already held. The key has changed. The key in use stays in
                // use until the rings have been stored under the new one.
                Err(_) if held.as_ref().is_some_and(|held| held.knows(blob)) => {
                    core_state.ring_store_under_new_key = Some(store);
                    return Ok(());
                }
                Err(e) => return Err(e),
            },
        };

        core_state.state.set_ring_persister(Box::new(store.clone()));
        core_state.ring_store = Some(store);
        core_state.ring_store_under_new_key = None;
        if behind {
            core_state.state.mark_rings_unsaved();
        }
        Ok(())
    }

    /// Store rings that changed outside a build: a scan that saw one of the wallet's own
    /// spends, an imported key image. The core stores them itself before a build or a
    /// relay; this keeps storage current in between. A failure is not final, since the
    /// core tries again before anything is sent and refuses to send if that fails too.
    fn persist_rings_soon(&self, core_state: &WalletCore) {
        if !core_state.has_rings_to_store() {
            return;
        }
        let state = self.core_state.clone();
        tokio::spawn(async move {
            let mut state = state.lock().await;
            if let Err(e) = state.store_rings().await {
                log::warn!("[Rings] {e}");
            }
        });
    }

    async fn listen_to_create_wallet(mut self_addr: Address<Self>) {
        let mut receiver = crate::ffi_web::get_create_wallet_request_receiver();
        while let Some(dart_msg) = receiver.recv().await {
            let request = dart_msg;
            let _ = self_addr.notify(request).await;
        }
    }

    async fn listen_to_balance_requests(mut self_addr: Address<Self>) {
        let mut receiver = crate::ffi_web::get_get_balance_request_receiver();
        while let Some(_dart_msg) = receiver.recv().await {
            let _ = self_addr.notify(GetBalanceRequest {}).await;
        }
    }

    async fn listen_to_test(_self_addr: Address<Self>) {
        let mut receiver = crate::ffi_web::get_monero_test_request_receiver();
        while let Some(_dart_msg) = receiver.recv().await {
            let result = "monero-ffi transport works".to_string();
            MoneroTestResponse { result }.send_signal_to_dart();
        }
    }

    async fn listen_to_generate_seed(_self_addr: Address<Self>) {
        use crate::error_codes::ErrorResponse;

        let mut receiver = crate::ffi_web::get_generate_seed_request_receiver();
        while let Some(dart_msg) = receiver.recv().await {
            let request = dart_msg;
            let format = match crate::seed_format::parse_seed_format(&request.seed_type) {
                Ok(format) => format,
                Err(e) => {
                    let err = ErrorResponse::from_string(&e);
                    SeedGeneratedResponse {
                        seed: String::new(),
                        success: false,
                        error: Some(err.message),
                        error_code: Some(err.code),
                        error_hint: err.hint,
                        error_transient: Some(err.transient),
                        restore_height: None,
                    }
                    .send_signal_to_dart();
                    continue;
                }
            };
            match monero_rust::generate_seed(format) {
                Ok(seed) => {
                    let restore_height = if format == monero_rust::SeedFormat::Polyseed {
                        monero_rust::seed_birthday(&seed)
                    } else {
                        None
                    };
                    SeedGeneratedResponse {
                        seed,
                        success: true,
                        error: None,
                        error_code: None,
                        error_hint: None,
                        error_transient: None,
                        restore_height,
                    }
                    .send_signal_to_dart();
                }
                Err(e) => {
                    let err = ErrorResponse::from_string(&e);
                    SeedGeneratedResponse {
                        seed: String::new(),
                        success: false,
                        error: Some(e),
                        error_code: Some(err.code),
                        error_hint: err.hint,
                        error_transient: Some(err.transient),
                        restore_height: None,
                    }
                    .send_signal_to_dart();
                }
            }
        }
    }

    async fn listen_to_get_seed_birthday(_self_addr: Address<Self>) {
        let mut receiver = crate::ffi_web::get_get_seed_birthday_request_receiver();
        while let Some(request) = receiver.recv().await {
            seed_birthday_response(
                &request.seed,
                &request.passphrase,
                request.bip39_account_index,
            )
            .send_signal_to_dart();
        }
    }

    async fn listen_to_get_block_height_from_timestamp(_self_addr: Address<Self>) {
        let mut receiver = crate::ffi_web::get_get_block_height_from_timestamp_request_receiver();
        while let Some(dart_msg) = receiver.recv().await {
            let request = dart_msg;
            match Self::find_block_height_for_timestamp(&request.node_url, request.timestamp).await
            {
                Ok(block_height) => {
                    BlockHeightFromTimestampResponse {
                        block_height,
                        success: true,
                        error: None,
                        error_code: None,
                        error_hint: None,
                        error_transient: None,
                    }
                    .send_signal_to_dart();
                }
                Err(e) => {
                    let err = crate::error_codes::ErrorResponse::from_string(&e);
                    BlockHeightFromTimestampResponse {
                        block_height: 0,
                        success: false,
                        error: Some(e),
                        error_code: Some(err.code),
                        error_hint: err.hint,
                        error_transient: Some(err.transient),
                    }
                    .send_signal_to_dart();
                }
            }
        }
    }

    /// Binary search to find the block height closest to a given timestamp.
    /// Uses JSON-RPC methods (get_block_count, get_block_header_by_height)
    /// which are supported on the /json_rpc endpoint.
    async fn find_block_height_for_timestamp(
        node_url: &str,
        target_timestamp: u64,
    ) -> Result<u64, String> {
        // Ensure we're hitting the /json_rpc endpoint
        let rpc_url = if node_url.ends_with("/json_rpc") {
            node_url.to_string()
        } else {
            format!("{}/json_rpc", node_url.trim_end_matches('/'))
        };

        // Get current chain height via get_block_count (proper JSON-RPC method)
        let height_resp =
            Self::json_rpc_call(&rpc_url, "get_block_count", serde_json::json!({})).await?;
        let max_height = height_resp["count"]
            .as_u64()
            .ok_or_else(|| "Invalid get_block_count response".to_string())?;

        let mut low = 1u64; // skip genesis
        let mut high = max_height.saturating_sub(1);
        let mut best_height = 0u64;
        let mut best_diff = u64::MAX;

        while low <= high {
            let mid = low + (high - low) / 2;

            let header_resp = Self::json_rpc_call(
                &rpc_url,
                "get_block_header_by_height",
                serde_json::json!({"height": mid}),
            )
            .await?;

            let block_timestamp = header_resp["block_header"]["timestamp"]
                .as_u64()
                .ok_or_else(|| format!("No timestamp in block header at height {}", mid))?;

            let diff = block_timestamp.abs_diff(target_timestamp);
            if diff < best_diff {
                best_diff = diff;
                best_height = mid;
            }

            if block_timestamp < target_timestamp {
                low = mid + 1;
            } else if block_timestamp > target_timestamp {
                if mid == 0 {
                    break;
                }
                high = mid - 1;
            } else {
                return Ok(mid);
            }
        }

        Ok(best_height)
    }

    /// Make a JSON-RPC call to a Monero daemon (WASM only; native uses reqwest).
    #[cfg(target_arch = "wasm32")]
    async fn json_rpc_call(
        url: &str,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        use wasm_bindgen::JsCast;
        use wasm_bindgen_futures::JsFuture;
        use web_sys::{Request, RequestCredentials, RequestInit, RequestMode, Response};

        let window = web_sys::window().ok_or("No window object")?;

        let body = serde_json::json!({
            "jsonrpc": "2.0",
            "id": "0",
            "method": method,
            "params": params,
        });
        let body_str = serde_json::to_string(&body).map_err(|e| e.to_string())?;

        let opts = RequestInit::new();
        opts.set_method("POST");
        opts.set_mode(RequestMode::Cors);
        opts.set_credentials(RequestCredentials::SameOrigin);
        opts.set_body(&wasm_bindgen::JsValue::from_str(&body_str));

        let request = Request::new_with_str_and_init(url, &opts)
            .map_err(|e| format!("Request creation failed: {:?}", e))?;
        request
            .headers()
            .set("Content-Type", "application/json")
            .map_err(|e| format!("Header set failed: {:?}", e))?;

        let resp_val = JsFuture::from(window.fetch_with_request(&request))
            .await
            .map_err(|e| format!("Fetch failed: {:?}", e))?;
        let resp: Response = resp_val
            .dyn_into()
            .map_err(|e| format!("Invalid response: {:?}", e))?;

        let text_val = JsFuture::from(resp.text().map_err(|e| format!("{:?}", e))?)
            .await
            .map_err(|e| format!("Read failed: {:?}", e))?;
        let text = text_val.as_string().ok_or("Response not a string")?;

        let json: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;

        if let Some(error) = json.get("error") {
            return Err(format!("RPC error: {}", error));
        }

        json.get("result")
            .cloned()
            .ok_or_else(|| "No 'result' in JSON-RPC response".to_string())
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn json_rpc_call(
        _url: &str,
        _method: &str,
        _params: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        Err("JSON-RPC fetch is only available in the wasm build".to_string())
    }

    async fn listen_to_derive_address(_self_addr: Address<Self>) {
        use crate::error_codes::ErrorResponse;

        let mut receiver = crate::ffi_web::get_derive_address_request_receiver();
        while let Some(dart_msg) = receiver.recv().await {
            let request = dart_msg;
            let resolved = match pre_resolve_bip39(
                &request.seed,
                &request.passphrase,
                request.bip39_account_index,
            ) {
                Ok(s) => s,
                Err(e) => {
                    let err = ErrorResponse::from_string(&e);
                    AddressDerivedResponse {
                        address: String::new(),
                        success: false,
                        error: Some(e),
                        error_code: Some(err.code),
                        error_hint: err.hint,
                        error_transient: Some(err.transient),
                    }
                    .send_signal_to_dart();
                    continue;
                }
            };
            match crate::error_codes::parse_core_network(&request.network).and_then(|network| {
                monero_rust::derive_address(&resolved, network, &request.passphrase)
            }) {
                Ok(address) => {
                    AddressDerivedResponse {
                        address: address.to_string(),
                        success: true,
                        error: None,
                        error_code: None,
                        error_hint: None,
                        error_transient: None,
                    }
                    .send_signal_to_dart();
                }
                Err(e) => {
                    let err = ErrorResponse::from_string(&e);
                    AddressDerivedResponse {
                        address: String::new(),
                        success: false,
                        error: Some(e),
                        error_code: Some(err.code),
                        error_hint: err.hint,
                        error_transient: Some(err.transient),
                    }
                    .send_signal_to_dart();
                }
            }
        }
    }

    async fn listen_to_derive_subaddress(_self_addr: Address<Self>) {
        use crate::error_codes::ErrorResponse;

        let mut receiver = crate::ffi_web::get_derive_subaddress_request_receiver();
        while let Some(dart_msg) = receiver.recv().await {
            let request = dart_msg;
            let resolved = match pre_resolve_bip39(
                &request.seed,
                &request.passphrase,
                request.bip39_account_index,
            ) {
                Ok(s) => s,
                Err(e) => {
                    let err = ErrorResponse::from_string(&e);
                    SubaddressDerivedResponse {
                        address: String::new(),
                        success: false,
                        error: Some(e),
                        error_code: Some(err.code),
                        error_hint: err.hint,
                        error_transient: Some(err.transient),
                    }
                    .send_signal_to_dart();
                    continue;
                }
            };
            match crate::error_codes::parse_core_network(&request.network).and_then(|network| {
                monero_rust::derive_subaddress(
                    &resolved,
                    network,
                    request.account,
                    request.address_index,
                    &request.passphrase,
                )
            }) {
                Ok(address) => {
                    SubaddressDerivedResponse {
                        address: address.to_string(),
                        success: true,
                        error: None,
                        error_code: None,
                        error_hint: None,
                        error_transient: None,
                    }
                    .send_signal_to_dart();
                }
                Err(e) => {
                    let err = ErrorResponse::from_string(&e);
                    SubaddressDerivedResponse {
                        address: String::new(),
                        success: false,
                        error: Some(e),
                        error_code: Some(err.code),
                        error_hint: err.hint,
                        error_transient: Some(err.transient),
                    }
                    .send_signal_to_dart();
                }
            }
        }
    }

    async fn listen_to_derive_keys(_self_addr: Address<Self>) {
        use crate::error_codes::ErrorResponse;

        let mut receiver = crate::ffi_web::get_derive_keys_request_receiver();
        while let Some(dart_msg) = receiver.recv().await {
            let request = dart_msg;
            let resolved = match pre_resolve_bip39(
                &request.seed,
                &request.passphrase,
                request.bip39_account_index,
            ) {
                Ok(s) => s,
                Err(e) => {
                    let err = ErrorResponse::from_string(&e);
                    KeysDerivedResponse {
                        address: String::new(),
                        secret_spend_key: String::new(),
                        secret_view_key: String::new(),
                        public_spend_key: String::new(),
                        public_view_key: String::new(),
                        success: false,
                        error: Some(e),
                        error_code: Some(err.code),
                        error_hint: err.hint,
                        error_transient: Some(err.transient),
                    }
                    .send_signal_to_dart();
                    continue;
                }
            };
            match crate::error_codes::parse_core_network(&request.network).and_then(|network| {
                monero_rust::derive_keys(&resolved, network, &request.passphrase)
            }) {
                Ok(keys) => {
                    KeysDerivedResponse {
                        address: keys.address.to_string(),
                        secret_spend_key: keys
                            .secret_spend_key
                            .as_deref()
                            .map(hex::encode)
                            .unwrap_or_default(),
                        secret_view_key: hex::encode(keys.secret_view_key.as_slice()),
                        public_spend_key: hex::encode(keys.public_spend_key),
                        public_view_key: hex::encode(keys.public_view_key),
                        success: true,
                        error: None,
                        error_code: None,
                        error_hint: None,
                        error_transient: None,
                    }
                    .send_signal_to_dart();
                }
                Err(e) => {
                    let err = ErrorResponse::from_string(&e);
                    KeysDerivedResponse {
                        address: String::new(),
                        secret_spend_key: String::new(),
                        secret_view_key: String::new(),
                        public_spend_key: String::new(),
                        public_view_key: String::new(),
                        success: false,
                        error: Some(e),
                        error_code: Some(err.code),
                        error_hint: err.hint,
                        error_transient: Some(err.transient),
                    }
                    .send_signal_to_dart();
                }
            }
        }
    }

    async fn listen_to_scan_block(mut self_addr: Address<Self>) {
        use crate::error_codes::ErrorResponse;

        let mut receiver = crate::ffi_web::get_scan_block_request_receiver();
        while let Some(dart_msg) = receiver.recv().await {
            let request = dart_msg;

            if let Err(err) = crate::error_codes::Network::parse(&request.network) {
                BlockScanResponse {
                    success: false,
                    error: Some(err.message.clone()),
                    error_code: Some(err.code),
                    error_hint: err.hint,
                    error_transient: Some(err.transient),
                    block_height: request.block_height,
                    block_hash: String::new(),
                    block_timestamp: 0,
                    tx_count: 0,
                    outputs: Vec::new(),
                    daemon_height: 0,
                    spent_key_images: Vec::new(),
                    spent_key_image_tx_hashes: Vec::new(),
                }
                .send_signal_to_dart();
                continue;
            }

            // Captured before the scan, so a wallet loaded while it runs invalidates it.
            let scan_hydration_seq = hydration_seq();

            let seed = match pre_resolve_bip39(
                &request.seed,
                &request.passphrase,
                request.bip39_account_index,
            ) {
                Ok(s) => s,
                Err(e) => {
                    let err = ErrorResponse::from_string(&e);
                    BlockScanResponse {
                        success: false,
                        error: Some(e),
                        error_code: Some(err.code),
                        error_hint: err.hint,
                        error_transient: Some(err.transient),
                        block_height: request.block_height,
                        block_hash: String::new(),
                        block_timestamp: 0,
                        tx_count: 0,
                        outputs: Vec::new(),
                        daemon_height: 0,
                        spent_key_images: Vec::new(),
                        spent_key_image_tx_hashes: Vec::new(),
                    }
                    .send_signal_to_dart();
                    continue;
                }
            };
            let network = request.network.clone();

            let lookahead = monero_rust::compute_lookahead(
                request.account_lookahead,
                request.subaddress_lookahead,
                request.accounts_to_scan.as_deref(),
            );

            match crate::core_rpc::scan_block_for_outputs_with_url_and_lookahead(
                &request.node_url,
                request.block_height,
                &seed,
                &request.network,
                lookahead,
                &request.passphrase,
            )
            .await
            {
                Ok(result) => {
                    let accounts_filter = request
                        .accounts_to_scan
                        .as_ref()
                        .map(|accounts| accounts.iter().copied().collect::<HashSet<u32>>());
                    let filtered_outputs = monero_rust::filter_outputs_by_accounts(
                        result.outputs.iter(),
                        accounts_filter.as_ref(),
                    );
                    let outputs: Vec<OwnedOutput> =
                        filtered_outputs.iter().map(|o| o.into()).collect();

                    let _ = self_addr
                        .notify(StoreOutputs {
                            seed,
                            network,
                            outputs: filtered_outputs.clone(),
                            daemon_height: result.daemon_height,
                            block_hashes: block_id(result.block_height, &result.block_hash)
                                .into_iter()
                                .collect(),
                            spent_rings: spent_rings_of(std::slice::from_ref(&result)),
                            hydration_seq: scan_hydration_seq,
                        })
                        .await;

                    if !result.spent_key_images.is_empty() {
                        let _ = self_addr
                            .notify(UpdateSpentStatus {
                                key_images: result.spent_key_images.clone(),
                                tx_hashes: result.spent_key_image_tx_hashes.clone(),
                                height: result.block_height,
                            })
                            .await;
                    }

                    BlockScanResponse {
                        success: true,
                        error: None,
                        error_code: None,
                        error_hint: None,
                        error_transient: None,
                        block_height: result.block_height,
                        block_hash: result.block_hash,
                        block_timestamp: result.block_timestamp,
                        tx_count: result.tx_count as u32,
                        outputs,
                        daemon_height: result.daemon_height,
                        spent_key_images: result.spent_key_images.clone(),
                        spent_key_image_tx_hashes: result.spent_key_image_tx_hashes.clone(),
                    }
                    .send_signal_to_dart();
                }
                Err(e) => {
                    let err = ErrorResponse::from_string(&e);
                    BlockScanResponse {
                        success: false,
                        error: Some(e),
                        error_code: Some(err.code),
                        error_hint: err.hint,
                        error_transient: Some(err.transient),
                        block_height: request.block_height,
                        block_hash: String::new(),
                        block_timestamp: 0,
                        tx_count: 0,
                        outputs: Vec::new(),
                        daemon_height: 0,
                        spent_key_images: Vec::new(),
                        spent_key_image_tx_hashes: Vec::new(),
                    }
                    .send_signal_to_dart();
                }
            }
        }
    }

    async fn listen_to_query_daemon_height(mut self_addr: Address<Self>) {
        let mut receiver = crate::ffi_web::get_query_daemon_height_request_receiver();
        while let Some(dart_msg) = receiver.recv().await {
            let request = dart_msg;

            match crate::core_rpc::get_daemon_height(&request.node_url).await {
                Ok(height) => {
                    let _ = self_addr.notify(SetDaemonHeight { height }).await;

                    DaemonHeightResponse {
                        success: true,
                        error: None,
                        error_code: None,
                        error_hint: None,
                        error_transient: None,
                        daemon_height: height,
                    }
                    .send_signal_to_dart();
                }
                Err(e) => {
                    let err = crate::error_codes::ErrorResponse::from_string(&e);
                    DaemonHeightResponse {
                        success: false,
                        error: Some(e),
                        error_code: Some(err.code),
                        error_hint: err.hint,
                        error_transient: Some(err.transient),
                        daemon_height: 0,
                    }
                    .send_signal_to_dart();
                }
            }
        }
    }

    async fn listen_to_start_continuous_scan(mut self_addr: Address<Self>) {
        use crate::error_codes::ErrorResponse;

        let mut receiver = crate::ffi_web::get_start_continuous_scan_request_receiver();
        while let Some(dart_msg) = receiver.recv().await {
            let request = dart_msg;

            if let Err(err) = crate::error_codes::Network::parse(&request.network) {
                BlockScanResponse {
                    success: false,
                    error: Some(err.message.clone()),
                    error_code: Some(err.code),
                    error_hint: err.hint,
                    error_transient: Some(err.transient),
                    block_height: request.start_height,
                    block_hash: String::new(),
                    block_timestamp: 0,
                    tx_count: 0,
                    outputs: Vec::new(),
                    daemon_height: 0,
                    spent_key_images: Vec::new(),
                    spent_key_image_tx_hashes: Vec::new(),
                }
                .send_signal_to_dart();
                continue;
            }

            let resolved_seed = match pre_resolve_bip39(
                &request.seed,
                &request.passphrase,
                request.bip39_account_index,
            ) {
                Ok(s) => s,
                Err(e) => {
                    let err = ErrorResponse::from_string(&e);
                    BlockScanResponse {
                        success: false,
                        error: Some(e),
                        error_code: Some(err.code),
                        error_hint: err.hint,
                        error_transient: Some(err.transient),
                        block_height: request.start_height,
                        block_hash: String::new(),
                        block_timestamp: 0,
                        tx_count: 0,
                        outputs: Vec::new(),
                        daemon_height: 0,
                        spent_key_images: Vec::new(),
                        spent_key_image_tx_hashes: Vec::new(),
                    }
                    .send_signal_to_dart();
                    continue;
                }
            };
            let _ = self_addr
                .notify(StartContinuousScan {
                    node_url: request.node_url,
                    start_height: request.start_height,
                    seed: Zeroizing::new(resolved_seed),
                    passphrase: Zeroizing::new(request.passphrase),
                    network: request.network,
                    account_lookahead: request.account_lookahead,
                    subaddress_lookahead: request.subaddress_lookahead,
                    accounts_to_scan: request.accounts_to_scan,
                    allow_insecure_http: request.allow_insecure_http,
                })
                .await;
        }
    }

    async fn listen_to_stop_scan(mut self_addr: Address<Self>) {
        let mut receiver = crate::ffi_web::get_stop_scan_request_receiver();
        while let Some(_dart_msg) = receiver.recv().await {
            let _ = self_addr.notify(StopScan).await;
        }
    }

    async fn listen_to_mempool_scan(self_addr: Address<Self>) {
        use crate::error_codes::ErrorResponse;

        let mut receiver = crate::ffi_web::get_mempool_scan_request_receiver();
        while let Some(dart_msg) = receiver.recv().await {
            let request = dart_msg;

            if let Err(err) = crate::error_codes::Network::parse(&request.network) {
                MempoolScanResponse {
                    success: false,
                    error: Some(err.message.clone()),
                    error_code: Some(err.code),
                    error_hint: err.hint,
                    error_transient: Some(err.transient),
                    tx_count: 0,
                    outputs: Vec::new(),
                    spent_key_images: Vec::new(),
                    spent_key_image_tx_hashes: Vec::new(),
                }
                .send_signal_to_dart();
                continue;
            }

            let resolved_seed = match pre_resolve_bip39(
                &request.seed,
                &request.passphrase,
                request.bip39_account_index,
            ) {
                Ok(s) => s,
                Err(e) => {
                    let err = ErrorResponse::from_string(&e);
                    MempoolScanResponse {
                        success: false,
                        error: Some(e),
                        error_code: Some(err.code),
                        error_hint: err.hint,
                        error_transient: Some(err.transient),
                        tx_count: 0,
                        outputs: Vec::new(),
                        spent_key_images: Vec::new(),
                        spent_key_image_tx_hashes: Vec::new(),
                    }
                    .send_signal_to_dart();
                    continue;
                }
            };
            let mut addr = self_addr.clone();

            spawn_local(async move {
                match crate::core_rpc::scan_mempool_for_outputs_with_account_lookahead(
                    &request.node_url,
                    &resolved_seed,
                    &request.network,
                    request.account_lookahead,
                    request.subaddress_lookahead,
                    request.accounts_to_scan.as_deref(),
                    &request.passphrase,
                )
                .await
                {
                    Ok(result) => {
                        let outputs: Vec<OwnedOutput> = result
                            .outputs
                            .iter()
                            .map(|o| {
                                let mut out: OwnedOutput = o.into();
                                out.block_height = 0; // Unconfirmed - in mempool
                                out
                            })
                            .collect();

                        let spent_key_images = result.spent_key_images.clone();

                        MempoolScanResponse {
                            success: true,
                            error: None,
                            error_code: None,
                            error_hint: None,
                            error_transient: None,
                            tx_count: result.tx_count as u32,
                            outputs,
                            spent_key_images: result.spent_key_images,
                            spent_key_image_tx_hashes: result.spent_key_image_tx_hashes,
                        }
                        .send_signal_to_dart();

                        if !spent_key_images.is_empty() {
                            // Track mempool-detected spends as pending
                            let _ = addr
                                .notify(AddMempoolPendingSpends {
                                    key_images: spent_key_images.clone(),
                                })
                                .await;
                            let _ = addr
                                .notify(CheckMempoolConflicts {
                                    key_images: spent_key_images,
                                })
                                .await;
                        }
                    }
                    Err(e) => {
                        let err = crate::error_codes::ErrorResponse::from_string(&e);
                        MempoolScanResponse {
                            success: false,
                            error: Some(e),
                            error_code: Some(err.code),
                            error_hint: err.hint,
                            error_transient: Some(err.transient),
                            tx_count: 0,
                            outputs: Vec::new(),
                            spent_key_images: Vec::new(),
                            spent_key_image_tx_hashes: Vec::new(),
                        }
                        .send_signal_to_dart();
                    }
                }
            });
        }
    }

    async fn listen_to_scan_block_multi_wallet() {
        let mut receiver = crate::ffi_web::get_scan_block_multi_wallet_request_receiver();
        while let Some(dart_msg) = receiver.recv().await {
            let request = dart_msg;

            // Pre-resolve all wallet seeds before spawning async task
            let mut resolved_seeds = Vec::new();
            let mut resolved_networks = Vec::new();
            let mut resolve_err = None;
            for w in &request.wallets {
                let resolved = pre_resolve_bip39(&w.seed, &w.passphrase, w.bip39_account_index);
                let network = crate::error_codes::parse_core_network(&w.network);
                match (resolved, network) {
                    (Ok(seed), Ok(network)) => {
                        resolved_seeds.push(seed);
                        resolved_networks.push(network);
                    }
                    (Err(error), _) | (_, Err(error)) => {
                        resolve_err = Some(error);
                        break;
                    }
                }
            }
            if let Some(e) = resolve_err {
                let err = crate::error_codes::ErrorResponse::from_string(&e);
                MultiWalletScanResponse {
                    success: false,
                    error: Some(e),
                    error_code: Some(err.code),
                    error_hint: err.hint,
                    error_transient: Some(err.transient),
                    block_height: request.block_height,
                    block_hash: String::new(),
                    block_timestamp: 0,
                    tx_count: 0,
                    daemon_height: 0,
                    spent_key_images: Vec::new(),
                    spent_key_image_tx_hashes: Vec::new(),
                    wallet_results: Vec::new(),
                }
                .send_signal_to_dart();
                continue;
            }

            spawn_local(async move {
                // Convert wallet configs to the format expected by the scanner
                let wallet_configs: Vec<monero_rust::WalletScanConfig> = request
                    .wallets
                    .iter()
                    .enumerate()
                    .map(|(i, w)| monero_rust::WalletScanConfig {
                        mnemonic: resolved_seeds[i].clone(),
                        network: resolved_networks[i],
                        lookahead: monero_rust::compute_lookahead(
                            w.account_lookahead,
                            w.subaddress_lookahead,
                            w.accounts_to_scan.as_deref(),
                        ),
                        passphrase: w.passphrase.clone(),
                    })
                    .collect();

                match crate::core_rpc::scan_block_multi_wallet_with_url(
                    &request.node_url,
                    request.block_height,
                    wallet_configs,
                )
                .await
                {
                    Ok(result) => {
                        // Convert each wallet's results
                        let wallet_results: Vec<WalletScanResult> = result
                            .wallet_results
                            .into_iter()
                            .map(|(address, wallet_data)| {
                                let outputs =
                                    wallet_data.outputs.iter().map(|o| o.into()).collect();

                                WalletScanResult { address, outputs }
                            })
                            .collect();

                        MultiWalletScanResponse {
                            success: true,
                            error: None,
                            error_code: None,
                            error_hint: None,
                            error_transient: None,
                            block_height: result.block_height,
                            block_hash: result.block_hash,
                            block_timestamp: result.block_timestamp,
                            tx_count: result.tx_count as u32,
                            daemon_height: result.daemon_height,
                            spent_key_images: result.spent_key_images,
                            spent_key_image_tx_hashes: result.spent_key_image_tx_hashes,
                            wallet_results,
                        }
                        .send_signal_to_dart();
                    }
                    Err(e) => {
                        let err = crate::error_codes::ErrorResponse::from_string(&e);
                        MultiWalletScanResponse {
                            success: false,
                            error: Some(e),
                            error_code: Some(err.code),
                            error_hint: err.hint,
                            error_transient: Some(err.transient),
                            block_height: request.block_height,
                            block_hash: String::new(),
                            block_timestamp: 0,
                            tx_count: 0,
                            daemon_height: 0,
                            spent_key_images: Vec::new(),
                            spent_key_image_tx_hashes: Vec::new(),
                            wallet_results: Vec::new(),
                        }
                        .send_signal_to_dart();
                    }
                }
            });
        }
    }

    async fn listen_to_start_multi_wallet_scan(self_addr: Address<Self>) {
        let mut receiver = crate::ffi_web::get_start_multi_wallet_scan_request_receiver();
        while let Some(dart_msg) = receiver.recv().await {
            let request = dart_msg;

            // Pre-resolve all wallet seeds
            let mut resolved_wallets = Vec::new();
            let mut resolve_err = None;
            for w in &request.wallets {
                let resolved = pre_resolve_bip39(&w.seed, &w.passphrase, w.bip39_account_index);
                let network = crate::error_codes::parse_core_network(&w.network);
                match (resolved, network) {
                    (Ok(s), Ok(_)) => resolved_wallets.push(WalletConfig {
                        seed: s,
                        network: w.network.clone(),
                        account_lookahead: w.account_lookahead,
                        subaddress_lookahead: w.subaddress_lookahead,
                        accounts_to_scan: w.accounts_to_scan.clone(),
                        passphrase: w.passphrase.clone(),
                        bip39_account_index: 0,
                    }),
                    (Err(e), _) | (_, Err(e)) => {
                        resolve_err = Some(e);
                        break;
                    }
                }
            }
            if let Some(e) = resolve_err {
                let msg = format!("Invalid wallet configuration: {}", e);
                let err = crate::error_codes::ErrorResponse::from_string(&msg);
                MultiWalletScanResponse {
                    success: false,
                    error: Some(msg),
                    error_code: Some(err.code),
                    error_hint: err.hint,
                    error_transient: Some(err.transient),
                    block_height: 0,
                    block_hash: String::new(),
                    block_timestamp: 0,
                    tx_count: 0,
                    daemon_height: 0,
                    spent_key_images: Vec::new(),
                    spent_key_image_tx_hashes: Vec::new(),
                    wallet_results: Vec::new(),
                }
                .send_signal_to_dart();
                continue;
            }

            let node_url = request.node_url.clone();
            let start_height = request.start_height;
            let wallets = resolved_wallets;
            let mut self_addr_clone = self_addr.clone();

            // Spawn task to get daemon height and start scanning
            spawn_local(async move {
                bump_generation();

                match crate::core_rpc::get_daemon_height(&node_url).await {
                    Ok(daemon_height) => {
                        // Initialize multi-wallet scanning state
                        let _ = self_addr_clone
                            .notify(UpdateMultiWalletScanState {
                                is_scanning: true,
                                current_height: start_height,
                                target_height: daemon_height,
                                node_url: node_url.clone(),
                                wallets,
                            })
                            .await;

                        // Send initial progress
                        SyncProgressResponse {
                            current_height: start_height,
                            daemon_height,
                            is_synced: start_height >= daemon_height,
                            is_scanning: true,
                        }
                        .send_signal_to_dart();

                        // Start scanning
                        let _ = self_addr_clone.notify(ContinueMultiWalletScan).await;
                    }
                    Err(e) => {
                        let msg = format!("Failed to get daemon height: {}", e);
                        let err = crate::error_codes::ErrorResponse::from_string(&msg);
                        MultiWalletScanResponse {
                            success: false,
                            error: Some(msg),
                            error_code: Some(err.code),
                            error_hint: err.hint,
                            error_transient: Some(err.transient),
                            block_height: 0,
                            block_hash: String::new(),
                            block_timestamp: 0,
                            tx_count: 0,
                            daemon_height: 0,
                            spent_key_images: Vec::new(),
                            spent_key_image_tx_hashes: Vec::new(),
                            wallet_results: Vec::new(),
                        }
                        .send_signal_to_dart();
                    }
                }
            });
        }
    }

    async fn listen_to_restore_wallet_data(mut self_addr: Address<Self>) {
        let mut receiver = crate::ffi_web::get_restore_wallet_data_request_receiver();
        while let Some(dart_msg) = receiver.recv().await {
            let msg = dart_msg;
            let resolved_seed =
                match pre_resolve_bip39(&msg.seed, &msg.passphrase, msg.bip39_account_index) {
                    Ok(s) => s,
                    Err(_e) => msg.seed.clone(), // Fall through; RestoreOutputs just stores seed
                };
            let outputs: Vec<monero_rust::WalletOutput> =
                msg.outputs.into_iter().map(|o| o.into()).collect();
            let _ = self_addr
                .notify(RestoreOutputs {
                    request_id: msg.request_id,
                    seed: resolved_seed,
                    network: msg.network,
                    outputs,
                    daemon_height: msg.daemon_height,
                    current_height: msg.current_height,
                    block_hashes_json: msg.block_hashes_json,
                    pending_state_json: msg.pending_state_json,
                    ring_storage: msg.ring_storage,
                })
                .await;
        }
    }

    async fn listen_to_get_block_hashes(mut self_addr: Address<Self>) {
        let mut receiver = crate::ffi_web::get_get_block_hashes_request_receiver();
        while let Some(_dart_msg) = receiver.recv().await {
            let _ = self_addr.notify(GetBlockHashesMsg).await;
        }
    }

    async fn listen_to_get_pending_state(mut self_addr: Address<Self>) {
        let mut receiver = crate::ffi_web::get_get_pending_state_request_receiver();
        while let Some(_dart_msg) = receiver.recv().await {
            let _ = self_addr.notify(GetPendingStateMsg).await;
        }
    }

    async fn listen_to_convert_bip39_to_legacy(_self_addr: Address<Self>) {
        use crate::error_codes::ErrorResponse;

        let mut receiver = crate::ffi_web::get_convert_bip39_to_legacy_request_receiver();
        while let Some(dart_msg) = receiver.recv().await {
            let request = dart_msg;
            match monero_rust::bip39_to_legacy_mnemonic(
                &request.bip39_mnemonic,
                &request.passphrase,
                request.account_index,
            ) {
                Ok(legacy) => {
                    Bip39LegacySeedResponse {
                        legacy_seed: legacy,
                        success: true,
                        error: None,
                        error_code: None,
                        error_hint: None,
                        error_transient: None,
                    }
                    .send_signal_to_dart();
                }
                Err(e) => {
                    let err = ErrorResponse::from_string(&e);
                    Bip39LegacySeedResponse {
                        legacy_seed: String::new(),
                        success: false,
                        error: Some(e),
                        error_code: Some(err.code),
                        error_hint: err.hint,
                        error_transient: Some(err.transient),
                    }
                    .send_signal_to_dart();
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct RestoreOutputs {
    pub(crate) request_id: String,
    pub(crate) seed: String,
    pub(crate) network: String,
    pub(crate) outputs: Vec<monero_rust::WalletOutput>,
    pub(crate) daemon_height: u64,
    pub(crate) current_height: u64,
    pub(crate) block_hashes_json: Option<String>,
    pub(crate) pending_state_json: Option<String>,
    /// Where this wallet's ring database is stored and what is stored there. Without it
    /// the actor holds the wallet for scanning and balances but cannot send from it.
    pub(crate) ring_storage: Option<RingStorage>,
}

#[derive(Debug, Clone)]
struct GetBlockHashesMsg;

#[derive(Debug, Clone)]
struct GetPendingStateMsg;

#[async_trait]
impl Notifiable<RestoreOutputs> for WalletActor {
    async fn notify(&mut self, msg: RestoreOutputs, _ctx: &Context<Self>) {
        let request_id = msg.request_id;
        let shared = self.core_state.clone();
        let mut core_state = shared.lock().await;

        // A *different* wallet is being loaded into the actor, so anything a scan started
        // before now finds belongs to the wallet that was here before it, not to this one.
        //
        // Only when it differs. The send path re-hydrates the actor with the wallet it is
        // already scanning before every transaction, and treating that as a wallet change
        // would throw away the scan's own results each time a user sends.
        //
        // A wallet stored under another id is a different wallet too, whatever its seed:
        // its rings are stored somewhere else.
        let is_a_different_wallet = self.holds_a_different_wallet(&msg.seed, &msg.network)
            || msg.ring_storage.as_ref().is_some_and(|storage| {
                core_state
                    .ring_store
                    .as_ref()
                    .is_some_and(|held| held.wallet_id() != storage.wallet_id)
            });
        if is_a_different_wallet {
            bump_hydration_seq();
        }
        log::info!(
            "[RestoreOutputs] outputs={}, daemon_height={}, current_height={}, has_block_hashes={}",
            msg.outputs.len(),
            msg.daemon_height,
            msg.current_height,
            msg.block_hashes_json.is_some()
        );
        if is_a_different_wallet {
            self.start_another_wallet(&mut core_state);
        }
        self.seed = Some(Zeroizing::new(msg.seed));
        self.network = Some(msg.network);

        // The rings first: loading outputs into a state whose stored rings have not been
        // loaded marks it as one the core must not store rings from.
        let rings_restored = match msg.ring_storage {
            Some(storage) => self.restore_rings(&mut core_state, storage),
            None => Ok(()),
        };
        core_state.daemon_height = msg.daemon_height;
        // `current_height` on the wire is where scanning resumes, as the scan reports it:
        // one past the last block scanned. The core keeps the last block scanned.
        core_state.current_height = msg.current_height.saturating_sub(1);
        core_state.replace_outputs(msg.outputs);

        if let Some(json) = msg.block_hashes_json {
            match serde_json::from_str::<monero_rust::BlockHashChain>(&json) {
                Ok(chain) => {
                    core_state.block_hashes = chain;
                    log::info!("[RestoreOutputs] Block hash chain restored");
                }
                Err(e) => {
                    log::error!("[RestoreOutputs] Failed to deserialize block hashes: {}", e);
                }
            }
        }

        if let Some(json) = msg.pending_state_json {
            #[derive(serde::Deserialize)]
            struct PendingStateBlob {
                #[serde(default)]
                pending_spends: std::collections::HashMap<String, monero_rust::PendingSpend>,
                #[serde(default)]
                tracked_transactions:
                    std::collections::HashMap<String, monero_rust::TrackedTransaction>,
            }
            match serde_json::from_str::<PendingStateBlob>(&json) {
                Ok(blob) => {
                    let now = current_time_secs();
                    core_state.restore_pending_spends(blob.pending_spends, now);
                    core_state.restore_tracked_transactions(blob.tracked_transactions);
                    log::info!("[RestoreOutputs] Pending state restored");
                }
                Err(e) => {
                    log::error!(
                        "[RestoreOutputs] Failed to deserialize pending state: {}",
                        e
                    );
                }
            }
        }

        // A load can find them too: rings learned from the chain before the stored ones
        // were loaded.
        report_ring_conflicts(&mut core_state);
        let rings_to_store = core_state.has_rings_to_store();
        drop(core_state);

        // The answer waits for the rings to be stored when the load left something to
        // store: a change of key, rings the blob handed over did not have. Dart can then
        // take a success to mean its blob is the rings held, under the key it gave.
        match rings_restored {
            Ok(()) if rings_to_store => {
                tokio::spawn(async move {
                    let stored = shared.lock().await.store_rings().await;
                    restored_response(request_id, stored).send_signal_to_dart();
                });
            }
            restored => restored_response(request_id, restored).send_signal_to_dart(),
        }
    }
}

/// The answer to a load: whether the wallet's rings are loaded and stored.
pub(crate) fn restored_response(
    request_id: String,
    rings: Result<(), String>,
) -> WalletDataRestoredResponse {
    match rings {
        Ok(()) => WalletDataRestoredResponse {
            request_id,
            success: true,
            error: None,
            error_code: None,
            error_hint: None,
            error_transient: None,
        },
        Err(e) => {
            log::error!("[RestoreOutputs] Ring database not restored: {}", e);
            let err = crate::error_codes::ErrorResponse::from_string(&format!(
                "Ring database not restored: {e}"
            ));
            WalletDataRestoredResponse {
                request_id,
                success: false,
                error: Some(err.message),
                error_code: Some(err.code),
                error_hint: err.hint,
                error_transient: Some(err.transient),
            }
        }
    }
}

#[async_trait]
impl Notifiable<GetPendingStateMsg> for WalletActor {
    async fn notify(&mut self, _msg: GetPendingStateMsg, _ctx: &Context<Self>) {
        #[derive(serde::Serialize)]
        struct PendingStateBlob<'a> {
            pending_spends: &'a std::collections::HashMap<String, monero_rust::PendingSpend>,
            tracked_transactions:
                &'a std::collections::HashMap<String, monero_rust::TrackedTransaction>,
        }
        let json_result = {
            let core_state = self.core_state.lock().await;
            serde_json::to_string(&PendingStateBlob {
                pending_spends: core_state.pending_spends(),
                tracked_transactions: core_state.tracked_transactions(),
            })
        };
        match json_result {
            Ok(json) => {
                PendingStateResponse {
                    success: true,
                    error: None,
                    error_code: None,
                    error_hint: None,
                    error_transient: None,
                    pending_state_json: Some(json),
                }
                .send_signal_to_dart();
            }
            Err(e) => {
                PendingStateResponse {
                    success: false,
                    error: Some(format!("Failed to serialize pending state: {}", e)),
                    error_code: Some(crate::error_codes::ERR_SERIALIZATION),
                    error_hint: None,
                    error_transient: Some(false),
                    pending_state_json: None,
                }
                .send_signal_to_dart();
            }
        }
    }
}

#[async_trait]
impl Notifiable<GetBlockHashesMsg> for WalletActor {
    async fn notify(&mut self, _msg: GetBlockHashesMsg, _ctx: &Context<Self>) {
        let json_result = serde_json::to_string(&self.core_state.lock().await.block_hashes);
        match json_result {
            Ok(json) => {
                BlockHashesResponse {
                    success: true,
                    error: None,
                    error_code: None,
                    error_hint: None,
                    error_transient: None,
                    block_hashes_json: Some(json),
                }
                .send_signal_to_dart();
            }
            Err(e) => {
                BlockHashesResponse {
                    success: false,
                    error: Some(format!("Failed to serialize block hashes: {}", e)),
                    error_code: Some(crate::error_codes::ERR_SERIALIZATION),
                    error_hint: None,
                    error_transient: Some(false),
                    block_hashes_json: None,
                }
                .send_signal_to_dart();
            }
        }
    }
}

#[async_trait]
impl Notifiable<CreateWalletRequest> for WalletActor {
    async fn notify(&mut self, msg: CreateWalletRequest, _ctx: &Context<Self>) {
        self.address = format!("4{}_placeholder", msg.network);
        WalletCreatedResponse {
            address: self.address.clone(),
        }
        .send_signal_to_dart();
    }
}

#[async_trait]
impl Notifiable<UpdateBalance> for WalletActor {
    async fn notify(&mut self, _msg: UpdateBalance, _ctx: &Context<Self>) {
        // Balance is now computed from core_state, no-op
    }
}

#[async_trait]
impl Notifiable<GetBalanceRequest> for WalletActor {
    async fn notify(&mut self, _msg: GetBalanceRequest, _ctx: &Context<Self>) {
        let bal = self.core_state.lock().await.balance();
        BalanceResponse {
            confirmed: bal.confirmed,
            unconfirmed: bal.unconfirmed,
            pending_spend: bal.pending_spend,
        }
        .send_signal_to_dart();
    }
}
#[async_trait]
impl Notifiable<StoreOutputs> for WalletActor {
    async fn notify(&mut self, msg: StoreOutputs, _ctx: &Context<Self>) {
        // Which wallet was this scanned for? Until now nothing asked: the handler set
        // self.seed from the batch and appended its outputs, so a batch that came back
        // after another wallet was loaded overwrote the seed and credited that wallet
        // with outputs it does not own - and advanced its scanned height past blocks it
        // never saw.
        if msg.hydration_seq < hydration_seq() {
            log::warn!(
                "[StoreOutputs] dropping {} output(s) and {} block hash(es) from a scan \
                 started before the current wallet was loaded",
                msg.outputs.len(),
                msg.block_hashes.len()
            );
            return;
        }
        let shared = self.core_state.clone();
        let mut core_state = shared.lock().await;
        // A batch for a wallet other than the one held starts that wallet's state. Adding
        // it to the state in hand would put its outputs, and the rings of its spends,
        // into the other wallet and into that wallet's ring storage.
        if self.holds_a_different_wallet(&msg.seed, &msg.network) {
            self.start_another_wallet(&mut core_state);
        }
        log::info!(
            "[StoreOutputs] new_outputs={}, daemon_height={}, total_after={}, block_hashes={}",
            msg.outputs.len(),
            msg.daemon_height,
            core_state.outputs().len() + msg.outputs.len(),
            msg.block_hashes.len()
        );
        self.seed = Some(Zeroizing::new(msg.seed));
        self.network = Some(msg.network);
        core_state.daemon_height = msg.daemon_height;
        core_state.add_outputs(msg.outputs);
        // After the outputs: a spend in the batch can be of an output the batch brought.
        let (spent_key_images, spent_rings): (Vec<String>, Vec<Vec<u64>>) =
            msg.spent_rings.into_iter().unzip();
        core_state.learn_spent_rings(&spent_key_images, &spent_rings);
        report_ring_conflicts(&mut core_state);
        for (height, hash) in msg.block_hashes {
            core_state.record_block_hash(height, hash);
            // The wallet's own height: what an output's unlock is measured against. It
            // moves with every block scanned, not only with the ones that paid it.
            core_state.current_height = core_state.current_height.max(height);
        }
        core_state.block_hashes.compact();
        self.persist_rings_soon(&core_state);
    }
}

#[async_trait]
impl Notifiable<RecordBlockHashes> for WalletActor {
    async fn notify(&mut self, msg: RecordBlockHashes, _ctx: &Context<Self>) {
        let mut core_state = self.core_state.lock().await;
        for (height, hash) in msg.block_hashes {
            core_state.record_block_hash(height, hash);
            core_state.current_height = core_state.current_height.max(height);
        }
        core_state.block_hashes.compact();
        if msg.daemon_height > core_state.daemon_height {
            core_state.daemon_height = msg.daemon_height;
        }
    }
}

#[async_trait]
impl Handler<GetWalletData> for WalletActor {
    type Result = WalletData;

    async fn handle(&mut self, _msg: GetWalletData, _ctx: &Context<Self>) -> Self::Result {
        let core_state = self.core_state.lock().await;
        WalletData {
            seed: self.seed.as_deref().map(String::from),
            network: self.network.clone(),
            outputs: core_state.outputs().to_vec(),
        }
    }
}

#[async_trait]
impl Notifiable<MarkOutputsSpent> for WalletActor {
    async fn notify(&mut self, msg: MarkOutputsSpent, _ctx: &Context<Self>) {
        self.core_state
            .lock()
            .await
            .mark_spent_by_output_keys(&msg.output_keys);
    }
}

#[async_trait]
impl Handler<UpdateOutputKeyImages> for WalletActor {
    type Result = Result<usize, String>;

    async fn handle(&mut self, msg: UpdateOutputKeyImages, _ctx: &Context<Self>) -> Self::Result {
        // Sorting into monero's export order, verifying and assigning are one call.
        // Sorting the output vector invalidates `WalletState`'s key_image -> index map,
        // so doing that separately leaves every later lookup by key image - freezing,
        // marking spent, confirming a pending spend - landing on the wrong output. And
        // the verification has to happen here because this is where the pairing is
        // decided: each ring signature is checked against the public key of the output
        // it actually lands on - at `offset + n`, not `n` - as monero does.
        let mut core_state = self.core_state.lock().await;
        let result = core_state.assign_verified_key_images_in_export_order(&msg.import);
        match &result {
            Ok(count) => log::info!(
                "[UpdateOutputKeyImages] assigned {} key images from output {} to {} outputs",
                count,
                msg.import.offset,
                core_state.outputs().len()
            ),
            Err(e) => log::warn!("[UpdateOutputKeyImages] refused the import: {}", e),
        }
        // An output that just learned its key image may bring a ring with it.
        self.persist_rings_soon(&core_state);
        result
    }
}

#[async_trait]
impl Notifiable<UpdateScanState> for WalletActor {
    async fn notify(&mut self, msg: UpdateScanState, ctx: &Context<Self>) {
        // If multi-wallet scan is active, stop it first to allow transition
        if self.is_scanning && self.active_scan_type == ScanType::MultiWallet {
            log::info!("Stopping multi-wallet scan to transition to single-wallet scan");

            // Stop the multi-wallet scan
            self.notify(StopScan {}, ctx).await;
        }

        self.is_scanning = msg.is_scanning;
        self.active_scan_type = if msg.is_scanning {
            ScanType::SingleWallet
        } else {
            ScanType::None
        };
        self.scan_current_height = msg.current_height;
        self.scan_target_height = msg.target_height;
        self.scan_node_url = msg.node_url;
        self.scan_seed = msg.seed;
        self.scan_passphrase = msg.passphrase;
        self.scan_network = msg.network;
        self.scan_account_lookahead = msg.account_lookahead;
        self.scan_subaddress_lookahead = msg.subaddress_lookahead;
        self.scan_accounts_to_scan = msg.accounts_to_scan;
    }
}

#[async_trait]
impl Notifiable<UpdateMultiWalletScanState> for WalletActor {
    async fn notify(&mut self, msg: UpdateMultiWalletScanState, ctx: &Context<Self>) {
        // If single-wallet scan is active, stop it first to allow transition
        if self.is_scanning && self.active_scan_type == ScanType::SingleWallet {
            log::info!("Stopping single-wallet scan to transition to multi-wallet scan");

            // Stop the single-wallet scan
            self.notify(StopScan {}, ctx).await;
        }

        self.is_scanning = msg.is_scanning;
        self.active_scan_type = if msg.is_scanning {
            ScanType::MultiWallet
        } else {
            ScanType::None
        };
        self.multi_wallet_scan_current_height = msg.current_height;
        self.multi_wallet_scan_target_height = msg.target_height;
        self.multi_wallet_scan_node_url = msg.node_url;
        self.multi_wallet_scan_wallets = msg.wallets;
        let mut core_state = self.core_state.lock().await;
        if msg.target_height > core_state.daemon_height {
            core_state.daemon_height = msg.target_height;
        }
    }
}

#[async_trait]
impl Notifiable<StartContinuousScan> for WalletActor {
    async fn notify(&mut self, msg: StartContinuousScan, ctx: &Context<Self>) {
        let node_url = msg.node_url.clone();
        let start_height = msg.start_height;
        let seed = msg.seed.clone();
        let passphrase = msg.passphrase.clone();
        let network = msg.network.clone();
        let account_lookahead = msg.account_lookahead;
        let subaddress_lookahead = msg.subaddress_lookahead;
        let allow_insecure_http = msg.allow_insecure_http;
        let mut self_addr = ctx.address();

        spawn_local(async move {
            // Validate URL for network BEFORE bump_generation (per RPCS-01)
            let parsed_network = match crate::error_codes::Network::parse(&network) {
                Ok(n) => n,
                Err(err) => {
                    BlockScanResponse {
                        success: false,
                        error: Some(err.message.clone()),
                        error_code: Some(err.code),
                        error_hint: err.hint,
                        error_transient: Some(err.transient),
                        block_height: 0,
                        block_hash: String::new(),
                        block_timestamp: 0,
                        tx_count: 0,
                        outputs: Vec::new(),
                        daemon_height: 0,
                        spent_key_images: Vec::new(),
                        spent_key_image_tx_hashes: Vec::new(),
                    }
                    .send_signal_to_dart();
                    return;
                }
            };
            if let Err(err) = crate::error_codes::validate_node_url_for_network(
                &node_url,
                parsed_network,
                allow_insecure_http,
            ) {
                BlockScanResponse {
                    success: false,
                    error: Some(err.message.clone()),
                    error_code: Some(err.code),
                    error_hint: err.hint,
                    error_transient: Some(err.transient),
                    block_height: 0,
                    block_hash: String::new(),
                    block_timestamp: 0,
                    tx_count: 0,
                    outputs: Vec::new(),
                    daemon_height: 0,
                    spent_key_images: Vec::new(),
                    spent_key_image_tx_hashes: Vec::new(),
                }
                .send_signal_to_dart();
                return;
            }

            bump_generation();

            match crate::core_rpc::get_daemon_height(&node_url).await {
                Ok(daemon_height) => {
                    // Initialize scanning state
                    let _ = self_addr
                        .notify(UpdateScanState {
                            is_scanning: true,
                            current_height: start_height,
                            target_height: daemon_height,
                            node_url: node_url.clone(),
                            seed: seed.clone(),
                            passphrase: passphrase.clone(),
                            network: network.clone(),
                            account_lookahead,
                            subaddress_lookahead,
                            accounts_to_scan: msg.accounts_to_scan.clone(),
                        })
                        .await;

                    // Send initial progress
                    SyncProgressResponse {
                        current_height: start_height,
                        daemon_height,
                        is_synced: start_height >= daemon_height,
                        is_scanning: true,
                    }
                    .send_signal_to_dart();

                    // Start scanning
                    let _ = self_addr.notify(ContinueScan).await;
                }
                Err(e) => {
                    let msg = format!("Failed to get daemon height: {}", e);
                    log::error!("[StartContinuousScan] {}", msg);

                    let err = crate::error_codes::ErrorResponse::from_string(&msg);
                    BlockScanResponse {
                        success: false,
                        error: Some(msg),
                        error_code: Some(err.code),
                        error_hint: err.hint,
                        error_transient: Some(err.transient),
                        block_height: 0,
                        block_hash: String::new(),
                        block_timestamp: 0,
                        tx_count: 0,
                        outputs: Vec::new(),
                        daemon_height: 0,
                        spent_key_images: Vec::new(),
                        spent_key_image_tx_hashes: Vec::new(),
                    }
                    .send_signal_to_dart();
                }
            }
        });
    }
}

#[async_trait]
impl Notifiable<StopScan> for WalletActor {
    async fn notify(&mut self, _msg: StopScan, _ctx: &Context<Self>) {
        bump_generation();
        self.is_scanning = false;

        if self.active_scan_type == ScanType::None {
            return;
        }

        // Use correct state fields based on which scan was active
        let (current_height, target_height) = match self.active_scan_type {
            ScanType::SingleWallet => (self.scan_current_height, self.scan_target_height),
            ScanType::MultiWallet => (
                self.multi_wallet_scan_current_height,
                self.multi_wallet_scan_target_height,
            ),
            ScanType::None => unreachable!(),
        };

        self.active_scan_type = ScanType::None;

        SyncProgressResponse {
            current_height,
            daemon_height: target_height,
            is_synced: current_height >= target_height,
            is_scanning: false,
        }
        .send_signal_to_dart();
    }
}

#[async_trait]
impl Notifiable<ContinueScan> for WalletActor {
    async fn notify(&mut self, _msg: ContinueScan, ctx: &Context<Self>) {
        if !self.is_scanning || self.scan_current_height >= self.scan_target_height {
            if self.scan_current_height >= self.scan_target_height {
                self.is_scanning = false;
                SyncProgressResponse {
                    current_height: self.scan_current_height,
                    daemon_height: self.scan_target_height,
                    is_synced: true,
                    is_scanning: false,
                }
                .send_signal_to_dart();
            }
            return;
        }

        let node_url = self.scan_node_url.clone();
        let batch_start_height = self.scan_current_height;
        let seed = self.scan_seed.clone();
        let passphrase = self.scan_passphrase.clone();
        let network = self.scan_network.clone();
        let account_lookahead = self.scan_account_lookahead;
        let subaddress_lookahead = self.scan_subaddress_lookahead;
        let accounts_to_scan = self.scan_accounts_to_scan.clone();
        let target_height = self.scan_target_height;
        let mut self_addr = ctx.address();
        let block_hash_history = self.core_state.lock().await.get_short_chain_history();

        // For batch scanning, we don't increment by 1 here.
        // The batch result will tell us how many blocks were fetched.
        // Set current_height to target to prevent re-entry; the async task
        // will update it via UpdateScanState or direct notify.
        self.scan_current_height = self.scan_target_height;

        let scan_gen = PREFETCH_GENERATION.with(|g| g.get());
        // Captured before the batch, so a wallet loaded while it runs invalidates it.
        let scan_hydration_seq = hydration_seq();

        spawn_local(async move {
            let lookahead = monero_rust::compute_lookahead(
                account_lookahead,
                subaddress_lookahead,
                accounts_to_scan.as_deref(),
            );

            // 1. Take from prefetch slot or fetch fresh (with history for reorg detection)
            let fetched = match take_prefetch(scan_gen, batch_start_height) {
                Some(data) => data,
                None => match crate::core_rpc::fetch_blocks_batch_with_history_url(
                    &node_url,
                    batch_start_height,
                    &block_hash_history,
                    false,
                )
                .await
                {
                    Ok((data, _actual_start)) => data,
                    Err(e) => {
                        log::error!(
                            "[ContinueScan] Batch fetch error at height {}: {}",
                            batch_start_height,
                            e
                        );

                        let err = crate::error_codes::ErrorResponse::from_string(&e);
                        BlockScanResponse {
                            success: false,
                            error: Some(e),
                            error_code: Some(err.code),
                            error_hint: err.hint,
                            error_transient: Some(err.transient),
                            block_height: batch_start_height,
                            block_hash: String::new(),
                            block_timestamp: 0,
                            tx_count: 0,
                            outputs: Vec::new(),
                            daemon_height: 0,
                            spent_key_images: Vec::new(),
                            spent_key_image_tx_hashes: Vec::new(),
                        }
                        .send_signal_to_dart();

                        SyncProgressResponse {
                            current_height: batch_start_height,
                            daemon_height: target_height,
                            is_synced: false,
                            is_scanning: false,
                        }
                        .send_signal_to_dart();

                        let _ = self_addr.notify(StopScan).await;
                        return;
                    }
                },
            };

            if fetched.is_empty() {
                let _ = self_addr.notify(StopScan).await;
                return;
            }

            // 2. Spawn prefetch for next batch while we process this one
            let next_height = batch_start_height + fetched.block_count() as u64;
            if next_height < target_height {
                let prefetch_url = node_url.clone();
                spawn_local(async move {
                    if let Ok(data) = crate::core_rpc::fetch_blocks_batch_with_url(
                        &prefetch_url,
                        next_height,
                        false,
                    )
                    .await
                    {
                        store_prefetch(scan_gen, next_height, data);
                    }
                });
            }

            // 3. Process current batch (reuse cached scanner if available via fingerprint match)
            let cached_scanner = match monero_rust::spend_key_fingerprint(&seed, &passphrase) {
                Ok(fp) => take_scanner_cache_by_fingerprint(&fp),
                Err(_) => None, // fingerprint failure is non-fatal; scanner will be rebuilt
            };
            let processed = match crate::error_codes::parse_core_network(&network) {
                Ok(network) => {
                    monero_rust::process_fetched_batch_cached(
                        fetched,
                        &seed,
                        network,
                        lookahead,
                        cached_scanner,
                        &passphrase,
                    )
                    .await
                }
                Err(error) => Err(error),
            };
            match processed {
                Ok((batch_results, returned_scanner)) => {
                    if batch_results.is_empty() {
                        let _ = self_addr.notify(StopScan).await;
                        return;
                    }

                    // Check for reorg: compare block hashes from batch against known hashes
                    let mut reorg_detected = false;
                    for result in &batch_results {
                        for (known_height, known_hash) in &block_hash_history {
                            if result.block_height == *known_height
                                && result.block_hash != hex::encode(known_hash)
                            {
                                reorg_detected = true;
                                break;
                            }
                        }
                        if reorg_detected {
                            break;
                        }
                    }

                    if reorg_detected {
                        log::info!(
                            "[ContinueScan] Reorg detected at batch starting {}",
                            batch_start_height
                        );
                        let _ = self_addr
                            .notify(HandleReorg {
                                batch_results,
                                accounts_to_scan,
                                target_height,
                                batch_start_height,
                                node_url,
                                seed,
                                passphrase,
                                network,
                                account_lookahead,
                                subaddress_lookahead,
                                hydration_seq: scan_hydration_seq,
                            })
                            .await;
                        return;
                    }

                    // Cache the scanner for the next batch
                    store_scanner_cache(scan_gen, returned_scanner);

                    let processed = monero_rust::process_single_wallet_batch(
                        &batch_results,
                        accounts_to_scan.as_deref(),
                        target_height,
                        batch_start_height,
                    );

                    // Send BlockScanResponse for each block with outputs
                    for block in &processed.blocks_with_outputs {
                        let outputs: Vec<OwnedOutput> =
                            block.outputs.iter().map(|o| o.into()).collect();
                        BlockScanResponse {
                            success: true,
                            error: None,
                            error_code: None,
                            error_hint: None,
                            error_transient: None,
                            block_height: block.block_height,
                            block_hash: block.block_hash.clone(),
                            block_timestamp: block.block_timestamp,
                            tx_count: block.tx_count as u32,
                            outputs,
                            daemon_height: block.daemon_height,
                            spent_key_images: block.spent_key_images.clone(),
                            spent_key_image_tx_hashes: block.spent_key_image_tx_hashes.clone(),
                        }
                        .send_signal_to_dart();
                    }

                    // Always update daemon_height so spendability checks
                    // stay current even when a batch has no new outputs.
                    let _ = self_addr
                        .notify(StoreOutputs {
                            seed: seed.to_string(),
                            network: network.clone(),
                            outputs: processed.outputs_to_store,
                            daemon_height: processed.daemon_height,
                            block_hashes: processed.block_hashes.clone(),
                            spent_rings: spent_rings_of(&batch_results),
                            hydration_seq: scan_hydration_seq,
                        })
                        .await;

                    if !processed.spent_key_images.is_empty() {
                        let _ = self_addr
                            .notify(UpdateSpentStatus {
                                key_images: processed.spent_key_images,
                                tx_hashes: processed.spent_key_image_tx_hashes,
                                height: processed.batch_end_height,
                            })
                            .await;
                    }

                    // If scan was cancelled (e.g. user paused) while we were
                    // processing, don't re-enable scanning or continue the loop.
                    // Outputs above were still stored so nothing is lost.
                    if PREFETCH_GENERATION.with(|g| g.get()) != scan_gen {
                        return;
                    }

                    let progress =
                        monero_rust::sync_progress(processed.batch_end_height, target_height);
                    SyncProgressResponse {
                        current_height: progress.current_height,
                        daemon_height: progress.target_height,
                        is_synced: progress.is_synced,
                        is_scanning: progress.is_scanning,
                    }
                    .send_signal_to_dart();

                    let _ = self_addr
                        .notify(UpdateScanState {
                            is_scanning: processed.should_continue,
                            current_height: processed.batch_end_height,
                            target_height,
                            node_url,
                            seed,
                            passphrase,
                            network,
                            account_lookahead,
                            subaddress_lookahead,
                            accounts_to_scan,
                        })
                        .await;

                    if processed.should_continue {
                        let _ = self_addr.notify(ContinueScan).await;
                    } else {
                        let _ = self_addr.notify(StopScan).await;
                    }
                }
                Err(e) => {
                    log::error!(
                        "[ContinueScan] Batch scan error at height {}: {}",
                        batch_start_height,
                        e
                    );

                    let err = crate::error_codes::ErrorResponse::from_string(&e);
                    BlockScanResponse {
                        success: false,
                        error: Some(e),
                        error_code: Some(err.code),
                        error_hint: err.hint,
                        error_transient: Some(err.transient),
                        block_height: batch_start_height,
                        block_hash: String::new(),
                        block_timestamp: 0,
                        tx_count: 0,
                        outputs: Vec::new(),
                        daemon_height: 0,
                        spent_key_images: Vec::new(),
                        spent_key_image_tx_hashes: Vec::new(),
                    }
                    .send_signal_to_dart();

                    SyncProgressResponse {
                        current_height: batch_start_height,
                        daemon_height: target_height,
                        is_synced: false,
                        is_scanning: false,
                    }
                    .send_signal_to_dart();

                    let _ = self_addr.notify(StopScan).await;
                }
            }
        });
    }
}

#[async_trait]
impl Notifiable<ContinueMultiWalletScan> for WalletActor {
    async fn notify(&mut self, _msg: ContinueMultiWalletScan, ctx: &Context<Self>) {
        if !self.is_scanning
            || self.multi_wallet_scan_current_height >= self.multi_wallet_scan_target_height
        {
            if self.multi_wallet_scan_current_height >= self.multi_wallet_scan_target_height {
                self.is_scanning = false;
                SyncProgressResponse {
                    current_height: self.multi_wallet_scan_current_height,
                    daemon_height: self.multi_wallet_scan_target_height,
                    is_synced: true,
                    is_scanning: false,
                }
                .send_signal_to_dart();
            }
            return;
        }

        let node_url = self.multi_wallet_scan_node_url.clone();
        let batch_start_height = self.multi_wallet_scan_current_height;
        let wallets = self.multi_wallet_scan_wallets.clone();
        let target_height = self.multi_wallet_scan_target_height;
        let mut self_addr = ctx.address();
        let block_hash_history = self.core_state.lock().await.get_short_chain_history();

        // Prevent re-entry while batch is in flight
        self.multi_wallet_scan_current_height = self.multi_wallet_scan_target_height;

        let scan_gen = PREFETCH_GENERATION.with(|g| g.get());
        // Captured before the batch, so a wallet loaded while it runs invalidates it.
        let scan_hydration_seq = hydration_seq();

        spawn_local(async move {
            // The networks were checked when the scan started; one that does not parse
            // now stops the scan with the reason, as any other failure of a batch does.
            let wallet_configs: Result<Vec<monero_rust::WalletScanConfig>, String> = wallets
                .iter()
                .map(|w| {
                    Ok(monero_rust::WalletScanConfig {
                        mnemonic: w.seed.clone(),
                        network: crate::error_codes::parse_core_network(&w.network)?,
                        lookahead: monero_rust::compute_lookahead(
                            w.account_lookahead,
                            w.subaddress_lookahead,
                            w.accounts_to_scan.as_deref(),
                        ),
                        passphrase: w.passphrase.clone(),
                    })
                })
                .collect();
            let wallet_configs = match wallet_configs {
                Ok(configs) => configs,
                Err(e) => {
                    let err = crate::error_codes::ErrorResponse::from_string(&e);
                    MultiWalletScanResponse {
                        success: false,
                        error: Some(e),
                        error_code: Some(err.code),
                        error_hint: err.hint,
                        error_transient: Some(err.transient),
                        block_height: batch_start_height,
                        block_hash: String::new(),
                        block_timestamp: 0,
                        tx_count: 0,
                        daemon_height: 0,
                        spent_key_images: Vec::new(),
                        spent_key_image_tx_hashes: Vec::new(),
                        wallet_results: Vec::new(),
                    }
                    .send_signal_to_dart();

                    let _ = self_addr.notify(StopScan).await;
                    return;
                }
            };

            // 1. Take from prefetch slot or fetch fresh (with history for reorg detection)
            let fetched = match take_prefetch(scan_gen, batch_start_height) {
                Some(data) => data,
                None => match crate::core_rpc::fetch_blocks_batch_with_history_url(
                    &node_url,
                    batch_start_height,
                    &block_hash_history,
                    false,
                )
                .await
                {
                    Ok((data, _actual_start)) => data,
                    Err(e) => {
                        let err = crate::error_codes::ErrorResponse::from_string(&e);
                        MultiWalletScanResponse {
                            success: false,
                            error: Some(e),
                            error_code: Some(err.code),
                            error_hint: err.hint,
                            error_transient: Some(err.transient),
                            block_height: batch_start_height,
                            block_hash: String::new(),
                            block_timestamp: 0,
                            tx_count: 0,
                            daemon_height: 0,
                            spent_key_images: Vec::new(),
                            spent_key_image_tx_hashes: Vec::new(),
                            wallet_results: Vec::new(),
                        }
                        .send_signal_to_dart();

                        let _ = self_addr.notify(StopScan).await;
                        return;
                    }
                },
            };

            if fetched.is_empty() {
                let _ = self_addr.notify(StopScan).await;
                return;
            }

            // 2. Spawn prefetch for next batch while we process this one
            let next_height = batch_start_height + fetched.block_count() as u64;
            if next_height < target_height {
                let prefetch_url = node_url.clone();
                spawn_local(async move {
                    if let Ok(data) = crate::core_rpc::fetch_blocks_batch_with_url(
                        &prefetch_url,
                        next_height,
                        false,
                    )
                    .await
                    {
                        store_prefetch(scan_gen, next_height, data);
                    }
                });
            }

            // 3. Process current batch (reuse cached scanners if available)
            let cached_scanners = take_multi_scanner_cache(scan_gen);
            match monero_rust::process_fetched_batch_multi_wallet_cached(
                fetched,
                wallet_configs,
                cached_scanners,
            )
            .await
            {
                Ok((batch_results, returned_scanners)) => {
                    if batch_results.is_empty() {
                        let _ = self_addr.notify(StopScan).await;
                        return;
                    }

                    // Check for reorg: compare block hashes against known history
                    let mut reorg_detected = false;
                    for result in &batch_results {
                        for (known_height, known_hash) in &block_hash_history {
                            if result.block_height == *known_height
                                && result.block_hash != hex::encode(known_hash)
                            {
                                reorg_detected = true;
                                break;
                            }
                        }
                        if reorg_detected {
                            break;
                        }
                    }

                    if reorg_detected {
                        log::warn!(
                            "[ContinueMultiWalletScan] Reorg detected at batch starting {}",
                            batch_start_height
                        );
                        // Convert MultiWalletScanResult to BlockScanResult for HandleReorg
                        // Use first wallet's data as representative (all wallets see same blocks)
                        let block_scan_results: Vec<monero_rust::BlockScanResult> = batch_results
                            .iter()
                            .map(|r| monero_rust::BlockScanResult {
                                block_height: r.block_height,
                                block_hash: r.block_hash.clone(),
                                previous_block_hash: r.previous_block_hash.clone(),
                                block_timestamp: r.block_timestamp,
                                tx_count: r.tx_count,
                                outputs: Vec::new(),
                                daemon_height: r.daemon_height,
                                spent_key_images: r.spent_key_images.clone(),
                                spent_key_image_tx_hashes: r.spent_key_image_tx_hashes.clone(),
                                spent_key_image_rings: r.spent_key_image_rings.clone(),
                            })
                            .collect();
                        // Use first wallet's config for reorg handling
                        let first_wallet = &wallets[0];
                        let _ = self_addr
                            .notify(HandleReorg {
                                batch_results: block_scan_results,
                                accounts_to_scan: first_wallet.accounts_to_scan.clone(),
                                target_height,
                                batch_start_height,
                                node_url,
                                seed: Zeroizing::new(first_wallet.seed.clone()),
                                passphrase: Zeroizing::new(first_wallet.passphrase.clone()),
                                network: first_wallet.network.clone(),
                                account_lookahead: first_wallet.account_lookahead,
                                subaddress_lookahead: first_wallet.subaddress_lookahead,
                                hydration_seq: scan_hydration_seq,
                            })
                            .await;
                        return;
                    }

                    // Cache the scanners for the next batch
                    store_multi_scanner_cache(scan_gen, returned_scanners);

                    let batch_end_height = batch_results
                        .last()
                        .map(|r| r.block_height + 1)
                        .unwrap_or(batch_start_height);

                    // Collect block hashes and spent key images from this batch
                    let mut block_hashes = Vec::new();
                    let mut all_spent_key_images = Vec::new();
                    let mut all_spent_tx_hashes = Vec::new();
                    let mut last_daemon_height = 0u64;
                    for result in &batch_results {
                        block_hashes.extend(block_id(result.block_height, &result.block_hash));
                        all_spent_key_images.extend(result.spent_key_images.iter().cloned());
                        all_spent_tx_hashes
                            .extend(result.spent_key_image_tx_hashes.iter().cloned());
                        if result.daemon_height > last_daemon_height {
                            last_daemon_height = result.daemon_height;
                        }
                    }

                    // Record block hashes into core_state
                    let _ = self_addr
                        .notify(RecordBlockHashes {
                            block_hashes,
                            daemon_height: last_daemon_height,
                        })
                        .await;

                    // Record spent key images into core_state
                    if !all_spent_key_images.is_empty() {
                        let _ = self_addr
                            .notify(UpdateSpentStatus {
                                key_images: all_spent_key_images,
                                tx_hashes: all_spent_tx_hashes,
                                height: batch_end_height,
                            })
                            .await;
                    }

                    // If scan was cancelled while we were processing, stop here.
                    if PREFETCH_GENERATION.with(|g| g.get()) != scan_gen {
                        return;
                    }

                    for result in &batch_results {
                        let wallet_results: Vec<WalletScanResult> = result
                            .wallet_results
                            .iter()
                            .map(|(address, wallet_data)| {
                                let outputs: Vec<OwnedOutput> =
                                    wallet_data.outputs.iter().map(|o| o.into()).collect();

                                WalletScanResult {
                                    address: address.clone(),
                                    outputs,
                                }
                            })
                            .collect();

                        let has_outputs = wallet_results.iter().any(|wr| !wr.outputs.is_empty());

                        if has_outputs {
                            MultiWalletScanResponse {
                                success: true,
                                error: None,
                                error_code: None,
                                error_hint: None,
                                error_transient: None,
                                block_height: result.block_height,
                                block_hash: result.block_hash.clone(),
                                block_timestamp: result.block_timestamp,
                                tx_count: result.tx_count as u32,
                                daemon_height: result.daemon_height,
                                spent_key_images: result.spent_key_images.clone(),
                                spent_key_image_tx_hashes: result.spent_key_image_tx_hashes.clone(),
                                wallet_results,
                            }
                            .send_signal_to_dart();
                        }
                    }

                    let progress = monero_rust::sync_progress(batch_end_height, target_height);
                    SyncProgressResponse {
                        current_height: progress.current_height,
                        daemon_height: progress.target_height,
                        is_synced: progress.is_synced,
                        is_scanning: progress.is_scanning,
                    }
                    .send_signal_to_dart();

                    let should_continue = batch_end_height < target_height;
                    let _ = self_addr
                        .notify(UpdateMultiWalletScanState {
                            is_scanning: should_continue,
                            current_height: batch_end_height,
                            target_height,
                            node_url,
                            wallets,
                        })
                        .await;

                    if should_continue {
                        let _ = self_addr.notify(ContinueMultiWalletScan).await;
                    } else {
                        let _ = self_addr.notify(StopScan).await;
                    }
                }
                Err(e) => {
                    let err = crate::error_codes::ErrorResponse::from_string(&e);
                    MultiWalletScanResponse {
                        success: false,
                        error: Some(e),
                        error_code: Some(err.code),
                        error_hint: err.hint,
                        error_transient: Some(err.transient),
                        block_height: batch_start_height,
                        block_hash: String::new(),
                        block_timestamp: 0,
                        tx_count: 0,
                        daemon_height: 0,
                        spent_key_images: Vec::new(),
                        spent_key_image_tx_hashes: Vec::new(),
                        wallet_results: Vec::new(),
                    }
                    .send_signal_to_dart();

                    let _ = self_addr.notify(StopScan).await;
                }
            }
        });
    }
}

#[async_trait]
impl Notifiable<SetDaemonHeight> for WalletActor {
    async fn notify(&mut self, msg: SetDaemonHeight, _ctx: &Context<Self>) {
        let mut core_state = self.core_state.lock().await;
        if msg.height > core_state.daemon_height {
            core_state.daemon_height = msg.height;
        }
    }
}

#[async_trait]
impl Notifiable<UpdateSpentStatus> for WalletActor {
    async fn notify(&mut self, msg: UpdateSpentStatus, _ctx: &Context<Self>) {
        let mut core_state = self.core_state.lock().await;
        // Confirm any pending spends that are now on-chain
        let mut confirmed_tx_ids: HashSet<String> = HashSet::new();
        for ki in &msg.key_images {
            if let Some(ps) = core_state.pending_spends().get(ki).cloned() {
                confirmed_tx_ids.insert(ps.tx_id.clone());
            }
            core_state.confirm_pending_spend(ki, msg.height);
        }

        let (updated_count, conflicts) =
            core_state.mark_spent_detecting_conflicts(&msg.key_images, &msg.tx_hashes, msg.height);

        if !conflicts.is_empty() {
            DoubleSpendDetectedResponse {
                conflicts: conflicts
                    .iter()
                    .map(|c| DoubleSpendConflict {
                        key_image: c.key_image.clone(),
                        previous_spent_height: c.previous_spent_height.unwrap_or(0),
                        new_height: c.new_height,
                    })
                    .collect(),
            }
            .send_signal_to_dart();
        }

        // Check if any tracked transaction is now fully confirmed
        for tx_id in &confirmed_tx_ids {
            let all_confirmed = core_state.pending_spends_for_tx(tx_id).is_empty();
            if all_confirmed
                && let Some(new_status) = core_state.advance_tx_status(
                    tx_id,
                    monero_rust::TxStatus::Confirmed { height: msg.height },
                )
            {
                let height = match new_status {
                    monero_rust::TxStatus::Confirmed { height } => Some(*height),
                    _ => None,
                };
                TransactionStatusUpdate {
                    tx_id: tx_id.clone(),
                    status: "confirmed".to_string(),
                    confirmed_height: height,
                }
                .send_signal_to_dart();
            }
        }

        if updated_count > 0 || !confirmed_tx_ids.is_empty() {
            let balance = core_state.balance();

            BalanceResponse {
                confirmed: balance.confirmed,
                unconfirmed: balance.unconfirmed,
                pending_spend: balance.pending_spend,
            }
            .send_signal_to_dart();

            SpentStatusUpdatedResponse {
                spent_key_images: msg.key_images.clone(),
            }
            .send_signal_to_dart();
        }
    }
}

#[async_trait]
impl Notifiable<CheckMempoolConflicts> for WalletActor {
    async fn notify(&mut self, msg: CheckMempoolConflicts, _ctx: &Context<Self>) {
        let conflicts = self
            .core_state
            .lock()
            .await
            .check_spent_conflicts(&msg.key_images);
        if !conflicts.is_empty() {
            DoubleSpendDetectedResponse {
                conflicts: conflicts
                    .iter()
                    .map(|c| DoubleSpendConflict {
                        key_image: c.key_image.clone(),
                        previous_spent_height: c.previous_spent_height.unwrap_or(0),
                        new_height: c.new_height,
                    })
                    .collect(),
            }
            .send_signal_to_dart();
        }
    }
}

#[async_trait]
impl Notifiable<HandleReorg> for WalletActor {
    async fn notify(&mut self, msg: HandleReorg, ctx: &Context<Self>) {
        // The other exit from the same batch, and the one `StoreOutputs`' guard does not
        // reach: this handler writes to `core_state` itself. Left unbound it did more than
        // credit the wrong wallet - `rollback_to_height` *removes* outputs at or above the
        // fork, so a reorg found by the previous wallet's scan deleted from the wallet in
        // front of the user and rewound it to a fork point it never saw.
        if msg.hydration_seq < hydration_seq() {
            log::warn!(
                "[HandleReorg] dropping a reorg over {} block(s) from a scan started before \
                 the current wallet was loaded",
                msg.batch_results.len()
            );
            return;
        }
        let shared = self.core_state.clone();
        let mut core_state = shared.lock().await;
        let outcome = monero_rust::process_batch_with_reorg_detection(
            &msg.batch_results,
            &mut core_state,
            msg.accounts_to_scan.as_deref(),
            msg.target_height,
            msg.batch_start_height,
        );

        match outcome {
            Ok(monero_rust::ScanBatchOutcome::Reorg(info)) => {
                log::info!(
                    "[HandleReorg] Reorg at height {}: {} blocks detached, {} outputs removed, {} outputs unspent",
                    info.split_height,
                    info.blocks_detached,
                    info.outputs_removed,
                    info.outputs_unspent
                );

                ReorgDetectedResponse {
                    split_height: info.split_height,
                    blocks_detached: info.blocks_detached,
                    outputs_removed: info.outputs_removed as u64,
                    outputs_unspent: info.outputs_unspent as u64,
                    removed_key_images: info.removed_key_images.clone(),
                    unspent_key_images: info.unspent_key_images.clone(),
                }
                .send_signal_to_dart();

                // Process new-chain blocks from same batch
                let new_blocks: Vec<_> = msg
                    .batch_results
                    .iter()
                    .filter(|r| r.block_height >= info.split_height)
                    .cloned()
                    .collect();
                let processed = monero_rust::process_single_wallet_batch(
                    &new_blocks,
                    msg.accounts_to_scan.as_deref(),
                    msg.target_height,
                    info.split_height,
                );

                core_state.add_outputs(processed.outputs_to_store);
                let (spent_key_images, spent_rings): (Vec<String>, Vec<Vec<u64>>) =
                    spent_rings_of(&new_blocks).into_iter().unzip();
                core_state.learn_spent_rings(&spent_key_images, &spent_rings);
                report_ring_conflicts(&mut core_state);
                for (h, hash) in &processed.block_hashes {
                    core_state.record_block_hash(*h, *hash);
                    core_state.current_height = core_state.current_height.max(*h);
                }
                core_state.block_hashes.compact();
                if !processed.spent_key_images.is_empty() {
                    core_state.mark_spent_detecting_conflicts(
                        &processed.spent_key_images,
                        &processed.spent_key_image_tx_hashes,
                        processed.batch_end_height,
                    );
                }

                let balance = core_state.balance();
                BalanceResponse {
                    confirmed: balance.confirmed,
                    unconfirmed: balance.unconfirmed,
                    pending_spend: balance.pending_spend,
                }
                .send_signal_to_dart();
                self.persist_rings_soon(&core_state);
                drop(core_state);

                // Continue scanning from where the batch left off
                let mut self_addr = ctx.address();
                let _ = self_addr
                    .notify(UpdateScanState {
                        is_scanning: processed.should_continue,
                        current_height: processed.batch_end_height,
                        target_height: msg.target_height,
                        node_url: msg.node_url,
                        seed: msg.seed,
                        passphrase: msg.passphrase,
                        network: msg.network,
                        account_lookahead: msg.account_lookahead,
                        subaddress_lookahead: msg.subaddress_lookahead,
                        accounts_to_scan: msg.accounts_to_scan,
                    })
                    .await;

                if processed.should_continue {
                    let _ = self_addr.notify(ContinueScan).await;
                }
            }
            Ok(monero_rust::ScanBatchOutcome::Normal(_)) => {
                // False alarm; hash comparison in spawn_local was wrong.
                // Continue scanning normally. The core has learned the batch's rings.
                report_ring_conflicts(&mut core_state);
                self.persist_rings_soon(&core_state);
                drop(core_state);
                let mut self_addr = ctx.address();
                let _ = self_addr.notify(ContinueScan).await;
            }
            Err(e) => {
                drop(core_state);
                log::error!("[HandleReorg] Error: {}", e);
                let mut self_addr = ctx.address();
                let _ = self_addr.notify(StopScan).await;
            }
        }
    }
}

// --- Pending spends ---

#[async_trait]
impl Notifiable<AddPendingSpends> for WalletActor {
    async fn notify(&mut self, msg: AddPendingSpends, _ctx: &Context<Self>) {
        let now = current_time_secs();
        let spends: Vec<monero_rust::PendingSpend> = msg
            .spends
            .into_iter()
            .map(|s| monero_rust::PendingSpend {
                tx_id: msg.tx_id.clone(),
                key_image: s.key_image,
                output_key: s.output_key,
                amount: s.amount,
                created_at_secs: now,
            })
            .collect();

        let mut core_state = self.core_state.lock().await;
        core_state.add_pending_spends(&msg.tx_id, spends);

        // Advance tracked tx to Broadcast status
        core_state.advance_tx_status(&msg.tx_id, monero_rust::TxStatus::Broadcast);

        let balance = core_state.balance();
        BalanceResponse {
            confirmed: balance.confirmed,
            unconfirmed: balance.unconfirmed,
            pending_spend: balance.pending_spend,
        }
        .send_signal_to_dart();

        TransactionStatusUpdate {
            tx_id: msg.tx_id,
            status: "broadcast".to_string(),
            confirmed_height: None,
        }
        .send_signal_to_dart();
    }
}

#[async_trait]
impl Notifiable<TrackTransaction> for WalletActor {
    async fn notify(&mut self, msg: TrackTransaction, _ctx: &Context<Self>) {
        let now = current_time_secs();
        let change_outputs: Vec<monero_rust::ChangeOutputRef> = msg.change_outputs;

        self.core_state
            .lock()
            .await
            .track_transaction(monero_rust::TrackedTransaction {
                tx_id: msg.tx_id.clone(),
                status: monero_rust::TxStatus::Created,
                spent_key_images: msg.spent_key_images,
                spent_output_keys: msg.spent_output_keys,
                change_outputs,
                fee: msg.fee,
                created_at_secs: now,
            });

        TransactionStatusUpdate {
            tx_id: msg.tx_id,
            status: "created".to_string(),
            confirmed_height: None,
        }
        .send_signal_to_dart();
    }
}

#[async_trait]
impl Notifiable<AddMempoolPendingSpends> for WalletActor {
    async fn notify(&mut self, msg: AddMempoolPendingSpends, _ctx: &Context<Self>) {
        // For mempool-detected spends, create pending spend entries
        // for any key images that match our outputs and aren't already pending/spent
        let now = current_time_secs();
        let mut added = false;
        let mut core_state = self.core_state.lock().await;
        for ki in &msg.key_images {
            if core_state.is_pending_spent(ki) {
                continue;
            }
            // Check if this key image belongs to one of our outputs
            if let Some(output) = core_state
                .outputs()
                .iter()
                .find(|o| &o.key_image == ki && !o.spent)
            {
                let tx_id = format!("mempool_{}", ki);
                let spend = monero_rust::PendingSpend {
                    tx_id: tx_id.clone(),
                    key_image: ki.clone(),
                    output_key: output.output_key(),
                    amount: output.amount,
                    created_at_secs: now,
                };
                core_state.add_pending_spends(&tx_id, vec![spend]);
                added = true;
            }
        }

        if added {
            let balance = core_state.balance();
            BalanceResponse {
                confirmed: balance.confirmed,
                unconfirmed: balance.unconfirmed,
                pending_spend: balance.pending_spend,
            }
            .send_signal_to_dart();
        }
    }
}

// --- .keys file import ---

impl WalletActor {
    async fn listen_to_import_keys_file() {
        let mut receiver = crate::ffi_web::get_import_keys_file_request_receiver();
        while let Some(request) = receiver.recv().await {
            let file_bytes = match hex::decode(&request.file_bytes_hex) {
                Ok(b) => b,
                Err(e) => {
                    ImportKeysFileResponse {
                        success: false,
                        error: Some(format!("hex decode: {e}")),
                        error_code: None,
                        error_hint: None,
                        error_transient: None,
                        spend_secret_key: None,
                        view_secret_key: None,
                        spend_public_key: None,
                        view_public_key: None,
                        creation_timestamp: 0,
                        watch_only: false,
                        network: None,
                        seed_language: None,
                        mnemonic: None,
                    }
                    .send_signal_to_dart();
                    continue;
                }
            };

            let result = monero_rust::decrypt_keys_data(&file_bytes, &request.password).and_then(
                |(plaintext, key, iv)| monero_rust::parse_decrypted_keys(&plaintext, &key, iv),
            );

            match result {
                Ok(mut imported) => {
                    // The keys file wipes its secrets on drop, so its fields cannot be
                    // moved out; take the two strings and leave the rest to be wiped.
                    let seed_language = imported.seed_language.take();
                    let mnemonic = imported.mnemonic.take();
                    let network = match imported.nettype {
                        0 => "mainnet",
                        1 => "testnet",
                        2 => "stagenet",
                        _ => "mainnet",
                    };

                    ImportKeysFileResponse {
                        success: true,
                        error: None,
                        error_code: None,
                        error_hint: None,
                        error_transient: None,
                        spend_secret_key: Some(hex::encode(imported.spend_secret_key)),
                        view_secret_key: Some(hex::encode(imported.view_secret_key)),
                        spend_public_key: Some(hex::encode(imported.spend_public_key)),
                        view_public_key: Some(hex::encode(imported.view_public_key)),
                        creation_timestamp: imported.creation_timestamp,
                        watch_only: imported.watch_only,
                        network: Some(network.to_string()),
                        seed_language,
                        mnemonic,
                    }
                    .send_signal_to_dart();
                }
                Err(e) => {
                    ImportKeysFileResponse {
                        success: false,
                        error: Some(e),
                        error_code: None,
                        error_hint: None,
                        error_transient: None,
                        spend_secret_key: None,
                        view_secret_key: None,
                        spend_public_key: None,
                        view_public_key: None,
                        creation_timestamp: 0,
                        watch_only: false,
                        network: None,
                        seed_language: None,
                        mnemonic: None,
                    }
                    .send_signal_to_dart();
                }
            }
        }
    }

    async fn listen_to_export_keys_file() {
        let mut receiver = crate::ffi_web::get_export_keys_file_request_receiver();
        while let Some(request) = receiver.recv().await {
            let result = (|| -> Result<Vec<u8>, String> {
                let network = crate::error_codes::parse_core_network(&request.network)?;
                let keys = monero_rust::derive_keys(&request.seed, network, "")
                    .map_err(|e| format!("derive keys: {e}"))?;

                let spend_secret = keys.secret_spend_key.as_deref().copied().ok_or_else(|| {
                    "cannot export a full keys file for a view-only wallet".to_string()
                })?;
                let view_secret = *keys.secret_view_key;
                let spend_public = keys.public_spend_key;
                let view_public = keys.public_view_key;

                let now = current_time_secs();

                let mut outer_iv = [0u8; 8];
                let mut encryption_iv = [0u8; 8];
                fill_random_bytes(&mut outer_iv).map_err(|e| format!("outer IV random: {e}"))?;
                fill_random_bytes(&mut encryption_iv)
                    .map_err(|e| format!("encryption IV random: {e}"))?;

                let nettype = match request.network.as_str() {
                    "mainnet" => 0u8,
                    "testnet" => 1,
                    "stagenet" => 2,
                    _ => return Err(format!("unknown network: {}", request.network)),
                };

                let wallet = monero_rust::ImportedKeysFile {
                    spend_secret_key: spend_secret,
                    view_secret_key: view_secret,
                    spend_public_key: spend_public,
                    view_public_key: view_public,
                    creation_timestamp: now,
                    watch_only: false,
                    seed_language: Some("English".to_string()),
                    mnemonic: Some(request.seed.clone()),
                    encryption_iv,
                    outer_iv,
                    nettype,
                };

                monero_rust::encrypt_keys_data(&request.password, &wallet)
            })();

            match result {
                Ok(file_bytes) => {
                    ExportKeysFileResponse {
                        success: true,
                        error: None,
                        file_bytes_hex: Some(hex::encode(&file_bytes)),
                    }
                    .send_signal_to_dart();
                }
                Err(e) => {
                    ExportKeysFileResponse {
                        success: false,
                        error: Some(e),
                        file_bytes_hex: None,
                    }
                    .send_signal_to_dart();
                }
            }
        }
    }
}

// --- Freeze/Thaw ---

impl WalletActor {
    async fn listen_to_freeze_output(mut self_addr: Address<Self>) {
        let mut receiver = crate::ffi_web::get_freeze_output_request_receiver();
        while let Some(dart_msg) = receiver.recv().await {
            let _ = self_addr.notify(dart_msg).await;
        }
    }

    async fn listen_to_thaw_output(mut self_addr: Address<Self>) {
        let mut receiver = crate::ffi_web::get_thaw_output_request_receiver();
        while let Some(dart_msg) = receiver.recv().await {
            let _ = self_addr.notify(dart_msg).await;
        }
    }
}

#[async_trait]
impl Notifiable<FreezeOutputRequest> for WalletActor {
    async fn notify(&mut self, msg: FreezeOutputRequest, _ctx: &Context<Self>) {
        let success = self.core_state.lock().await.freeze_output(&msg.key_image);
        FreezeThawResponse {
            success,
            key_image: msg.key_image,
            frozen: true,
        }
        .send_signal_to_dart();
    }
}

#[async_trait]
impl Notifiable<ThawOutputRequest> for WalletActor {
    async fn notify(&mut self, msg: ThawOutputRequest, _ctx: &Context<Self>) {
        let success = self.core_state.lock().await.thaw_output(&msg.key_image);
        FreezeThawResponse {
            success,
            key_image: msg.key_image,
            frozen: false,
        }
        .send_signal_to_dart();
    }
}
