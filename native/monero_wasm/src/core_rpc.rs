#[cfg(target_arch = "wasm32")]
use monero_rust::monero_rpc::Rpc;

pub(crate) async fn get_daemon_height(node_url: &str) -> Result<u64, String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        monero_rust::get_daemon_height(node_url).await
    }

    #[cfg(target_arch = "wasm32")]
    {
        crate::error_codes::validate_node_url(node_url).map_err(|e| e.message)?;
        let rpc = Rpc::new_with_connection(crate::rpc_adapter::WasmRpcAdapter::new(
            node_url.to_string(),
        ));
        monero_rust::daemon_height(&rpc).await
    }
}

pub(crate) async fn is_key_image_spent(
    node_url: &str,
    key_images: &[String],
) -> Result<Vec<u32>, String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        monero_rust::is_key_image_spent(node_url, key_images).await
    }

    #[cfg(target_arch = "wasm32")]
    {
        crate::error_codes::validate_node_url(node_url).map_err(|e| e.message)?;
        let rpc = Rpc::new_with_connection(crate::rpc_adapter::WasmRpcAdapter::new(
            node_url.to_string(),
        ));
        monero_rust::key_image_spent_status(&rpc, key_images).await
    }
}

pub(crate) async fn fetch_blocks_batch_with_url(
    node_url: &str,
    start_height: u64,
    prune: bool,
) -> Result<monero_rust::FetchedBlocks, String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        monero_rust::fetch_blocks_batch_with_url(node_url, start_height, prune).await
    }

    #[cfg(target_arch = "wasm32")]
    {
        crate::error_codes::validate_node_url(node_url).map_err(|e| e.message)?;
        let rpc = Rpc::new_with_connection(crate::rpc_adapter::WasmRpcAdapter::new(
            node_url.to_string(),
        ));
        monero_rust::fetch_blocks_batch(&rpc, start_height, prune).await
    }
}

pub(crate) async fn fetch_blocks_batch_with_history_url(
    node_url: &str,
    start_height: u64,
    known_hashes: &[(u64, monero_rust::BlockId)],
    prune: bool,
) -> Result<(monero_rust::FetchedBlocks, u64), String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        monero_rust::fetch_blocks_batch_with_history_url(
            node_url,
            start_height,
            known_hashes,
            prune,
        )
        .await
    }

    #[cfg(target_arch = "wasm32")]
    {
        crate::error_codes::validate_node_url(node_url).map_err(|e| e.message)?;
        let rpc = Rpc::new_with_connection(crate::rpc_adapter::WasmRpcAdapter::new(
            node_url.to_string(),
        ));
        monero_rust::fetch_blocks_batch_with_history(&rpc, start_height, known_hashes, prune).await
    }
}

pub(crate) async fn scan_block_for_outputs_with_url_and_lookahead(
    node_url: &str,
    block_height: u64,
    mnemonic: &str,
    network: &str,
    lookahead: monero_rust::Lookahead,
    passphrase: &str,
) -> Result<monero_rust::BlockScanResult, String> {
    let network = crate::error_codes::parse_core_network(network)?;
    #[cfg(not(target_arch = "wasm32"))]
    {
        monero_rust::scan_block_for_outputs_with_url_and_lookahead(
            node_url,
            block_height,
            mnemonic,
            network,
            lookahead,
            passphrase,
        )
        .await
    }

    #[cfg(target_arch = "wasm32")]
    {
        crate::error_codes::validate_node_url(node_url).map_err(|e| e.message)?;
        let rpc = Rpc::new_with_connection(crate::rpc_adapter::WasmRpcAdapter::new(
            node_url.to_string(),
        ));
        monero_rust::scanner::scan_block_for_outputs_with_lookahead(
            &rpc,
            block_height,
            mnemonic,
            network,
            lookahead,
            passphrase,
        )
        .await
    }
}

