use crate::ffi_web::SendToDart;
// The *Request types this actor listens for are never named here: each
// get_<signal>_receiver() returns an already-typed receiver, so they come in inferred.
use crate::error_codes::{ERR_DECRYPTION, ERR_ENCRYPTION, ERR_INVALID_KEY, ErrorResponse};
use crate::signals::{
    EncryptionKeyDerivedResponse, WalletDataLoadedResponse, WalletDataSavedResponse,
};
use async_trait::async_trait;
use messages::prelude::{Actor, Address, Context, Notifiable};
use monero_rust::encryption;

pub struct StorageActor {}

impl Actor for StorageActor {}

impl StorageActor {
    pub fn new(self_addr: Address<Self>) -> Self {
        tokio_with_wasm::alias::spawn(Self::listen_to_save_requests(self_addr.clone()));
        tokio_with_wasm::alias::spawn(Self::listen_to_load_requests(self_addr.clone()));
        tokio_with_wasm::alias::spawn(Self::listen_to_derive_key_requests(self_addr.clone()));
        tokio_with_wasm::alias::spawn(Self::listen_to_save_with_key_requests(self_addr));
        tokio_with_wasm::alias::spawn(Self::listen_to_ring_database_stored());
        StorageActor {}
    }

    /// Dart's answers to `StoreRingDatabaseUpdate`. They go straight to the write that is
    /// waiting, not through an actor: the wallet state is locked by the build or relay
    /// that asked for the write, and it is this answer that lets it go on.
    async fn listen_to_ring_database_stored() {
        let mut receiver = crate::ffi_web::get_ring_database_stored_request_receiver();
        while let Some(answer) = receiver.recv().await {
            let outcome = if answer.success {
                Ok(())
            } else {
                Err(answer
                    .error
                    .unwrap_or_else(|| "the ring database was not stored".to_string()))
            };
            if !crate::ring_storage::confirm_stored(&answer.request_id, outcome) {
                log::warn!(
                    "Ring database store answer {} matches no write that is waiting",
                    answer.request_id
                );
            }
        }
    }

    async fn listen_to_save_requests(mut self_addr: Address<Self>) {
        let mut receiver = crate::ffi_web::get_save_wallet_data_request_receiver();
        while let Some(dart_msg) = receiver.recv().await {
            let request = dart_msg;
            let _ = self_addr
                .notify(SaveWalletData {
                    request_id: request.request_id,
                    password: request.password,
                    wallet_data_json: request.wallet_data_json,
                })
                .await;
        }
    }

    async fn listen_to_load_requests(mut self_addr: Address<Self>) {
        let mut receiver = crate::ffi_web::get_load_wallet_data_request_receiver();
        while let Some(dart_msg) = receiver.recv().await {
            let request = dart_msg;
            let _ = self_addr
                .notify(LoadWalletData {
                    request_id: request.request_id,
                    password: request.password,
                    encrypted_data: request.encrypted_data,
                })
                .await;
        }
    }

    async fn listen_to_derive_key_requests(mut self_addr: Address<Self>) {
        let mut receiver = crate::ffi_web::get_derive_encryption_key_request_receiver();
        while let Some(dart_msg) = receiver.recv().await {
            let _ = self_addr
                .notify(DeriveKey {
                    request_id: dart_msg.request_id,
                    password: dart_msg.password,
                    for_encrypted_data: dart_msg.for_encrypted_data,
                })
                .await;
        }
    }

    async fn listen_to_save_with_key_requests(mut self_addr: Address<Self>) {
        let mut receiver = crate::ffi_web::get_save_with_derived_key_request_receiver();
        while let Some(dart_msg) = receiver.recv().await {
            let request = dart_msg;
            let _ = self_addr
                .notify(SaveWithKey {
                    request_id: request.request_id,
                    key_hex: request.key_hex,
                    salt_hex: request.salt_hex,
                    wallet_data_json: request.wallet_data_json,
                })
                .await;
        }
    }
}

#[derive(Debug, Clone)]
pub struct SaveWalletData {
    pub request_id: String,
    pub password: String,
    pub wallet_data_json: String,
}

#[derive(Debug, Clone)]
pub struct LoadWalletData {
    pub request_id: String,
    pub password: String,
    pub encrypted_data: String,
}

