use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WalletState {
    pub address: String,
    pub current_height: u64,
    pub daemon_height: u64,
    pub confirmed_balance: u64,
    pub unconfirmed_balance: u64,
    pub seed: Option<String>,
    pub network: Option<String>,
    pub outputs: Vec<monero_rust::WalletOutput>,
}

#[derive(Debug, Clone)]
pub struct BuildTransaction {
    pub node_url: String,
    pub seed: String,
    /// The seed offset passphrase, which picks a different wallet out of the same mnemonic.
    /// It travels with the seed everywhere the seed does; dropping it signs as the wrong
    /// wallet.
    pub passphrase: String,
    pub network: String,
    pub recipients: Vec<(String, u64)>, // (address, amount) pairs
    pub selected_outputs: Option<Vec<String>>, // "txHash:outputIndex" keys for coin control
    /// The account to spend from; see `core_rpc::source_account`.
    pub source_account: Option<u32>,
    pub subtract_fee: bool,
}

#[derive(Debug, Clone)]
pub struct SweepAll {
    pub node_url: String,
    pub seed: String,
    pub passphrase: String,
    pub network: String,
    pub destination_address: String,
    pub selected_outputs: Option<Vec<String>>, // "txHash:outputIndex" keys to sweep
    pub source_account: Option<u32>,
    /// The subaddresses of the account to sweep, when no outputs are selected. `None`
    /// sweeps all of them.
    pub subaddress_indices: Option<Vec<u32>>,
}

#[derive(Debug, Clone)]
pub struct GetWalletData;

#[derive(Debug, Clone)]
pub struct WalletData {
    #[allow(dead_code)]
    pub seed: Option<String>,
    #[allow(dead_code)]
    pub network: Option<String>,
    pub outputs: Vec<monero_rust::WalletOutput>,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct UpdateBalance {
    pub confirmed: u64,
    pub unconfirmed: u64,
}

#[derive(Debug, Clone)]
pub struct StoreOutputs {
    pub seed: String,
    pub network: String,
    pub outputs: Vec<monero_rust::WalletOutput>,
    pub daemon_height: u64,
    pub block_hashes: Vec<(u64, monero_rust::BlockId)>,
    /// Every key image the batch's blocks spent, with the ring it was spent in. The
    /// wallet's own are recorded in its ring database, so that an output this wallet
    /// spent is never spent again with a different ring.
    pub spent_rings: Vec<(String, Vec<u64>)>,
    /// The value of `wallet::hydration_seq()` when the scan that produced this batch
    /// started. The actor drops the batch if a wallet has been loaded since - see the
    /// HYDRATION_SEQ comment in actors/wallet.rs.
    pub hydration_seq: u64,
}

#[derive(Debug, Clone)]
pub struct MarkOutputsSpent {
    pub output_keys: Vec<String>, // "txHash:outputIndex" format
}

#[derive(Debug, Clone)]
pub struct BroadcastTransaction {
    pub node_url: String,
    pub tx_blob: String,
    pub spent_output_hashes: Vec<String>,
    pub tx_id: String,
    pub spent_key_images: Vec<String>,
    pub do_not_relay: bool,
}

/// Relay an offline signer's answer to `unsigned_tx_hex`, once it checks out.
#[derive(Clone)]
pub struct BroadcastSignedOffline {
    pub node_url: String,
    pub unsigned_tx_hex: String,
    pub signed: monero_rust::native::OfflineSignResult,
    pub view_key_hex: Zeroizing<String>,
    pub pub_spend_key_hex: String,
    pub spent_output_hashes: Vec<String>,
    pub do_not_relay: bool,
}

/// The view key stays out of logs.
impl std::fmt::Debug for BroadcastSignedOffline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BroadcastSignedOffline")
            .field("node_url", &self.node_url)
            .field("signed", &self.signed)
            .field("do_not_relay", &self.do_not_relay)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone)]
pub struct StartContinuousScan {
    pub node_url: String,
    pub start_height: u64,
    pub seed: Zeroizing<String>,
    pub passphrase: Zeroizing<String>,
    pub network: String,
    pub account_lookahead: u32,
    pub subaddress_lookahead: u32,
    pub accounts_to_scan: Option<Vec<u32>>,
    pub allow_insecure_http: bool,
}

#[derive(Debug, Clone)]
pub struct StopScan;

#[derive(Debug, Clone)]
pub struct ContinueScan;

#[derive(Debug, Clone)]
pub struct ContinueMultiWalletScan;

#[derive(Debug, Clone)]
pub struct UpdateScanState {
    pub is_scanning: bool,
    pub current_height: u64,
    pub target_height: u64,
    pub node_url: String,
    pub seed: Zeroizing<String>,
    pub passphrase: Zeroizing<String>,
    pub network: String,
    pub account_lookahead: u32,
    pub subaddress_lookahead: u32,
    pub accounts_to_scan: Option<Vec<u32>>,
}

#[derive(Debug, Clone)]
pub struct UpdateMultiWalletScanState {
    pub is_scanning: bool,
    pub current_height: u64,
    pub target_height: u64,
    pub node_url: String,
    pub wallets: Vec<crate::signals::WalletConfig>,
}

