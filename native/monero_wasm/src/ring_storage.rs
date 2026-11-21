//! Durable storage for a wallet's ring database.
//!
//! The core keeps the ring chosen for every key image and will not ask a daemon for
//! decoys, hand back a built transaction or relay one until the [`RingPersister`] set on
//! its `WalletState` has stored a changed database. Spending an output a second time with
//! a different ring lets an observer intersect the two and find the real input, so a ring
//! that is lost is worse than a send that is refused.
//!
//! This crate does not own storage. Wallet data is stored by the Dart side: it asks the
//! storage actor to encrypt a blob under the wallet's key and writes the ciphertext
//! itself. Rings take the same path, started from this side:
//!
//! 1. `RestoreWalletDataRequest.ring_storage` names the wallet the rings belong to,
//!    carries the derived key and salt its wallet data is encrypted with, and the ring
//!    database stored for it, if any.
//! 2. When the database changes, [`SignalRingPersister`] encrypts it with that key, the
//!    way wallet data is encrypted, and sends `StoreRingDatabaseUpdate`.
//! 3. Dart writes the ciphertext under that wallet's key in its storage and answers with
//!    `RingDatabaseStoredRequest` once the write has completed.
//!
//! `persist` returns `Ok` only on that answer. A refusal, a missing answer or an answer
//! for another write is an error, and the core then refuses the build or the relay.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use async_trait::async_trait;
use monero_rust::{RingDatabase, RingPersister};
use tokio::sync::oneshot;
use tokio_with_wasm::alias::time::timeout;
use zeroize::Zeroizing;

use crate::ffi_web::SendToDart;
use crate::signals::StoreRingDatabaseUpdate;

/// How long Dart has to write the ring database and say so. A wallet save on that side
/// allows each of its own steps ten seconds.
const STORE_TIMEOUT: Duration = Duration::from_secs(30);

type StoreOutcome = Result<(), String>;

/// Where a `StoreRingDatabaseUpdate` goes. The signal to Dart, except in tests.
pub(crate) type RingOutbox = Arc<dyn Fn(StoreRingDatabaseUpdate) + Send + Sync>;

/// The outbox that sends the update to Dart.
pub(crate) fn dart_outbox() -> RingOutbox {
    Arc::new(|update: StoreRingDatabaseUpdate| update.send_signal_to_dart())
}

/// Writes waiting for Dart's answer, by request id.
fn pending() -> &'static Mutex<HashMap<String, oneshot::Sender<StoreOutcome>>> {
    static PENDING: OnceLock<Mutex<HashMap<String, oneshot::Sender<StoreOutcome>>>> =
        OnceLock::new();
    PENDING.get_or_init(|| Mutex::new(HashMap::new()))
}

fn with_pending<R>(f: impl FnOnce(&mut HashMap<String, oneshot::Sender<StoreOutcome>>) -> R) -> R {
    // Nothing panics while holding this lock, and the map stays usable if something did.
    let mut guard = pending()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    f(&mut guard)
}

