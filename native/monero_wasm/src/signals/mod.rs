use serde::{Deserialize, Serialize};

const PICONERO_PER_XMR: u64 = 1_000_000_000_000;

pub(crate) fn format_xmr_amount(amount: u64) -> String {
    format!(
        "{}.{:012}",
        amount / PICONERO_PER_XMR,
        amount % PICONERO_PER_XMR
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Recipient {
    pub address: String,
    pub amount: u64,
}

#[derive(Deserialize)]
pub struct MoneroTestRequest {}

#[derive(Serialize)]
pub struct MoneroTestResponse {
    pub result: String,
}

#[derive(Deserialize)]
pub struct CreateWalletRequest {
    #[allow(dead_code)]
    pub password: String,
    pub network: String,
}

#[derive(Serialize)]
pub struct WalletCreatedResponse {
    pub address: String,
}

#[derive(Deserialize)]
pub struct StartSyncRequest {}

#[derive(Serialize)]
pub struct SyncProgressResponse {
    pub current_height: u64,
    pub daemon_height: u64,
    pub is_synced: bool,
    pub is_scanning: bool,
}

#[derive(Deserialize)]
pub struct GetBalanceRequest {}

#[derive(Serialize)]
pub struct BalanceResponse {
    pub confirmed: u64,
    pub unconfirmed: u64,
    pub pending_spend: u64,
}

/// Build and sign a send from the wallet loaded with `RestoreWalletDataRequest`.
///
/// Inputs are chosen as wallet2 chooses them, at the fee the node quotes for the
/// wallet's own chain height. An output counts as unlocked by the height the wallet has
/// scanned to (`RestoreWalletDataRequest.current_height` and the scans since), never by
/// the height the node claims, so a wallet that is behind sees less to spend. All inputs
/// come from one account, and the change returns to it.
#[derive(Deserialize)]
pub struct CreateTransactionRequest {
    pub node_url: String,
    pub seed: String,
    pub network: String,
    pub recipients: Vec<Recipient>,
    /// "txHash:outputIndex" keys for coin control: spend exactly these outputs. They
    /// must all be in one account.
    pub selected_outputs: Option<Vec<String>>,
    #[serde(default)]
    pub passphrase: String,
    #[serde(default)]
    pub bip39_account_index: u32,
    /// Take the fee out of the amounts. With one recipient this sends everything the
    /// account (or the selection) holds and ignores the amount given.
    #[serde(default)]
    pub subtract_fee: bool,
    /// The account to spend from. Absent, it is the account of `selected_outputs`, or
    /// account 0 when nothing is selected.
    #[serde(default)]
    pub source_account: Option<u32>,
}

/// Sweep one account to an address, in one transaction.
///
/// Without `selected_outputs` this sends every unlocked output of the account that is
/// worth its own fee, from all its subaddresses or from those in `subaddress_indices`.
/// Sweeping several subaddresses together links them on chain. A sweep too large for
/// one transaction is refused; sweep fewer outputs at a time.
#[derive(Deserialize)]
pub struct SweepAllRequest {
    pub node_url: String,
    pub seed: String,
    pub network: String,
    pub destination_address: String,
    /// "txHash:outputIndex" keys: sweep exactly these outputs. They must all be in one
    /// account.
    pub selected_outputs: Option<Vec<String>>,
    #[serde(default)]
    pub passphrase: String,
    #[serde(default)]
    pub bip39_account_index: u32,
    /// The account to sweep. Absent, it is the account of `selected_outputs`, or
    /// account 0 when nothing is selected.
    #[serde(default)]
    pub source_account: Option<u32>,
    /// With no `selected_outputs`: sweep only these subaddresses of the account.
    #[serde(default)]
    pub subaddress_indices: Option<Vec<u32>>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct ChangeOutput {
    pub tx_hash: String,
    pub output_index: u8,
    pub amount: u64,
    pub amount_xmr: String,
    pub key: String,
    pub key_offset: String,
    pub commitment_mask: String,
    pub subaddress_index: Option<(u32, u32)>,
    pub received_output_bytes: String,
    pub key_image: String,
}

#[derive(Serialize)]
pub struct TransactionCreatedResponse {
    pub success: bool,
    pub error: Option<String>,
    pub error_code: Option<u32>,
    pub error_hint: Option<String>,
    pub error_transient: Option<bool>,
    pub tx_id: String,
    pub fee: u64,
    pub tx_blob: Option<String>,
    /// The private transaction key (r scalar), hex-encoded.
    /// Required to prove payments to recipients.
    pub tx_key: Option<String>,
    /// Additional private keys for subaddress outputs, hex-encoded.
    pub tx_key_additional: Vec<String>,
    pub spent_output_hashes: Vec<String>,
    pub change_outputs: Vec<ChangeOutput>,
}

#[derive(Deserialize)]
pub struct GenerateSeedRequest {
    pub seed_type: String,
}

#[derive(Serialize)]
pub struct SeedGeneratedResponse {
    pub seed: String,
    pub success: bool,
    pub error: Option<String>,
    pub error_code: Option<u32>,
    pub error_hint: Option<String>,
    pub error_transient: Option<bool>,
    pub restore_height: Option<u64>,
}

#[derive(Deserialize)]
pub struct GetSeedBirthdayRequest {
    pub seed: String,
    #[serde(default)]
    pub passphrase: String,
    #[serde(default)]
    pub bip39_account_index: u32,
}

/// The birthday a seed carries. Only a Polyseed carries one: a valid classic or BIP39
/// seed, or valid view-only keys, answer `success` with no birthday. A seed that cannot
/// be imported (invalid, a password-protected Polyseed, a Polyseed valid in more than
/// one language) answers failure with the reason's code and hint.
#[derive(Serialize)]
pub struct SeedBirthdayResponse {
    pub birthday: Option<u64>,
    pub success: bool,
    pub error: Option<String>,
    pub error_code: Option<u32>,
    pub error_hint: Option<String>,
    pub error_transient: Option<bool>,
}

#[derive(Deserialize)]
pub struct GetBlockHeightFromTimestampRequest {
    pub timestamp: u64,
    pub node_url: String,
}

#[derive(Serialize)]
pub struct BlockHeightFromTimestampResponse {
    pub block_height: u64,
    pub success: bool,
    pub error: Option<String>,
    pub error_code: Option<u32>,
    pub error_hint: Option<String>,
    pub error_transient: Option<bool>,
}

#[derive(Deserialize)]
pub struct DeriveAddressRequest {
    pub seed: String,
    pub network: String,
    #[serde(default)]
    pub passphrase: String,
    #[serde(default)]
    pub bip39_account_index: u32,
}

#[derive(Serialize)]
pub struct AddressDerivedResponse {
    pub address: String,
    pub success: bool,
    pub error: Option<String>,
    pub error_code: Option<u32>,
    pub error_hint: Option<String>,
    pub error_transient: Option<bool>,
}

#[derive(Deserialize)]
pub struct DeriveSubaddressRequest {
    pub seed: String,
    pub network: String,
    pub account: u32,
    pub address_index: u32,
    #[serde(default)]
    pub passphrase: String,
    #[serde(default)]
    pub bip39_account_index: u32,
}

#[derive(Serialize)]
pub struct SubaddressDerivedResponse {
    pub address: String,
    pub success: bool,
    pub error: Option<String>,
    pub error_code: Option<u32>,
    pub error_hint: Option<String>,
    pub error_transient: Option<bool>,
}

#[derive(Deserialize)]
pub struct DeriveKeysRequest {
    pub seed: String,
    pub network: String,
    #[serde(default)]
    pub passphrase: String,
    #[serde(default)]
    pub bip39_account_index: u32,
}

#[derive(Serialize)]
pub struct KeysDerivedResponse {
    pub address: String,
    pub secret_spend_key: String,
    pub secret_view_key: String,
    pub public_spend_key: String,
    pub public_view_key: String,
    pub success: bool,
    pub error: Option<String>,
    pub error_code: Option<u32>,
    pub error_hint: Option<String>,
    pub error_transient: Option<bool>,
}

#[derive(Deserialize)]
pub struct ScanBlockRequest {
    pub node_url: String,
    pub block_height: u64,
    pub seed: String,
    pub network: String,
    #[serde(default)]
    pub accounts_to_scan: Option<Vec<u32>>,
    #[serde(default)]
    pub account_lookahead: u32,
    #[serde(default)]
    pub subaddress_lookahead: u32,
    #[serde(default)]
    pub passphrase: String,
    #[serde(default)]
    pub bip39_account_index: u32,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct OwnedOutput {
    pub tx_hash: String,
    /// Position of the output in its transaction. A coinbase transaction can have more
    /// than 255 outputs.
    pub output_index: u64,
    pub amount: u64,
    pub amount_xmr: String,
    pub key: String,
    pub key_offset: String,
    pub commitment_mask: String,
    pub subaddress_index: Option<(u32, u32)>,
    pub payment_id: Option<String>,
    pub received_output_bytes: String,
    /// The output's global index, learned when the block holding it is scanned. An output
    /// without one (a pool output, or change recorded when its transaction was built)
    /// cannot be spent until a scan fills it in, so it has to be stored with the output
    /// and handed back in `RestoreWalletDataRequest`.
    #[serde(default)]
    pub global_index: Option<u64>,
    pub block_height: u64,
    pub spent: bool,
    #[serde(default)]
    pub spent_height: Option<u64>,
    pub key_image: String,
    pub is_coinbase: bool,
    #[serde(default)]
    pub frozen: bool,
    /// Set on a record that replaced a smaller output with the same one-time key: the
    /// height of the first one, which keeps the output's place in key image exports.
    #[serde(default)]
    pub export_height: Option<u64>,
}

impl From<monero_rust::WalletOutput> for OwnedOutput {
    fn from(o: monero_rust::WalletOutput) -> Self {
        OwnedOutput {
            tx_hash: o.tx_hash,
            output_index: o.output_index,
            amount: o.amount,
            amount_xmr: format_xmr_amount(o.amount),
            key: o.key,
            key_offset: o.key_offset,
            commitment_mask: o.commitment_mask,
            subaddress_index: o.subaddress_index,
            payment_id: o.payment_id,
            received_output_bytes: o.received_output_bytes,
            global_index: o.global_index,
            block_height: o.block_height,
            spent: o.spent,
            spent_height: o.spent_height,
            key_image: o.key_image,
            is_coinbase: o.is_coinbase,
            frozen: o.frozen,
            export_height: o.export_height,
        }
    }
}

impl From<&monero_rust::WalletOutput> for OwnedOutput {
    fn from(o: &monero_rust::WalletOutput) -> Self {
        OwnedOutput {
            tx_hash: o.tx_hash.clone(),
            output_index: o.output_index,
            amount: o.amount,
            amount_xmr: format_xmr_amount(o.amount),
            key: o.key.clone(),
            key_offset: o.key_offset.clone(),
            commitment_mask: o.commitment_mask.clone(),
            subaddress_index: o.subaddress_index,
            payment_id: o.payment_id.clone(),
            received_output_bytes: o.received_output_bytes.clone(),
            global_index: o.global_index,
            block_height: o.block_height,
            spent: o.spent,
            spent_height: o.spent_height,
            key_image: o.key_image.clone(),
            is_coinbase: o.is_coinbase,
            frozen: o.frozen,
            export_height: o.export_height,
        }
    }
}

impl From<OwnedOutput> for monero_rust::WalletOutput {
    fn from(o: OwnedOutput) -> Self {
        monero_rust::WalletOutput {
            tx_hash: o.tx_hash,
            output_index: o.output_index,
            amount: o.amount,
            key: o.key,
            key_offset: o.key_offset,
            commitment_mask: o.commitment_mask,
            subaddress_index: o.subaddress_index,
            payment_id: o.payment_id,
            received_output_bytes: o.received_output_bytes,
            global_index: o.global_index,
            // The output's ring is a copy of the wallet's ring database entry, which is
            // stored on its own and attached again when the database is restored.
            ring: None,
            block_height: o.block_height,
            spent: o.spent,
            spent_height: o.spent_height,
            key_image: o.key_image,
            is_coinbase: o.is_coinbase,
            frozen: o.frozen,
            export_height: o.export_height,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct BlockScanResponse {
    pub success: bool,
    pub error: Option<String>,
    pub error_code: Option<u32>,
    pub error_hint: Option<String>,
    pub error_transient: Option<bool>,
    pub block_height: u64,
    pub block_hash: String,
    pub block_timestamp: u64,
    pub tx_count: u32,
    pub outputs: Vec<OwnedOutput>,
    pub daemon_height: u64,
    pub spent_key_images: Vec<String>,
    pub spent_key_image_tx_hashes: Vec<String>,
}

#[derive(Deserialize)]
pub struct BroadcastTransactionRequest {
    pub node_url: String,
    pub tx_blob: String,
    pub spent_output_hashes: Vec<String>,
    #[serde(default)]
    pub tx_id: String,
    #[serde(default)]
    pub spent_key_images: Vec<String>,
    #[serde(default)]
    pub do_not_relay: bool,
}

#[derive(Serialize)]
pub struct TransactionBroadcastResponse {
    pub success: bool,
    pub error: Option<String>,
    pub error_code: Option<u32>,
    pub error_hint: Option<String>,
    pub error_transient: Option<bool>,
    pub tx_id: Option<String>,
    #[serde(default)]
    pub is_retryable: bool,
    #[serde(default)]
    pub is_double_spend: bool,
}

#[derive(Deserialize)]
pub struct QueryDaemonHeightRequest {
    pub node_url: String,
}

#[derive(Serialize)]
pub struct DaemonHeightResponse {
    pub success: bool,
    pub error: Option<String>,
    pub error_code: Option<u32>,
    pub error_hint: Option<String>,
    pub error_transient: Option<bool>,
    pub daemon_height: u64,
}

#[derive(Deserialize)]
pub struct StartContinuousScanRequest {
    pub node_url: String,
    pub start_height: u64,
    pub seed: String,
    pub network: String,
    pub account_lookahead: u32,
    #[serde(default)]
    pub subaddress_lookahead: u32,
    #[serde(default)]
    pub accounts_to_scan: Option<Vec<u32>>,
    #[serde(default)]
    pub passphrase: String,
    #[serde(default)]
    pub bip39_account_index: u32,
    #[serde(default)]
    pub allow_insecure_http: bool,
}

#[derive(Deserialize)]
pub struct StopScanRequest {}

#[derive(Serialize)]
pub struct SpentStatusUpdatedResponse {
    pub spent_key_images: Vec<String>,
}

#[derive(Deserialize)]
pub struct MempoolScanRequest {
    pub node_url: String,
    pub seed: String,
    pub network: String,
    pub account_lookahead: u32,
    #[serde(default)]
    pub subaddress_lookahead: u32,
    #[serde(default)]
    #[allow(dead_code)]
    pub accounts_to_scan: Option<Vec<u32>>,
    #[serde(default)]
    pub passphrase: String,
    #[serde(default)]
    pub bip39_account_index: u32,
}

#[derive(Serialize)]
pub struct MempoolScanResponse {
    pub success: bool,
    pub error: Option<String>,
    pub error_code: Option<u32>,
    pub error_hint: Option<String>,
    pub error_transient: Option<bool>,
    pub tx_count: u32,
    pub outputs: Vec<OwnedOutput>,
    pub spent_key_images: Vec<String>,
    pub spent_key_image_tx_hashes: Vec<String>,
}

#[derive(Deserialize)]
pub struct GenerateOutProofRequest {
    pub tx_id: String,
    pub tx_key: String,
    pub recipient_address: String,
    pub message: String,
    pub network: String,
}

#[derive(Serialize)]
pub struct OutProofGeneratedResponse {
    pub success: bool,
    pub error: Option<String>,
    pub error_code: Option<u32>,
    pub error_hint: Option<String>,
    pub error_transient: Option<bool>,
    /// The OutProofV2 signature string (e.g., "OutProofV2...")
    pub signature: Option<String>,
    /// Feather-style formatted proof with headers
    pub formatted: Option<String>,
}

#[derive(Deserialize)]
pub struct SaveWalletDataRequest {
    pub request_id: String,
    pub password: String,
    pub wallet_data_json: String,
}

#[derive(Serialize)]
pub struct WalletDataSavedResponse {
    /// Echoed from the request. `SaveWalletDataRequest` and `SaveWithDerivedKeyRequest`
    /// both answer with this type, so without it a caller waiting on the stream takes
    /// whichever response lands first - including one from a request that already timed
    /// out, whose ciphertext then gets written under the *next* request's wallet id.
    pub request_id: String,
    pub success: bool,
    pub error: Option<String>,
    pub error_code: Option<u32>,
    pub error_hint: Option<String>,
    pub error_transient: Option<bool>,
    pub encrypted_data: Option<String>,
}

#[derive(Deserialize)]
pub struct LoadWalletDataRequest {
    pub request_id: String,
    pub password: String,
    pub encrypted_data: String,
}

#[derive(Serialize)]
pub struct WalletDataLoadedResponse {
    /// Echoed from the request; see `WalletDataSavedResponse`.
    pub request_id: String,
    pub success: bool,
    pub error: Option<String>,
    pub error_code: Option<u32>,
    pub error_hint: Option<String>,
    pub error_transient: Option<bool>,
    pub wallet_data_json: Option<String>,
}

// --- Derived-key encryption signals (for auto-save without caching raw password) ---

/// Derive an encryption key from a password.
///
/// Without `for_encrypted_data` the key gets a new random salt, for data about to be
/// written. With it, the key is the one that opens that stored blob: it is derived with
/// the blob's own salt, and the answer is a success only if it does open the blob, so a
/// wrong password or a damaged blob shows here. That is how the key for a wallet's
/// stored ring database is obtained at unlock; see `RingStorage`.
#[derive(Deserialize)]
pub struct DeriveEncryptionKeyRequest {
    pub request_id: String,
    pub password: String,
    /// A blob this crate encrypted (`StoreRingDatabaseUpdate.encrypted_data` or
    /// `WalletDataSavedResponse.encrypted_data`), to get the key that opens it.
    #[serde(default)]
    pub for_encrypted_data: Option<String>,
}

#[derive(Serialize)]
pub struct EncryptionKeyDerivedResponse {
    /// Echoed from the request; see `WalletDataSavedResponse`.
    pub request_id: String,
    pub success: bool,
    pub error: Option<String>,
    pub error_code: Option<u32>,
    pub error_hint: Option<String>,
    pub error_transient: Option<bool>,
    pub key_hex: Option<String>,
    pub salt_hex: Option<String>,
}

#[derive(Deserialize)]
pub struct SaveWithDerivedKeyRequest {
    pub request_id: String,
    pub key_hex: String,
    pub salt_hex: String,
    pub wallet_data_json: String,
}

// Multi-wallet scanning signals

#[derive(Deserialize, Debug, Clone)]
pub struct WalletConfig {
    pub seed: String,
    pub network: String,
    pub account_lookahead: u32, // Keep for backwards compatibility
    #[serde(default)]
    pub subaddress_lookahead: u32,
    #[serde(default)]
    pub accounts_to_scan: Option<Vec<u32>>,
    #[serde(default)]
    pub passphrase: String,
    #[serde(default)]
    pub bip39_account_index: u32,
}

#[derive(Deserialize)]
pub struct ScanBlockMultiWalletRequest {
    pub node_url: String,
    pub block_height: u64,
    pub wallets: Vec<WalletConfig>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct WalletScanResult {
    pub address: String,
    pub outputs: Vec<OwnedOutput>,
}

#[derive(Serialize)]
pub struct MultiWalletScanResponse {
    pub success: bool,
    pub error: Option<String>,
    pub error_code: Option<u32>,
    pub error_hint: Option<String>,
    pub error_transient: Option<bool>,
    pub block_height: u64,
    pub block_hash: String,
    pub block_timestamp: u64,
    pub tx_count: u32,
    pub daemon_height: u64,
    pub spent_key_images: Vec<String>,
    pub spent_key_image_tx_hashes: Vec<String>,
    pub wallet_results: Vec<WalletScanResult>,
}

#[derive(Deserialize)]
pub struct StartMultiWalletScanRequest {
    pub node_url: String,
    pub start_height: u64,
    pub wallets: Vec<WalletConfig>,
}

/// Where a wallet's ring database is stored, and what is stored there now.
///
/// The ring chosen for each spend has to outlive the session: an output spent again
/// with a different ring gives the real input away. The wallet actor will not build or
/// relay a transaction unless a changed ring database has been stored, and it stores it
/// through `StoreRingDatabaseUpdate`, encrypted with the key given here. Dart keeps the
/// blob and hands it back; it never holds the rings in the clear.
#[derive(Deserialize, Clone)]
pub struct RingStorage {
    /// Which stored wallet the rings belong to. Echoed in every `StoreRingDatabaseUpdate`
    /// so the write lands under this wallet whatever is on screen by then.
    pub wallet_id: String,
    /// The key the ring database is sealed with, and its salt, as
    /// `EncryptionKeyDerivedResponse` returned them. It has to open `encrypted_data`:
    /// when a blob is stored, derive the key for it with
    /// `DeriveEncryptionKeyRequest.for_encrypted_data` and keep using that key. A key
    /// with a new salt is right only when nothing is stored yet, or to change the key of
    /// a wallet the actor already holds (it then stores the rings again under it).
    pub key_hex: String,
    pub salt_hex: String,
    /// The blob stored for this wallet: the newest
    /// `StoreRingDatabaseUpdate.encrypted_data` for it, unchanged. Absent only if nothing
    /// has ever been stored for this wallet, in which case its rings start empty. A blob
    /// that is given must open, or the wallet cannot be sent from.
    #[serde(default)]
    pub encrypted_data: Option<String>,
}

/// The key and the blob stay out of logs.
impl std::fmt::Debug for RingStorage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RingStorage")
            .field("wallet_id", &self.wallet_id)
            .finish_non_exhaustive()
    }
}

/// Load a wallet into the wallet actor. Answered with `WalletDataRestoredResponse`.
#[derive(Deserialize)]
pub struct RestoreWalletDataRequest {
    /// Correlates this load with its `WalletDataRestoredResponse` even when an earlier
    /// load finishes after the caller has timed out.
    pub request_id: String,
    pub seed: String,
    pub network: String,
    pub outputs: Vec<OwnedOutput>,
    pub daemon_height: u64,
    /// The height the wallet has scanned to: where scanning resumes, one past the last
    /// block scanned, as `SyncProgressResponse.current_height` reports it. Outputs
    /// unlock for spending by this height, not by `daemon_height`.
    pub current_height: u64,
    #[serde(default)]
    pub block_hashes_json: Option<String>,
    #[serde(default)]
    pub pending_state_json: Option<String>,
    #[serde(default)]
    pub passphrase: String,
    #[serde(default)]
    pub bip39_account_index: u32,
    /// Required before anything is sent from this wallet. Without it the actor has
    /// nowhere to store rings and refuses to build or relay.
    #[serde(default)]
    pub ring_storage: Option<RingStorage>,
}

#[derive(Deserialize)]
pub struct GetBlockHashesRequest {}

#[derive(Serialize)]
pub struct BlockHashesResponse {
    pub success: bool,
    pub error: Option<String>,
    pub error_code: Option<u32>,
    pub error_hint: Option<String>,
    pub error_transient: Option<bool>,
    pub block_hashes_json: Option<String>,
}

#[derive(Deserialize)]
pub struct GetPendingStateRequest {}

#[derive(Serialize)]
pub struct PendingStateResponse {
    pub success: bool,
    pub error: Option<String>,
    pub error_code: Option<u32>,
    pub error_hint: Option<String>,
    pub error_transient: Option<bool>,
    pub pending_state_json: Option<String>,
}

#[derive(Serialize)]
pub struct ReorgDetectedResponse {
    pub split_height: u64,
    pub blocks_detached: u64,
    pub outputs_removed: u64,
    pub outputs_unspent: u64,
    pub removed_key_images: Vec<String>,
    pub unspent_key_images: Vec<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct DoubleSpendConflict {
    pub key_image: String,
    pub previous_spent_height: u64, // 0 = unknown
    pub new_height: u64,            // 0 = mempool
}

#[derive(Serialize)]
pub struct DoubleSpendDetectedResponse {
    pub conflicts: Vec<DoubleSpendConflict>,
}

#[derive(Deserialize)]
pub struct ConvertBip39ToLegacyRequest {
    pub bip39_mnemonic: String,
    pub account_index: u32,
    #[serde(default)]
    pub passphrase: String,
}

#[derive(Serialize)]
pub struct Bip39LegacySeedResponse {
    pub legacy_seed: String,
    pub success: bool,
    pub error: Option<String>,
    pub error_code: Option<u32>,
    pub error_hint: Option<String>,
    pub error_transient: Option<bool>,
}

// --- Freeze/Thaw signals ---

#[derive(Deserialize)]
pub struct FreezeOutputRequest {
    pub key_image: String,
}

#[derive(Deserialize)]
pub struct ThawOutputRequest {
    pub key_image: String,
}

#[derive(Serialize)]
pub struct FreezeThawResponse {
    pub success: bool,
    pub key_image: String,
    pub frozen: bool,
}

#[derive(Serialize)]
pub struct TransactionStatusUpdate {
    pub tx_id: String,
    pub status: String,
    pub confirmed_height: Option<u64>,
}

// --- Offline signing signals ---

#[derive(Deserialize)]
pub struct CreateUnsignedTransactionRequest {
    pub node_url: String,
    pub view_key_hex: String,
    pub pub_spend_key_hex: String,
    pub network: String,
    pub recipients: Vec<Recipient>,
    pub selected_outputs: Option<Vec<String>>,
    #[serde(default)]
    pub max_fee_per_weight: Option<u64>,
    /// The account to spend from, as in `CreateTransactionRequest`.
    #[serde(default)]
    pub source_account: Option<u32>,
}

/// Ask what an unsigned transaction would pay, without signing it.
///
/// The offline signer is the trusted half of a cold setup; the unsigned transaction is
/// authored by the online, view-only half, which it does not trust. Monero answers that
/// with a confirmation prompt listing every destination, and this is the data behind ours.
#[derive(Deserialize)]
pub struct PreviewUnsignedTransactionRequest {
    pub seed: String,
    pub unsigned_tx_hex: String,
    pub network: String,
    #[serde(default)]
    pub passphrase: String,
    #[serde(default)]
    pub bip39_account_index: u32,
    #[serde(default)]
    pub spend_secret_key_hex: Option<String>,
    #[serde(default)]
    pub view_secret_key_hex: Option<String>,
}

/// Sign an unsigned transaction the user has reviewed and approved.
///
/// Signing is gated on that review. `review` is the record
/// `UnsignedTransactionPreviewedResponse` returned for the screen the user confirmed, and
/// the signer refuses unless previewing these exact bytes for this wallet and network
/// gives the same record again - so what is signed is what was shown, not whatever the
/// online wallet supplies afterwards. The two limits are checked against the reviewed
/// totals, here and again at signing.
#[derive(Deserialize)]
pub struct SignUnsignedTransactionRequest {
    pub seed: String,
    pub unsigned_tx_hex: String,
    pub network: String,
    #[serde(default)]
    pub passphrase: String,
    #[serde(default)]
    pub bip39_account_index: u32,
    #[serde(default)]
    pub spend_secret_key_hex: Option<String>,
    #[serde(default)]
    pub view_secret_key_hex: Option<String>,
    /// `UnsignedTransactionPreviewedResponse.review`, unchanged, from the preview the
    /// user approved.
    pub review: String,
    /// The most the user agreed to pay in fees across the whole container, in piconero.
    /// It is the user's limit: take it from what they confirmed or from a wallet policy,
    /// never from a fee the unsigned transaction claims.
    pub max_total_fee: u64,
    /// The most the user agreed to have leave the wallet, fees included, in piconero.
    pub max_wallet_debit: u64,
}

#[derive(Deserialize)]
pub struct ExtractSignedTxSetRequest {
    pub data_hex: String,
    pub view_key_hex: String,
}

#[derive(Deserialize)]
pub struct InspectUnsignedTxSetRequest {
    pub data_hex: String,
    pub view_key_hex: String,
}

#[derive(Deserialize)]
pub struct BuildSignedTxSetRequest {
    pub unsigned_txset_hex: String,
    pub view_key_hex: String,
    pub tx_blob_hex: String,
    #[serde(default)]
    pub tx_blobs_hex: Vec<String>,
    pub key_images: Vec<String>,
    pub tx_key_images: Vec<SignedTxSetKeyImageEntry>,
}

#[derive(Deserialize)]
pub struct ExportKeyImagesRequest {
    pub seed: String,
    pub network: String,
    #[serde(default)]
    pub passphrase: String,
    #[serde(default)]
    pub bip39_account_index: u32,
}

#[derive(Deserialize)]
pub struct ImportKeyImagesRequest {
    pub data_hex: String,
    pub node_url: String,
    pub seed: String,
    #[serde(default)]
    pub passphrase: String,
    #[serde(default)]
    pub bip39_account_index: u32,
}

#[derive(Serialize)]
pub struct UnsignedTransactionCreatedResponse {
    pub success: bool,
    pub error: Option<String>,
    pub error_code: Option<u32>,
    pub error_hint: Option<String>,
    pub error_transient: Option<bool>,
    pub unsigned_tx_hex: Option<String>,
    pub fee: u64,
    pub recipients: Vec<Recipient>,
}

/// One transaction an offline signer produced, with what the online wallet needs to
/// check and relay it. It crosses both ways: out in `TransactionSignedOfflineResponse`,
/// and back in `BroadcastSignedOfflineTransactionRequest`.
#[derive(Serialize, Deserialize)]
pub struct SignedOfflineTransaction {
    pub tx_id: String,
    pub tx_blob: String,
    pub fee: u64,
    pub tx_key: String,
    pub tx_key_additional: Vec<String>,
    pub spent_key_images: Vec<String>,
    pub change_outputs: Vec<ChangeOutput>,
}

/// One destination of an unsigned transaction, for the confirmation screen.
#[derive(Serialize, Deserialize)]
pub struct TransactionDestinationPreview {
    pub address: String,
    pub amount: u64,
    /// The transaction declares this output as change.
    pub is_change: bool,
    /// This wallet can spend from `address`. Change that is not ours is the redirection
    /// attack the signer rejects - the screen must show it, not hide it.
    pub is_ours: bool,
    /// The dummy output of a one-payment transaction without change. It pays nobody: its
    /// `address` is empty and its amount is zero.
    pub is_dummy: bool,
}

/// One transaction of an unsigned container, for the confirmation screen. A wallet2
/// unsigned txset can hold several; each is signed and relayed as its own transaction.
/// Amounts are piconero.
#[derive(Serialize, Deserialize)]
pub struct TransactionSummaryPreview {
    /// The account every input was selected from; change returns to its address.
    pub source_account: u32,
    pub destinations: Vec<TransactionDestinationPreview>,
    /// Total of the inputs, each verified to belong to this wallet.
    pub input_total: u64,
    pub fee: u64,
    /// Input total minus every output this wallet can recover, so the fee and whatever
    /// is paid to others.
    pub wallet_debit: u64,
}

/// The review of an unsigned transaction: every transaction in the container with its
/// destinations, and the totals. The confirmation screen shows all of it.
#[derive(Serialize)]
pub struct UnsignedTransactionPreviewedResponse {
    pub success: bool,
    pub error: Option<String>,
    pub error_code: Option<u32>,
    pub error_hint: Option<String>,
    pub error_transient: Option<bool>,
    pub transactions: Vec<TransactionSummaryPreview>,
    pub transaction_count: u64,
    /// Totals across `transactions`, in piconero.
    pub input_total: u64,
    pub fee: u64,
    pub wallet_debit: u64,
    /// The record of this review, bound to the unsigned bytes, the wallet and the
    /// network. Opaque: hand it back unchanged as `SignUnsignedTransactionRequest.review`
    /// once the user has approved what this response shows. Absent on failure.
    pub review: Option<String>,
}

#[derive(Serialize)]
pub struct TransactionSignedOfflineResponse {
    pub success: bool,
    pub error: Option<String>,
    pub error_code: Option<u32>,
    pub error_hint: Option<String>,
    pub error_transient: Option<bool>,
    pub tx_id: Option<String>,
    pub fee: u64,
    pub tx_blob: Option<String>,
    pub signed_txset_hex: Option<String>,
    pub tx_key: Option<String>,
    pub tx_key_additional: Vec<String>,
    pub change_outputs: Vec<ChangeOutput>,
    pub spent_key_images: Vec<String>,
    pub transactions: Vec<SignedOfflineTransaction>,
}

#[derive(Serialize)]
pub struct ExtractedSignedTransaction {
    pub tx_id: String,
    pub tx_blob: String,
    pub tx_version: u64,
    pub tx_unlock_time: u64,
    pub tx_input_count: u64,
    pub tx_input_ring_sizes: Vec<u64>,
    pub tx_output_count: u64,
    pub tx_extra_len: usize,
    pub rct_type: Option<u8>,
    pub rct_fee: Option<u64>,
    pub dust: u64,
    pub fee: u64,
    pub dust_added_to_fee: bool,
    pub change_amount: u64,
    pub selected_transfer_count: u64,
    pub selected_transfer_indices: Vec<u64>,
    pub key_images_len: usize,
    pub key_images_blob_hex: String,
    pub tx_key_is_zero: bool,
    pub tx_key: Option<String>,
    pub additional_tx_key_count: u64,
    pub tx_key_additional: Vec<String>,
    pub destination_count: u64,
    pub destination_total_amount: u64,
    pub multisig_sig_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignedTxSetKeyImageEntry {
    pub public_key: String,
    pub key_image: String,
}

#[derive(Serialize)]
pub struct SignedTxSetExtractedResponse {
    pub success: bool,
    pub error: Option<String>,
    pub error_code: Option<u32>,
    pub error_hint: Option<String>,
    pub error_transient: Option<bool>,
    pub transactions: Vec<ExtractedSignedTransaction>,
    pub key_images: Vec<String>,
    pub tx_key_images: Vec<SignedTxSetKeyImageEntry>,
}

#[derive(Serialize)]
pub struct UnsignedTxSetSourceRingEntry {
    pub global_output_index: u64,
    pub output_public_key: String,
    pub commitment: String,
}

#[derive(Serialize)]
pub struct UnsignedTxSetSourceSummary {
    pub ring_size: u64,
    pub ring: Vec<UnsignedTxSetSourceRingEntry>,
    pub real_output: u64,
    pub real_global_output_index: u64,
    pub real_output_public_key: String,
    pub real_tx_public_key: String,
    pub real_out_additional_tx_keys: Vec<String>,
    pub real_output_in_tx_index: u64,
    pub amount: u64,
    pub rct: bool,
    pub mask: String,
}

#[derive(Serialize)]
pub struct UnsignedTxSetDestinationSummary {
    pub original_address_hex: String,
    pub amount: u64,
    pub spend_public_key: String,
    pub view_public_key: String,
    pub is_subaddress: bool,
    pub is_integrated: bool,
}

#[derive(Serialize)]
pub struct UnsignedTxSetConstructionSummary {
    pub source_count: u64,
    pub source_ring_sizes: Vec<u64>,
    pub sources: Vec<UnsignedTxSetSourceSummary>,
    pub change_amount: u64,
    pub change: UnsignedTxSetDestinationSummary,
    pub split_destination_count: u64,
    pub split_destination_total_amount: u64,
    pub split_destinations: Vec<UnsignedTxSetDestinationSummary>,
    pub selected_transfer_indices: Vec<u64>,
    pub extra_hex: String,
    pub unlock_time: u64,
    pub construction_flags: u8,
    pub use_rct: bool,
    pub use_view_tags: bool,
    pub rct_range_proof_type: u64,
    pub rct_bp_version: u64,
    pub destination_count: u64,
    pub destination_total_amount: u64,
    pub destinations: Vec<UnsignedTxSetDestinationSummary>,
    pub subaddr_account: u32,
    pub subaddr_indices: Vec<u32>,
}

#[derive(Serialize)]
pub struct UnsignedTxSetTransferSummary {
    pub output_public_key: String,
    pub internal_output_index: u64,
    pub global_output_index: u64,
    pub tx_public_key: String,
    pub flags_raw: u8,
    pub spent: bool,
    pub frozen: bool,
    pub rct: bool,
    pub key_image_known: bool,
    pub key_image_request: bool,
    pub key_image_partial: bool,
    pub amount: u64,
    pub additional_tx_keys: Vec<String>,
    pub subaddress_major: u64,
    pub subaddress_minor: u64,
}

#[derive(Serialize)]
pub struct UnsignedTxSetInspectedResponse {
    pub success: bool,
    pub error: Option<String>,
    pub error_code: Option<u32>,
    pub error_hint: Option<String>,
    pub error_transient: Option<bool>,
    pub archive_version: u64,
    pub transaction_count: u64,
    pub new_transfer_first: u64,
    pub new_transfer_second: u64,
    pub new_transfer_count: u64,
    pub new_transfers: Vec<UnsignedTxSetTransferSummary>,
    pub constructions: Vec<UnsignedTxSetConstructionSummary>,
}

#[derive(Serialize)]
pub struct SignedTxSetBuiltResponse {
    pub success: bool,
    pub error: Option<String>,
    pub error_code: Option<u32>,
    pub error_hint: Option<String>,
    pub error_transient: Option<bool>,
    pub signed_txset_hex: Option<String>,
}

#[derive(Serialize)]
pub struct KeyImagesExportedResponse {
    pub success: bool,
    pub error: Option<String>,
    pub error_code: Option<u32>,
    pub error_hint: Option<String>,
    pub error_transient: Option<bool>,
    pub key_images_hex: Option<String>,
    pub count: u64,
}

#[derive(Serialize)]
pub struct KeyImagesImportedResponse {
    pub success: bool,
    pub error: Option<String>,
    pub error_code: Option<u32>,
    pub error_hint: Option<String>,
    pub error_transient: Option<bool>,
    pub imported_count: u64,
    pub spent_count: u64,
    pub key_images: Vec<String>,
    pub spent_key_images: Vec<String>,
}

// --- .keys file import signals ---

#[derive(Deserialize)]
pub struct ImportKeysFileRequest {
    pub file_bytes_hex: String,
    pub password: String,
}

#[derive(Serialize)]
pub struct ImportKeysFileResponse {
    pub success: bool,
    pub error: Option<String>,
    pub error_code: Option<u32>,
    pub error_hint: Option<String>,
    pub error_transient: Option<bool>,
    pub spend_secret_key: Option<String>,
    pub view_secret_key: Option<String>,
    pub spend_public_key: Option<String>,
    pub view_public_key: Option<String>,
    pub creation_timestamp: u64,
    pub watch_only: bool,
    pub network: Option<String>,
    pub seed_language: Option<String>,
    pub mnemonic: Option<String>,
}

#[derive(Deserialize)]
pub struct ExportKeysFileRequest {
    pub seed: String,
    pub network: String,
    pub password: String,
}

#[derive(Serialize)]
pub struct ExportKeysFileResponse {
    pub success: bool,
    pub error: Option<String>,
    pub file_bytes_hex: Option<String>,
}

#[derive(Deserialize)]
pub struct StartUrEncoderRequest {
    pub data_hex: String,
    pub ur_type: String,
    pub max_fragment_len: u32,
}

#[derive(Deserialize)]
pub struct StopUrEncoderRequest {}

#[derive(Serialize)]
pub struct QrFrameResponse {
    pub modules: Vec<bool>,
    pub size: u32,
    pub seq_num: u32,
    pub seq_len: u32,
    pub uri: String,
}

#[derive(Deserialize)]
pub struct UrDecodeFrameRequest {
    pub uri: String,
}

#[derive(Deserialize)]
pub struct ResetUrDecoderRequest {}

#[derive(Serialize)]
pub struct UrDecodeProgressResponse {
    pub progress: f64,
    pub is_complete: bool,
}

#[derive(Serialize)]
pub struct UrDecodeCompleteResponse {
    pub data_hex: String,
    pub ur_type: String,
}

// --- Declared last so the numeric ids of the signals above do not move ---

/// The answer to `RestoreWalletDataRequest`, sent once the wallet is loaded and any ring
/// database write the load called for has been answered. A success means the blob Dart
/// holds is the rings held here, sealed under the key it gave.
///
/// A failure is one of two kinds, and the wallet stays loaded for scanning and balances
/// in both:
///
/// - The rings could not be loaded: the blob given did not open with the key given, it
///   disagrees with the rings already held, or the key is unusable. The actor refuses to
///   build or relay until a load succeeds. `error_transient` is false.
/// - The rings could not be stored again, after a change of key or because the blob
///   handed over was older than the rings held. `error_transient` is true. A change of
///   key is not taken up, so keep the previous key; nothing is sent until the write
///   succeeds, which the next load, build or relay tries again.
#[derive(Serialize)]
pub struct WalletDataRestoredResponse {
    pub request_id: String,
    pub success: bool,
    pub error: Option<String>,
    pub error_code: Option<u32>,
    pub error_hint: Option<String>,
    pub error_transient: Option<bool>,
}

/// Rust asks Dart to store a wallet's ring database, and waits for
/// `RingDatabaseStoredRequest` with the same `request_id` before it goes on. A build or
/// a relay is waiting on that answer, so answer every one, and do it without waiting on
/// anything else the wallet actor has to answer first.
#[derive(Serialize)]
pub struct StoreRingDatabaseUpdate {
    pub request_id: String,
    /// `RingStorage.wallet_id` of the wallet these rings belong to.
    pub wallet_id: String,
    /// The ring database sealed with that wallet's ring key, base64. Opaque: write it,
    /// replacing whatever is stored for the wallet, atomically, and hand the same string
    /// back as `RingStorage.encrypted_data` from then on.
    pub encrypted_data: String,
}

/// Dart's answer to `StoreRingDatabaseUpdate`: `success` only once `encrypted_data` is
/// durably stored.
#[derive(Deserialize)]
pub struct RingDatabaseStoredRequest {
    pub request_id: String,
    pub success: bool,
    #[serde(default)]
    pub error: Option<String>,
}

/// Relay a transaction an offline signer returned, after checking it against the
/// request it was asked to sign. Answered with `TransactionBroadcastResponse`.
///
/// The signer is another device, and what comes back from it is checked before it is
/// trusted: the transaction must spend the inputs of the request, with the rings the
/// request chose, pay its destinations their amounts, return the change to this wallet
/// and pay the fee the request allows. Anything else is refused and nothing is sent.
/// This is for a transaction built with `CreateUnsignedTransactionRequest`; one built
/// and signed online goes through `BroadcastTransactionRequest`.
#[derive(Deserialize)]
pub struct BroadcastSignedOfflineTransactionRequest {
    pub node_url: String,
    /// `UnsignedTransactionCreatedResponse.unsigned_tx_hex`: what this wallet asked the
    /// signer to sign, as this wallet kept it, not as the signer returns it.
    pub unsigned_tx_hex: String,
    /// The signer's answer: the one entry of
    /// `TransactionSignedOfflineResponse.transactions`.
    pub signed: SignedOfflineTransaction,
    /// The wallet's view key and public spend key, as given to
    /// `CreateUnsignedTransactionRequest`.
    pub view_key_hex: String,
    pub pub_spend_key_hex: String,
    /// "txHash:outputIndex" of the outputs spent, in the order of
    /// `signed.spent_key_images`, to mark them pending once relayed.
    #[serde(default)]
    pub spent_output_hashes: Vec<String>,
    #[serde(default)]
    pub do_not_relay: bool,
}

/// A ring the chain showed for one of the wallet's own spends that differs from the
/// ring the wallet recorded for it.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct RingConflict {
    pub key_image: String,
    /// The global output indexes of the ring the wallet recorded and keeps. If no ring
    /// was recorded yet, the set of outputs it had asked the daemon about.
    pub recorded_ring: Vec<u64>,
    /// The global output indexes of the ring seen on chain.
    pub seen_ring: Vec<u64>,
}

/// Sent, unasked, when a scan or a load finds rings on chain that differ from the ones
/// recorded for the same key images.
///
/// It means the output was spent with a ring this wallet did not choose: by another
/// copy of the wallet that does not share its ring database, or in blocks a node made
/// up. The wallet keeps its recorded ring, since a node can lie, so nothing changes by
/// itself. It is worth showing: two rings for one output narrow down which member is
/// real, and a second device spending from the same seed is something a user should
/// know about.
#[derive(Serialize)]
pub struct RingConflictDetectedResponse {
    pub conflicts: Vec<RingConflict>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_atomic_amounts_without_floating_point_loss() {
        assert_eq!(format_xmr_amount(0), "0.000000000000");
        assert_eq!(format_xmr_amount(1), "0.000000000001");
        assert_eq!(format_xmr_amount(u64::MAX), "18446744.073709551615");
    }

    fn round_trip<T>(value: &T) -> serde_json::Value
    where
        T: Serialize,
    {
        let json_str = serde_json::to_string(value).expect("serialize");
        serde_json::from_str(&json_str).expect("deserialize")
    }

    #[test]
    fn owned_output_round_trip_no_optionals() {
        let output = OwnedOutput {
            tx_hash: "aabb".repeat(16),
            output_index: 0,
            amount: 10_000_000_000_000,
            amount_xmr: "10.000000000000".into(),
            key: "key_hex".into(),
            key_offset: "offset_hex".into(),
            commitment_mask: "mask_hex".into(),
            subaddress_index: None,
            payment_id: None,
            received_output_bytes: "received_bytes".into(),
            block_height: 1_384_526,
            spent: false,
            spent_height: None,
            key_image: "ki_hex".into(),
            is_coinbase: false,
            frozen: false,
            global_index: None,
            export_height: None,
        };

        let json_str = serde_json::to_string(&output).expect("serialize");
        let restored: OwnedOutput = serde_json::from_str(&json_str).expect("deserialize");

        assert_eq!(restored.tx_hash, output.tx_hash);
        assert_eq!(restored.output_index, 0);
        assert_eq!(restored.amount, 10_000_000_000_000);
        assert_eq!(restored.subaddress_index, None);
        assert_eq!(restored.payment_id, None);
        assert_eq!(restored.block_height, 1_384_526);
        assert!(!restored.spent);
        assert_eq!(restored.spent_height, None);
        assert!(!restored.is_coinbase);
        assert!(!restored.frozen);
    }

    /// The global index is what a spend needs and only a scan can supply, so it has to
    /// survive the trip to Dart's storage and back. The ring does not make that trip: it
    /// is a copy of the ring database entry, which is stored on its own.
    #[test]
    fn owned_output_carries_the_global_index_and_not_the_ring() {
        let core = monero_rust::WalletOutput {
            tx_hash: "indexed".into(),
            output_index: 300,
            amount: 5,
            key: "k".into(),
            key_offset: "o".into(),
            commitment_mask: "m".into(),
            subaddress_index: None,
            payment_id: None,
            received_output_bytes: "b".into(),
            global_index: Some(123_456_789),
            ring: Some(monero_rust::native::DecoySelection {
                real_index: 1,
                offsets: vec![5, 2, 9],
                ring: Vec::new(),
            }),
            block_height: 999,
            spent: false,
            spent_height: None,
            key_image: "ki".into(),
            is_coinbase: true,
            frozen: false,
            export_height: Some(990),
        };

        let signal = OwnedOutput::from(&core);
        let json = round_trip(&signal);
        assert_eq!(json["output_index"], 300);
        assert_eq!(json["global_index"], 123_456_789);
        assert_eq!(json["export_height"], 990);
        assert!(json.get("ring").is_none());

        let restored: OwnedOutput = serde_json::from_value(json).expect("deserialize");
        let back = monero_rust::WalletOutput::from(restored);
        assert_eq!(back.output_index, 300);
        assert_eq!(back.global_index, Some(123_456_789));
        assert_eq!(back.export_height, Some(990));
        assert_eq!(back.ring, None);
    }

    /// Outputs stored before the global index existed have no such key. They load, and
    /// the core refuses to spend them until a scan supplies the index.
    #[test]
    fn owned_output_without_a_global_index_reads_as_none() {
        let json = r#"{
            "tx_hash": "old", "output_index": 0, "amount": 1, "amount_xmr": "0.000000000001",
            "key": "k", "key_offset": "o", "commitment_mask": "m",
            "subaddress_index": null, "payment_id": null, "received_output_bytes": "b",
            "block_height": 10, "spent": false, "key_image": "ki", "is_coinbase": false
        }"#;
        let output: OwnedOutput = serde_json::from_str(json).expect("deserialize");
        assert_eq!(output.global_index, None);
        assert_eq!(output.export_height, None);
    }

    #[test]
    fn owned_output_round_trip_with_subaddress_and_payment_id() {
        let output = OwnedOutput {
            tx_hash: "tx_with_sub".into(),
            output_index: 1,
            amount: 500,
            amount_xmr: "0.000000000500".into(),
            key: "k".into(),
            key_offset: "o".into(),
            commitment_mask: "m".into(),
            subaddress_index: Some((2, 5)),
            payment_id: Some("deadbeef12345678".into()),
            received_output_bytes: "b".into(),
            block_height: 999,
            spent: true,
            spent_height: Some(1_000),
            key_image: "ki".into(),
            is_coinbase: true,
            frozen: true,
            global_index: None,
            export_height: None,
        };

        let json_str = serde_json::to_string(&output).expect("serialize");
        let restored: OwnedOutput = serde_json::from_str(&json_str).expect("deserialize");

        assert_eq!(restored.subaddress_index, Some((2, 5)));
        assert_eq!(restored.payment_id.as_deref(), Some("deadbeef12345678"));
        assert!(restored.spent);
        assert!(restored.is_coinbase);
        assert!(restored.frozen);
    }

    #[test]
    fn change_output_round_trip() {
        let change = ChangeOutput {
            tx_hash: "change_tx".into(),
            output_index: 1,
            amount: 999_956_000_000,
            amount_xmr: "0.999956000000".into(),
            key: "ck".into(),
            key_offset: "co".into(),
            commitment_mask: "cm".into(),
            subaddress_index: Some((0, 1)),
            received_output_bytes: "cb".into(),
            key_image: "cki".into(),
        };

        let json_str = serde_json::to_string(&change).expect("serialize");
        let restored: ChangeOutput = serde_json::from_str(&json_str).expect("deserialize");

        assert_eq!(restored.tx_hash, "change_tx");
        assert_eq!(restored.subaddress_index, Some((0, 1)));
        assert_eq!(restored.amount, 999_956_000_000);
    }

    #[test]
    fn change_output_no_subaddress() {
        let change = ChangeOutput {
            tx_hash: "c2".into(),
            output_index: 0,
            amount: 100,
            amount_xmr: "0.000000000100".into(),
            key: "k".into(),
            key_offset: "o".into(),
            commitment_mask: "m".into(),
            subaddress_index: None,
            received_output_bytes: "b".into(),
            key_image: "ki".into(),
        };

        let json_str = serde_json::to_string(&change).expect("serialize");
        let restored: ChangeOutput = serde_json::from_str(&json_str).expect("deserialize");

        assert_eq!(restored.subaddress_index, None);
    }

    #[test]
    fn block_scan_response_round_trip() {
        let output = OwnedOutput {
            tx_hash: "scan_tx".into(),
            output_index: 0,
            amount: 7_777,
            amount_xmr: "0.000000007777".into(),
            key: "k".into(),
            key_offset: "o".into(),
            commitment_mask: "m".into(),
            subaddress_index: Some((0, 0)),
            payment_id: None,
            received_output_bytes: "b".into(),
            block_height: 1_384_526,
            spent: false,
            spent_height: None,
            key_image: "ki".into(),
            is_coinbase: false,
            frozen: false,
            global_index: None,
            export_height: None,
        };

        let response = BlockScanResponse {
            success: true,
            error: None,
            error_code: None,
            error_hint: None,
            error_transient: None,
            block_height: 1_384_526,
            block_hash: "a5918cf3".into(),
            block_timestamp: 1_688_074_142,
            tx_count: 2,
            outputs: vec![output],
            daemon_height: 2_037_532,
            spent_key_images: vec!["spent_ki_1".into(), "spent_ki_2".into()],
            spent_key_image_tx_hashes: vec!["spent_tx_1".into()],
        };

        let json_str = serde_json::to_string(&response).expect("serialize");
        let restored: BlockScanResponse = serde_json::from_str(&json_str).expect("deserialize");

        assert!(restored.success);
        assert_eq!(restored.error, None);
        assert_eq!(restored.block_height, 1_384_526);
        assert_eq!(restored.tx_count, 2);
        assert_eq!(restored.outputs.len(), 1);
        assert_eq!(restored.outputs[0].tx_hash, "scan_tx");
        assert_eq!(restored.outputs[0].subaddress_index, Some((0, 0)));
        assert_eq!(restored.spent_key_images.len(), 2);
        assert_eq!(restored.daemon_height, 2_037_532);
    }

    #[test]
    fn block_scan_response_empty_outputs() {
        let response = BlockScanResponse {
            success: true,
            error: None,
            error_code: None,
            error_hint: None,
            error_transient: None,
            block_height: 100,
            block_hash: "hash".into(),
            block_timestamp: 0,
            tx_count: 0,
            outputs: vec![],
            daemon_height: 200,
            spent_key_images: vec![],
            spent_key_image_tx_hashes: vec![],
        };

        let json_str = serde_json::to_string(&response).expect("serialize");
        let restored: BlockScanResponse = serde_json::from_str(&json_str).expect("deserialize");

        assert!(restored.outputs.is_empty());
        assert!(restored.spent_key_images.is_empty());
    }

    #[test]
    fn block_scan_response_with_error() {
        let response = BlockScanResponse {
            success: false,
            error: Some("Connection refused".into()),
            error_code: None,
            error_hint: None,
            error_transient: None,
            block_height: 0,
            block_hash: String::new(),
            block_timestamp: 0,
            tx_count: 0,
            outputs: vec![],
            daemon_height: 0,
            spent_key_images: vec![],
            spent_key_image_tx_hashes: vec![],
        };

        let v = round_trip(&response);
        assert_eq!(v["success"], false);
        assert_eq!(v["error"], "Connection refused");
    }

    #[test]
    fn transaction_created_response_round_trip() {
        let change = ChangeOutput {
            tx_hash: "change_hash".into(),
            output_index: 1,
            amount: 800_000,
            amount_xmr: "0.000000800000".into(),
            key: "ck".into(),
            key_offset: "co".into(),
            commitment_mask: "cm".into(),
            subaddress_index: Some((0, 0)),
            received_output_bytes: "cb".into(),
            key_image: "cki".into(),
        };

        let response = TransactionCreatedResponse {
            success: true,
            error: None,
            error_code: None,
            error_hint: None,
            error_transient: None,
            tx_id: "txid_hex".into(),
            fee: 44_000_000,
            tx_blob: Some("blob_hex".into()),
            tx_key: Some("txkey_hex".into()),
            tx_key_additional: vec!["extra1".into()],
            spent_output_hashes: vec!["spent1:0".into(), "spent2:1".into()],
            change_outputs: vec![change],
        };

        let v = round_trip(&response);
        assert_eq!(v["success"], true);
        assert_eq!(v["tx_id"], "txid_hex");
        assert_eq!(v["fee"], 44_000_000);
        assert_eq!(v["tx_blob"], "blob_hex");
        assert_eq!(v["tx_key"], "txkey_hex");
        assert_eq!(v["tx_key_additional"].as_array().map(|a| a.len()), Some(1));
        assert_eq!(
            v["spent_output_hashes"].as_array().map(|a| a.len()),
            Some(2)
        );
        assert_eq!(v["change_outputs"].as_array().map(|a| a.len()), Some(1));
        assert_eq!(v["change_outputs"][0]["subaddress_index"][0], 0);
        assert_eq!(v["change_outputs"][0]["subaddress_index"][1], 0);
    }

    #[test]
    fn multi_wallet_scan_response_round_trip() {
        let output = OwnedOutput {
            tx_hash: "multi_tx".into(),
            output_index: 0,
            amount: 500,
            amount_xmr: "0.000000000500".into(),
            key: "k".into(),
            key_offset: "o".into(),
            commitment_mask: "m".into(),
            subaddress_index: None,
            payment_id: None,
            received_output_bytes: "b".into(),
            block_height: 5_000,
            spent: false,
            spent_height: None,
            key_image: "ki".into(),
            is_coinbase: false,
            frozen: false,
            global_index: None,
            export_height: None,
        };

        let response = MultiWalletScanResponse {
            success: true,
            error: None,
            error_code: None,
            error_hint: None,
            error_transient: None,
            block_height: 5_000,
            block_hash: "blockhash".into(),
            block_timestamp: 1_700_000_000,
            tx_count: 3,
            daemon_height: 5_100,
            spent_key_images: vec!["ki1".into()],
            spent_key_image_tx_hashes: vec!["txh1".into()],
            wallet_results: vec![
                WalletScanResult {
                    address: "5wallet1addr".into(),
                    outputs: vec![],
                },
                WalletScanResult {
                    address: "5wallet2addr".into(),
                    outputs: vec![output],
                },
            ],
        };

        let v = round_trip(&response);
        assert_eq!(v["wallet_results"].as_array().map(|a| a.len()), Some(2));
        assert_eq!(
            v["wallet_results"][0]["outputs"]
                .as_array()
                .map(|a| a.len()),
            Some(0)
        );
        assert_eq!(
            v["wallet_results"][1]["outputs"]
                .as_array()
                .map(|a| a.len()),
            Some(1)
        );
        assert_eq!(v["wallet_results"][1]["address"], "5wallet2addr");
    }

    #[test]
    fn recipient_round_trip() {
        let r = Recipient {
            address: "5addr1".into(),
            amount: 1_000_000_000_000,
        };

        let json_str = serde_json::to_string(&r).expect("serialize");
        let restored: Recipient = serde_json::from_str(&json_str).expect("deserialize");

        assert_eq!(restored.address, "5addr1");
        assert_eq!(restored.amount, 1_000_000_000_000);
    }

    #[test]
    fn wallet_scan_result_round_trip() {
        let result = WalletScanResult {
            address: "5scanaddr".into(),
            outputs: vec![],
        };

        let json_str = serde_json::to_string(&result).expect("serialize");
        let restored: WalletScanResult = serde_json::from_str(&json_str).expect("deserialize");

        assert_eq!(restored.address, "5scanaddr");
        assert!(restored.outputs.is_empty());
    }

    #[test]
    fn double_spend_conflict_round_trip() {
        let conflict = DoubleSpendConflict {
            key_image: "ki_conflict".into(),
            previous_spent_height: 1000,
            new_height: 1005,
        };

        let json_str = serde_json::to_string(&conflict).expect("serialize");
        let restored: DoubleSpendConflict = serde_json::from_str(&json_str).expect("deserialize");

        assert_eq!(restored.key_image, "ki_conflict");
        assert_eq!(restored.previous_spent_height, 1000);
        assert_eq!(restored.new_height, 1005);
    }

    #[test]
    fn sync_progress_response_serialize() {
        let response = SyncProgressResponse {
            current_height: 1500,
            daemon_height: 2000,
            is_synced: false,
            is_scanning: true,
        };

        let v = round_trip(&response);
        assert_eq!(v["current_height"], 1500);
        assert_eq!(v["daemon_height"], 2000);
        assert_eq!(v["is_synced"], false);
        assert_eq!(v["is_scanning"], true);
    }

    #[test]
    fn keys_derived_response_serialize() {
        let response = KeysDerivedResponse {
            address: "5addr".into(),
            secret_spend_key: "ssk".into(),
            secret_view_key: "svk".into(),
            public_spend_key: "psk".into(),
            public_view_key: "pvk".into(),
            success: true,
            error: None,
            error_code: None,
            error_hint: None,
            error_transient: None,
        };

        let v = round_trip(&response);
        assert_eq!(v["address"], "5addr");
        assert_eq!(v["secret_spend_key"], "ssk");
        assert_eq!(v["error"], serde_json::Value::Null);
    }

    #[test]
    fn transaction_broadcast_response_serialize() {
        let response = TransactionBroadcastResponse {
            success: false,
            error: Some("Double spend".into()),
            error_code: None,
            error_hint: None,
            error_transient: None,
            tx_id: None,
            is_retryable: false,
            is_double_spend: true,
        };

        let v = round_trip(&response);
        assert_eq!(v["success"], false);
        assert_eq!(v["error"], "Double spend");
        assert_eq!(v["tx_id"], serde_json::Value::Null);
        assert_eq!(v["is_double_spend"], true);
        assert_eq!(v["is_retryable"], false);
    }

    #[test]
    fn reorg_detected_response_serialize() {
        let response = ReorgDetectedResponse {
            split_height: 1000,
            blocks_detached: 5,
            outputs_removed: 2,
            outputs_unspent: 1,
            removed_key_images: vec!["rki1".into(), "rki2".into()],
            unspent_key_images: vec!["uki1".into()],
        };

        let v = round_trip(&response);
        assert_eq!(v["split_height"], 1000);
        assert_eq!(v["blocks_detached"], 5);
        assert_eq!(v["removed_key_images"].as_array().map(|a| a.len()), Some(2));
        assert_eq!(v["unspent_key_images"].as_array().map(|a| a.len()), Some(1));
    }

    #[test]
    fn double_spend_detected_response_serialize() {
        let response = DoubleSpendDetectedResponse {
            conflicts: vec![
                DoubleSpendConflict {
                    key_image: "ki_a".into(),
                    previous_spent_height: 100,
                    new_height: 105,
                },
                DoubleSpendConflict {
                    key_image: "ki_b".into(),
                    previous_spent_height: 0,
                    new_height: 0,
                },
            ],
        };

        let v = round_trip(&response);
        let conflicts = v["conflicts"].as_array().expect("conflicts array");
        assert_eq!(conflicts.len(), 2);
        assert_eq!(conflicts[0]["key_image"], "ki_a");
        assert_eq!(conflicts[1]["previous_spent_height"], 0);
    }

    #[test]
    fn unsigned_transaction_created_response_serialize() {
        let response = UnsignedTransactionCreatedResponse {
            success: true,
            error: None,
            error_code: None,
            error_hint: None,
            error_transient: None,
            unsigned_tx_hex: Some("aabbccdd".into()),
            fee: 50_000_000,
            recipients: vec![Recipient {
                address: "5dest1".into(),
                amount: 1_000_000_000_000,
            }],
        };

        let v = round_trip(&response);
        assert_eq!(v["unsigned_tx_hex"], "aabbccdd");
        assert_eq!(v["fee"], 50_000_000);
        assert_eq!(v["recipients"][0]["address"], "5dest1");
    }

    #[test]
    fn transaction_signed_offline_response_serialize() {
        let change = ChangeOutput {
            tx_hash: "signed_change".into(),
            output_index: 1,
            amount: 800_000,
            amount_xmr: "0.000000800000".into(),
            key: "ck".into(),
            key_offset: "co".into(),
            commitment_mask: "cm".into(),
            subaddress_index: None,
            received_output_bytes: "cb".into(),
            key_image: "cki".into(),
        };

        let response = TransactionSignedOfflineResponse {
            success: true,
            error: None,
            error_code: None,
            error_hint: None,
            error_transient: None,
            tx_id: Some("signed_txid".into()),
            fee: 44_000_000,
            tx_blob: Some("signed_blob".into()),
            signed_txset_hex: Some("signed_txset".into()),
            tx_key: Some("signed_key".into()),
            tx_key_additional: vec![],
            change_outputs: vec![change],
            spent_key_images: vec!["spent_ki".into()],
            transactions: vec![SignedOfflineTransaction {
                tx_id: "signed_txid".into(),
                tx_blob: "signed_blob".into(),
                fee: 44_000_000,
                tx_key: "signed_key".into(),
                tx_key_additional: vec![],
                spent_key_images: vec!["spent_ki".into()],
                change_outputs: vec![],
            }],
        };

        let v = round_trip(&response);
        assert_eq!(v["tx_id"], "signed_txid");
        assert_eq!(v["signed_txset_hex"], "signed_txset");
        assert_eq!(
            v["change_outputs"][0]["subaddress_index"],
            serde_json::Value::Null
        );
        assert_eq!(v["spent_key_images"][0], "spent_ki");
        assert_eq!(v["transactions"][0]["tx_id"], "signed_txid");
    }

    #[test]
    fn signed_txset_extracted_response_serialize() {
        let response = SignedTxSetExtractedResponse {
            success: true,
            error: None,
            error_code: None,
            error_hint: None,
            error_transient: None,
            transactions: vec![ExtractedSignedTransaction {
                tx_id: "signed_txid".into(),
                tx_blob: "signed_blob".into(),
                tx_version: 2,
                tx_unlock_time: 0,
                tx_input_count: 2,
                tx_input_ring_sizes: vec![16, 16],
                tx_output_count: 2,
                tx_extra_len: 44,
                rct_type: Some(6),
                rct_fee: Some(123),
                dust: 0,
                fee: 123,
                dust_added_to_fee: false,
                change_amount: 456,
                selected_transfer_count: 2,
                selected_transfer_indices: vec![0, 20],
                key_images_len: 64,
                key_images_blob_hex: "abcd".into(),
                tx_key_is_zero: false,
                tx_key: Some("txkey".into()),
                additional_tx_key_count: 1,
                tx_key_additional: vec!["txkey2".into()],
                destination_count: 1,
                destination_total_amount: 789,
                multisig_sig_count: 0,
            }],
            key_images: vec!["ki1".into(), "ki2".into()],
            tx_key_images: vec![SignedTxSetKeyImageEntry {
                public_key: "pubkey".into(),
                key_image: "ki1".into(),
            }],
        };

        let v = round_trip(&response);
        assert_eq!(v["success"], true);
        assert_eq!(v["transactions"].as_array().map(|a| a.len()), Some(1));
        assert_eq!(v["transactions"][0]["tx_id"], "signed_txid");
        assert_eq!(v["transactions"][0]["tx_blob"], "signed_blob");
        assert_eq!(v["transactions"][0]["tx_version"], 2);
        assert_eq!(v["transactions"][0]["tx_unlock_time"], 0);
        assert_eq!(v["transactions"][0]["tx_input_count"], 2);
        assert_eq!(
            v["transactions"][0]["tx_input_ring_sizes"],
            serde_json::json!([16, 16])
        );
        assert_eq!(v["transactions"][0]["tx_output_count"], 2);
        assert_eq!(v["transactions"][0]["tx_extra_len"], 44);
        assert_eq!(v["transactions"][0]["rct_type"], 6);
        assert_eq!(v["transactions"][0]["rct_fee"], 123);
        assert_eq!(v["transactions"][0]["dust"], 0);
        assert_eq!(v["transactions"][0]["fee"], 123);
        assert_eq!(v["transactions"][0]["dust_added_to_fee"], false);
        assert_eq!(v["transactions"][0]["change_amount"], 456);
        assert_eq!(v["transactions"][0]["selected_transfer_count"], 2);
        assert_eq!(
            v["transactions"][0]["selected_transfer_indices"],
            serde_json::json!([0, 20])
        );
        assert_eq!(v["transactions"][0]["key_images_len"], 64);
        assert_eq!(v["transactions"][0]["key_images_blob_hex"], "abcd");
        assert_eq!(v["transactions"][0]["tx_key_is_zero"], false);
        assert_eq!(v["transactions"][0]["tx_key"], "txkey");
        assert_eq!(v["transactions"][0]["additional_tx_key_count"], 1);
        assert_eq!(v["transactions"][0]["tx_key_additional"][0], "txkey2");
        assert_eq!(v["transactions"][0]["destination_count"], 1);
        assert_eq!(v["transactions"][0]["destination_total_amount"], 789);
        assert_eq!(v["transactions"][0]["multisig_sig_count"], 0);
        assert_eq!(v["key_images"].as_array().map(|a| a.len()), Some(2));
        assert_eq!(v["tx_key_images"].as_array().map(|a| a.len()), Some(1));
        assert_eq!(v["tx_key_images"][0]["public_key"], "pubkey");
        assert_eq!(v["tx_key_images"][0]["key_image"], "ki1");
    }

    #[test]
    fn unsigned_txset_inspected_response_serialize() {
        let response = UnsignedTxSetInspectedResponse {
            success: true,
            error: None,
            error_code: None,
            error_hint: None,
            error_transient: None,
            archive_version: 2,
            transaction_count: 1,
            new_transfer_first: 80,
            new_transfer_second: 81,
            new_transfer_count: 1,
            new_transfers: vec![UnsignedTxSetTransferSummary {
                output_public_key: "transfer_opk".into(),
                internal_output_index: 2,
                global_output_index: 1234,
                tx_public_key: "transfer_tpk".into(),
                flags_raw: 0x0c,
                spent: false,
                frozen: false,
                rct: true,
                key_image_known: true,
                key_image_request: false,
                key_image_partial: false,
                amount: 42,
                additional_tx_keys: vec!["transfer_extra_tpk".into()],
                subaddress_major: 0,
                subaddress_minor: 1,
            }],
            constructions: vec![UnsignedTxSetConstructionSummary {
                source_count: 2,
                source_ring_sizes: vec![16, 16],
                sources: vec![UnsignedTxSetSourceSummary {
                    ring_size: 16,
                    ring: vec![
                        UnsignedTxSetSourceRingEntry {
                            global_output_index: 122,
                            output_public_key: "ring_opk_0".into(),
                            commitment: "ring_commitment_0".into(),
                        },
                        UnsignedTxSetSourceRingEntry {
                            global_output_index: 123,
                            output_public_key: "opk".into(),
                            commitment: "ring_commitment_1".into(),
                        },
                    ],
                    real_output: 4,
                    real_global_output_index: 123,
                    real_output_public_key: "opk".into(),
                    real_tx_public_key: "tpk".into(),
                    real_out_additional_tx_keys: vec!["extra_tpk".into()],
                    real_output_in_tx_index: 1,
                    amount: 0,
                    rct: true,
                    mask: "mask".into(),
                }],
                change_amount: 10,
                change: UnsignedTxSetDestinationSummary {
                    original_address_hex: String::new(),
                    amount: 10,
                    spend_public_key: "change_spend".into(),
                    view_public_key: "change_view".into(),
                    is_subaddress: false,
                    is_integrated: false,
                },
                split_destination_count: 2,
                split_destination_total_amount: 50,
                split_destinations: vec![
                    UnsignedTxSetDestinationSummary {
                        original_address_hex: String::new(),
                        amount: 10,
                        spend_public_key: "change_spend".into(),
                        view_public_key: "change_view".into(),
                        is_subaddress: false,
                        is_integrated: false,
                    },
                    UnsignedTxSetDestinationSummary {
                        original_address_hex: "0011".into(),
                        amount: 40,
                        spend_public_key: "spend".into(),
                        view_public_key: "view".into(),
                        is_subaddress: false,
                        is_integrated: false,
                    },
                ],
                selected_transfer_indices: vec![0, 20],
                extra_hex: "abcd".into(),
                unlock_time: 0,
                construction_flags: 3,
                use_rct: true,
                use_view_tags: true,
                rct_range_proof_type: 3,
                rct_bp_version: 4,
                destination_count: 1,
                destination_total_amount: 40,
                destinations: vec![UnsignedTxSetDestinationSummary {
                    original_address_hex: "0011".into(),
                    amount: 40,
                    spend_public_key: "spend".into(),
                    view_public_key: "view".into(),
                    is_subaddress: false,
                    is_integrated: false,
                }],
                subaddr_account: 0,
                subaddr_indices: vec![0],
            }],
        };

        let v = round_trip(&response);
        assert_eq!(v["success"], true);
        assert_eq!(v["archive_version"], 2);
        assert_eq!(v["transaction_count"], 1);
        assert_eq!(v["new_transfer_first"], 80);
        assert_eq!(v["new_transfer_second"], 81);
        assert_eq!(v["new_transfer_count"], 1);
        assert_eq!(v["new_transfers"][0]["flags_raw"], 12);
        assert_eq!(
            v["new_transfers"][0]["additional_tx_keys"][0],
            "transfer_extra_tpk"
        );
        assert_eq!(v["constructions"][0]["source_ring_sizes"][0], 16);
        assert_eq!(
            v["constructions"][0]["sources"][0]["ring"]
                .as_array()
                .map(|a| a.len()),
            Some(2)
        );
        assert_eq!(
            v["constructions"][0]["sources"][0]["ring"][1]["commitment"],
            "ring_commitment_1"
        );
        assert_eq!(
            v["constructions"][0]["sources"][0]["real_out_additional_tx_keys"][0],
            "extra_tpk"
        );
        assert_eq!(v["constructions"][0]["sources"][0]["mask"], "mask");
        assert_eq!(v["constructions"][0]["change"]["amount"], 10);
        assert_eq!(v["constructions"][0]["construction_flags"], 3);
        assert_eq!(
            v["constructions"][0]["split_destinations"]
                .as_array()
                .map(|a| a.len()),
            Some(2)
        );
        assert_eq!(v["constructions"][0]["selected_transfer_indices"][1], 20);
        assert_eq!(v["constructions"][0]["destinations"][0]["amount"], 40);
    }

    #[test]
    fn create_transaction_request_deserialize() {
        let json = r#"{
            "node_url": "http://localhost:38081",
            "seed": "test seed words",
            "network": "stagenet",
            "recipients": [{"address": "5addr", "amount": 1000000000000}],
            "selected_outputs": ["txhash1:0"],
            "passphrase": "mypass",
            "bip39_account_index": 2,
            "subtract_fee": true
        }"#;

        let req: CreateTransactionRequest = serde_json::from_str(json).expect("deserialize");

        assert_eq!(req.node_url, "http://localhost:38081");
        assert_eq!(req.recipients.len(), 1);
        assert_eq!(req.recipients[0].amount, 1_000_000_000_000);
        assert_eq!(req.selected_outputs, Some(vec!["txhash1:0".into()]));
        assert_eq!(req.passphrase, "mypass");
        assert_eq!(req.bip39_account_index, 2);
        assert!(req.subtract_fee);
    }

    #[test]
    fn create_transaction_request_defaults() {
        let json = r#"{
            "node_url": "http://node:38081",
            "seed": "seed",
            "network": "mainnet",
            "recipients": [{"address": "a", "amount": 1}]
        }"#;

        let req: CreateTransactionRequest = serde_json::from_str(json).expect("deserialize");

        assert_eq!(req.selected_outputs, None);
        assert_eq!(req.passphrase, "");
        assert_eq!(req.bip39_account_index, 0);
        assert!(!req.subtract_fee);
    }

    #[test]
    fn create_unsigned_transaction_request_fee_override_deserialize() {
        let json = r#"{
            "node_url": "http://localhost:18081",
            "view_key_hex": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "pub_spend_key_hex": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
            "network": "mainnet",
            "recipients": [{"address": "4dest", "amount": 1000000000000}],
            "selected_outputs": ["txhash1:0"],
            "max_fee_per_weight": 2000000
        }"#;

        let req: CreateUnsignedTransactionRequest =
            serde_json::from_str(json).expect("deserialize");

        assert_eq!(req.node_url, "http://localhost:18081");
        assert_eq!(req.recipients.len(), 1);
        assert_eq!(req.selected_outputs, Some(vec!["txhash1:0".into()]));
        assert_eq!(req.max_fee_per_weight, Some(2_000_000));
    }

    #[test]
    fn scan_block_request_accounts_deserialize() {
        let json = r#"{
            "node_url": "http://localhost:38081",
            "block_height": 1384526,
            "seed": "seed words",
            "network": "stagenet",
            "account_lookahead": 1,
            "subaddress_lookahead": 20,
            "accounts_to_scan": [1]
        }"#;

        let req: ScanBlockRequest = serde_json::from_str(json).expect("deserialize");

        assert_eq!(req.block_height, 1_384_526);
        assert_eq!(req.account_lookahead, 1);
        assert_eq!(req.subaddress_lookahead, 20);
        assert_eq!(req.accounts_to_scan, Some(vec![1]));
    }

    #[test]
    fn start_continuous_scan_request_deserialize() {
        let json = r#"{
            "node_url": "http://localhost:38081",
            "start_height": 1000,
            "seed": "seed words",
            "network": "stagenet",
            "account_lookahead": 5,
            "subaddress_lookahead": 10,
            "accounts_to_scan": [0, 1, 2]
        }"#;

        let req: StartContinuousScanRequest = serde_json::from_str(json).expect("deserialize");

        assert_eq!(req.start_height, 1000);
        assert_eq!(req.account_lookahead, 5);
        assert_eq!(req.subaddress_lookahead, 10);
        assert_eq!(req.accounts_to_scan, Some(vec![0, 1, 2]));
    }

    /// Requests written before the account fields existed still parse, and mean what
    /// they meant where they can: account 0, or the account of the selection.
    #[test]
    fn send_requests_take_an_optional_source_account() {
        let send: CreateTransactionRequest = serde_json::from_str(
            r#"{"node_url":"http://n","seed":"s","network":"mainnet","recipients":[],
                "selected_outputs":null}"#,
        )
        .expect("deserialize");
        assert_eq!(send.source_account, None);

        let send: CreateTransactionRequest = serde_json::from_str(
            r#"{"node_url":"http://n","seed":"s","network":"mainnet","recipients":[],
                "selected_outputs":null,"source_account":2}"#,
        )
        .expect("deserialize");
        assert_eq!(send.source_account, Some(2));

        let sweep: SweepAllRequest = serde_json::from_str(
            r#"{"node_url":"http://n","seed":"s","network":"mainnet",
                "destination_address":"4dest","selected_outputs":null,
                "source_account":1,"subaddress_indices":[0,3]}"#,
        )
        .expect("deserialize");
        assert_eq!(sweep.source_account, Some(1));
        assert_eq!(sweep.subaddress_indices, Some(vec![0, 3]));

        let sweep: SweepAllRequest = serde_json::from_str(
            r#"{"node_url":"http://n","seed":"s","network":"mainnet",
                "destination_address":"4dest","selected_outputs":null}"#,
        )
        .expect("deserialize");
        assert_eq!(sweep.source_account, None);
        assert_eq!(sweep.subaddress_indices, None);

        let unsigned: CreateUnsignedTransactionRequest = serde_json::from_str(
            r#"{"node_url":"http://n","view_key_hex":"v","pub_spend_key_hex":"p",
                "network":"mainnet","recipients":[],"selected_outputs":null,
                "source_account":4}"#,
        )
        .expect("deserialize");
        assert_eq!(unsigned.source_account, Some(4));
    }

    #[test]
    fn broadcast_signed_offline_transaction_request_deserialize() {
        let json = r#"{
            "node_url": "http://node:18081",
            "unsigned_tx_hex": "aabb",
            "signed": {
                "tx_id": "txid", "tx_blob": "ccdd", "fee": 42, "tx_key": "key",
                "tx_key_additional": ["extra"], "spent_key_images": ["ki"],
                "change_outputs": [{
                    "tx_hash": "txid", "output_index": 1, "amount": 7,
                    "amount_xmr": "0.000000000007", "key": "k", "key_offset": "o",
                    "commitment_mask": "m", "subaddress_index": null,
                    "received_output_bytes": "b", "key_image": "cki"
                }]
            },
            "view_key_hex": "view",
            "pub_spend_key_hex": "spend",
            "spent_output_hashes": ["h:0"]
        }"#;
        let req: BroadcastSignedOfflineTransactionRequest =
            serde_json::from_str(json).expect("deserialize");
        assert_eq!(req.unsigned_tx_hex, "aabb");
        assert_eq!(req.signed.tx_id, "txid");
        assert_eq!(req.signed.fee, 42);
        assert_eq!(req.signed.tx_key_additional, vec!["extra"]);
        assert_eq!(req.signed.change_outputs[0].key_image, "cki");
        assert_eq!(req.spent_output_hashes, vec!["h:0"]);
        assert!(!req.do_not_relay);
    }

    #[test]
    fn ring_conflict_detected_response_serialize() {
        let json = round_trip(&RingConflictDetectedResponse {
            conflicts: vec![RingConflict {
                key_image: "ki".into(),
                recorded_ring: vec![5, 7, 16],
                seen_ring: vec![10, 40, 45],
            }],
        });
        assert_eq!(json["conflicts"][0]["key_image"], "ki");
        assert_eq!(
            json["conflicts"][0]["recorded_ring"],
            serde_json::json!([5, 7, 16])
        );
        assert_eq!(
            json["conflicts"][0]["seen_ring"],
            serde_json::json!([10, 40, 45])
        );
    }

    #[test]
    fn restore_wallet_data_request_carries_ring_storage() {
        let json = r#"{
            "request_id": "load-rings",
            "seed": "test seed",
            "network": "stagenet",
            "outputs": [],
            "daemon_height": 2000,
            "current_height": 1500,
            "ring_storage": {
                "wallet_id": "wallet-a",
                "key_hex": "aa",
                "salt_hex": "bb",
                "encrypted_data": "Y2lwaGVydGV4dA=="
            }
        }"#;
        let req: RestoreWalletDataRequest = serde_json::from_str(json).expect("deserialize");
        let storage = req.ring_storage.expect("ring storage");
        assert_eq!(storage.wallet_id, "wallet-a");
        assert_eq!(storage.key_hex, "aa");
        assert_eq!(storage.salt_hex, "bb");
        assert_eq!(storage.encrypted_data.as_deref(), Some("Y2lwaGVydGV4dA=="));

        // The key and the blob are not for logs.
        let debug = format!("{storage:?}");
        assert!(debug.contains("wallet-a"));
        assert!(!debug.contains("aa\""), "{debug}");
        assert!(!debug.contains("Y2lwaGVydGV4dA"), "{debug}");
    }

    /// The ring database does not cross to Dart in the clear in either direction: a
    /// request that still carries the old plaintext field has it ignored, not loaded.
    #[test]
    fn ring_storage_takes_no_plaintext_ring_database() {
        let json = r#"{
            "wallet_id": "wallet-a", "key_hex": "aa", "salt_hex": "bb",
            "ring_database_json": "{\"rings\":{}}"
        }"#;
        let storage: RingStorage = serde_json::from_str(json).expect("deserialize");
        assert_eq!(storage.encrypted_data, None);
    }

    /// A wallet that has never stored rings has no blob to hand over, and a request
    /// without ring storage at all still loads the wallet.
    #[test]
    fn restore_wallet_data_request_ring_storage_is_optional() {
        let json = r#"{
            "request_id": "load-new",
            "seed": "test seed", "network": "stagenet", "outputs": [],
            "daemon_height": 1, "current_height": 1,
            "ring_storage": { "wallet_id": "new", "key_hex": "aa", "salt_hex": "bb" }
        }"#;
        let req: RestoreWalletDataRequest = serde_json::from_str(json).expect("deserialize");
        assert_eq!(req.ring_storage.expect("ring storage").encrypted_data, None);

        let json = r#"{
            "request_id": "load-none",
            "seed": "test seed", "network": "stagenet", "outputs": [],
            "daemon_height": 1, "current_height": 1
        }"#;
        let req: RestoreWalletDataRequest = serde_json::from_str(json).expect("deserialize");
        assert!(req.ring_storage.is_none());
    }

    #[test]
    fn store_ring_database_update_serialize() {
        let json = round_trip(&StoreRingDatabaseUpdate {
            request_id: "rings-00-1".into(),
            wallet_id: "wallet-a".into(),
            encrypted_data: "Y2lwaGVydGV4dA==".into(),
        });
        assert_eq!(json["request_id"], "rings-00-1");
        assert_eq!(json["wallet_id"], "wallet-a");
        assert_eq!(json["encrypted_data"], "Y2lwaGVydGV4dA==");
        assert_eq!(
            json.as_object().map(|fields| fields.len()),
            Some(3),
            "nothing but the id, the wallet and the sealed blob crosses to Dart"
        );
    }

    #[test]
    fn derive_encryption_key_request_for_stored_data() {
        let fresh: DeriveEncryptionKeyRequest =
            serde_json::from_str(r#"{"request_id":"k1","password":"pw"}"#).expect("deserialize");
        assert_eq!(fresh.for_encrypted_data, None);

        let for_blob: DeriveEncryptionKeyRequest = serde_json::from_str(
            r#"{"request_id":"k2","password":"pw","for_encrypted_data":"Y2lwaGVydGV4dA=="}"#,
        )
        .expect("deserialize");
        assert_eq!(
            for_blob.for_encrypted_data.as_deref(),
            Some("Y2lwaGVydGV4dA==")
        );
    }

    #[test]
    fn ring_database_stored_request_deserialize() {
        let stored: RingDatabaseStoredRequest =
            serde_json::from_str(r#"{"request_id":"rings-00-1","success":true}"#)
                .expect("deserialize");
        assert_eq!(stored.request_id, "rings-00-1");
        assert!(stored.success);
        assert_eq!(stored.error, None);

        let refused: RingDatabaseStoredRequest = serde_json::from_str(
            r#"{"request_id":"rings-00-2","success":false,"error":"quota exceeded"}"#,
        )
        .expect("deserialize");
        assert!(!refused.success);
        assert_eq!(refused.error.as_deref(), Some("quota exceeded"));
    }

    #[test]
    fn wallet_data_restored_response_serialize() {
        let json = round_trip(&WalletDataRestoredResponse {
            request_id: "load-7".into(),
            success: false,
            error: Some("Ring database not restored: bad".into()),
            error_code: Some(1105),
            error_hint: None,
            error_transient: Some(false),
        });
        assert_eq!(json["request_id"], "load-7");
        assert_eq!(json["success"], false);
        assert_eq!(json["error_code"], 1105);
        assert!(json["error_hint"].is_null());
    }

    #[test]
    fn restore_wallet_data_request_deserialize() {
        let json = r#"{
            "request_id": "load-7",
            "seed": "test seed",
            "network": "stagenet",
            "outputs": [{
                "tx_hash": "tx1",
                "output_index": 0,
                "amount": 100,
                "amount_xmr": "0.000000000100",
                "key": "k",
                "key_offset": "o",
                "commitment_mask": "m",
                "subaddress_index": [1, 3],
                "received_output_bytes": "b",
                "block_height": 50,
                "spent": true,
                "spent_height": 45,
                "key_image": "ki",
                "is_coinbase": false,
                "frozen": false
            }],
            "daemon_height": 2000,
            "current_height": 1500,
            "block_hashes_json": "{\"hashes\":[\"abc\"]}",
            "pending_state_json": "{\"pending\":[]}"
        }"#;

        let req: RestoreWalletDataRequest = serde_json::from_str(json).expect("deserialize");
        assert_eq!(req.request_id, "load-7");

        assert_eq!(req.outputs.len(), 1);
        assert_eq!(req.outputs[0].subaddress_index, Some((1, 3)));
        assert_eq!(req.outputs[0].spent_height, Some(45));
        assert_eq!(req.daemon_height, 2000);
        assert_eq!(req.current_height, 1500);
        assert!(req.block_hashes_json.is_some());
        assert!(req.pending_state_json.is_some());
    }

    #[test]
    fn owned_output_zero_values() {
        let output = OwnedOutput {
            tx_hash: String::new(),
            output_index: 0,
            amount: 0,
            amount_xmr: "0.000000000000".into(),
            key: String::new(),
            key_offset: String::new(),
            commitment_mask: String::new(),
            subaddress_index: None,
            payment_id: None,
            received_output_bytes: String::new(),
            block_height: 0,
            spent: false,
            spent_height: None,
            key_image: String::new(),
            is_coinbase: false,
            frozen: false,
            global_index: None,
            export_height: None,
        };

        let json_str = serde_json::to_string(&output).expect("serialize");
        let restored: OwnedOutput = serde_json::from_str(&json_str).expect("deserialize");

        assert_eq!(restored.amount, 0);
        assert_eq!(restored.block_height, 0);
        assert_eq!(restored.tx_hash, "");
    }

    #[test]
    fn owned_output_large_u64_amount() {
        let output = OwnedOutput {
            tx_hash: "large".into(),
            output_index: 255,
            amount: u64::MAX,
            amount_xmr: "18446744073.709551615".into(),
            key: "k".into(),
            key_offset: "o".into(),
            commitment_mask: "m".into(),
            subaddress_index: Some((u32::MAX, u32::MAX)),
            payment_id: None,
            received_output_bytes: "b".into(),
            block_height: u64::MAX,
            spent: false,
            spent_height: Some(u64::MAX),
            key_image: "ki".into(),
            is_coinbase: false,
            frozen: false,
            global_index: None,
            export_height: None,
        };

        let json_str = serde_json::to_string(&output).expect("serialize");
        let restored: OwnedOutput = serde_json::from_str(&json_str).expect("deserialize");

        assert_eq!(restored.amount, u64::MAX);
        assert_eq!(restored.output_index, 255);
        assert_eq!(restored.block_height, u64::MAX);
        assert_eq!(restored.spent_height, Some(u64::MAX));
        assert_eq!(restored.subaddress_index, Some((u32::MAX, u32::MAX)));
    }
}
