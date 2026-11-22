use crate::error_codes::ErrorResponse;
use crate::ffi_web::SendToDart;
use crate::messages::{
    AddPendingSpends, BroadcastSignedOffline, BroadcastTransaction, BuildSignedTxSet,
    BuildTransaction, CreateUnsignedTx, ExportKeyImages, ExtractSignedTxSet, GetWalletData,
    ImportKeyImages, InspectUnsignedTxSet, PendingSpendInfo, PreviewUnsignedTx, SignUnsignedTx,
    SweepAll, UpdateOutputKeyImages,
};
use crate::signals::{
    ChangeOutput, ExtractedSignedTransaction, KeyImagesExportedResponse, KeyImagesImportedResponse,
    OutProofGeneratedResponse, Recipient, SignedOfflineTransaction, SignedTxSetBuiltResponse,
    SignedTxSetExtractedResponse, SignedTxSetKeyImageEntry, TransactionBroadcastResponse,
    TransactionCreatedResponse, TransactionDestinationPreview, TransactionSignedOfflineResponse,
    TransactionSummaryPreview, UnsignedTransactionCreatedResponse,
    UnsignedTransactionPreviewedResponse, UnsignedTxSetConstructionSummary,
    UnsignedTxSetDestinationSummary, UnsignedTxSetInspectedResponse, UnsignedTxSetSourceRingEntry,
    UnsignedTxSetSourceSummary, UnsignedTxSetTransferSummary,
};
use async_trait::async_trait;
use messages::prelude::{Actor, Address, Context, Notifiable};
use tokio::task::JoinSet;
use tokio_with_wasm::alias as tokio;

#[cfg(target_arch = "wasm32")]
fn spawn_local<F: std::future::Future<Output = ()> + 'static>(f: F) {
    wasm_bindgen_futures::spawn_local(f);
}

#[cfg(not(target_arch = "wasm32"))]
fn spawn_local<F: std::future::Future<Output = ()> + 'static>(f: F) {
    tokio::task::spawn_local(f);
}

fn tx_error_response(msg: String) -> TransactionCreatedResponse {
    let err = ErrorResponse::from_string(&msg);
    TransactionCreatedResponse {
        success: false,
        error: Some(msg),
        error_code: Some(err.code),
        error_hint: err.hint,
        error_transient: Some(err.transient),
        tx_id: String::new(),
        fee: 0,
        tx_blob: None,
        tx_key: None,
        tx_key_additional: Vec::new(),
        spent_output_hashes: Vec::new(),
        change_outputs: Vec::new(),
    }
}

pub struct TxBuilderActor {
    wallet_actor: Option<Address<super::wallet::WalletActor>>,
    /// The wallet actor's core state. Builds and relays run on it directly: the core
    /// records each input's ring in it and stores the ring database through its
    /// persister before anything is sent to a daemon.
    wallet_state: Option<super::wallet::SharedWalletState>,
    _owned_tasks: JoinSet<()>,
}

impl Actor for TxBuilderActor {}

impl TxBuilderActor {
    pub fn new(self_addr: Address<Self>) -> Self {
        let mut _owned_tasks = JoinSet::new();
        _owned_tasks.spawn(Self::listen_to_tx_requests(self_addr.clone()));
        _owned_tasks.spawn(Self::listen_to_sweep_requests(self_addr.clone()));
        _owned_tasks.spawn(Self::listen_to_broadcast_requests(self_addr.clone()));
        _owned_tasks.spawn(Self::listen_to_broadcast_signed_offline_requests(
            self_addr.clone(),
        ));
        _owned_tasks.spawn(Self::listen_to_proof_requests(self_addr.clone()));
        _owned_tasks.spawn(Self::listen_to_unsigned_tx_requests(self_addr.clone()));
        _owned_tasks.spawn(Self::listen_to_sign_unsigned_requests(self_addr.clone()));
        _owned_tasks.spawn(Self::listen_to_preview_unsigned_requests(self_addr.clone()));
        _owned_tasks.spawn(Self::listen_to_inspect_unsigned_txsets(self_addr.clone()));
        _owned_tasks.spawn(Self::listen_to_extract_signed_txsets(self_addr.clone()));
        _owned_tasks.spawn(Self::listen_to_build_signed_txsets(self_addr.clone()));
        _owned_tasks.spawn(Self::listen_to_export_key_images(self_addr.clone()));
        _owned_tasks.spawn(Self::listen_to_import_key_images(self_addr));

        TxBuilderActor {
            wallet_actor: None,
            wallet_state: None,
            _owned_tasks,
        }
    }

    pub fn set_wallet_actor(
        &mut self,
        addr: Address<super::wallet::WalletActor>,
        state: super::wallet::SharedWalletState,
    ) {
        self.wallet_actor = Some(addr);
        self.wallet_state = Some(state);
    }

    async fn listen_to_tx_requests(mut self_addr: Address<Self>) {
        let mut receiver = crate::ffi_web::get_create_transaction_request_receiver();
        while let Some(dart_msg) = receiver.recv().await {
            let request = dart_msg;
            let resolved_seed = match super::wallet::pre_resolve_bip39(
                &request.seed,
                &request.passphrase,
                request.bip39_account_index,
            ) {
                Ok(s) => s,
                Err(e) => {
                    let err = ErrorResponse::from_string(&e);
                    TransactionCreatedResponse {
                        success: false,
                        error: Some(e),
                        error_code: Some(err.code),
                        error_hint: err.hint,
                        error_transient: Some(err.transient),
                        tx_id: String::new(),
                        fee: 0,
                        tx_blob: None,
                        tx_key: None,
                        tx_key_additional: Vec::new(),
                        spent_output_hashes: Vec::new(),
                        change_outputs: Vec::new(),
                    }
                    .send_signal_to_dart();
                    continue;
                }
            };
            // Convert Vec<Recipient> to Vec<(String, u64)>
            let recipients: Vec<(String, u64)> = request
                .recipients
                .into_iter()
                .map(|r| (r.address, r.amount))
                .collect();
            let _ = self_addr
                .notify(BuildTransaction {
                    node_url: request.node_url,
                    seed: resolved_seed,
                    passphrase: request.passphrase,
                    network: request.network,
                    recipients,
                    selected_outputs: request.selected_outputs,
                    source_account: request.source_account,
                    subtract_fee: request.subtract_fee,
                })
                .await;
        }
    }

    async fn listen_to_sweep_requests(mut self_addr: Address<Self>) {
        let mut receiver = crate::ffi_web::get_sweep_all_request_receiver();
        while let Some(dart_msg) = receiver.recv().await {
            let request = dart_msg;
            let resolved_seed = match super::wallet::pre_resolve_bip39(
                &request.seed,
                &request.passphrase,
                request.bip39_account_index,
            ) {
                Ok(s) => s,
                Err(e) => {
                    let err = ErrorResponse::from_string(&e);
                    TransactionCreatedResponse {
                        success: false,
                        error: Some(e),
                        error_code: Some(err.code),
                        error_hint: err.hint,
                        error_transient: Some(err.transient),
                        tx_id: String::new(),
                        fee: 0,
                        tx_blob: None,
                        tx_key: None,
                        tx_key_additional: Vec::new(),
                        spent_output_hashes: Vec::new(),
                        change_outputs: Vec::new(),
                    }
                    .send_signal_to_dart();
                    continue;
                }
            };
            let _ = self_addr
                .notify(SweepAll {
                    node_url: request.node_url,
                    seed: resolved_seed,
                    passphrase: request.passphrase,
                    network: request.network,
                    destination_address: request.destination_address,
                    selected_outputs: request.selected_outputs,
                    source_account: request.source_account,
                    subaddress_indices: request.subaddress_indices,
                })
                .await;
        }
    }

    async fn listen_to_broadcast_requests(mut self_addr: Address<Self>) {
        let mut receiver = crate::ffi_web::get_broadcast_transaction_request_receiver();
        while let Some(dart_msg) = receiver.recv().await {
            let request = dart_msg;
            let _ = self_addr
                .notify(BroadcastTransaction {
                    node_url: request.node_url,
                    tx_blob: request.tx_blob,
                    spent_output_hashes: request.spent_output_hashes,
                    tx_id: request.tx_id,
                    spent_key_images: request.spent_key_images,
                    do_not_relay: request.do_not_relay,
                })
                .await;
        }
    }

    async fn listen_to_broadcast_signed_offline_requests(mut self_addr: Address<Self>) {
        let mut receiver =
            crate::ffi_web::get_broadcast_signed_offline_transaction_request_receiver();
        while let Some(request) = receiver.recv().await {
            let _ = self_addr
                .notify(BroadcastSignedOffline {
                    node_url: request.node_url,
                    unsigned_tx_hex: request.unsigned_tx_hex,
                    signed: offline_sign_result(request.signed),
                    view_key_hex: zeroize::Zeroizing::new(request.view_key_hex),
                    pub_spend_key_hex: request.pub_spend_key_hex,
                    spent_output_hashes: request.spent_output_hashes,
                    do_not_relay: request.do_not_relay,
                })
                .await;
        }
    }

    async fn listen_to_proof_requests(_self_addr: Address<Self>) {
        let mut receiver = crate::ffi_web::get_generate_out_proof_request_receiver();
        while let Some(dart_msg) = receiver.recv().await {
            let request = dart_msg;

            // Generate the proof (network is passed as string)
            match monero_rust::tx_proof::generate_out_proof_v2(
                &request.tx_id,
                &request.tx_key,
                &request.recipient_address,
                &request.message,
                &request.network,
            ) {
                Ok(result) => {
                    OutProofGeneratedResponse {
                        success: true,
                        error: None,
                        error_code: None,
                        error_hint: None,
                        error_transient: None,
                        signature: Some(result.signature),
                        formatted: Some(result.formatted),
                    }
                    .send_signal_to_dart();
                }
                Err(e) => {
                    OutProofGeneratedResponse {
                        success: false,
                        error: Some(e),
                        error_code: None,
                        error_hint: None,
                        error_transient: None,
                        signature: None,
                        formatted: None,
                    }
                    .send_signal_to_dart();
                }
            }
        }
    }

    async fn listen_to_unsigned_tx_requests(mut self_addr: Address<Self>) {
        let mut receiver = crate::ffi_web::get_create_unsigned_transaction_request_receiver();
        while let Some(dart_msg) = receiver.recv().await {
            let request = dart_msg;
            let recipients: Vec<(String, u64)> = request
                .recipients
                .iter()
                .map(|r| (r.address.clone(), r.amount))
                .collect();
            let _ = self_addr
                .notify(CreateUnsignedTx {
                    node_url: request.node_url,
                    view_key_hex: request.view_key_hex,
                    pub_spend_key_hex: request.pub_spend_key_hex,
                    network: request.network,
                    recipients,
                    selected_outputs: request.selected_outputs,
                    source_account: request.source_account,
                    max_fee_per_weight: request.max_fee_per_weight,
                })
                .await;
        }
    }