pub(crate) async fn scan_block_multi_wallet_with_url(
    node_url: &str,
    block_height: u64,
    wallets: Vec<monero_rust::WalletScanConfig>,
) -> Result<monero_rust::MultiWalletScanResult, String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        monero_rust::scan_block_multi_wallet_with_url(node_url, block_height, wallets).await
    }

    #[cfg(target_arch = "wasm32")]
    {
        crate::error_codes::validate_node_url(node_url).map_err(|e| e.message)?;
        let rpc = Rpc::new_with_connection(crate::rpc_adapter::WasmRpcAdapter::new(
            node_url.to_string(),
        ));
        monero_rust::scan_block_multi_wallet_wasm(&rpc, block_height, wallets).await
    }
}

pub(crate) async fn scan_mempool_for_outputs_with_account_lookahead(
    node_url: &str,
    mnemonic: &str,
    network: &str,
    account_lookahead: u32,
    subaddress_lookahead: u32,
    accounts_to_scan: Option<&[u32]>,
    passphrase: &str,
) -> Result<monero_rust::MempoolScanResult, String> {
    let network = crate::error_codes::parse_core_network(network)?;
    #[cfg(not(target_arch = "wasm32"))]
    {
        monero_rust::scan_mempool_for_outputs_with_account_lookahead(
            node_url,
            mnemonic,
            network,
            account_lookahead,
            subaddress_lookahead,
            accounts_to_scan,
            passphrase,
        )
        .await
    }

    #[cfg(target_arch = "wasm32")]
    {
        crate::error_codes::validate_node_url(node_url).map_err(|e| e.message)?;
        let rpc = Rpc::new_with_connection(crate::rpc_adapter::WasmRpcAdapter::new(
            node_url.to_string(),
        ));
        let lookahead = monero_rust::Lookahead {
            account: account_lookahead,
            subaddress: if subaddress_lookahead > 0 {
                subaddress_lookahead
            } else {
                monero_rust::DEFAULT_LOOKAHEAD.subaddress
            },
        };
        monero_rust::scan_mempool(
            &rpc,
            mnemonic,
            network,
            lookahead,
            accounts_to_scan,
            passphrase,
        )
        .await
    }
}

/// A connection to the node at `node_url`, for the calls of one send.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) type NodeRpc = monero_rust::monero_rpc::Rpc<monero_rust::monero_rpc::HttpRpc>;
#[cfg(target_arch = "wasm32")]
pub(crate) type NodeRpc = Rpc<crate::rpc_adapter::WasmRpcAdapter>;

pub(crate) fn node_rpc(node_url: &str) -> Result<NodeRpc, String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        monero_rust::validation::validate_node_url(node_url).map_err(|e| e.to_string())?;
        monero_rust::monero_rpc::HttpRpc::new(node_url.to_string())
            .map_err(|e| format!("Failed to create RPC client: {:?}", e))
    }

    #[cfg(target_arch = "wasm32")]
    {
        crate::error_codes::validate_node_url(node_url).map_err(|e| e.message)?;
        Ok(Rpc::new_with_connection(
            crate::rpc_adapter::WasmRpcAdapter::new(node_url.to_string()),
        ))
    }
}

/// The fee policy of a send from `wallet_state`: wallet2's automatic priority, judged
/// at the wallet's own chain height.
pub(crate) fn fee_policy(
    wallet_state: &monero_rust::WalletState,
    max_fee_per_weight: Option<u64>,
) -> monero_rust::native::FeePolicy {
    monero_rust::native::FeePolicy {
        priority: monero_rust::monero_rpc::FeePriority::Automatic,
        wallet_height: Some(wallet_state.chain_height()),
        max_fee_per_weight: max_fee_per_weight
            .unwrap_or(monero_rust::monero_rpc::DEFAULT_MAX_FEE_PER_BYTE),
    }
}

/// The account a send spends from. Every input of a transaction comes from one account,
/// and change returns to it.
///
/// `requested` wins when given, and the outputs named in `selected` must then all be in
/// it. Without it, a selection decides (it must not span accounts), and without either
/// it is account 0.
pub(crate) fn source_account(
    wallet_state: &monero_rust::WalletState,
    selected: Option<&[String]>,
    requested: Option<u32>,
) -> Result<u32, String> {
    let mut selected_accounts: Vec<u32> = wallet_state
        .outputs()
        .iter()
        .filter(|output| selected.is_some_and(|keys| keys.contains(&output.output_key())))
        .map(|output| output.subaddress_index.map_or(0, |(account, _)| account))
        .collect();
    selected_accounts.sort_unstable();
    selected_accounts.dedup();
    match (requested, selected_accounts.as_slice()) {
        (Some(account), accounts) if accounts.iter().any(|other| *other != account) => {
            Err(format!(
                "Cannot combine outputs from different accounts: a selected output is not in \
                 account {account}"
            ))
        }
        (Some(account), _) => Ok(account),
        (None, []) => Ok(0),
        (None, [account]) => Ok(*account),
        (None, _) => Err(
            "Cannot combine outputs from different accounts: the selected outputs span more \
             than one"
                .to_string(),
        ),
    }
}