#[derive(Debug, Clone)]
pub struct UpdateSpentStatus {
    pub key_images: Vec<String>,
    pub tx_hashes: Vec<String>,
    pub height: u64,
}

#[derive(Debug, Clone)]
pub struct HandleReorg {
    pub batch_results: Vec<monero_rust::BlockScanResult>,
    pub accounts_to_scan: Option<Vec<u32>>,
    pub target_height: u64,
    pub batch_start_height: u64,
    pub node_url: String,
    pub seed: Zeroizing<String>,
    pub passphrase: Zeroizing<String>,
    pub network: String,
    pub account_lookahead: u32,
    pub subaddress_lookahead: u32,
    /// The hydration sequence the scan that produced `batch_results` started at.
    ///
    /// `StoreOutputs` carries the same value for the same reason: this message is the
    /// other half of the same batch, and it writes to `core_state` directly rather than
    /// through that handler, so its guard does not cover this path.
    pub hydration_seq: u64,
}

#[derive(Debug, Clone)]
pub struct RecordBlockHashes {
    pub block_hashes: Vec<(u64, monero_rust::BlockId)>,
    pub daemon_height: u64,
}

#[derive(Debug, Clone)]
pub struct SetDaemonHeight {
    pub height: u64,
}

#[derive(Debug, Clone)]
pub struct CheckMempoolConflicts {
    pub key_images: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct PendingSpendInfo {
    pub key_image: String,
    pub output_key: String,
    pub amount: u64,
}

#[derive(Debug, Clone)]
pub struct AddPendingSpends {
    pub tx_id: String,
    pub spends: Vec<PendingSpendInfo>,
}

#[derive(Debug, Clone)]
pub struct TrackTransaction {
    pub tx_id: String,
    pub spent_key_images: Vec<String>,
    pub spent_output_keys: Vec<String>,
    pub change_outputs: Vec<monero_rust::ChangeOutputRef>,
    pub fee: u64,
}

#[derive(Debug, Clone)]
pub struct AddMempoolPendingSpends {
    pub key_images: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct CreateUnsignedTx {
    pub node_url: String,
    pub view_key_hex: String,
    pub pub_spend_key_hex: String,
    pub network: String,
    pub recipients: Vec<(String, u64)>,
    pub selected_outputs: Option<Vec<String>>,
    pub source_account: Option<u32>,
    pub max_fee_per_weight: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct SignUnsignedTx {
    pub seed: String,
    pub passphrase: String,
    pub unsigned_tx_hex: String,
    pub network: String,
    pub spend_secret_key_hex: Option<String>,
    pub view_secret_key_hex: Option<String>,
    /// The review the user approved, as `UnsignedTransactionPreviewedResponse.review`
    /// carried it, and the limits they approved it under.
    pub review: String,
    pub max_total_fee: u64,
    pub max_wallet_debit: u64,
}

#[derive(Debug, Clone)]
pub struct PreviewUnsignedTx {
    pub seed: String,
    pub passphrase: String,
    pub unsigned_tx_hex: String,
    pub network: String,
    pub spend_secret_key_hex: Option<String>,
    pub view_secret_key_hex: Option<String>,
}

#[derive(Debug, Clone)]
pub struct InspectUnsignedTxSet {
    pub data_hex: String,
    pub view_key_hex: String,
}

#[derive(Debug, Clone)]
pub struct ExtractSignedTxSet {
    pub data_hex: String,
    pub view_key_hex: String,
}

#[derive(Debug, Clone)]
pub struct BuildSignedTxSet {
    pub unsigned_txset_hex: String,
    pub view_key_hex: String,
    pub tx_blob_hex: String,
    pub tx_blobs_hex: Vec<String>,
    pub key_images: Vec<String>,
    pub tx_key_images: Vec<crate::signals::SignedTxSetKeyImageEntry>,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct ExportKeyImages {
    pub seed: String,
    pub network: String,
    pub passphrase: String,
}

#[derive(Debug, Clone)]
pub struct ImportKeyImages {
    pub data_hex: String,
    pub node_url: String,
    pub seed: String,
    pub passphrase: String,
}

/// Assign key images to wallet outputs positionally (for view-only wallet import).
/// Key images are matched to outputs sorted by (block_height, output_index).
#[derive(Debug, Clone)]
pub struct UpdateOutputKeyImages {
    /// The entries, the ring signature proving each belongs to the output it is paired
    /// with, and the export's offset. All three travel together because the pairing is
    /// positional: the offset says which output entry 0 is about, and only the signature
    /// can confirm the answer. A partial export - monero-wallet-cli's `export_key_images`
    /// without `all` - carries a nonzero offset, and applying it from 0 mispairs
    /// everything.
    pub import: monero_rust::SignedKeyImageImport,
}

#[derive(Debug, Clone)]
pub struct StartUrEncoder {
    pub data: Vec<u8>,
    pub ur_type: String,
    pub max_fragment_len: usize,
}

#[derive(Debug, Clone)]
pub struct StopUrEncoder;

#[derive(Debug, Clone)]
pub struct UrDecodeFrame {
    pub uri: String,
}

#[derive(Debug, Clone)]
pub struct ResetUrDecoder;