#[async_trait]
impl Notifiable<SaveWalletData> for StorageActor {
    async fn notify(&mut self, msg: SaveWalletData, _ctx: &Context<Self>) {
        log::info!("Encrypting wallet data...");

        // Encrypt the wallet data
        match encryption::encrypt(msg.wallet_data_json.as_bytes(), &msg.password) {
            Ok(encrypted_bytes) => {
                // Encode as base64 for storage
                let encrypted_base64 = base64::Engine::encode(
                    &base64::engine::general_purpose::STANDARD,
                    &encrypted_bytes,
                );

                log::info!(
                    "Wallet data encrypted successfully ({} bytes)",
                    encrypted_bytes.len()
                );

                WalletDataSavedResponse {
                    request_id: msg.request_id.clone(),
                    success: true,
                    error: None,
                    error_code: None,
                    error_hint: None,
                    error_transient: None,
                    encrypted_data: Some(encrypted_base64),
                }
                .send_signal_to_dart();
            }
            Err(e) => {
                log::error!("Encryption failed: {}", e);

                let err = ErrorResponse::new(ERR_ENCRYPTION, format!("Encryption failed: {}", e));
                WalletDataSavedResponse {
                    request_id: msg.request_id.clone(),
                    success: false,
                    error: Some(err.message.clone()),
                    error_code: Some(err.code),
                    error_hint: err.hint,
                    error_transient: Some(err.transient),
                    encrypted_data: None,
                }
                .send_signal_to_dart();
            }
        }
    }
}

