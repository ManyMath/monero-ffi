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
//! itself. Rings take the same path, started from this side, and Dart only ever holds
//! the ciphertext:
//!
//! 1. `RestoreWalletDataRequest.ring_storage` names the wallet the rings belong to and
//!    carries a derived key with its salt and the blob stored for the wallet, if any.
//!    The blob is opened here with that key and merged into the rings already held.
//! 2. When the database changes, [`SignalRingPersister`] encrypts it with that key, the
//!    way wallet data is encrypted, and sends `StoreRingDatabaseUpdate`.
//! 3. Dart writes the blob under that wallet's key in its storage, keeps it to hand back
//!    at the next load, and answers with `RingDatabaseStoredRequest` once the write has
//!    completed.
//!
//! `persist` returns `Ok` only on that answer. A refusal, a missing answer or an answer
//! for another write is an error, and the core then refuses the build or the relay.
//!
//! # The key
//!
//! A blob opens only with the key it was sealed under, and that key's salt is part of
//! the blob. The key Dart caches for saving wallet data is derived with a new salt each
//! time, so it does not open a blob written in an earlier session. At unlock Dart
//! therefore asks for the key of the stored blob itself: `DeriveEncryptionKeyRequest`
//! with `for_encrypted_data` derives the key from the password and the blob's own salt,
//! and answers only if it opens the blob.
//!
//! The key can change while a wallet is held, after a change of password for one. The
//! blob Dart then hands back is sealed under the previous key and does not open with the
//! new one, but if it is a blob this process itself sealed or loaded, its contents are
//! rings already held. They are stored again under the new key, which takes over only
//! once that write is confirmed; if it fails the previous key stays in use. A blob that
//! neither opens nor is known is refused.
//!
//! When a load leaves the rings held ahead of what Dart handed back, the state is told
//! so with `WalletState::mark_rings_unsaved`, and the core stores them before the next
//! build or relay like any other change.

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

/// Stores the ring database through Dart, encrypted as the wallet's data is, and opens
/// what was stored.
///
/// Holds only the wallet's storage identity and key; the storage call itself is the
/// signal sent from `persist`. Clones share the record of the blobs it has handled.
#[derive(Clone)]
pub(crate) struct SignalRingPersister {
    wallet_id: String,
    key: Zeroizing<[u8; 32]>,
    salt: [u8; 16],
    outbox: RingOutbox,
    timeout: Duration,
    /// The newest blobs this process sealed from the rings it holds or opened and merged
    /// into them: whichever of these Dart holds, its contents are rings already here. A
    /// blob counts from the moment it is sent, not from Dart's answer, because a write
    /// whose answer never came may still have happened.
    known_blobs: Arc<Mutex<Vec<String>>>,
}

/// How many blobs are remembered. The one Dart holds is the last one confirmed or one
/// sent since and not answered, so a few are enough.
const KNOWN_BLOBS: usize = 4;