/// Whether a recipient is an integrated address, which costs a payment ID in the
/// transaction's extra and so in its fee.
fn pays_integrated(network: &str, recipients: &[(String, u64)]) -> bool {
    let Ok(network) = crate::error_codes::parse_core_network(network) else {
        return false;
    };
    recipients.iter().any(|(address, _)| {
        monero_rust::MoneroAddress::from_str(network, address)
            .is_ok_and(|address| address.payment_id().is_some())
    })
}

/// Choose the inputs of a send as wallet2 does, at the fee tier the build will use.
///
/// Outputs unlock by the wallet's own chain height, never by a height the node claims,
/// and pending spends are left out. With `selected`, exactly those outputs are spent.
pub(crate) async fn prepare_send(
    rpc: &NodeRpc,
    wallet_state: &monero_rust::WalletState,
    network: &str,
    recipients: &[(String, u64)],
    selected: Option<&[String]>,
    source_account: u32,
    max_fee_per_weight: Option<u64>,
) -> Result<monero_rust::PreparedInputs, String> {
    let total = recipients
        .iter()
        .try_fold(0u64, |sum, (_, amount)| sum.checked_add(*amount))
        .ok_or_else(|| "requested amounts overflow".to_string())?;
    monero_rust::prepare_send_inputs_with_rpc(
        &rpc.for_wallet(wallet_state),
        wallet_state.outputs(),
        wallet_state.chain_height(),
        total,
        recipients.len(),
        pays_integrated(network, recipients),
        selected,
        Some(&wallet_state.pending_key_images()),
        source_account,
        fee_policy(wallet_state, max_fee_per_weight),
    )
    .await
}

/// Choose the inputs of a sweep: exactly the `selected` outputs, or else every unlocked
/// output of `source_account` worth its fee, in the subaddresses named or in all of
/// them. A sweep of several subaddresses links them on chain.
pub(crate) async fn prepare_sweep(
    rpc: &NodeRpc,
    wallet_state: &monero_rust::WalletState,
    selected: Option<&[String]>,
    subaddresses: Option<&[u32]>,
    source_account: u32,
) -> Result<monero_rust::PreparedInputs, String> {
    let rpc = rpc.for_wallet(wallet_state);
    let pending = wallet_state.pending_key_images();
    let policy = fee_policy(wallet_state, None);
    match selected {
        Some(keys) => {
            monero_rust::prepare_sweep_inputs_with_rpc(
                &rpc,
                wallet_state.outputs(),
                wallet_state.chain_height(),
                Some(keys),
                Some(&pending),
                source_account,
                policy,
            )
            .await
        }
        None => {
            monero_rust::prepare_sweep_inputs_from_subaddresses_with_rpc(
                &rpc,
                wallet_state.outputs(),
                wallet_state.chain_height(),
                match subaddresses {
                    Some(indexes) => monero_rust::SweepSubaddresses::Only(indexes),
                    None => monero_rust::SweepSubaddresses::All,
                },
                Some(&pending),
                source_account,
                policy,
            )
            .await
        }
    }
}