#[async_trait]
impl Notifiable<LoadWalletData> for StorageActor {
    async fn notify(&mut self, msg: LoadWalletData, _ctx: &Context<Self>) {
        log::info!("Decrypting wallet data...");

        // Decode base64
        let encrypted_bytes = match base64::Engine::decode(
            &base64::engine::general_purpose::STANDARD,
            &msg.encrypted_data,
        ) {
            Ok(bytes) => bytes,
            Err(e) => {
                log::error!("Base64 decode failed: {}", e);

                let err =
                    ErrorResponse::new(ERR_DECRYPTION, format!("Invalid encrypted data: {}", e))
                        .with_hint("The stored data may be corrupted");
                WalletDataLoadedResponse {
                    request_id: msg.request_id.clone(),
                    success: false,
                    error: Some(err.message.clone()),
                    error_code: Some(err.code),
                    error_hint: err.hint,
                    error_transient: Some(err.transient),
                    wallet_data_json: None,
                }
                .send_signal_to_dart();
                return;
            }
        };

        // Decrypt the wallet data
        match encryption::decrypt(&encrypted_bytes, &msg.password) {
            Ok(decrypted_bytes) => match String::from_utf8(decrypted_bytes) {
                Ok(wallet_data_json) => {
                    log::info!("Wallet data decrypted successfully");

                    WalletDataLoadedResponse {
                        request_id: msg.request_id.clone(),
                        success: true,
                        error: None,
                        error_code: None,
                        error_hint: None,
                        error_transient: None,
                        wallet_data_json: Some(wallet_data_json),
                    }
                    .send_signal_to_dart();
                }
                Err(e) => {
                    log::error!("UTF-8 decode failed: {}", e);

                    let err = ErrorResponse::new(
                        ERR_DECRYPTION,
                        format!("Invalid decrypted data: {}", e),
                    )
                    .with_hint("Wrong password or corrupted data");
                    WalletDataLoadedResponse {
                        request_id: msg.request_id.clone(),
                        success: false,
                        error: Some(err.message.clone()),
                        error_code: Some(err.code),
                        error_hint: err.hint,
                        error_transient: Some(err.transient),
                        wallet_data_json: None,
                    }
                    .send_signal_to_dart();
                }
            },
            Err(e) => {
                log::error!("Decryption failed: {}", e);

                let err = ErrorResponse::new(ERR_DECRYPTION, format!("Decryption failed: {}", e))
                    .with_hint("Check that the password is correct");
                WalletDataLoadedResponse {
                    request_id: msg.request_id.clone(),
                    success: false,
                    error: Some(err.message.clone()),
                    error_code: Some(err.code),
                    error_hint: err.hint,
                    error_transient: Some(err.transient),
                    wallet_data_json: None,
                }
                .send_signal_to_dart();
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct DeriveKey {
    pub request_id: String,
    pub password: String,
    /// A stored blob to derive the key for, in place of a key with a new salt.
    pub for_encrypted_data: Option<String>,
}

/// The key `password` gives: with a new salt, or, for a stored blob, with that blob's
/// salt and only if the key opens it.
///
/// A blob carries the salt its key was derived with, so the same password gives its key
/// again in a later session. Deriving it here, and checking it against the blob, is what
/// lets Dart hand the wallet actor a key that opens the stored ring database without
/// ever opening it itself.
pub(crate) fn derive_key_for(
    password: &str,
    for_encrypted_data: Option<&str>,
) -> Result<(zeroize::Zeroizing<[u8; 32]>, [u8; 16]), ErrorResponse> {
    let Some(encrypted_data) = for_encrypted_data else {
        return encryption::derive_key_fresh(password).map_err(|e| {
            ErrorResponse::new(ERR_ENCRYPTION, format!("Key derivation failed: {}", e))
        });
    };
    let not_ours = || {
        ErrorResponse::new(
            ERR_DECRYPTION,
            "Invalid encrypted data: no key can be derived for it",
        )
        .with_hint("The stored data may be corrupted")
    };
    let sealed = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, encrypted_data)
        .map_err(|_| not_ours())?;
    let salt: [u8; 16] = sealed
        .get(..16)
        .and_then(|salt| salt.try_into().ok())
        .ok_or_else(not_ours)?;
    let key = encryption::derive_key(password, &salt)
        .map_err(|e| ErrorResponse::new(ERR_ENCRYPTION, format!("Key derivation failed: {}", e)))?;
    match encryption::decrypt_with_key(&sealed, &key, &salt) {
        // Only that it opens matters here; what it holds is not looked at or kept.
        Ok(plaintext) => drop(zeroize::Zeroizing::new(plaintext)),
        Err(encryption::EncryptionError::InvalidData) => return Err(not_ours()),
        Err(e) => {
            return Err(ErrorResponse::new(
                ERR_DECRYPTION,
                format!("The stored data does not open with this password: {}", e),
            )
            .with_hint(
                "Check that the password is correct. If it is, the stored data is damaged or \
                 was sealed under another password",
            ));
        }
    }
    Ok((key, salt))
}

#[async_trait]
impl Notifiable<DeriveKey> for StorageActor {
    async fn notify(&mut self, msg: DeriveKey, _ctx: &Context<Self>) {
        match derive_key_for(&msg.password, msg.for_encrypted_data.as_deref()) {
            Ok((key, salt)) => {
                EncryptionKeyDerivedResponse {
                    request_id: msg.request_id.clone(),
                    success: true,
                    error: None,
                    error_code: None,
                    error_hint: None,
                    error_transient: None,
                    key_hex: Some(hex::encode(key.as_slice())),
                    salt_hex: Some(hex::encode(salt)),
                }
                .send_signal_to_dart();
            }
            Err(err) => {
                EncryptionKeyDerivedResponse {
                    request_id: msg.request_id.clone(),
                    success: false,
                    error: Some(err.message.clone()),
                    error_code: Some(err.code),
                    error_hint: err.hint,
                    error_transient: Some(err.transient),
                    key_hex: None,
                    salt_hex: None,
                }
                .send_signal_to_dart();
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct SaveWithKey {
    pub request_id: String,
    pub key_hex: String,
    pub salt_hex: String,
    pub wallet_data_json: String,
}

#[async_trait]
impl Notifiable<SaveWithKey> for StorageActor {
    async fn notify(&mut self, msg: SaveWithKey, _ctx: &Context<Self>) {
        // Zeroizing: this is the derived encryption key coming back from Dart on every
        // save, so it is here on every save. Dart's copy is an immutable JS string that
        // cannot be wiped - that half is not fixable from Rust - but ours can be.
        let key_bytes = match hex::decode(&msg.key_hex).map(zeroize::Zeroizing::new) {
            Ok(b) if b.len() == 32 => {
                let mut arr = zeroize::Zeroizing::new([0u8; 32]);
                arr.copy_from_slice(&b);
                arr
            }
            _ => {
                WalletDataSavedResponse {
                    request_id: msg.request_id.clone(),
                    success: false,
                    error: Some("Invalid derived key".to_string()),
                    error_code: Some(ERR_INVALID_KEY),
                    error_hint: Some("Derived key must be 32 bytes hex-encoded".to_string()),
                    error_transient: Some(false),
                    encrypted_data: None,
                }
                .send_signal_to_dart();
                return;
            }
        };

        let salt_bytes = match hex::decode(&msg.salt_hex) {
            Ok(b) if b.len() == 16 => {
                let mut arr = [0u8; 16];
                arr.copy_from_slice(&b);
                arr
            }
            _ => {
                WalletDataSavedResponse {
                    request_id: msg.request_id.clone(),
                    success: false,
                    error: Some("Invalid salt".to_string()),
                    error_code: Some(ERR_INVALID_KEY),
                    error_hint: Some("Salt must be 16 bytes hex-encoded".to_string()),
                    error_transient: Some(false),
                    encrypted_data: None,
                }
                .send_signal_to_dart();
                return;
            }
        };

        match encryption::encrypt_with_key(msg.wallet_data_json.as_bytes(), &key_bytes, &salt_bytes)
        {
            Ok(encrypted_bytes) => {
                let encrypted_base64 = base64::Engine::encode(
                    &base64::engine::general_purpose::STANDARD,
                    &encrypted_bytes,
                );

                WalletDataSavedResponse {
                    request_id: msg.request_id.clone(),
                    success: true,
                    error: None,
                    error_code: None,
                    error_hint: None,
                    error_transient: None,
                    encrypted_data: Some(encrypted_base64),
                }
                .send_signal_to_dart();
            }
            Err(e) => {
                let err = ErrorResponse::new(ERR_ENCRYPTION, format!("Encryption failed: {}", e));
                WalletDataSavedResponse {
                    request_id: msg.request_id.clone(),
                    success: false,
                    error: Some(err.message.clone()),
                    error_code: Some(err.code),
                    error_hint: err.hint,
                    error_transient: Some(err.transient),
                    encrypted_data: None,
                }
                .send_signal_to_dart();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sealed(plaintext: &[u8], password: &str) -> String {
        let (key, salt) = encryption::derive_key_fresh(password).expect("a key");
        let blob = encryption::encrypt_with_key(plaintext, &key, &salt).expect("a blob");
        base64::Engine::encode(&base64::engine::general_purpose::STANDARD, blob)
    }

    /// The case this exists for: a blob written in an earlier session, under a key whose
    /// salt nobody kept, opens again with the key the password gives for it.
    #[test]
    fn the_key_derived_for_a_blob_opens_it() {
        let blob = sealed(b"rings", "pw");
        let (key, salt) = derive_key_for("pw", Some(&blob)).expect("the blob's key");

        let bytes =
            base64::Engine::decode(&base64::engine::general_purpose::STANDARD, &blob).expect("b64");
        assert_eq!(
            &bytes[..16],
            &salt,
            "the key is derived with the blob's salt"
        );
        assert_eq!(
            encryption::decrypt_with_key(&bytes, &key, &salt).expect("opens"),
            b"rings"
        );
        // And it is stable: asking again gives the same key, so two sessions agree.
        let (again, same_salt) = derive_key_for("pw", Some(&blob)).expect("the blob's key");
        assert_eq!(*again, *key);
        assert_eq!(same_salt, salt);
    }

    #[test]
    fn a_wrong_password_gives_no_key_for_a_blob() {
        let blob = sealed(b"rings", "pw");
        let error = derive_key_for("another password", Some(&blob)).expect_err("no key");
        assert_eq!(error.code, ERR_DECRYPTION);
        assert!(error.message.contains("does not open"), "{}", error.message);
    }

    #[test]
    fn data_that_is_no_blob_gives_no_key() {
        for not_a_blob in ["", "not base64 !", "c2hvcnQ="] {
            let error = derive_key_for("pw", Some(not_a_blob)).expect_err("no key");
            assert_eq!(error.code, ERR_DECRYPTION, "{not_a_blob:?}");
        }
    }

    #[test]
    fn without_a_blob_the_key_has_a_new_salt() {
        let (_, first) = derive_key_for("pw", None).expect("a key");
        let (_, second) = derive_key_for("pw", None).expect("a key");
        assert_ne!(first, second);
    }
}