    async fn listen_to_sign_unsigned_requests(mut self_addr: Address<Self>) {
        let mut receiver = crate::ffi_web::get_sign_unsigned_transaction_request_receiver();
        while let Some(dart_msg) = receiver.recv().await {
            let request = dart_msg;
            let has_private_keys = request
                .spend_secret_key_hex
                .as_deref()
                .is_some_and(|key| !key.is_empty())
                || request
                    .view_secret_key_hex
                    .as_deref()
                    .is_some_and(|key| !key.is_empty());
            let resolved_seed = if has_private_keys {
                request.seed.clone()
            } else {
                match super::wallet::pre_resolve_bip39(
                    &request.seed,
                    &request.passphrase,
                    request.bip39_account_index,
                ) {
                    Ok(s) => s,
                    Err(e) => {
                        TransactionSignedOfflineResponse {
                            success: false,
                            error: Some(e),
                            tx_id: None,
                            fee: 0,
                            error_code: None,
                            error_hint: None,
                            error_transient: None,
                            tx_blob: None,
                            signed_txset_hex: None,
                            tx_key: None,
                            tx_key_additional: vec![],
                            change_outputs: vec![],
                            spent_key_images: vec![],
                            transactions: vec![],
                        }
                        .send_signal_to_dart();
                        continue;
                    }
                }
            };
            let _ = self_addr
                .notify(SignUnsignedTx {
                    seed: resolved_seed,
                    passphrase: request.passphrase,
                    unsigned_tx_hex: request.unsigned_tx_hex,
                    network: request.network,
                    spend_secret_key_hex: request.spend_secret_key_hex,
                    view_secret_key_hex: request.view_secret_key_hex,
                    review: request.review,
                    max_total_fee: request.max_total_fee,
                    max_wallet_debit: request.max_wallet_debit,
                })
                .await;
        }
    }

    async fn listen_to_preview_unsigned_requests(mut self_addr: Address<Self>) {
        let mut receiver = crate::ffi_web::get_preview_unsigned_transaction_request_receiver();
        while let Some(request) = receiver.recv().await {
            // Resolve exactly as the signer does. The preview exists to show a user what
            // they are about to sign, so a preview derived from a different wallet than the
            // signature is worse than no preview: it would mark the wallet's own change as
            // somebody else's, or somebody else's as its own.
            let has_private_keys = request
                .spend_secret_key_hex
                .as_deref()
                .is_some_and(|key| !key.is_empty())
                || request
                    .view_secret_key_hex
                    .as_deref()
                    .is_some_and(|key| !key.is_empty());
            let resolved_seed = if has_private_keys {
                request.seed.clone()
            } else {
                match super::wallet::pre_resolve_bip39(
                    &request.seed,
                    &request.passphrase,
                    request.bip39_account_index,
                ) {
                    Ok(s) => s,
                    Err(e) => {
                        preview_error_response(e).send_signal_to_dart();
                        continue;
                    }
                }
            };
            let _ = self_addr
                .notify(PreviewUnsignedTx {
                    seed: resolved_seed,
                    passphrase: request.passphrase,
                    unsigned_tx_hex: request.unsigned_tx_hex,
                    network: request.network,
                    spend_secret_key_hex: request.spend_secret_key_hex,
                    view_secret_key_hex: request.view_secret_key_hex,
                })
                .await;
        }
    }

    async fn listen_to_extract_signed_txsets(mut self_addr: Address<Self>) {
        let mut receiver = crate::ffi_web::get_extract_signed_txset_request_receiver();
        while let Some(dart_msg) = receiver.recv().await {
            let request = dart_msg;
            let _ = self_addr
                .notify(ExtractSignedTxSet {
                    data_hex: request.data_hex,
                    view_key_hex: request.view_key_hex,
                })
                .await;
        }
    }

    async fn listen_to_build_signed_txsets(mut self_addr: Address<Self>) {
        let mut receiver = crate::ffi_web::get_build_signed_txset_request_receiver();
        while let Some(dart_msg) = receiver.recv().await {
            let request = dart_msg;
            let _ = self_addr
                .notify(BuildSignedTxSet {
                    unsigned_txset_hex: request.unsigned_txset_hex,
                    view_key_hex: request.view_key_hex,
                    tx_blob_hex: request.tx_blob_hex,
                    tx_blobs_hex: request.tx_blobs_hex,
                    key_images: request.key_images,
                    tx_key_images: request.tx_key_images,
                })
                .await;
        }
    }

    async fn listen_to_inspect_unsigned_txsets(mut self_addr: Address<Self>) {
        let mut receiver = crate::ffi_web::get_inspect_unsigned_txset_request_receiver();
        while let Some(dart_msg) = receiver.recv().await {
            let request = dart_msg;
            let _ = self_addr
                .notify(InspectUnsignedTxSet {
                    data_hex: request.data_hex,
                    view_key_hex: request.view_key_hex,
                })
                .await;
        }
    }

    async fn listen_to_export_key_images(mut self_addr: Address<Self>) {
        let mut receiver = crate::ffi_web::get_export_key_images_request_receiver();
        while let Some(dart_msg) = receiver.recv().await {
            let request = dart_msg;
            let resolved_seed = match super::wallet::pre_resolve_bip39(
                &request.seed,
                &request.passphrase,
                request.bip39_account_index,
            ) {
                Ok(s) => s,
                Err(e) => {
                    KeyImagesExportedResponse {
                        success: false,
                        error: Some(e),
                        key_images_hex: None,
                        count: 0,
                        error_code: None,
                        error_hint: None,
                        error_transient: None,
                    }
                    .send_signal_to_dart();
                    continue;
                }
            };
            let _ = self_addr
                .notify(ExportKeyImages {
                    seed: resolved_seed,
                    network: request.network,
                    passphrase: request.passphrase.clone(),
                })
                .await;
        }
    }

    async fn listen_to_import_key_images(mut self_addr: Address<Self>) {
        let mut receiver = crate::ffi_web::get_import_key_images_request_receiver();
        while let Some(request) = receiver.recv().await {
            let resolved_seed = match super::wallet::pre_resolve_bip39(
                &request.seed,
                &request.passphrase,
                request.bip39_account_index,
            ) {
                Ok(s) => s,
                Err(e) => {
                    KeyImagesImportedResponse {
                        success: false,
                        error: Some(e),
                        error_code: None,
                        error_hint: None,
                        error_transient: None,
                        imported_count: 0,
                        spent_count: 0,
                        key_images: vec![],
                        spent_key_images: vec![],
                    }
                    .send_signal_to_dart();
                    continue;
                }
            };
            let _ = self_addr
                .notify(ImportKeyImages {
                    data_hex: request.data_hex,
                    node_url: request.node_url,
                    seed: resolved_seed,
                    passphrase: request.passphrase.clone(),
                })
                .await;
        }
    }
}

/// The answer for a transaction that was built: what Dart needs to relay it and to
/// account for it. The outputs spent are read off the transaction's own rings, since a
/// build may add inputs to the ones first chosen.
fn created_response(
    wallet_state: &monero_rust::WalletState,
    result: monero_rust::native::TransactionResult,
) -> TransactionCreatedResponse {
    let spent_output_hashes = result
        .input_rings
        .iter()
        .filter_map(|input| {
            wallet_state
                .outputs()
                .iter()
                .find(|output| output.key_image.eq_ignore_ascii_case(&input.key_image))
                .map(monero_rust::WalletOutput::output_key)
        })
        .collect();
    let change_outputs = result
        .change_outputs
        .into_iter()
        .map(|c| ChangeOutput {
            tx_hash: c.tx_hash,
            output_index: c.output_index,
            amount: c.amount,
            amount_xmr: crate::signals::format_xmr_amount(c.amount),
            key: c.key,
            key_offset: c.key_offset,
            commitment_mask: c.commitment_mask,
            subaddress_index: c.subaddress_index,
            received_output_bytes: c.received_output_bytes,
            key_image: c.key_image,
        })
        .collect();
    TransactionCreatedResponse {
        success: true,
        error: None,
        error_code: None,
        error_hint: None,
        error_transient: None,
        tx_id: result.tx_id,
        fee: result.fee,
        tx_blob: Some(result.tx_blob),
        tx_key: Some(result.tx_key),
        tx_key_additional: result.tx_key_additional,
        spent_output_hashes,
        change_outputs,
    }
}

/// Build and sign a send.
///
/// The wallet state is this build's from the lock until it has answered: inputs are
/// chosen from the outputs it holds now, at the wallet's own chain height, and the core
/// records and stores their rings in it.
async fn build_transaction(
    wallet_state: &super::wallet::SharedWalletState,
    msg: BuildTransaction,
) -> Result<TransactionCreatedResponse, String> {
    let rpc = crate::core_rpc::node_rpc(&msg.node_url)?;
    let mut state = wallet_state.lock().await;
    let selected = msg.selected_outputs.as_deref();
    let source_account = crate::core_rpc::source_account(&state, selected, msg.source_account)?;
    log::info!(
        "[BuildTx] outputs={}, account={}, wallet_height={}",
        state.outputs().len(),
        source_account,
        state.chain_height()
    );

    // One recipient paying the fee out of the amount is a send of everything: a sweep,
    // whose fee is exact because there is no change to estimate around.
    if msg.subtract_fee && msg.recipients.len() == 1 {
        let prepared =
            crate::core_rpc::prepare_sweep(&rpc, &state, selected, None, source_account).await?;
        let result = crate::core_rpc::sweep_all(
            &rpc,
            &msg.seed,
            &msg.network,
            &prepared,
            &msg.recipients[0].0,
            &msg.passphrase,
            &mut state,
        )
        .await
        .map_err(|e| format!("Transaction building failed: {}", e))?;
        return Ok(created_response(&state, result));
    }

    let prepared = crate::core_rpc::prepare_send(
        &rpc,
        &state,
        &msg.network,
        &msg.recipients,
        selected,
        source_account,
        None,
    )
    .await;
    let prepared = match prepared {
        Ok(prepared) => prepared,
        // Amounts that add up to the balance leave nothing for a fee on top of them.
        // With the fee coming out of the amounts, spend everything instead.
        Err(_) if msg.subtract_fee => {
            crate::core_rpc::prepare_sweep(&rpc, &state, selected, None, source_account).await?
        }
        Err(e) => return Err(e),
    };

    let recipients = if msg.subtract_fee {
        let adjusted =
            monero_rust::adjust_recipients_for_fee(&msg.recipients, prepared.estimated_fee);
        if adjusted.iter().any(|(_, amount)| *amount == 0) {
            return Err(
                "Recipient amount(s) too small to cover the fee after subtraction".to_string(),
            );
        }
        adjusted
    } else {
        msg.recipients
    };

    // Inputs the caller chose, or amounts fitted to the inputs, are spent as they are.
    let add_inputs = selected.is_none() && !msg.subtract_fee;
    let result = crate::core_rpc::create_transaction(
        &rpc,
        &msg.seed,
        &msg.network,
        &prepared,
        &recipients,
        &msg.passphrase,
        add_inputs,
        &mut state,
    )
    .await
    .map_err(|e| format!("Transaction building failed: {}", e))?;
    Ok(created_response(&state, result))
}

/// Build and sign a sweep of an account, or of the outputs selected, to one address.
async fn build_sweep(
    wallet_state: &super::wallet::SharedWalletState,
    msg: SweepAll,
) -> Result<TransactionCreatedResponse, String> {
    let rpc = crate::core_rpc::node_rpc(&msg.node_url)?;
    let mut state = wallet_state.lock().await;
    let selected = msg.selected_outputs.as_deref();
    let source_account = crate::core_rpc::source_account(&state, selected, msg.source_account)?;
    let prepared = crate::core_rpc::prepare_sweep(
        &rpc,
        &state,
        selected,
        msg.subaddress_indices.as_deref(),
        source_account,
    )
    .await?;
    let result = crate::core_rpc::sweep_all(
        &rpc,
        &msg.seed,
        &msg.network,
        &prepared,
        &msg.destination_address,
        &msg.passphrase,
        &mut state,
    )
    .await?;
    Ok(created_response(&state, result))
}