/// Build and sign a send from prepared inputs. `add_inputs` lets the core add the
/// inputs the preparer kept in reserve if the first choice cannot pay its real fee; a
/// send of outputs the caller chose, or one whose amounts were fitted to those inputs,
/// spends exactly them.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn create_transaction(
    rpc: &NodeRpc,
    seed_phrase: &str,
    network: &str,
    prepared: &monero_rust::PreparedInputs,
    recipients: &[(String, u64)],
    passphrase: &str,
    add_inputs: bool,
    wallet_state: &mut monero_rust::WalletState,
) -> Result<monero_rust::native::TransactionResult, String> {
    let policy = prepared
        .fee_policy
        .unwrap_or_else(|| fee_policy(wallet_state, None));
    if add_inputs {
        monero_rust::native::create_transaction_from_prepared_inputs(
            rpc,
            seed_phrase,
            network,
            prepared,
            recipients,
            passphrase,
            policy,
            &monero_rust::native::DecoyPolicy::default(),
            wallet_state,
        )
        .await
    } else {
        monero_rust::native::create_transaction_with_rpc_and_policy(
            rpc,
            seed_phrase,
            network,
            prepared.stored_outputs.clone(),
            recipients,
            passphrase,
            policy,
            wallet_state,
        )
        .await
    }
}

/// Build and sign a sweep of the prepared inputs to one address.
pub(crate) async fn sweep_all(
    rpc: &NodeRpc,
    seed_phrase: &str,
    network: &str,
    prepared: &monero_rust::PreparedInputs,
    destination_address: &str,
    passphrase: &str,
    wallet_state: &mut monero_rust::WalletState,
) -> Result<monero_rust::native::TransactionResult, String> {
    let policy = prepared
        .fee_policy
        .unwrap_or_else(|| fee_policy(wallet_state, None));
    monero_rust::native::sweep_all_with_rpc_and_policy(
        rpc,
        seed_phrase,
        network,
        prepared.stored_outputs.clone(),
        destination_address,
        passphrase,
        policy,
        wallet_state,
    )
    .await
}

/// Relay signed transaction bytes. The core first records the rings the transaction
/// carries in `wallet_state` and stores them through its ring persister, and relays only
/// once that has succeeded; a ring that differs from the one recorded for a key image is
/// refused.
pub(crate) async fn broadcast_transaction(
    node_url: &str,
    tx_blob_hex: &str,
    wallet_state: &mut monero_rust::WalletState,
    do_not_relay: bool,
) -> Result<(), String> {
    let rpc = node_rpc(node_url)?;
    monero_rust::native::broadcast_raw_transaction_with_rpc(
        &rpc,
        tx_blob_hex,
        wallet_state,
        do_not_relay,
    )
    .await
}

/// Relay an offline signer's answer to `unsigned_tx_hex`. The core checks the signed
/// transaction against that request first, with the wallet's view key and public spend
/// key, and refuses anything that is not what was asked for; then it relays as
/// `broadcast_transaction` does.
pub(crate) async fn broadcast_offline_signed_transaction(
    node_url: &str,
    unsigned_tx_hex: &str,
    signed: &monero_rust::native::OfflineSignResult,
    view_key_hex: &str,
    pub_spend_key_hex: &str,
    wallet_state: &mut monero_rust::WalletState,
    do_not_relay: bool,
) -> Result<(), String> {
    let rpc = node_rpc(node_url)?;
    // Only the request's bytes matter to the check; the rest of the build result is
    // what the builder told this wallet at the time.
    let request = monero_rust::native::UnsignedTransactionResult {
        unsigned_tx_hex: unsigned_tx_hex.to_string(),
        fee: signed.fee,
        recipients: Vec::new(),
        input_rings: Vec::new(),
    };
    monero_rust::native::broadcast_offline_signed_transaction_with_rpc(
        &rpc,
        &request,
        signed,
        view_key_hex,
        pub_spend_key_hex,
        wallet_state,
        do_not_relay,
    )
    .await
}