impl SignalRingPersister {
    /// `key_hex` and `salt_hex` are a derived key and its salt, as
    /// `EncryptionKeyDerivedResponse` returned them: the key the stored blob is sealed
    /// under, if there is one.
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
            known_blobs: Arc::new(Mutex::new(Vec::new())),
        })
    }

    pub(crate) fn wallet_id(&self) -> &str {
        &self.wallet_id
    }

    /// Open a stored blob: `StoreRingDatabaseUpdate.encrypted_data` as Dart kept it.
    ///
    /// Fails if it was sealed under another key or salt, was damaged, or does not hold a
    /// ring database. The messages share their opening words, which the error
    /// classification relies on.
    pub(crate) fn open(&self, encrypted_data: &str) -> Result<RingDatabase, String> {
        let not_ours = || {
            "The stored ring database could not be opened: it is not an encrypted ring database"
                .to_string()
        };
        let sealed =
            base64::Engine::decode(&base64::engine::general_purpose::STANDARD, encrypted_data)
                .map_err(|_| not_ours())?;
        let plaintext = Zeroizing::new(
            monero_rust::encryption::decrypt_with_key(&sealed, &self.key, &self.salt).map_err(
                |e| match e {
                    monero_rust::EncryptionError::InvalidData => not_ours(),
                    _ => "The stored ring database could not be opened with the key given: it \
                          was sealed under another key, or it is damaged"
                        .to_string(),
                },
            )?,
        );
        serde_json::from_slice(&plaintext).map_err(|_| not_ours())
    }

    /// Whether `blob` is one this process sealed or loaded for the wallet, so that its
    /// contents are rings already held.
    pub(crate) fn knows(&self, blob: &str) -> bool {
        self.known_blobs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .any(|known| known == blob)
    }

    /// Record a blob whose contents are held: one just sealed, or one just merged in.
    pub(crate) fn remember(&self, blob: &str) {
        let mut known = self
            .known_blobs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        known.retain(|other| other != blob);
        known.push(blob.to_string());
        if known.len() > KNOWN_BLOBS {
            known.remove(0);
        }
    }

    /// Carry on the record of what `earlier` handled for the same wallet.
    pub(crate) fn continue_from(&mut self, earlier: &Self) {
        self.known_blobs = earlier.known_blobs.clone();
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
        self.remember(&encrypted_data);
        (self.outbox)(StoreRingDatabaseUpdate {
            request_id: store.request_id.clone(),
            wallet_id: self.wallet_id.clone(),
            encrypted_data,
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
        let persister = SignalRingPersister::new(
            wallet_id,
            &hex::encode(key.as_slice()),
            &hex::encode(salt),
            outbox,
        )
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

    /// What Dart is asked to write is ciphertext under the wallet's own key, and nothing
    /// else travels with it: the persister that sealed it opens it again, and so does
    /// the wallet's password.
    #[tokio::test]
    async fn the_update_carries_the_rings_sealed_and_nothing_else() {
        let (persister, updates) = persister("wallet-a");
        let opener = persister.clone();
        let (task, update) = persist_until_sent(persister, &updates).await;
        confirm_stored(&update.request_id, Ok(()));
        task.await.expect("persist task").expect("stored");

        assert_eq!(update.wallet_id, "wallet-a");
        let sent = serde_json::to_string(&update).expect("the signal as Dart receives it");
        assert!(
            !sent.contains(KEY_IMAGE) && !sent.contains("offsets"),
            "the signal must not hold the rings in the clear: {sent}"
        );
        assert_eq!(opener.open(&update.encrypted_data).expect("opens"), rings());

        let blob = base64::Engine::decode(
            &base64::engine::general_purpose::STANDARD,
            &update.encrypted_data,
        )
        .expect("base64");
        let opened = monero_rust::decrypt(&blob, PASSWORD).expect("the wallet's password opens it");
        let stored: RingDatabase = serde_json::from_slice(&opened).expect("a ring database");
        assert_eq!(stored, rings());
        assert!(monero_rust::decrypt(&blob, "another password").is_err());
    }

    /// A blob opens only with the key it was sealed under. The same password with
    /// another salt is another key.
    #[tokio::test]
    async fn a_blob_does_not_open_under_another_key() {
        let (persister, updates) = persister("wallet-a");
        let (task, update) = persist_until_sent(persister, &updates).await;
        confirm_stored(&update.request_id, Ok(()));
        task.await.expect("persist task").expect("stored");

        let (same_password_new_salt, _) = self::persister("wallet-a");
        let error = same_password_new_salt
            .open(&update.encrypted_data)
            .expect_err("another key must not open it");
        assert!(
            error.starts_with("The stored ring database could not be opened with the key given"),
            "{error}"
        );
    }

    #[test]
    fn what_is_not_a_sealed_ring_database_does_not_open() {
        let (persister, _updates) = persister("wallet-a");
        for not_a_blob in ["", "not base64 !", "c2hvcnQ=", "{\"rings\":{}}"] {
            let error = persister
                .open(not_a_blob)
                .expect_err("only a sealed ring database opens");
            assert!(
                error.starts_with("The stored ring database could not be opened"),
                "{not_a_blob:?}: {error}"
            );
        }
    }

    /// A blob that opens but holds something other than a ring database, such as a
    /// wallet's data sealed under the same key, is not loaded as rings.
    #[test]
    fn a_blob_that_holds_no_ring_database_does_not_open() {
        let (key, salt) = monero_rust::derive_key_fresh(PASSWORD).expect("a derived key");
        let persister = SignalRingPersister::new(
            "wallet-a",
            &hex::encode(key.as_slice()),
            &hex::encode(salt),
            dart_outbox(),
        )
        .expect("a persister");
        let sealed =
            monero_rust::encrypt_with_key(b"[1, 2, 3]", &key, &salt).expect("a sealed blob");
        let blob = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, sealed);
        assert!(persister.open(&blob).is_err());
    }

    /// The persister remembers the blobs it sealed, from the moment they are sent: it is
    /// how a later load recognises one of its own after the key has changed, whether or
    /// not the answer to that write ever arrived.
    #[tokio::test]
    async fn the_blobs_it_sealed_are_remembered() {
        let (persister, updates) = persister("wallet-a");
        let watcher = persister.clone();
        assert!(!watcher.knows("anything"));

        let (task, unanswered) = persist_until_sent(
            persister.clone().with_timeout(Duration::from_millis(20)),
            &updates,
        )
        .await;
        assert!(task.await.expect("persist task").is_err());
        assert!(
            watcher.knows(&unanswered.encrypted_data),
            "the write may have happened"
        );

        let (task, stored) = persist_until_sent(persister, &updates).await;
        confirm_stored(&stored.request_id, Ok(()));
        task.await.expect("persist task").expect("stored");
        assert!(watcher.knows(&stored.encrypted_data));
        assert!(watcher.knows(&unanswered.encrypted_data));
        assert!(!watcher.knows("a blob from somewhere else"));
    }

    #[test]
    fn only_the_newest_blobs_are_remembered() {
        let (persister, _updates) = persister("wallet-a");
        for n in 0..=KNOWN_BLOBS {
            persister.remember(&format!("blob-{n}"));
        }
        assert!(!persister.knows("blob-0"));
        assert!(persister.knows("blob-1"));
        assert!(persister.knows(&format!("blob-{KNOWN_BLOBS}")));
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
    fn the_persister_needs_a_wallet_and_a_whole_key() {
        let key = "00".repeat(32);
        let salt = "00".repeat(16);
        assert!(SignalRingPersister::new("w", &key, &salt, dart_outbox()).is_ok());
        assert!(SignalRingPersister::new("", &key, &salt, dart_outbox()).is_err());
        assert!(SignalRingPersister::new("w", "00", &salt, dart_outbox()).is_err());
        assert!(SignalRingPersister::new("w", &key, "zz", dart_outbox()).is_err());
    }
}
