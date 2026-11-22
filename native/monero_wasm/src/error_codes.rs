//! Compatibility error metadata for the existing Dart/Flutter signal protocol.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Network {
    Mainnet,
    Testnet,
    Stagenet,
}

impl Network {
    pub(crate) fn parse(value: &str) -> Result<Self, ErrorResponse> {
        match value.to_lowercase().as_str() {
            "mainnet" => Ok(Self::Mainnet),
            "testnet" => Ok(Self::Testnet),
            "stagenet" => Ok(Self::Stagenet),
            _ => Err(ErrorResponse::new(
                ERR_INVALID_NETWORK,
                format!(
                    "Invalid network: '{}'. Expected mainnet, testnet, or stagenet",
                    value
                ),
            )),
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Mainnet => "mainnet",
            Self::Testnet => "testnet",
            Self::Stagenet => "stagenet",
        }
    }
}

impl From<Network> for monero_rust::Network {
    fn from(network: Network) -> Self {
        match network {
            Network::Mainnet => Self::Mainnet,
            Network::Testnet => Self::Testnet,
            Network::Stagenet => Self::Stagenet,
        }
    }
}

pub(crate) fn parse_core_network(value: &str) -> Result<monero_rust::Network, String> {
    Network::parse(value)
        .map(Into::into)
        .map_err(|error| error.message)
}

pub(crate) fn validate_node_url(url: &str) -> Result<(), ErrorResponse> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err(ErrorResponse::new(ERR_INVALID_URL, "Node URL is empty")
            .with_hint("Provide a URL like http://127.0.0.1:18081"));
    }
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return Err(ErrorResponse::new(
            ERR_INVALID_URL,
            format!("Node URL has invalid scheme: '{}'", trimmed),
        )
        .with_hint("URL must start with http:// or https://"));
    }
    Ok(())
}