/// Build an unsigned send from prepared inputs, for an offline signer. As for
/// `create_transaction`, `add_inputs` lets the core add the inputs kept in reserve.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn create_unsigned_transaction(
    rpc: &NodeRpc,
    view_key_hex: &str,
    pub_spend_key_hex: &str,
    network: &str,
    prepared: &monero_rust::PreparedInputs,
    recipients: &[(String, u64)],
    max_fee_per_weight: Option<u64>,
    add_inputs: bool,
    wallet_state: &mut monero_rust::WalletState,
) -> Result<monero_rust::native::UnsignedTransactionResult, String> {
    let policy = prepared
        .fee_policy
        .unwrap_or_else(|| fee_policy(wallet_state, max_fee_per_weight));
    if add_inputs {
        monero_rust::native::create_unsigned_transaction_from_prepared_inputs(
            rpc,
            view_key_hex,
            pub_spend_key_hex,
            network,
            prepared,
            recipients,
            policy,
            &monero_rust::native::DecoyPolicy::default(),
            wallet_state,
        )
        .await
    } else {
        monero_rust::native::create_unsigned_transaction_with_rpc_and_policy(
            rpc,
            view_key_hex,
            pub_spend_key_hex,
            network,
            prepared.stored_outputs.clone(),
            recipients,
            policy,
            wallet_state,
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(tx_hash: &str, account: u32) -> monero_rust::WalletOutput {
        monero_rust::WalletOutput {
            tx_hash: tx_hash.to_string(),
            output_index: 0,
            amount: 1,
            key: format!("key_{tx_hash}"),
            key_offset: String::new(),
            commitment_mask: String::new(),
            subaddress_index: (account > 0).then_some((account, 0)),
            payment_id: None,
            received_output_bytes: String::new(),
            global_index: None,
            ring: None,
            block_height: 10,
            spent: false,
            spent_height: None,
            key_image: format!("ki_{tx_hash}"),
            is_coinbase: false,
            frozen: false,
            export_height: None,
        }
    }

    fn state() -> monero_rust::WalletState {
        let mut state = monero_rust::WalletState::new();
        state.add_outputs(vec![output("a", 0), output("b", 1), output("c", 1)]);
        state
    }

    fn keys(hashes: &[&str]) -> Vec<String> {
        hashes.iter().map(|hash| format!("{hash}:0")).collect()
    }

    #[test]
    fn with_nothing_said_a_send_is_from_account_zero() {
        assert_eq!(source_account(&state(), None, None), Ok(0));
    }

    #[test]
    fn a_selection_decides_the_account() {
        assert_eq!(
            source_account(&state(), Some(&keys(&["b", "c"])), None),
            Ok(1)
        );
        assert_eq!(source_account(&state(), Some(&keys(&["a"])), None), Ok(0));
    }

    /// The core drops selected outputs that are not in the source account without a
    /// word, so a selection across accounts would spend less than was chosen.
    #[test]
    fn a_selection_across_accounts_is_refused() {
        let error = source_account(&state(), Some(&keys(&["a", "b"])), None)
            .expect_err("two accounts cannot fund one transaction");
        assert!(error.contains("different accounts"), "{error}");

        let error = source_account(&state(), Some(&keys(&["b"])), Some(0))
            .expect_err("the selection is not in the account asked for");
        assert!(error.contains("different accounts"), "{error}");
    }

    #[test]
    fn the_account_asked_for_wins() {
        assert_eq!(source_account(&state(), None, Some(1)), Ok(1));
        assert_eq!(
            source_account(&state(), Some(&keys(&["c"])), Some(1)),
            Ok(1)
        );
    }

    #[test]
    fn the_fee_policy_is_judged_at_the_wallets_own_height() {
        let mut state = state();
        state.current_height = 99;
        state.daemon_height = 5_000;
        let policy = fee_policy(&state, None);
        assert_eq!(policy.wallet_height, Some(100));
        assert_eq!(
            policy.max_fee_per_weight,
            monero_rust::monero_rpc::DEFAULT_MAX_FEE_PER_BYTE
        );
        assert_eq!(fee_policy(&state, Some(7)).max_fee_per_weight, 7);
    }

    #[test]
    fn an_integrated_recipient_is_noticed() {
        // The integrated and the standard address of Monero's test vectors.
        let standard = "4AdUndXHHZ6cfufTMvppY6JwXNouMBzSkbLYfpAV5Usx3skxNgYeYTRj5UzqtReoS44qo9mtmXCqY45DJ852K5Jv2684Rge";
        let integrated = "4LL9oSLmtpccfufTMvppY6JwXNouMBzSkbLYfpAV5Usx3skxNgYeYTRj5UzqtReoS44qo9mtmXCqY45DJ852K5Jv2bYXZKKQePHES9khPK";
        assert!(!pays_integrated("mainnet", &[(standard.to_string(), 1)]));
        assert!(pays_integrated(
            "mainnet",
            &[(standard.to_string(), 1), (integrated.to_string(), 1)]
        ));
    }
}