#[async_trait]
impl Notifiable<BuildTransaction> for TxBuilderActor {
    async fn notify(&mut self, msg: BuildTransaction, _ctx: &Context<Self>) {
        let Some(wallet_state) = self.wallet_state.clone() else {
            tx_error_response("Wallet actor not initialized".to_string()).send_signal_to_dart();
            return;
        };
        spawn_local(async move {
            build_transaction(&wallet_state, msg)
                .await
                .unwrap_or_else(tx_error_response)
                .send_signal_to_dart();
        });
    }
}

#[async_trait]
impl Notifiable<SweepAll> for TxBuilderActor {
    async fn notify(&mut self, msg: SweepAll, _ctx: &Context<Self>) {
        let Some(wallet_state) = self.wallet_state.clone() else {
            tx_error_response("Wallet actor not initialized".to_string()).send_signal_to_dart();
            return;
        };
        spawn_local(async move {
            build_sweep(&wallet_state, msg)
                .await
                .unwrap_or_else(tx_error_response)
                .send_signal_to_dart();
        });
    }
}

/// What a relay leaves to do once the daemon has the transaction.
struct Relayed {
    tx_id: String,
    spent_key_images: Vec<String>,
    spent_output_hashes: Vec<String>,
    do_not_relay: bool,
}

/// Tell the wallet actor and Dart how a relay went.
async fn finish_relay(
    outcome: Result<(), String>,
    relayed: Relayed,
    wallet_actor: Option<Address<super::wallet::WalletActor>>,
) {
    match outcome {
        Ok(()) => {
            log::info!("Transaction broadcast successful!");

            // Only mutate wallet pending state when the transaction was actually relayed.
            if !relayed.do_not_relay
                && let Some(mut wallet) = wallet_actor
            {
                // Build PendingSpendInfo by zipping key images with output hashes
                let spends: Vec<PendingSpendInfo> = relayed
                    .spent_key_images
                    .iter()
                    .zip(relayed.spent_output_hashes.iter())
                    .map(|(ki, oh)| PendingSpendInfo {
                        key_image: ki.clone(),
                        output_key: oh.clone(),
                        amount: 0, // amount will be resolved from wallet state
                    })
                    .collect();

                let _ = wallet
                    .notify(AddPendingSpends {
                        tx_id: relayed.tx_id.clone(),
                        spends,
                    })
                    .await;
            }

            TransactionBroadcastResponse {
                success: true,
                error: None,
                error_code: None,
                error_hint: None,
                error_transient: None,
                tx_id: Some(relayed.tx_id),
                is_retryable: false,
                is_double_spend: false,
            }
            .send_signal_to_dart();
        }
        Err(e) => relay_error_response(&e).send_signal_to_dart(),
    }
}

/// The answer for a relay that failed. A transaction refused before it was sent is not
/// worth sending again, whatever words its reason happens to contain.
fn relay_error_response(error: &str) -> TransactionBroadcastResponse {
    let error_str = format!("Broadcast failed: {}", error);
    log::error!("{}", error_str);
    let err = ErrorResponse::from_string(&error_str);
    let refused = err.code == crate::error_codes::ERR_TX_NOT_AS_REQUESTED;
    let (is_double_spend, is_retryable) = if refused {
        (false, false)
    } else {
        monero_rust::classify_broadcast_error(&error_str)
    };
    let error_code = if is_double_spend {
        crate::error_codes::ERR_TX_DOUBLE_SPEND
    } else if is_retryable {
        crate::error_codes::ERR_RPC_CONNECTION
    } else {
        err.code
    };
    TransactionBroadcastResponse {
        success: false,
        error: Some(error_str),
        error_code: Some(error_code),
        error_hint: err.hint,
        error_transient: Some(is_retryable || err.transient),
        tx_id: None,
        is_retryable,
        is_double_spend,
    }
}

#[async_trait]
impl Notifiable<BroadcastTransaction> for TxBuilderActor {
    async fn notify(&mut self, msg: BroadcastTransaction, _ctx: &Context<Self>) {
        let wallet_actor = self.wallet_actor.clone();
        let wallet_state = self.wallet_state.clone();

        log::info!("Broadcasting transaction...");

        // Spawn in local task to avoid Send requirements
        spawn_local(async move {
            // The relay goes through the wallet state: the core records the rings the
            // transaction carries, stores them, and only then hands it to the daemon.
            // The lock is released before the wallet actor is told about the spend.
            let outcome = match &wallet_state {
                Some(wallet_state) => {
                    let mut state = wallet_state.lock().await;
                    crate::core_rpc::broadcast_transaction(
                        &msg.node_url,
                        &msg.tx_blob,
                        &mut state,
                        msg.do_not_relay,
                    )
                    .await
                }
                None => Err("Wallet actor not initialized".to_string()),
            };
            let relayed = Relayed {
                tx_id: msg.tx_id,
                spent_key_images: msg.spent_key_images,
                spent_output_hashes: msg.spent_output_hashes,
                do_not_relay: msg.do_not_relay,
            };
            finish_relay(outcome, relayed, wallet_actor).await;
        });
    }
}

/// Relay an offline signer's answer through the wallet state, after the core has
/// checked it against the request.
async fn relay_signed_offline(
    wallet_state: &super::wallet::SharedWalletState,
    msg: &BroadcastSignedOffline,
) -> Result<(), String> {
    let mut state = wallet_state.lock().await;
    crate::core_rpc::broadcast_offline_signed_transaction(
        &msg.node_url,
        &msg.unsigned_tx_hex,
        &msg.signed,
        &msg.view_key_hex,
        &msg.pub_spend_key_hex,
        &mut state,
        msg.do_not_relay,
    )
    .await
}

/// The signer's one transaction as the core's sign result: the result describes its
/// first transaction at the top and lists every one below, and the check holds the two
/// against each other.
fn offline_sign_result(signed: SignedOfflineTransaction) -> monero_rust::native::OfflineSignResult {
    let change_outputs: Vec<monero_rust::native::ChangeOutputInfo> = signed
        .change_outputs
        .into_iter()
        .map(|c| monero_rust::native::ChangeOutputInfo {
            tx_hash: c.tx_hash,
            output_index: c.output_index,
            amount: c.amount,
            key: c.key,
            key_offset: c.key_offset,
            commitment_mask: c.commitment_mask,
            subaddress_index: c.subaddress_index,
            received_output_bytes: c.received_output_bytes,
            key_image: c.key_image,
        })
        .collect();
    let transaction = monero_rust::native::OfflineSignedTransaction {
        tx_id: signed.tx_id,
        fee: signed.fee,
        tx_blob: signed.tx_blob,
        tx_key: signed.tx_key,
        tx_key_additional: signed.tx_key_additional,
        spent_key_images: signed.spent_key_images,
        change_outputs,
    };
    monero_rust::native::OfflineSignResult {
        tx_id: transaction.tx_id.clone(),
        fee: transaction.fee,
        tx_blob: transaction.tx_blob.clone(),
        tx_key: transaction.tx_key.clone(),
        tx_key_additional: transaction.tx_key_additional.clone(),
        spent_key_images: transaction.spent_key_images.clone(),
        change_outputs: transaction.change_outputs.clone(),
        transactions: vec![transaction],
    }
}

#[async_trait]
impl Notifiable<BroadcastSignedOffline> for TxBuilderActor {
    async fn notify(&mut self, msg: BroadcastSignedOffline, _ctx: &Context<Self>) {
        let wallet_actor = self.wallet_actor.clone();
        let wallet_state = self.wallet_state.clone();

        log::info!("Checking and broadcasting an offline-signed transaction...");

        spawn_local(async move {
            let outcome = match &wallet_state {
                Some(wallet_state) => relay_signed_offline(wallet_state, &msg).await,
                None => Err("Wallet actor not initialized".to_string()),
            };
            let relayed = Relayed {
                tx_id: msg.signed.tx_id,
                spent_key_images: msg.signed.spent_key_images,
                spent_output_hashes: msg.spent_output_hashes,
                do_not_relay: msg.do_not_relay,
            };
            finish_relay(outcome, relayed, wallet_actor).await;
        });
    }
}

/// Build an unsigned send for an offline signer, choosing inputs as a signed send does.
async fn build_unsigned_transaction(
    wallet_state: &super::wallet::SharedWalletState,
    msg: CreateUnsignedTx,
) -> Result<monero_rust::native::UnsignedTransactionResult, String> {
    let rpc = crate::core_rpc::node_rpc(&msg.node_url)?;
    let mut state = wallet_state.lock().await;
    let selected = msg.selected_outputs.as_deref();
    let source_account = crate::core_rpc::source_account(&state, selected, msg.source_account)?;
    let prepared = crate::core_rpc::prepare_send(
        &rpc,
        &state,
        &msg.network,
        &msg.recipients,
        selected,
        source_account,
        msg.max_fee_per_weight,
    )
    .await?;
    crate::core_rpc::create_unsigned_transaction(
        &rpc,
        &msg.view_key_hex,
        &msg.pub_spend_key_hex,
        &msg.network,
        &prepared,
        &msg.recipients,
        msg.max_fee_per_weight,
        selected.is_none(),
        &mut state,
    )
    .await
}

fn unsigned_error_response(error: String) -> UnsignedTransactionCreatedResponse {
    let err = ErrorResponse::from_string(&error);
    UnsignedTransactionCreatedResponse {
        success: false,
        error: Some(error),
        error_code: Some(err.code),
        error_hint: err.hint,
        error_transient: Some(err.transient),
        unsigned_tx_hex: None,
        fee: 0,
        recipients: vec![],
    }
}

#[async_trait]
impl Notifiable<CreateUnsignedTx> for TxBuilderActor {
    async fn notify(&mut self, msg: CreateUnsignedTx, _ctx: &Context<Self>) {
        let Some(wallet_state) = self.wallet_state.clone() else {
            unsigned_error_response("Wallet not initialized".to_string()).send_signal_to_dart();
            return;
        };
        spawn_local(async move {
            match build_unsigned_transaction(&wallet_state, msg).await {
                Ok(result) => UnsignedTransactionCreatedResponse {
                    success: true,
                    error: None,
                    error_code: None,
                    error_hint: None,
                    error_transient: None,
                    unsigned_tx_hex: Some(result.unsigned_tx_hex),
                    fee: result.fee,
                    recipients: result
                        .recipients
                        .iter()
                        .map(|(addr, amt)| Recipient {
                            address: addr.clone(),
                            amount: *amt,
                        })
                        .collect(),
                },
                Err(e) => unsigned_error_response(e),
            }
            .send_signal_to_dart();
        });
    }
}

#[async_trait]
impl Notifiable<InspectUnsignedTxSet> for TxBuilderActor {
    async fn notify(&mut self, msg: InspectUnsignedTxSet, _ctx: &Context<Self>) {
        spawn_local(async move {
            let response =
                match decode_txset_request(&msg.data_hex, &msg.view_key_hex, "unsigned txset") {
                    Ok((data, view_key)) => {
                        match monero_rust::epee_compat::parse_unsigned_monero_txset_summary(
                            &data, &view_key,
                        ) {
                            Ok(summary) => match unsigned_txset_response(summary) {
                                Ok(response) => response,
                                Err(e) => unsigned_txset_error_response(e),
                            },
                            Err(e) => unsigned_txset_error_response(e),
                        }
                    }
                    Err(e) => unsigned_txset_error_response(e),
                };

            response.send_signal_to_dart();
        });
    }
}