pub(crate) fn validate_node_url_for_network(
    url: &str,
    network: Network,
    allow_http: bool,
) -> Result<(), ErrorResponse> {
    validate_node_url(url)?;
    let is_http = url.trim().starts_with("http://");
    if is_http && network == Network::Mainnet && !allow_http {
        return Err(ErrorResponse::new(
            ERR_RPC_MAINNET_HTTP_NOT_ALLOWED,
            "Mainnet RPC connections require HTTPS",
        )
        .with_hint(
            "Use an https:// URL, or set allow_insecure_http: true for development testing",
        ));
    }
    if is_http {
        log::warn!(
            "Insecure HTTP connection for {} RPC ({})",
            network.as_str(),
            url.trim()
        );
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ErrorResponse {
    pub(crate) code: u32,
    pub(crate) message: String,
    pub(crate) hint: Option<String>,
    pub(crate) transient: bool,
}

impl ErrorResponse {
    pub(crate) fn new(code: u32, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            hint: None,
            transient: false,
        }
    }

    pub(crate) fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub(crate) fn transient(mut self) -> Self {
        self.transient = true;
        self
    }

    /// Classify legacy string errors for the existing numeric signal protocol.
    pub(crate) fn from_string(message: &str) -> Self {
        let lower = message.to_lowercase();
        // The core reports a seed it cannot import as "Invalid seed phrase: <reason>".
        // The reasons come first: every one of them also matches the general
        // "invalid seed" rule below, whose hint (look for a typo) is wrong for a seed
        // that is well formed but cannot be imported as it is.
        if lower.contains("encrypted polyseed") {
            return Self::new(ERR_SEED_ENCRYPTED_POLYSEED, message).with_hint(
                "This Polyseed is protected with a password. Remove the password in the \
                 wallet that created it, or decrypt the seed with another Polyseed tool, and \
                 import the 16 words that gives. The seed offset passphrase does not decrypt \
                 a Polyseed",
            );
        }
        if lower.contains("polyseed is valid in more than one language") {
            return Self::new(ERR_SEED_AMBIGUOUS_POLYSEED_LANGUAGE, message).with_hint(
                "These 16 words are a valid Polyseed in more than one language, and each \
                 reading is a different wallet, so the language cannot be guessed. Restore \
                 the seed in the wallet that created it, where its language is known, and \
                 import that wallet's keys instead",
            );
        }
        if lower.contains("seed phrase is empty") {
            return Self::new(ERR_EMPTY_FIELD, message)
                .with_hint("Provide a non-empty seed phrase");
        }
        if lower.contains("unknown language") {
            return Self::new(ERR_SEED_UNKNOWN_LANGUAGE, message);
        }
        if lower.contains("invalid checksum") {
            return Self::new(ERR_SEED_INVALID_CHECKSUM, message)
                .with_hint("Double-check the seed phrase for typos");
        }
        if lower.contains("invalid seed length")
            || lower.contains("invalid word count")
            || lower.contains("invalid number of words")
        {
            return Self::new(ERR_SEED_INVALID_LENGTH, message).with_hint(
                "A classic seed is 25 words, a Polyseed is 16 words and a BIP39 seed is 12",
            );
        }
        if lower.contains("invalid seed")
            || lower.contains("failed to parse seed")
            || lower.contains("invalid bip39")
            || lower.contains("failed to parse derived legacy seed")
        {
            return Self::new(ERR_SEED_INVALID, message)
                .with_hint("Double-check the seed phrase for typos");
        }
        if lower.contains("invalid network") {
            return Self::new(ERR_INVALID_NETWORK, message)
                .with_hint("Expected mainnet, testnet, or stagenet");
        }
        // The core refuses to build or relay unless the wallet's ring database is
        // stored. Checked before the RPC and transaction rules below, which the wrapped
        // forms of these messages would otherwise match.
        if lower.contains("failed to persist the ring database") {
            return Self::new(ERR_RING_STORAGE, message)
                .with_hint(
                    "The wallet's rings could not be saved, so nothing was sent. Check that \
                     wallet storage is available and try again",
                )
                .transient();
        }
        // A wallet with nothing stored yet is not an error: it is loaded without a blob
        // and starts empty. These are the loads that named something stored and could
        // not use it, and the hints say which.
        if lower.contains("stored ring database could not be opened") {
            return Self::new(ERR_RING_STORAGE, message).with_hint(
                "Rings are stored for this wallet but did not open with RingStorage.key_hex. \
                 Hand back StoreRingDatabaseUpdate.encrypted_data unchanged, with the key \
                 DeriveEncryptionKeyRequest.for_encrypted_data gives for it and the wallet's \
                 password. Leave encrypted_data out only for a wallet that has never stored \
                 rings",
            );
        }
        if lower.contains("ring storage key")
            || lower.contains("ring storage salt")
            || lower.contains("ring storage needs")
        {
            return Self::new(ERR_RING_STORAGE, message).with_hint(
                "RingStorage needs a wallet_id, and key_hex and salt_hex as \
                 EncryptionKeyDerivedResponse returned them",
            );
        }
        if lower.contains("stored ring database holds") {
            return Self::new(ERR_RING_STORAGE, message).with_hint(
                "The rings stored for this wallet disagree with the rings already held for \
                 it, and neither can be dropped safely. Hand back the blob this wallet's \
                 last StoreRingDatabaseUpdate carried",
            );
        }
        if lower.contains("no ring persister")
            || lower.contains("its ring database was not")
            || lower.contains("ring database not restored")
        {
            return Self::new(ERR_RING_STORAGE, message).with_hint(
                "Load the wallet with its ring storage (RestoreWalletDataRequest.ring_storage) \
                 before sending from it",
            );
        }
        if lower.contains("address") && lower.contains("invalid") {
            return Self::new(ERR_INVALID_ADDRESS, message);
        }
        if lower.contains("different network") {
            return Self::new(ERR_ADDRESS_WRONG_NETWORK, message);
        }
        if lower.contains("connection")
            || lower.contains("fetch failed")
            || lower.contains("failed to get height")
            || lower.contains("failed to create rpc")
        {
            return Self::new(ERR_RPC_CONNECTION, message)
                .with_hint("Check your network connection and node URL")
                .transient();
        }
        if lower.contains("refusing to relay") {
            return Self::new(ERR_TX_NOT_AS_REQUESTED, message).with_hint(
                "The signed transaction is not the one this wallet asked the signer to sign, \
                 so it was not sent. Build the request again and have it signed afresh",
            );
        }
        if lower.contains("no spendable outputs")
            || lower.contains("no selected outputs")
            || lower.contains("no confirmed outputs")
        {
            return Self::new(ERR_NO_OUTPUTS, message);
        }
        if lower.contains("insufficient") {
            return Self::new(ERR_INSUFFICIENT_FUNDS, message);
        }
        if lower.contains("transaction") && (lower.contains("failed") || lower.contains("error")) {
            return Self::new(ERR_TX_BUILD_FAILED, message);
        }
        Self::new(ERR_INTERNAL, message)
    }
}

pub(crate) const ERR_EMPTY_FIELD: u32 = 1000;
pub(crate) const ERR_INVALID_NETWORK: u32 = 1001;
pub(crate) const ERR_INVALID_ADDRESS: u32 = 1002;
pub(crate) const ERR_ADDRESS_WRONG_NETWORK: u32 = 1003;
pub(crate) const ERR_INVALID_URL: u32 = 1004;
pub(crate) const ERR_NO_OUTPUTS: u32 = 1101;
pub(crate) const ERR_INSUFFICIENT_FUNDS: u32 = 1102;
pub(crate) const ERR_ENCRYPTION: u32 = 1103;
pub(crate) const ERR_DECRYPTION: u32 = 1104;
pub(crate) const ERR_RING_STORAGE: u32 = 1105;
pub(crate) const ERR_TX_BUILD_FAILED: u32 = 1200;
pub(crate) const ERR_TX_DOUBLE_SPEND: u32 = 1202;
pub(crate) const ERR_TX_NOT_AS_REQUESTED: u32 = 1203;
pub(crate) const ERR_RPC_CONNECTION: u32 = 2000;
pub(crate) const ERR_RPC_MAINNET_HTTP_NOT_ALLOWED: u32 = 2008;
pub(crate) const ERR_SEED_INVALID_LENGTH: u32 = 3000;
pub(crate) const ERR_SEED_INVALID_CHECKSUM: u32 = 3001;
pub(crate) const ERR_SEED_UNKNOWN_LANGUAGE: u32 = 3002;
pub(crate) const ERR_SEED_INVALID: u32 = 3003;
pub(crate) const ERR_INVALID_KEY: u32 = 3005;
pub(crate) const ERR_SEED_ENCRYPTED_POLYSEED: u32 = 3006;
pub(crate) const ERR_SEED_AMBIGUOUS_POLYSEED_LANGUAGE: u32 = 3007;
pub(crate) const ERR_INTERNAL: u32 = 9000;
pub(crate) const ERR_SERIALIZATION: u32 = 9001;

#[cfg(test)]
mod tests {
    use super::*;

    // The core's Polyseed test vectors. The encrypted one is the plain one encrypted with
    // the password "CakeWallet"; the ambiguous one is valid in English and in Spanish.
    const ENCRYPTED_POLYSEED: &str = "arm dutch crystal reduce elephant mix squeeze garlic slam \
         brand tent seed rubber fame summer sample";
    const PLAIN_POLYSEED: &str = "unaware yard donate shallow slot sing oil oxygen loyal bench \
         near hill surround forum execute lamp";
    const AMBIGUOUS_POLYSEED: &str =
        "util ener vita ante ranc eleg indi tale acti circ sist famo fals eter abus admi";

    #[test]
    fn preserves_mainnet_http_policy_code() {
        let error = validate_node_url_for_network("http://node.example", Network::Mainnet, false)
            .unwrap_err();
        assert_eq!(error.code, ERR_RPC_MAINNET_HTTP_NOT_ALLOWED);
    }

    /// The core's own error for an encrypted Polyseed, through the call an import makes.
    /// The seed is a valid one with the encrypted feature bit set, which is the core's
    /// own test vector for this case.
    #[test]
    fn classifies_an_encrypted_polyseed() {
        let message = monero_rust::validate_seed(ENCRYPTED_POLYSEED)
            .expect_err("an encrypted Polyseed is not imported");
        assert_eq!(
            message,
            "Invalid seed phrase: encrypted Polyseed is not supported; decrypt it with a \
             Polyseed-compatible tool before importing"
        );
        let error = ErrorResponse::from_string(&message);
        assert_eq!(error.code, ERR_SEED_ENCRYPTED_POLYSEED);
        assert!(!error.transient);
        let hint = error.hint.expect("a hint");
        assert!(hint.contains("password"), "{hint}");
        assert!(!hint.contains("typo"), "{hint}");
    }

    /// Sixteen word prefixes that are a valid Polyseed in English and in Spanish, each a
    /// different wallet: the core's test vector, and the error the core gives for it.
    #[test]
    fn classifies_an_ambiguous_polyseed_language() {
        let message = monero_rust::validate_seed(AMBIGUOUS_POLYSEED)
            .expect_err("a Polyseed that names two wallets is not imported");
        assert_eq!(
            message,
            "Invalid seed phrase: Polyseed is valid in more than one language and each gives \
             a different wallet"
        );
        let error = ErrorResponse::from_string(&message);
        assert_eq!(error.code, ERR_SEED_AMBIGUOUS_POLYSEED_LANGUAGE);
        assert!(!error.transient);
        let hint = error.hint.expect("a hint");
        assert!(hint.contains("language"), "{hint}");
        assert!(!hint.contains("typo"), "{hint}");
    }

    /// The same Polyseed errors wrapped by a caller keep their classification.
    #[test]
    fn polyseed_import_errors_keep_their_code_when_wrapped() {
        let wrapped = "Transaction building failed: Invalid seed phrase: encrypted Polyseed \
                       is not supported; decrypt it with a Polyseed-compatible tool before \
                       importing";
        assert_eq!(
            ErrorResponse::from_string(wrapped).code,
            ERR_SEED_ENCRYPTED_POLYSEED
        );
    }

    /// A Polyseed is supported: a good one validates, and a mistyped one is reported as
    /// an invalid seed with the typo hint, not as an unsupported format.
    #[test]
    fn a_polyseed_with_a_typo_is_an_invalid_seed() {
        monero_rust::validate_seed(PLAIN_POLYSEED).expect("a Polyseed is a valid seed");
        let generated =
            monero_rust::generate_seed(monero_rust::SeedFormat::Polyseed).expect("a Polyseed");
        assert_eq!(generated.split_whitespace().count(), 16);
        monero_rust::validate_seed(&generated).expect("a generated Polyseed is valid");

        let mistyped = PLAIN_POLYSEED.replacen("unaware yard", "yard unaware", 1);
        assert_ne!(mistyped, PLAIN_POLYSEED);
        let message = monero_rust::validate_seed(&mistyped)
            .expect_err("a Polyseed with two words exchanged fails its checksum");
        let error = ErrorResponse::from_string(&message);
        assert_eq!(error.code, ERR_SEED_INVALID, "{message}");
        assert_eq!(
            error.hint.as_deref(),
            Some("Double-check the seed phrase for typos")
        );
    }

    /// The reasons the core gives for a classic seed, which the general rule used to
    /// swallow once they arrived as "Invalid seed phrase: <reason>".
    #[test]
    fn classifies_the_reason_a_seed_is_invalid() {
        for (message, code) in [
            (
                "Invalid seed phrase: invalid number of words in seed",
                ERR_SEED_INVALID_LENGTH,
            ),
            (
                "Invalid seed phrase: unknown language",
                ERR_SEED_UNKNOWN_LANGUAGE,
            ),
            (
                "Invalid seed phrase: invalid checksum",
                ERR_SEED_INVALID_CHECKSUM,
            ),
            ("Invalid seed phrase: invalid seed", ERR_SEED_INVALID),
        ] {
            assert_eq!(ErrorResponse::from_string(message).code, code, "{message}");
        }
        let seventeen_words = "abandon ".repeat(17);
        let message =
            monero_rust::validate_seed(&seventeen_words).expect_err("17 words are no seed");
        assert_eq!(
            ErrorResponse::from_string(&message).code,
            ERR_SEED_INVALID_LENGTH,
            "{message}"
        );
    }

    /// The texts are the core's. A send that was refused because the rings could not be
    /// saved is worth retrying; one refused because the wallet was loaded without ring
    /// storage is not, until it is loaded with it.
    #[test]
    fn classifies_ring_storage_errors() {
        let failed_write = ErrorResponse::from_string(
            "Transaction building failed: Failed to persist the ring database: No answer that \
             the ring database was stored within 30 seconds",
        );
        assert_eq!(failed_write.code, ERR_RING_STORAGE);
        assert!(failed_write.transient);

        for message in [
            "Broadcast failed: The ring database has changes and no ring persister to store \
             them; call WalletState::set_ring_persister first",
            "Transaction building failed: This wallet state was loaded from storage but its \
             ring database was not: call restore_ring_database first",
        ] {
            let error = ErrorResponse::from_string(message);
            assert_eq!(error.code, ERR_RING_STORAGE, "{message}");
            assert!(!error.transient, "{message}");
            assert!(
                error
                    .hint
                    .as_deref()
                    .is_some_and(|hint| hint.contains("ring_storage")),
                "{message}"
            );
        }
    }

    /// A load that named stored rings and could not use them says what was wrong with
    /// what it was given: the blob, the key, or the two together.
    #[test]
    fn classifies_why_stored_rings_were_not_loaded() {
        let unopened = ErrorResponse::from_string(
            "Ring database not restored: The stored ring database could not be opened with \
             the key given: it was sealed under another key, or it is damaged",
        );
        assert_eq!(unopened.code, ERR_RING_STORAGE);
        assert!(!unopened.transient);
        let hint = unopened.hint.expect("a hint");
        assert!(hint.contains("for_encrypted_data"), "{hint}");
        assert!(hint.contains("never stored"), "{hint}");

        let bad_key = ErrorResponse::from_string(
            "Ring database not restored: Ring storage key must be 32 bytes hex-encoded",
        );
        assert_eq!(bad_key.code, ERR_RING_STORAGE);
        assert!(bad_key.hint.expect("a hint").contains("key_hex"));

        let conflict = ErrorResponse::from_string(
            "Ring database not restored: Stored ring database holds a different ring for key \
             image ab",
        );
        assert_eq!(conflict.code, ERR_RING_STORAGE);
        assert!(conflict.hint.expect("a hint").contains("disagree"));

        let not_stored = ErrorResponse::from_string(
            "Ring database not restored: Failed to persist the ring database: quota exceeded",
        );
        assert_eq!(not_stored.code, ERR_RING_STORAGE);
        assert!(not_stored.transient, "storing again is worth another try");
    }

    /// A signed transaction that is not what was asked for is refused for good, however
    /// the reason reads: no retry sends it.
    #[test]
    fn classifies_a_refused_relay() {
        for message in [
            "Broadcast failed: Refusing to relay: signed transaction does not pay the \
             requested destinations",
            "Broadcast failed: Refusing to relay: the signer returned 2 transactions for one \
             unsigned transaction",
        ] {
            let error = ErrorResponse::from_string(message);
            assert_eq!(error.code, ERR_TX_NOT_AS_REQUESTED, "{message}");
            assert!(!error.transient);
            assert!(error.hint.is_some());
        }
    }

    #[test]
    fn classifies_connection_errors_as_transient() {
        let error = ErrorResponse::from_string("connection refused");
        assert_eq!(error.code, ERR_RPC_CONNECTION);
        assert!(error.transient);
    }
}