/// A request id no earlier run of this runtime handed out. Dart outlives a restarted
/// worker, so an answer to a write the previous worker asked for must not be taken for
/// the answer to one of ours; a counter alone would start again from zero.
fn next_request_id() -> Result<String, String> {
    static RUN: OnceLock<Result<String, String>> = OnceLock::new();
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let run = RUN
        .get_or_init(|| {
            let mut bytes = [0u8; 8];
            getrandom::getrandom(&mut bytes)
                .map_err(|e| format!("No randomness for a ring store request id: {e}"))?;
            Ok(hex::encode(bytes))
        })
        .clone()?;
    Ok(format!(
        "rings-{run}-{}",
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

/// One write waiting for its answer. Dropping it stops waiting.
struct PendingStore {
    request_id: String,
    answer: oneshot::Receiver<StoreOutcome>,
}

impl PendingStore {
    fn register() -> Result<Self, String> {
        let request_id = next_request_id()?;
        let (sender, answer) = oneshot::channel();
        with_pending(|pending| pending.insert(request_id.clone(), sender));
        Ok(Self { request_id, answer })
    }
}

impl Drop for PendingStore {
    fn drop(&mut self) {
        with_pending(|pending| pending.remove(&self.request_id));
    }
}

/// Deliver Dart's answer to the write that is waiting for it. Returns whether one was:
/// an answer that arrives after its write gave up, or for an id nobody asked about,
/// changes nothing.
pub(crate) fn confirm_stored(request_id: &str, outcome: StoreOutcome) -> bool {
    match with_pending(|pending| pending.remove(request_id)) {
        Some(sender) => sender.send(outcome).is_ok(),
        None => false,
    }
}

/// The ring database a wallet had stored, as Dart hands it over after decrypting it.
/// A wallet with nothing stored yet starts from an empty one.
pub(crate) fn stored_ring_database(json: Option<&str>) -> Result<RingDatabase, String> {
    match json {
        None => Ok(RingDatabase::default()),
        Some(json) => serde_json::from_str(json)
            .map_err(|e| format!("The stored ring database could not be read: {e}")),
    }
}

/// Stores the ring database through Dart, encrypted as the wallet's data is.
///
/// Holds only the wallet's storage identity and key; the storage call itself is the
/// signal sent from `persist`.
pub(crate) struct SignalRingPersister {
    wallet_id: String,
    key: Zeroizing<[u8; 32]>,
    salt: [u8; 16],
    outbox: RingOutbox,
    timeout: Duration,
}

impl SignalRingPersister {
    /// `key_hex` and `salt_hex` are the derived key and salt the wallet's data is
    /// encrypted with, as `EncryptionKeyDerivedResponse` returned them.
    pub(crate) fn new(
        wallet_id: &str,
        key_hex: &str,
        salt_hex: &str,
        outbox: RingOutbox,
    ) -> Result<Self, String> {
        if wallet_id.is_empty() {
            return Err("Ring storage needs the id of the wallet the rings belong to".to_string());
        }
        let key_bytes = Zeroizing::new(
            hex::decode(key_hex).map_err(|_| "Ring storage key is not hex".to_string())?,
        );
        let mut key = Zeroizing::new([0u8; 32]);
        if key_bytes.len() != key.len() {
            return Err("Ring storage key must be 32 bytes hex-encoded".to_string());
        }
        key.copy_from_slice(&key_bytes);
        let salt: [u8; 16] = hex::decode(salt_hex)
            .ok()
            .and_then(|salt| salt.try_into().ok())
            .ok_or_else(|| "Ring storage salt must be 16 bytes hex-encoded".to_string())?;
        Ok(Self {
            wallet_id: wallet_id.to_string(),
            key,
            salt,
            outbox,
            timeout: STORE_TIMEOUT,
        })
    }

    #[cfg(test)]
    fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
}

impl std::fmt::Debug for SignalRingPersister {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SignalRingPersister")
            .field("wallet_id", &self.wallet_id)
            .finish_non_exhaustive()
    }
}

#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
impl RingPersister for SignalRingPersister {
    async fn persist(&mut self, rings: &RingDatabase) -> Result<(), String> {
        let plaintext = Zeroizing::new(
            serde_json::to_string(rings)
                .map_err(|e| format!("Failed to encode the ring database: {e}"))?,
        );
        let encrypted =
            monero_rust::encryption::encrypt_with_key(plaintext.as_bytes(), &self.key, &self.salt)
                .map_err(|e| format!("Failed to encrypt the ring database: {e}"))?;
        let encrypted_data =
            base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &encrypted);

        let mut store = PendingStore::register()?;
        (self.outbox)(StoreRingDatabaseUpdate {
            request_id: store.request_id.clone(),
            wallet_id: self.wallet_id.clone(),
            encrypted_data,
            ring_database_json: plaintext.to_string(),
        });

        match timeout(self.timeout, &mut store.answer).await {
            Ok(Ok(outcome)) => outcome,
            Ok(Err(_)) => Err("The ring database write was abandoned".to_string()),
            Err(_) => Err(format!(
                "No answer that the ring database was stored within {} seconds",
                self.timeout.as_secs()
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    const PASSWORD: &str = "correct horse battery staple";
    const KEY_IMAGE: &str = "1111111111111111111111111111111111111111111111111111111111111111";

    fn rings() -> RingDatabase {
        serde_json::from_value(serde_json::json!({
            "rings": { KEY_IMAGE: { "real_index": 1, "offsets": [5, 2, 9] } }
        }))
        .expect("a ring database")
    }

    /// A persister for a wallet whose data is encrypted under `PASSWORD`, and the
    /// updates it sends.
    fn persister(
        wallet_id: &str,
    ) -> (SignalRingPersister, mpsc::Receiver<StoreRingDatabaseUpdate>) {
        let (key, salt) = monero_rust::derive_key_fresh(PASSWORD).expect("a derived key");
        let (sender, updates) = mpsc::channel();
        let sender = Mutex::new(sender);
        let outbox: RingOutbox = Arc::new(move |update| {
            let _ = sender
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .send(update);
        });
        let persister =
            SignalRingPersister::new(wallet_id, &hex::encode(&*key), &hex::encode(salt), outbox)
                .expect("a persister");
        (persister, updates)
    }

    /// Run `persist` until it has sent its update, and hand both back.
    async fn persist_until_sent(
        persister: SignalRingPersister,
        updates: &mpsc::Receiver<StoreRingDatabaseUpdate>,
    ) -> (
        tokio::task::JoinHandle<Result<(), String>>,
        StoreRingDatabaseUpdate,
    ) {
        let mut persister = persister;
        let task = tokio::spawn(async move { persister.persist(&rings()).await });
        let update = loop {
            if let Ok(update) = updates.try_recv() {
                break update;
            }
            tokio::task::yield_now().await;
        };
        (task, update)
    }

    #[tokio::test]
    async fn persist_returns_only_once_the_write_is_confirmed() {
        let (persister, updates) = persister("wallet-a");
        let (task, update) = persist_until_sent(persister, &updates).await;

        // Sent, not yet answered: the write is not durable and persist has not returned.
        for _ in 0..50 {
            tokio::task::yield_now().await;
        }
        assert!(
            !task.is_finished(),
            "persist returned before the write was confirmed"
        );

        assert!(confirm_stored(&update.request_id, Ok(())));
        assert_eq!(task.await.expect("persist task"), Ok(()));
    }

    /// What Dart is asked to write is ciphertext under the wallet's own key: the wallet's
    /// password opens it, and it holds the database.
    #[tokio::test]
    async fn the_update_carries_the_rings_encrypted_as_wallet_data_is() {
        let (persister, updates) = persister("wallet-a");
        let (task, update) = persist_until_sent(persister, &updates).await;
        confirm_stored(&update.request_id, Ok(()));
        task.await.expect("persist task").expect("stored");

        assert_eq!(update.wallet_id, "wallet-a");
        assert!(
            !update.encrypted_data.contains(KEY_IMAGE),
            "the blob to store must not hold the rings in the clear"
        );
        let blob = base64::Engine::decode(
            &base64::engine::general_purpose::STANDARD,
            &update.encrypted_data,
        )
        .expect("base64");
        let opened = monero_rust::decrypt(&blob, PASSWORD).expect("the wallet's password opens it");
        let stored = String::from_utf8(opened).expect("utf-8");
        assert_eq!(stored, update.ring_database_json);
        assert_eq!(
            stored_ring_database(Some(&stored)).expect("a ring database"),
            rings()
        );
        assert!(monero_rust::decrypt(&blob, "another password").is_err());
    }

    #[tokio::test]
    async fn a_refused_write_fails_the_persist() {
        let (persister, updates) = persister("wallet-a");
        let (task, update) = persist_until_sent(persister, &updates).await;
        confirm_stored(&update.request_id, Err("quota exceeded".to_string()));
        assert_eq!(
            task.await.expect("persist task"),
            Err("quota exceeded".to_string())
        );
    }

    #[tokio::test]
    async fn an_unanswered_write_fails_the_persist() {
        let (persister, updates) = persister("wallet-a");
        let persister = persister.with_timeout(Duration::from_millis(20));
        let (task, update) = persist_until_sent(persister, &updates).await;
        let error = task
            .await
            .expect("persist task")
            .expect_err("no answer, no durable write");
        assert!(error.starts_with("No answer"), "{error}");
        // The answer arriving after the write gave up confirms nothing.
        assert!(!confirm_stored(&update.request_id, Ok(())));
    }

    #[tokio::test]
    async fn an_answer_for_another_write_confirms_nothing() {
        let (persister, updates) = persister("wallet-a");
        let persister = persister.with_timeout(Duration::from_millis(50));
        let (task, _update) = persist_until_sent(persister, &updates).await;
        assert!(!confirm_stored("rings-from-an-earlier-run-0", Ok(())));
        assert!(task.await.expect("persist task").is_err());
    }

    #[test]
    fn request_ids_are_not_reused() {
        let first = next_request_id().expect("an id");
        let second = next_request_id().expect("an id");
        assert_ne!(first, second);
    }

    #[test]
    fn a_wallet_with_nothing_stored_starts_from_an_empty_database() {
        assert_eq!(
            stored_ring_database(None).expect("default"),
            RingDatabase::default()
        );
        assert!(stored_ring_database(Some("not json")).is_err());
    }

    #[test]
    fn the_persister_needs_a_wallet_and_a_whole_key() {
        let key = "00".repeat(32);
        let salt = "00".repeat(16);
        assert!(SignalRingPersister::new("w", &key, &salt, dart_outbox()).is_ok());
        assert!(SignalRingPersister::new("", &key, &salt, dart_outbox()).is_err());
        assert!(SignalRingPersister::new("w", "00", &salt, dart_outbox()).is_err());
        assert!(SignalRingPersister::new("w", &key, "zz", dart_outbox()).is_err());
    }
}