#[async_trait]
impl Notifiable<ExtractSignedTxSet> for TxBuilderActor {
    async fn notify(&mut self, msg: ExtractSignedTxSet, _ctx: &Context<Self>) {
        spawn_local(async move {
            let response =
                match decode_txset_request(&msg.data_hex, &msg.view_key_hex, "signed txset") {
                    Ok((data, view_key)) => {
                        match monero_rust::epee_compat::parse_signed_monero_txset_summary(
                            &data, &view_key,
                        ) {
                            Ok(summary) => SignedTxSetExtractedResponse {
                                success: true,
                                error: None,
                                error_code: None,
                                error_hint: None,
                                error_transient: None,
                                transactions: summary
                                    .ptxes
                                    .into_iter()
                                    .map(|tx| ExtractedSignedTransaction {
                                        tx_id: hex::encode(tx.tx_hash),
                                        tx_blob: hex::encode(tx.tx_blob),
                                        tx_version: tx.tx_version,
                                        tx_unlock_time: tx.tx_unlock_time,
                                        tx_input_count: tx.tx_input_count,
                                        tx_input_ring_sizes: tx.tx_input_ring_sizes,
                                        tx_output_count: tx.tx_output_count,
                                        tx_extra_len: tx.tx_extra_len,
                                        rct_type: tx.rct_type,
                                        rct_fee: tx.rct_fee,
                                        dust: tx.dust,
                                        fee: tx.fee,
                                        dust_added_to_fee: tx.dust_added_to_fee,
                                        change_amount: tx.change_amount,
                                        selected_transfer_count: tx.selected_transfer_count,
                                        selected_transfer_indices: tx.selected_transfer_indices,
                                        key_images_len: tx.key_images_len,
                                        key_images_blob_hex: hex::encode(tx.key_images_blob),
                                        tx_key_is_zero: tx.tx_key_is_zero,
                                        tx_key: if tx.tx_key_is_zero {
                                            None
                                        } else {
                                            Some(hex::encode(tx.tx_key))
                                        },
                                        additional_tx_key_count: tx.additional_tx_key_count,
                                        tx_key_additional: tx
                                            .additional_tx_keys
                                            .into_iter()
                                            .map(hex::encode)
                                            .collect(),
                                        destination_count: tx.destination_count,
                                        destination_total_amount: tx.destination_total_amount,
                                        multisig_sig_count: tx.multisig_sig_count,
                                    })
                                    .collect(),
                                key_images: summary.key_images.iter().map(hex::encode).collect(),
                                tx_key_images: summary
                                    .tx_key_images
                                    .iter()
                                    .map(|entry| SignedTxSetKeyImageEntry {
                                        public_key: hex::encode(entry.public_key),
                                        key_image: hex::encode(entry.key_image),
                                    })
                                    .collect(),
                            },
                            Err(e) => signed_txset_error_response(e),
                        }
                    }
                    Err(e) => signed_txset_error_response(e),
                };

            response.send_signal_to_dart();
        });
    }
}

#[async_trait]
impl Notifiable<BuildSignedTxSet> for TxBuilderActor {
    async fn notify(&mut self, msg: BuildSignedTxSet, _ctx: &Context<Self>) {
        spawn_local(async move {
            let response = match build_signed_txset_response(msg) {
                Ok(response) => response,
                Err(e) => signed_txset_built_error_response(e),
            };

            response.send_signal_to_dart();
        });
    }
}

fn decode_txset_request(
    data_hex: &str,
    view_key_hex: &str,
    label: &str,
) -> Result<(Vec<u8>, [u8; 32]), String> {
    let data = hex::decode(data_hex.trim()).map_err(|e| format!("Invalid {label} hex: {e}"))?;
    let view_key_bytes =
        hex::decode(view_key_hex.trim()).map_err(|e| format!("Invalid view key hex: {e}"))?;
    let view_key: [u8; 32] = view_key_bytes
        .try_into()
        .map_err(|_| "View key must be exactly 32 bytes".to_string())?;
    Ok((data, view_key))
}

fn build_signed_txset_response(msg: BuildSignedTxSet) -> Result<SignedTxSetBuiltResponse, String> {
    let (unsigned_txset, view_key) =
        decode_txset_request(&msg.unsigned_txset_hex, &msg.view_key_hex, "unsigned txset")?;
    let tx_blobs = if msg.tx_blobs_hex.is_empty() {
        vec![
            hex::decode(msg.tx_blob_hex.trim())
                .map_err(|e| format!("Invalid signed transaction blob hex: {e}"))?,
        ]
    } else {
        msg.tx_blobs_hex
            .into_iter()
            .enumerate()
            .map(|(index, tx_blob_hex)| {
                hex::decode(tx_blob_hex.trim()).map_err(|e| {
                    format!("Invalid signed transaction blob hex at index {index}: {e}")
                })
            })
            .collect::<Result<Vec<_>, String>>()?
    };
    let tx_blob_refs = tx_blobs.iter().map(Vec::as_slice).collect::<Vec<&[u8]>>();
    let key_images = decode_fixed_hex_list(msg.key_images, "key image")?;
    let tx_key_images = msg
        .tx_key_images
        .into_iter()
        .map(|entry| {
            Ok(monero_rust::epee_compat::SignedTxSetKeyImagePair {
                public_key: decode_fixed_hex(&entry.public_key, "tx key image public key")?,
                key_image: decode_fixed_hex(&entry.key_image, "tx key image key image")?,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;

    let signed_txset = monero_rust::epee_compat::build_signed_monero_txset(
        monero_rust::epee_compat::BuildSignedTxSetRequest {
            unsigned_txset: &unsigned_txset,
            view_secret_key: &view_key,
            tx_blobs: tx_blob_refs,
            key_images: &key_images,
            tx_key_images: &tx_key_images,
        },
    )?;

    Ok(SignedTxSetBuiltResponse {
        success: true,
        error: None,
        error_code: None,
        error_hint: None,
        error_transient: None,
        signed_txset_hex: Some(hex::encode(signed_txset)),
    })
}

fn decode_fixed_hex_list(values: Vec<String>, label: &str) -> Result<Vec<[u8; 32]>, String> {
    values
        .into_iter()
        .enumerate()
        .map(|(index, value)| decode_fixed_hex(&value, &format!("{label} {index}")))
        .collect()
}

fn decode_fixed_hex(hex_value: &str, label: &str) -> Result<[u8; 32], String> {
    let bytes = hex::decode(hex_value.trim()).map_err(|e| format!("Invalid {label} hex: {e}"))?;
    bytes
        .try_into()
        .map_err(|bytes: Vec<u8>| format!("{label} must be 32 bytes, got {}", bytes.len()))
}

fn unsigned_txset_response(
    summary: monero_rust::epee_compat::ParsedUnsignedTxSetSummary,
) -> Result<UnsignedTxSetInspectedResponse, String> {
    let mut constructions = Vec::with_capacity(summary.txes.len());
    for construction in summary.txes {
        constructions.push(unsigned_construction_summary(construction)?);
    }
    let new_transfer_count = summary.new_transfers.len() as u64;
    Ok(UnsignedTxSetInspectedResponse {
        success: true,
        error: None,
        error_code: None,
        error_hint: None,
        error_transient: None,
        archive_version: summary.archive_version,
        transaction_count: constructions.len() as u64,
        new_transfer_first: summary.new_transfer_first,
        new_transfer_second: summary.new_transfer_second,
        new_transfer_count,
        new_transfers: summary
            .new_transfers
            .into_iter()
            .map(unsigned_transfer_summary)
            .collect(),
        constructions,
    })
}

fn unsigned_construction_summary(
    construction: monero_rust::epee_compat::TxConstructionDataSummary,
) -> Result<UnsignedTxSetConstructionSummary, String> {
    let mut sources = Vec::with_capacity(construction.sources.len());
    for source in construction.sources {
        sources.push(unsigned_source_summary(source)?);
    }

    Ok(UnsignedTxSetConstructionSummary {
        source_count: construction.source_count,
        source_ring_sizes: construction.source_ring_sizes,
        sources,
        change_amount: construction.change_amount,
        change: unsigned_destination_summary(construction.change),
        split_destination_count: construction.split_destination_count,
        split_destination_total_amount: construction.split_destination_total_amount,
        split_destinations: construction
            .split_destinations
            .into_iter()
            .map(unsigned_destination_summary)
            .collect(),
        selected_transfer_indices: construction.selected_transfer_indices,
        extra_hex: hex::encode(construction.extra),
        unlock_time: construction.unlock_time,
        construction_flags: construction.construction_flags,
        use_rct: construction.use_rct,
        use_view_tags: construction.use_view_tags,
        rct_range_proof_type: construction.rct_range_proof_type,
        rct_bp_version: construction.rct_bp_version,
        destination_count: construction.destination_count,
        destination_total_amount: construction.destination_total_amount,
        destinations: construction
            .destinations
            .into_iter()
            .map(unsigned_destination_summary)
            .collect(),
        subaddr_account: construction.subaddr_account,
        subaddr_indices: construction.subaddr_indices,
    })
}

fn unsigned_source_summary(
    source: monero_rust::epee_compat::TxSourceEntrySummary,
) -> Result<UnsignedTxSetSourceSummary, String> {
    let real_index: usize = source
        .real_output
        .try_into()
        .map_err(|_| "Source real output index exceeds usize".to_string())?;
    let real_output = source
        .ring
        .get(real_index)
        .ok_or_else(|| "Source real output index is outside ring".to_string())?;
    let ring = source
        .ring
        .iter()
        .map(|entry| UnsignedTxSetSourceRingEntry {
            global_output_index: entry.global_output_index,
            output_public_key: hex::encode(entry.output_public_key),
            commitment: hex::encode(entry.commitment),
        })
        .collect();
    Ok(UnsignedTxSetSourceSummary {
        ring_size: source.ring.len() as u64,
        ring,
        real_output: source.real_output,
        real_global_output_index: real_output.global_output_index,
        real_output_public_key: hex::encode(real_output.output_public_key),
        real_tx_public_key: hex::encode(source.real_out_tx_key),
        real_out_additional_tx_keys: source
            .real_out_additional_tx_keys
            .iter()
            .map(hex::encode)
            .collect(),
        real_output_in_tx_index: source.real_output_in_tx_index,
        amount: source.amount,
        rct: source.rct,
        mask: hex::encode(source.mask),
    })
}

fn unsigned_destination_summary(
    destination: monero_rust::epee_compat::TxDestinationEntrySummary,
) -> UnsignedTxSetDestinationSummary {
    UnsignedTxSetDestinationSummary {
        original_address_hex: hex::encode(destination.original),
        amount: destination.amount,
        spend_public_key: hex::encode(destination.spend_public_key),
        view_public_key: hex::encode(destination.view_public_key),
        is_subaddress: destination.is_subaddress,
        is_integrated: destination.is_integrated,
    }
}

fn unsigned_transfer_summary(
    transfer: monero_rust::epee_compat::ExportedTransferDetails,
) -> UnsignedTxSetTransferSummary {
    UnsignedTxSetTransferSummary {
        output_public_key: hex::encode(transfer.output_public_key),
        internal_output_index: transfer.internal_output_index,
        global_output_index: transfer.global_output_index,
        tx_public_key: hex::encode(transfer.tx_public_key),
        flags_raw: transfer.flags.raw,
        spent: transfer.flags.spent,
        frozen: transfer.flags.frozen,
        rct: transfer.flags.rct,
        key_image_known: transfer.flags.key_image_known,
        key_image_request: transfer.flags.key_image_request,
        key_image_partial: transfer.flags.key_image_partial,
        amount: transfer.amount,
        additional_tx_keys: transfer
            .additional_tx_keys
            .iter()
            .map(hex::encode)
            .collect(),
        subaddress_major: transfer.subaddress_major,
        subaddress_minor: transfer.subaddress_minor,
    }
}

fn unsigned_txset_error_response(msg: String) -> UnsignedTxSetInspectedResponse {
    let err = ErrorResponse::from_string(&msg);
    UnsignedTxSetInspectedResponse {
        success: false,
        error: Some(msg),
        error_code: Some(err.code),
        error_hint: err.hint,
        error_transient: Some(err.transient),
        archive_version: 0,
        transaction_count: 0,
        new_transfer_first: 0,
        new_transfer_second: 0,
        new_transfer_count: 0,
        new_transfers: Vec::new(),
        constructions: Vec::new(),
    }
}

fn decode_private_key_hex(hex_value: &str, label: &str) -> Result<[u8; 32], String> {
    let bytes = hex::decode(hex_value).map_err(|e| format!("Invalid {label} hex: {e}"))?;
    bytes
        .try_into()
        .map_err(|bytes: Vec<u8>| format!("{label} must be 32 bytes, got {}", bytes.len()))
}

fn signed_txset_error_response(msg: String) -> SignedTxSetExtractedResponse {
    let err = ErrorResponse::from_string(&msg);
    SignedTxSetExtractedResponse {
        success: false,
        error: Some(msg),
        error_code: Some(err.code),
        error_hint: err.hint,
        error_transient: Some(err.transient),
        transactions: Vec::new(),
        key_images: Vec::new(),
        tx_key_images: Vec::new(),
    }
}

fn signed_txset_built_error_response(msg: String) -> SignedTxSetBuiltResponse {
    let err = ErrorResponse::from_string(&msg);
    SignedTxSetBuiltResponse {
        success: false,
        error: Some(msg),
        error_code: Some(err.code),
        error_hint: err.hint,
        error_transient: Some(err.transient),
        signed_txset_hex: None,
    }
}

#[async_trait]
impl Notifiable<PreviewUnsignedTx> for TxBuilderActor {
    async fn notify(&mut self, msg: PreviewUnsignedTx, _ctx: &Context<Self>) {
        spawn_local(async move {
            let spend_hex = msg.spend_secret_key_hex.filter(|key| !key.is_empty());
            let view_hex = msg.view_secret_key_hex.filter(|key| !key.is_empty());
            let result = match (spend_hex, view_hex) {
                (Some(spend_hex), Some(view_hex)) => {
                    decode_private_key_hex(&spend_hex, "spend secret key").and_then(|spend_key| {
                        decode_private_key_hex(&view_hex, "view secret key").and_then(|view_key| {
                            monero_rust::tx_builder::preview_unsigned_transaction(
                                spend_key,
                                view_key,
                                &msg.unsigned_tx_hex,
                                &msg.network,
                            )
                        })
                    })
                }
                (None, None) => monero_rust::tx_builder::preview_unsigned_transaction_from_seed(
                    &msg.seed,
                    &msg.unsigned_tx_hex,
                    &msg.network,
                    &msg.passphrase,
                ),
                _ => Err(
                    "Both spend and view secret keys are required for key-based preview"
                        .to_string(),
                ),
            };

            match result.and_then(|preview| preview_response(&preview)) {
                Ok(response) => response.send_signal_to_dart(),
                Err(error) => preview_error_response(error).send_signal_to_dart(),
            }
        });
    }
}

/// The review of an unsigned transaction as the confirmation screen receives it: every
/// transaction and destination the core reviewed, the totals, and the review itself as
/// the opaque record a signing request must hand back.
fn preview_response(
    preview: &monero_rust::tx_builder::TransactionPreview,
) -> Result<UnsignedTransactionPreviewedResponse, String> {
    let review = serde_json::to_string(preview)
        .map_err(|e| format!("Failed to encode the transaction review: {e}"))?;
    Ok(UnsignedTransactionPreviewedResponse {
        success: true,
        error: None,
        error_code: None,
        error_hint: None,
        error_transient: None,
        transactions: preview
            .transactions
            .iter()
            .map(|transaction| TransactionSummaryPreview {
                source_account: transaction.source_account,
                destinations: transaction
                    .destinations
                    .iter()
                    .map(|d| TransactionDestinationPreview {
                        address: d.address.clone(),
                        amount: d.amount,
                        is_change: d.is_change,
                        is_ours: d.is_ours,
                        is_dummy: d.is_dummy,
                    })
                    .collect(),
                input_total: transaction.input_total,
                fee: transaction.fee,
                wallet_debit: transaction.wallet_debit,
            })
            .collect(),
        transaction_count: preview.transaction_count as u64,
        input_total: preview.input_total,
        fee: preview.fee,
        wallet_debit: preview.wallet_debit,
        review: Some(review),
    })
}

fn preview_error_response(error: String) -> UnsignedTransactionPreviewedResponse {
    UnsignedTransactionPreviewedResponse {
        success: false,
        error: Some(error),
        error_code: None,
        error_hint: None,
        error_transient: None,
        transactions: vec![],
        transaction_count: 0,
        input_total: 0,
        fee: 0,
        wallet_debit: 0,
        review: None,
    }
}

/// The user's approval of a review, for the signer.
///
/// `review` is what `preview_response` handed out for the screen the user confirmed. The
/// approval made from it is not what authorises the bytes: the signer previews the
/// unsigned transaction again with the signing keys and refuses unless that gives this
/// same review, so a transaction swapped after the user confirmed, or a review taken
/// from another transaction, wallet or network, does not sign. The limits are the
/// user's; a review whose totals exceed them is refused here.
fn signing_approval(
    review: &str,
    max_total_fee: u64,
    max_wallet_debit: u64,
) -> Result<monero_rust::tx_builder::SigningApproval, String> {
    if review.is_empty() {
        return Err(
            "Refusing to sign: no approved review was supplied. Preview the transaction, \
             show it to the user, and send the review that preview returned"
                .to_string(),
        );
    }
    let reviewed: monero_rust::tx_builder::TransactionPreview = serde_json::from_str(review)
        .map_err(|_| {
            "Refusing to sign: the approved review is not a transaction review".to_string()
        })?;
    reviewed.approve(max_total_fee, max_wallet_debit)
}

#[async_trait]
impl Notifiable<SignUnsignedTx> for TxBuilderActor {
    async fn notify(&mut self, msg: SignUnsignedTx, _ctx: &Context<Self>) {
        let seed = msg.seed;
        let passphrase = msg.passphrase;
        let unsigned_tx_hex = msg.unsigned_tx_hex;
        let network = msg.network;
        let spend_secret_key_hex = msg.spend_secret_key_hex;
        let view_secret_key_hex = msg.view_secret_key_hex;
        let review = msg.review;
        let max_total_fee = msg.max_total_fee;
        let max_wallet_debit = msg.max_wallet_debit;

        spawn_local(async move {
            let spend_secret_key_hex = spend_secret_key_hex.filter(|key| !key.is_empty());
            let view_secret_key_hex = view_secret_key_hex.filter(|key| !key.is_empty());
            let result =
                signing_approval(&review, max_total_fee, max_wallet_debit).and_then(|approval| {
                    match (spend_secret_key_hex, view_secret_key_hex) {
                        (Some(spend_hex), Some(view_hex)) => {
                            let spend_key = decode_private_key_hex(&spend_hex, "spend secret key")?;
                            let view_key = decode_private_key_hex(&view_hex, "view secret key")?;
                            monero_rust::tx_builder::sign_unsigned_transaction_with_private_keys(
                                spend_key,
                                view_key,
                                &unsigned_tx_hex,
                                &network,
                                &approval,
                            )
                        }
                        (None, None) => monero_rust::tx_builder::sign_unsigned_transaction(
                            &seed,
                            &unsigned_tx_hex,
                            &network,
                            &passphrase,
                            &approval,
                        ),
                        _ => Err(
                            "Both spend and view secret keys are required for key-based signing"
                                .to_string(),
                        ),
                    }
                });

            match result {
                Ok(result) => {
                    TransactionSignedOfflineResponse {
                        success: true,
                        error: None,
                        error_code: None,
                        error_hint: None,
                        error_transient: None,
                        tx_id: Some(result.tx_id),
                        fee: result.fee,
                        tx_blob: Some(result.tx_blob),
                        signed_txset_hex: None,
                        tx_key: Some(result.tx_key),
                        tx_key_additional: result.tx_key_additional,
                        spent_key_images: result.spent_key_images,
                        change_outputs: result
                            .change_outputs
                            .into_iter()
                            .map(|co| ChangeOutput {
                                tx_hash: co.tx_hash,
                                output_index: co.output_index,
                                amount: co.amount,
                                amount_xmr: crate::signals::format_xmr_amount(co.amount),
                                key: co.key,
                                key_offset: co.key_offset,
                                commitment_mask: co.commitment_mask,
                                subaddress_index: co.subaddress_index,
                                received_output_bytes: co.received_output_bytes,
                                key_image: co.key_image,
                            })
                            .collect(),
                        transactions: result
                            .transactions
                            .into_iter()
                            .map(|tx| SignedOfflineTransaction {
                                tx_id: tx.tx_id,
                                tx_blob: tx.tx_blob,
                                fee: tx.fee,
                                tx_key: tx.tx_key,
                                tx_key_additional: tx.tx_key_additional,
                                spent_key_images: tx.spent_key_images,
                                change_outputs: tx
                                    .change_outputs
                                    .into_iter()
                                    .map(|co| ChangeOutput {
                                        tx_hash: co.tx_hash,
                                        output_index: co.output_index,
                                        amount: co.amount,
                                        amount_xmr: crate::signals::format_xmr_amount(co.amount),
                                        key: co.key,
                                        key_offset: co.key_offset,
                                        commitment_mask: co.commitment_mask,
                                        subaddress_index: co.subaddress_index,
                                        received_output_bytes: co.received_output_bytes,
                                        key_image: co.key_image,
                                    })
                                    .collect(),
                            })
                            .collect(),
                    }
                    .send_signal_to_dart();
                }
                Err(e) => {
                    TransactionSignedOfflineResponse {
                        success: false,
                        error: Some(e),
                        error_code: None,
                        error_hint: None,
                        error_transient: None,
                        tx_id: None,
                        fee: 0,
                        tx_blob: None,
                        signed_txset_hex: None,
                        tx_key: None,
                        tx_key_additional: vec![],
                        change_outputs: vec![],
                        spent_key_images: vec![],
                        transactions: vec![],
                    }
                    .send_signal_to_dart();
                }
            }
        });
    }
}

#[async_trait]
impl Notifiable<ExportKeyImages> for TxBuilderActor {
    async fn notify(&mut self, _msg: ExportKeyImages, _ctx: &Context<Self>) {
        if let Some(wallet_addr) = &mut self.wallet_actor {
            let wallet_data_result = wallet_addr.send(GetWalletData).await;
            match wallet_data_result {
                Ok(wallet_data) => {
                    // Sort outputs to match import ordering
                    let mut sorted_outputs: Vec<monero_rust::WalletOutput> = wallet_data
                        .outputs
                        .iter()
                        .filter(|o| !o.key_image.is_empty())
                        .cloned()
                        .collect();
                    sorted_outputs.sort_by(|a, b| {
                        a.block_height
                            .cmp(&b.block_height)
                            .then(a.output_index.cmp(&b.output_index))
                    });

                    let count = sorted_outputs.len() as u64;

                    // Use v3 format with per-key-image ring signatures and view-key encryption
                    match monero_rust::key_image_signing::export_key_images_from_outputs(
                        &_msg.seed,
                        &_msg.passphrase,
                        &sorted_outputs,
                    ) {
                        Ok(data) => {
                            KeyImagesExportedResponse {
                                success: true,
                                error: None,
                                error_code: None,
                                error_hint: None,
                                error_transient: None,
                                key_images_hex: Some(hex::encode(data)),
                                count,
                            }
                            .send_signal_to_dart();
                        }
                        Err(e) => {
                            KeyImagesExportedResponse {
                                success: false,
                                error: Some(e),
                                error_code: None,
                                error_hint: None,
                                error_transient: None,
                                key_images_hex: None,
                                count: 0,
                            }
                            .send_signal_to_dart();
                        }
                    }
                }
                Err(_) => {
                    KeyImagesExportedResponse {
                        success: false,
                        error: Some("Failed to get wallet data".to_string()),
                        error_code: None,
                        error_hint: None,
                        error_transient: None,
                        key_images_hex: None,
                        count: 0,
                    }
                    .send_signal_to_dart();
                }
            }
        } else {
            KeyImagesExportedResponse {
                success: false,
                error: Some("Wallet not initialized".to_string()),
                error_code: None,
                error_hint: None,
                error_transient: None,
                key_images_hex: None,
                count: 0,
            }
            .send_signal_to_dart();
        }
    }
}

#[async_trait]
impl Notifiable<ImportKeyImages> for TxBuilderActor {
    async fn notify(&mut self, msg: ImportKeyImages, _ctx: &Context<Self>) {
        if let Some(wallet_addr) = &mut self.wallet_actor {
            let data = match hex::decode(&msg.data_hex) {
                Ok(d) => d,
                Err(e) => {
                    KeyImagesImportedResponse {
                        success: false,
                        error: Some(format!("Invalid hex data: {:?}", e)),
                        error_code: None,
                        error_hint: None,
                        error_transient: None,
                        imported_count: 0,
                        spent_count: 0,
                        key_images: vec![],
                        spent_key_images: vec![],
                    }
                    .send_signal_to_dart();
                    return;
                }
            };

            // The signed form, not the bare hex list: each ring signature is what proves
            // its key image belongs to the output it will be paired with, and the pairing
            // is positional. Dropping the proofs here leaves nothing downstream able to
            // tell a real export from one whose entries were reordered or invented.
            // The same struct carries the file's `offset`, which says which output entry 0
            // is about - a partial export starts part-way through the transfer list.
            let import = match monero_rust::key_image_signing::import_signed_key_images_from_seed(
                &msg.seed,
                &msg.passphrase,
                &data,
            ) {
                Ok(import) => import,
                Err(e) => {
                    KeyImagesImportedResponse {
                        success: false,
                        error: Some(format!("Failed to parse key images: {}", e)),
                        error_code: None,
                        error_hint: None,
                        error_transient: None,
                        imported_count: 0,
                        spent_count: 0,
                        key_images: vec![],
                        spent_key_images: vec![],
                    }
                    .send_signal_to_dart();
                    return;
                }
            };

            // Assign key images positionally to wallet outputs so the view-only
            // wallet can later detect spends during blockchain scanning. The wallet
            // actor sorts outputs into Monero's export order, verifies each signature
            // against the output it lands on, and reindexes, in one step. It can reject
            // the list - a key image that does not belong to its output, a repeated one,
            // or more than we hold outputs for - and a refusal has to reach the user:
            // reporting a successful import of key images that were never applied leaves
            // them believing the wallet tracks spends when it does not, which reads as a
            // zero balance change rather than as an error.
            let assigned = wallet_addr
                .send(UpdateOutputKeyImages {
                    import: import.clone(),
                })
                .await;

            let imported_count = match assigned {
                Ok(Ok(count)) => count as u64,
                Ok(Err(e)) => {
                    KeyImagesImportedResponse {
                        success: false,
                        error: Some(format!("Key image import refused: {}", e)),
                        error_code: None,
                        error_hint: Some(
                            "Rescan the wallet, then import the key image file again".to_string(),
                        ),
                        error_transient: Some(false),
                        imported_count: 0,
                        spent_count: 0,
                        key_images: vec![],
                        spent_key_images: vec![],
                    }
                    .send_signal_to_dart();
                    return;
                }
                Err(e) => {
                    KeyImagesImportedResponse {
                        success: false,
                        error: Some(format!("Wallet did not apply key images: {:?}", e)),
                        error_code: None,
                        error_hint: None,
                        error_transient: Some(true),
                        imported_count: 0,
                        spent_count: 0,
                        key_images: vec![],
                        spent_key_images: vec![],
                    }
                    .send_signal_to_dart();
                    return;
                }
            };

            let node_url = msg.node_url;
            let key_images = import.key_images_hex();
            let response_key_images = key_images.clone();
            let non_empty_kis: Vec<String> =
                key_images.into_iter().filter(|ki| !ki.is_empty()).collect();

            if non_empty_kis.is_empty() || node_url.is_empty() {
                KeyImagesImportedResponse {
                    success: true,
                    error: None,
                    error_code: None,
                    error_hint: None,
                    error_transient: None,
                    imported_count,
                    spent_count: 0,
                    key_images: response_key_images,
                    spent_key_images: vec![],
                }
                .send_signal_to_dart();
                return;
            }

            spawn_local(async move {
                let spent_key_images =
                    match crate::core_rpc::is_key_image_spent(&node_url, &non_empty_kis).await {
                        Ok(statuses) => non_empty_kis
                            .iter()
                            .zip(statuses.iter())
                            .filter_map(
                                |(ki, &status)| {
                                    if status > 0 { Some(ki.clone()) } else { None }
                                },
                            )
                            .collect::<Vec<_>>(),
                        Err(_) => vec![],
                    };
                let spent_count = spent_key_images.len() as u64;

                KeyImagesImportedResponse {
                    success: true,
                    error: None,
                    error_code: None,
                    error_hint: None,
                    error_transient: None,
                    imported_count,
                    spent_count,
                    key_images: response_key_images,
                    spent_key_images,
                }
                .send_signal_to_dart();
            });
        } else {
            KeyImagesImportedResponse {
                success: false,
                error: Some("Wallet not initialized".to_string()),
                error_code: None,
                error_hint: None,
                error_transient: None,
                imported_count: 0,
                spent_count: 0,
                key_images: vec![],
                spent_key_images: vec![],
            }
            .send_signal_to_dart();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Helper function to create a test output
    fn create_output(
        amount: u64,
        tx_hash: &str,
        output_index: u64,
        block_height: u64,
    ) -> monero_rust::WalletOutput {
        monero_rust::WalletOutput {
            tx_hash: tx_hash.to_string(),
            output_index,
            amount,
            key: "test_key".to_string(),
            key_offset: "test_offset".to_string(),
            commitment_mask: "test_mask".to_string(),
            subaddress_index: None,
            payment_id: None,
            received_output_bytes: String::new(),
            global_index: None,
            ring: None,
            block_height,
            spent: false,
            spent_height: None,
            key_image: format!("key_image_{}", output_index),
            is_coinbase: false,
            frozen: false,
            export_height: None,
        }
    }

    // -----------------------------------------------------------------------
    // Signing is gated on the review the user approved
    // -----------------------------------------------------------------------
    //
    // The unsigned txset is the one monero-wallet-cli wrote in Monero's own cold signing
    // functional test (tests/functional_tests/cold_signing.py, v0.18 regtest), copied
    // from the core's test vectors, and the seed is that test's published wallet.

    const COLD_SEED: &str = "velvet lymph giddy number token physics poetry unquoted nibs useful \
         sabotage limits benches lifestyle eden nitrogen anvil fewest avoid batch vials \
         washing fences goat unquoted";
    const COLD_FEE: u64 = 2_599_200_000;

    fn cold_unsigned_tx_hex() -> String {
        hex::encode(include_bytes!(
            "../../tests/vectors/cold_signing_regtest_v0_18_5_0/unsigned_monero_tx"
        ))
    }

    fn cold_preview() -> UnsignedTransactionPreviewedResponse {
        let preview = monero_rust::tx_builder::preview_unsigned_transaction_from_seed(
            COLD_SEED,
            &cold_unsigned_tx_hex(),
            "mainnet",
            "",
        )
        .expect("the cold wallet previews its own unsigned txset");
        preview_response(&preview).expect("the review encodes")
    }

    fn sign_cold(
        review: &str,
        max_total_fee: u64,
        max_wallet_debit: u64,
    ) -> Result<monero_rust::tx_builder::OfflineSignResult, String> {
        let approval = signing_approval(review, max_total_fee, max_wallet_debit)?;
        monero_rust::tx_builder::sign_unsigned_transaction(
            COLD_SEED,
            &cold_unsigned_tx_hex(),
            "mainnet",
            "",
            &approval,
        )
    }

    #[test]
    fn the_preview_shows_every_transaction_and_the_totals() {
        let response = cold_preview();
        assert!(response.success);
        assert_eq!(response.transaction_count, 1);
        assert_eq!(response.transactions.len(), 1);
        let transaction = &response.transactions[0];
        assert_eq!(transaction.source_account, 0);
        assert_eq!(response.fee, COLD_FEE);
        assert_eq!(transaction.fee, COLD_FEE);
        assert_eq!(response.input_total, transaction.input_total);
        // The test wallet pays one XMR to its own address, so only the fee leaves it.
        assert_eq!(response.wallet_debit, COLD_FEE);
        assert_eq!(transaction.wallet_debit, COLD_FEE);

        let destinations = &transaction.destinations;
        assert_eq!(destinations.len(), 2);
        assert!(destinations.iter().all(|d| d.is_ours && !d.is_dummy));
        let payment: Vec<_> = destinations.iter().filter(|d| !d.is_change).collect();
        let change: Vec<_> = destinations.iter().filter(|d| d.is_change).collect();
        assert_eq!(payment.len(), 1);
        assert_eq!(payment[0].amount, 1_000_000_000_000);
        assert_eq!(change.len(), 1);
        assert_eq!(
            transaction.input_total,
            payment[0].amount + change[0].amount + COLD_FEE
        );
        assert!(response.review.is_some());
    }

    #[test]
    fn the_review_the_user_approved_signs() {
        let response = cold_preview();
        let review = response.review.expect("a review");
        let signed = sign_cold(&review, response.fee, response.wallet_debit)
            .expect("the approved review signs the transaction it reviewed");
        assert_eq!(signed.fee, COLD_FEE);
    }

    #[test]
    fn signing_without_a_review_is_refused() {
        for review in ["", "{}", "not a review"] {
            let error = sign_cold(review, u64::MAX, u64::MAX).expect_err("no review, no signature");
            assert!(error.starts_with("Refusing to sign"), "{error}");
        }
    }

    /// The review is checked against a fresh preview of the bytes being signed, so a
    /// record that says anything else - here, a lower fee than the transaction pays -
    /// does not authorise them.
    #[test]
    fn a_review_that_differs_from_the_transaction_is_refused() {
        let response = cold_preview();
        let mut review: serde_json::Value =
            serde_json::from_str(&response.review.expect("a review")).expect("review is JSON");
        review["fee"] = serde_json::json!(1);
        let error = sign_cold(&review.to_string(), response.fee, response.wallet_debit)
            .expect_err("an edited review must not sign");
        assert!(
            error.contains("differs from the approved review"),
            "{error}"
        );
    }

    #[test]
    fn a_review_over_the_approved_limits_is_refused() {
        let response = cold_preview();
        let review = response.review.expect("a review");

        let error = sign_cold(&review, response.fee - 1, response.wallet_debit)
            .expect_err("a fee over the limit must not sign");
        assert!(
            error.contains("total fee exceeds the approved limit"),
            "{error}"
        );

        let error = sign_cold(&review, response.fee, response.wallet_debit - 1)
            .expect_err("a debit over the limit must not sign");
        assert!(
            error.contains("wallet debit exceeds the approved limit"),
            "{error}"
        );
    }

    // -----------------------------------------------------------------------
    // An offline signer's answer is checked against the request before relay
    // -----------------------------------------------------------------------
    //
    // The request is the same cold signing vector, in the crate's own unsigned format.
    // The online wallet holds the view key and the public spend key only.

    const COLD_SPEND_KEY: &str = "148d78d2aba7dbca5cd8f6abcfb0b3c009ffbdbea1ff373d50ed94d78286640e";
    const COLD_VIEW_KEY: &str = "49774391fa5e8d249fc2c5b45dadef13534bf2483dede880dac88f061e809100";
    /// Nothing listens here: a relay that gets as far as the node fails on the node.
    const NO_NODE: &str = "http://127.0.0.1:1";

    fn key(hex_key: &str) -> [u8; 32] {
        decode_private_key_hex(hex_key, "test key").expect("a 32-byte key")
    }

    fn cold_public_spend_key() -> String {
        let keys = monero_rust::derive_keys(COLD_SEED, monero_rust::Network::Mainnet, "")
            .expect("the cold wallet's keys");
        hex::encode(keys.public_spend_key)
    }

    /// What the online wallet asks the signer to sign.
    fn offline_request() -> String {
        monero_rust::native::create_unsigned_transaction_from_wallet2_txset_keys(
            key(COLD_SPEND_KEY),
            key(COLD_VIEW_KEY),
            include_bytes!("../../tests/vectors/cold_signing_regtest_v0_18_5_0/unsigned_monero_tx"),
            "mainnet",
        )
        .expect("the vector converts")
        .unsigned_tx_hex
    }

    /// A request that differs from `offline_request` as `edit` makes it.
    fn edited_request(
        edit: impl FnOnce(&mut monero_rust::unsigned_tx::UnsignedTransaction),
    ) -> String {
        let bytes = hex::decode(offline_request()).expect("hex");
        let mut unsigned =
            monero_rust::unsigned_tx::UnsignedTransaction::from_bytes(&bytes).expect("a request");
        edit(&mut unsigned);
        hex::encode(unsigned.serialize())
    }

    /// The signer's answer to `unsigned_hex`, as it reaches the online wallet in
    /// `TransactionSignedOfflineResponse.transactions`.
    fn signed_offline(unsigned_hex: &str) -> SignedOfflineTransaction {
        let (spend, view) = (key(COLD_SPEND_KEY), key(COLD_VIEW_KEY));
        let approval = monero_rust::tx_builder::preview_unsigned_transaction(
            spend,
            view,
            unsigned_hex,
            "mainnet",
        )
        .and_then(|preview| preview.approve(u64::MAX, u64::MAX))
        .expect("the signer reviews and approves");
        let result = monero_rust::tx_builder::sign_unsigned_transaction_with_private_keys(
            spend,
            view,
            unsigned_hex,
            "mainnet",
            &approval,
        )
        .expect("the signer signs");
        let tx = result
            .transactions
            .into_iter()
            .next()
            .expect("one transaction");
        SignedOfflineTransaction {
            tx_id: tx.tx_id,
            tx_blob: tx.tx_blob,
            fee: tx.fee,
            tx_key: tx.tx_key,
            tx_key_additional: tx.tx_key_additional,
            spent_key_images: tx.spent_key_images,
            change_outputs: tx
                .change_outputs
                .into_iter()
                .map(|c| ChangeOutput {
                    tx_hash: c.tx_hash,
                    output_index: c.output_index,
                    amount: c.amount,
                    amount_xmr: crate::signals::format_xmr_amount(c.amount),
                    key: c.key,
                    key_offset: c.key_offset,
                    commitment_mask: c.commitment_mask,
                    subaddress_index: c.subaddress_index,
                    received_output_bytes: c.received_output_bytes,
                    key_image: c.key_image,
                })
                .collect(),
        }
    }

    fn copy_of(signed: &SignedOfflineTransaction) -> SignedOfflineTransaction {
        serde_json::to_value(signed)
            .and_then(serde_json::from_value)
            .expect("the signal crosses both ways")
    }

    /// Relay `signed` as the answer to `unsigned_hex`, the way the signal's handler
    /// does, to a node that is not there.
    async fn relay_offline(
        unsigned_hex: &str,
        signed: SignedOfflineTransaction,
    ) -> Result<(), String> {
        let ctx = Context::new();
        let wallet = crate::actors::wallet::WalletActor::new(ctx.address());
        let msg = BroadcastSignedOffline {
            node_url: NO_NODE.to_string(),
            unsigned_tx_hex: unsigned_hex.to_string(),
            signed: offline_sign_result(signed),
            view_key_hex: zeroize::Zeroizing::new(COLD_VIEW_KEY.to_string()),
            pub_spend_key_hex: cold_public_spend_key(),
            spent_output_hashes: Vec::new(),
            do_not_relay: false,
        };
        relay_signed_offline(&wallet.shared_state(), &msg).await
    }

    /// The transaction that was asked for passes the check. With no node to take it the
    /// relay then fails there, and not for anything about the transaction.
    #[tokio::test]
    async fn the_offline_signed_transaction_that_was_asked_for_passes_the_check() {
        let request = offline_request();
        let signed = signed_offline(&request);

        monero_rust::signed_tx_checks::check_offline_signed_transaction(
            &request,
            &offline_sign_result(copy_of(&signed)),
            &key(COLD_VIEW_KEY),
            &key(&cold_public_spend_key()),
        )
        .expect("the honest signer's transaction is what was asked for");

        let error = relay_offline(&request, signed)
            .await
            .expect_err("no node is listening");
        assert!(!error.contains("Refusing to relay"), "{error}");
        assert!(error.contains("Failed to broadcast"), "{error}");
    }

    /// A transaction that is not what the request asks for - another amount, other
    /// inputs - or whose transaction key or fee is misstated is refused before anything
    /// is sent. The request it is held against is this wallet's own copy, so a signer
    /// that signed something else has nothing to hand back that makes it pass.
    #[tokio::test]
    async fn an_offline_signed_transaction_that_differs_from_the_request_is_refused() {
        let request = offline_request();
        let signed = signed_offline(&request);

        // The same signed transaction held against requests it does not answer.
        let asked_for_another_amount = edited_request(|tx| tx.payments[0].1 -= 1);
        let asked_for_other_inputs = edited_request(|tx| {
            tx.inputs.reverse();
            tx.inputs.truncate(1);
        });
        let mut misstated_key = copy_of(&signed);
        misstated_key.tx_key = "07".to_string() + &"00".repeat(31);
        let mut misstated_fee = copy_of(&signed);
        misstated_fee.fee += 1;

        for (case, request, signed) in [
            (
                "another amount",
                &asked_for_another_amount,
                copy_of(&signed),
            ),
            ("other inputs", &asked_for_other_inputs, copy_of(&signed)),
            ("a misstated transaction key", &request, misstated_key),
            ("a misstated fee", &request, misstated_fee),
        ] {
            let error = relay_offline(request, signed).await.expect_err(case);
            assert!(error.starts_with("Refusing to relay"), "{case}: {error}");

            let response = relay_error_response(&error);
            assert_eq!(
                response.error_code,
                Some(crate::error_codes::ERR_TX_NOT_AS_REQUESTED),
                "{case}"
            );
            assert!(!response.is_retryable, "{case}: a refusal is final");
            assert_eq!(response.error_transient, Some(false), "{case}");
        }
    }

    // Helper function to simulate the input selection logic using core
    fn select_outputs(
        available_outputs: Vec<monero_rust::WalletOutput>,
        total_send_amount: u64,
    ) -> Vec<monero_rust::WalletOutput> {
        monero_rust::select_inputs(&available_outputs, total_send_amount, 1, None)
            .map(|r| r.selected)
            .unwrap_or(available_outputs)
    }

    #[test]
    fn test_scenario_1_single_output_sufficient() {
        // Scenario 1: Send 1 XMR with outputs [5 XMR, 2 XMR, 0.5 XMR, 0.3 XMR]
        // Should use only the 2 XMR output (smallest that covers 1 XMR + fee)
        let outputs = vec![
            create_output(5_000_000_000_000, "tx1", 0, 100), // 5 XMR
            create_output(2_000_000_000_000, "tx2", 0, 101), // 2 XMR
            create_output(500_000_000_000, "tx3", 0, 102),   // 0.5 XMR
            create_output(300_000_000_000, "tx4", 0, 103),   // 0.3 XMR
        ];

        let send_amount = 1_000_000_000_000; // 1 XMR
        let selected = select_outputs(outputs, send_amount);

        // Should select exactly 1 output
        assert_eq!(selected.len(), 1, "Should select exactly 1 output");

        // Should be the 2 XMR output (smallest sufficient)
        assert_eq!(
            selected[0].amount, 2_000_000_000_000,
            "Should select 2 XMR output"
        );
        assert_eq!(selected[0].tx_hash, "tx2", "Should select the 2 XMR output");
    }

    #[test]
    fn test_scenario_2_multiple_outputs_needed() {
        // Scenario 2: Send 3 XMR with outputs [2 XMR, 1.5 XMR, 0.8 XMR, 0.5 XMR]
        // Should use 2 XMR + 1.5 XMR (largest first to minimize inputs)
        let outputs = vec![
            create_output(2_000_000_000_000, "tx1", 0, 100), // 2 XMR
            create_output(1_500_000_000_000, "tx2", 0, 101), // 1.5 XMR
            create_output(800_000_000_000, "tx3", 0, 102),   // 0.8 XMR
            create_output(500_000_000_000, "tx4", 0, 103),   // 0.5 XMR
        ];

        let send_amount = 3_000_000_000_000; // 3 XMR
        let selected = select_outputs(outputs, send_amount);

        // Should select exactly 2 outputs (2 XMR + 1.5 XMR = 3.5 XMR covers 3 XMR + fee)
        assert_eq!(
            selected.len(),
            2,
            "Should select exactly 2 outputs (largest first)"
        );

        // Should select the two largest outputs
        assert_eq!(
            selected[0].amount, 2_000_000_000_000,
            "First should be 2 XMR"
        );
        assert_eq!(
            selected[1].amount, 1_500_000_000_000,
            "Second should be 1.5 XMR"
        );

        // Total should be enough to cover amount + fee
        let total: u64 = selected.iter().map(|o| o.amount).sum();
        let estimated_fee = 20_000_000 + (selected.len() as u64 * 15_000_000);
        assert!(
            total >= send_amount + estimated_fee,
            "Total selected ({}) should cover amount + fee ({})",
            total,
            send_amount + estimated_fee
        );
    }

    #[test]
    fn test_scenario_3_small_send_small_output() {
        // Scenario 3: Send 0.5 XMR with outputs [5 XMR, 2 XMR, 0.8 XMR, 0.3 XMR]
        // Should use only the 0.8 XMR output (smallest sufficient)
        let outputs = vec![
            create_output(5_000_000_000_000, "tx1", 0, 100), // 5 XMR
            create_output(2_000_000_000_000, "tx2", 0, 101), // 2 XMR
            create_output(800_000_000_000, "tx3", 0, 102),   // 0.8 XMR
            create_output(300_000_000_000, "tx4", 0, 103),   // 0.3 XMR
        ];

        let send_amount = 500_000_000_000; // 0.5 XMR
        let selected = select_outputs(outputs, send_amount);

        // Should select exactly 1 output
        assert_eq!(selected.len(), 1, "Should select exactly 1 output");

        // Should be the 0.8 XMR output (smallest sufficient)
        assert_eq!(
            selected[0].amount, 800_000_000_000,
            "Should select 0.8 XMR output"
        );
        assert_eq!(
            selected[0].tx_hash, "tx3",
            "Should select the 0.8 XMR output"
        );
    }

    #[test]
    fn test_avoids_using_all_outputs_unnecessarily() {
        // Verify that we don't use all outputs when only some are needed
        let outputs = vec![
            create_output(1_000_000_000_000, "tx1", 0, 100), // 1 XMR
            create_output(1_000_000_000_000, "tx2", 0, 101), // 1 XMR
            create_output(1_000_000_000_000, "tx3", 0, 102), // 1 XMR
            create_output(1_000_000_000_000, "tx4", 0, 103), // 1 XMR
            create_output(1_000_000_000_000, "tx5", 0, 104), // 1 XMR
        ];

        let send_amount = 500_000_000_000; // 0.5 XMR
        let selected = select_outputs(outputs.clone(), send_amount);

        // Should use only 1 output, not all 5
        assert_eq!(
            selected.len(),
            1,
            "Should use only 1 output, not all available outputs"
        );

        // Verify for a larger amount that still doesn't need all
        let send_amount_2 = 1_500_000_000_000; // 1.5 XMR
        let selected_2 = select_outputs(outputs, send_amount_2);

        // Should use minimal outputs, not all 5
        assert!(
            selected_2.len() <= 3,
            "Should use minimal outputs, not all available"
        );
        assert!(
            selected_2.len() >= 2,
            "Should use at least 2 outputs for 1.5 XMR"
        );
    }

    #[test]
    fn test_exact_amount_match() {
        // Test when we have an output that exactly matches (or very close to) the needed amount
        let outputs = vec![
            create_output(5_000_000_000_000, "tx1", 0, 100), // 5 XMR
            create_output(1_035_000_000_000, "tx2", 0, 101), // 1.035 XMR (~1 XMR + fee)
            create_output(500_000_000_000, "tx3", 0, 102),   // 0.5 XMR
        ];

        let send_amount = 1_000_000_000_000; // 1 XMR
        let selected = select_outputs(outputs, send_amount);

        // Should select the output closest to needed amount
        assert_eq!(selected.len(), 1, "Should select exactly 1 output");
        assert_eq!(
            selected[0].amount, 1_035_000_000_000,
            "Should select output close to needed amount + fee"
        );
    }

    #[test]
    fn test_prefers_single_large_over_multiple_small() {
        // Verify we use 1 large output rather than combining many small ones
        let outputs = vec![
            create_output(3_000_000_000_000, "tx_large", 0, 100), // 3 XMR
            create_output(100_000_000_000, "tx1", 0, 101),        // 0.1 XMR
            create_output(100_000_000_000, "tx2", 0, 102),        // 0.1 XMR
            create_output(100_000_000_000, "tx3", 0, 103),        // 0.1 XMR
            create_output(100_000_000_000, "tx4", 0, 104),        // 0.1 XMR
            create_output(100_000_000_000, "tx5", 0, 105),        // 0.1 XMR
        ];

        let send_amount = 400_000_000_000; // 0.4 XMR
        let selected = select_outputs(outputs, send_amount);

        // Even though we have many small outputs, should use the single large one
        assert_eq!(selected.len(), 1, "Should use single large output");
        assert_eq!(
            selected[0].tx_hash, "tx_large",
            "Should select the 3 XMR output"
        );
    }

    #[test]
    fn test_minimize_inputs_and_change() {
        // Send 3 XMR with outputs [0.75, 1, 1.5, 2.5 XMR]
        // Should use 2.5 + 0.75 = 3.25 XMR (2 inputs, locks only ~0.25 XMR as change)
        // NOT 2.5 + 1.0 = 3.5 XMR (2 inputs, locks ~0.5 XMR as change)
        // NOT 2.5 + 1.5 = 4.0 XMR (2 inputs, locks ~1.0 XMR as change)
        // NOT 0.75 + 1 + 1.5 = 3.25 XMR (3 inputs - more inputs is worse)
        let outputs = vec![
            create_output(750_000_000_000, "tx1", 0, 100), // 0.75 XMR
            create_output(1_000_000_000_000, "tx2", 0, 101), // 1 XMR
            create_output(1_500_000_000_000, "tx3", 0, 102), // 1.5 XMR
            create_output(2_500_000_000_000, "tx4", 0, 103), // 2.5 XMR
        ];

        let send_amount = 3_000_000_000_000; // 3 XMR
        let selected = select_outputs(outputs, send_amount);

        // Should select exactly 2 outputs (minimizing inputs)
        assert_eq!(
            selected.len(),
            2,
            "Should select 2 outputs to minimize inputs"
        );

        // Should select 2.5 + 0.75 = 3.25 XMR (minimizes locked change)
        let total: u64 = selected.iter().map(|o| o.amount).sum();
        assert_eq!(
            total, 3_250_000_000_000,
            "Total should be 3.25 XMR (2.5 + 0.75) to minimize locked change"
        );

        // Verify we have the right outputs
        assert!(
            selected.iter().any(|o| o.amount == 2_500_000_000_000),
            "Should include 2.5 XMR"
        );
        assert!(
            selected.iter().any(|o| o.amount == 750_000_000_000),
            "Should include 0.75 XMR"
        );

        let estimated_fee = 20_000_000 + (2 * 15_000_000); // 50M atomic units
        assert!(
            total >= send_amount + estimated_fee,
            "Should have enough to cover 3 XMR + fee"
        );

        // Change locked = 3.25 - 3.0 - 0.05 = ~0.20 XMR (minimized!)
        let change_locked = total - send_amount - estimated_fee;
        assert!(
            change_locked < 250_000_000_000,
            "Should lock < 0.25 XMR as change"
        );
    }

    #[test]
    fn test_edge_case_no_single_output_works() {
        // Edge case: No single output is sufficient, must combine
        // Outputs: [0.5, 0.6, 0.7, 0.8 XMR], send 1.2 XMR
        // Need: 1.2 + 0.05 fee = 1.25 XMR
        // Should use 0.8 + 0.5 = 1.3 XMR (minimizes locked change: ~0.05 XMR)
        // NOT 0.8 + 0.6 = 1.4 XMR (locks ~0.15 XMR)
        // NOT 0.8 + 0.7 = 1.5 XMR (locks ~0.25 XMR)
        let outputs = vec![
            create_output(500_000_000_000, "tx1", 0, 100), // 0.5 XMR
            create_output(600_000_000_000, "tx2", 0, 101), // 0.6 XMR
            create_output(700_000_000_000, "tx3", 0, 102), // 0.7 XMR
            create_output(800_000_000_000, "tx4", 0, 103), // 0.8 XMR
        ];

        let send_amount = 1_200_000_000_000; // 1.2 XMR
        let selected = select_outputs(outputs, send_amount);

        // Should select 2 outputs
        assert_eq!(selected.len(), 2, "Should select 2 outputs");

        // Should select 0.8 + 0.5 to minimize locked change
        let total: u64 = selected.iter().map(|o| o.amount).sum();
        assert_eq!(
            total, 1_300_000_000_000,
            "Total should be 1.3 XMR (0.8 + 0.5)"
        );

        assert!(
            selected.iter().any(|o| o.amount == 800_000_000_000),
            "Should include 0.8 XMR"
        );
        assert!(
            selected.iter().any(|o| o.amount == 500_000_000_000),
            "Should include 0.5 XMR"
        );
    }

    #[test]
    fn test_prefers_fewer_large_over_many_small() {
        // Send 2 XMR with outputs [1.5, 1, 0.4, 0.4, 0.4, 0.4, 0.4]
        // Should use 1.5 + 1 = 2.5 XMR (2 inputs)
        // NOT 0.4 + 0.4 + 0.4 + 0.4 + 0.4 = 2.0 XMR (5 inputs)
        let outputs = vec![
            create_output(1_500_000_000_000, "tx_large1", 0, 100), // 1.5 XMR
            create_output(1_000_000_000_000, "tx_large2", 0, 101), // 1 XMR
            create_output(400_000_000_000, "tx1", 0, 102),         // 0.4 XMR
            create_output(400_000_000_000, "tx2", 0, 103),         // 0.4 XMR
            create_output(400_000_000_000, "tx3", 0, 104),         // 0.4 XMR
            create_output(400_000_000_000, "tx4", 0, 105),         // 0.4 XMR
            create_output(400_000_000_000, "tx5", 0, 106),         // 0.4 XMR
        ];

        let send_amount = 2_000_000_000_000; // 2 XMR
        let selected = select_outputs(outputs, send_amount);

        // Should use only 2 large outputs, not 5+ small ones
        assert_eq!(
            selected.len(),
            2,
            "Should use 2 outputs, not many small ones"
        );
        assert_eq!(
            selected[0].amount, 1_500_000_000_000,
            "First should be 1.5 XMR"
        );
        assert_eq!(
            selected[1].amount, 1_000_000_000_000,
            "Second should be 1 XMR"
        );
    }

    #[test]
    fn test_single_output_preference_over_combination() {
        // Send 1 XMR with outputs [1.05, 0.6, 0.5]
        // Should use single 1.05 XMR output (covers 1 XMR + ~0.035 fee)
        // NOT combine 0.6 + 0.5 = 1.1 XMR
        let outputs = vec![
            create_output(1_050_000_000_000, "tx_single", 0, 100), // 1.05 XMR
            create_output(600_000_000_000, "tx1", 0, 101),         // 0.6 XMR
            create_output(500_000_000_000, "tx2", 0, 102),         // 0.5 XMR
        ];

        let send_amount = 1_000_000_000_000; // 1 XMR
        let selected = select_outputs(outputs, send_amount);

        // Should prefer single output
        assert_eq!(selected.len(), 1, "Should use single output");
        assert_eq!(
            selected[0].amount, 1_050_000_000_000,
            "Should use 1.05 XMR output"
        );
        assert_eq!(selected[0].tx_hash, "tx_single");
    }

    #[test]
    fn test_three_outputs_minimized_to_two() {
        // Send 5 XMR with outputs [3, 2.5, 1, 0.5, 0.3]
        // Should use 3 + 2.5 = 5.5 XMR (2 inputs)
        // NOT 2.5 + 1 + 0.5 + 0.3 + ... (3+ inputs)
        let outputs = vec![
            create_output(3_000_000_000_000, "tx1", 0, 100), // 3 XMR
            create_output(2_500_000_000_000, "tx2", 0, 101), // 2.5 XMR
            create_output(1_000_000_000_000, "tx3", 0, 102), // 1 XMR
            create_output(500_000_000_000, "tx4", 0, 103),   // 0.5 XMR
            create_output(300_000_000_000, "tx5", 0, 104),   // 0.3 XMR
        ];

        let send_amount = 5_000_000_000_000; // 5 XMR
        let selected = select_outputs(outputs, send_amount);

        // Should use exactly 2 outputs (the two largest)
        assert_eq!(selected.len(), 2, "Should use 2 outputs, not more");
        assert_eq!(
            selected[0].amount, 3_000_000_000_000,
            "First should be 3 XMR"
        );
        assert_eq!(
            selected[1].amount, 2_500_000_000_000,
            "Second should be 2.5 XMR"
        );

        let total: u64 = selected.iter().map(|o| o.amount).sum();
        assert_eq!(total, 5_500_000_000_000, "Total should be 5.5 XMR");
    }
}
