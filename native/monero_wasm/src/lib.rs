//! WASM entry point for the Monero wallet extension.

// The crate denies `unwrap` and `expect`: a wallet must not panic on input. A test is
// the place where a failed expectation should panic, with the reason in the message.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

pub mod abstractions;
mod actors;
#[cfg(target_arch = "wasm32")]
pub mod browser_impl;
mod core_rpc;
mod error_codes;
pub mod ffi_web;
pub mod legacy_signal_facade;
pub(crate) mod logging;
mod messages;
#[cfg(target_arch = "wasm32")]
mod protocol_transport;
mod ring_storage;
#[cfg(target_arch = "wasm32")]
pub mod rpc_adapter;
mod seed_format;
/// The numeric id of every signal, for hosts that address signals by number: the
/// native transport (`hub_send_dart_signal` and the callback) and the legacy facade.
#[allow(dead_code)]
pub mod signal_ids;
mod signals;
pub mod wallet2_facade;
#[cfg(target_arch = "wasm32")]
mod wasm_fetch;

#[cfg(target_arch = "wasm32")]
pub use browser_impl::{BrowserStorage, CallbackRpcClient, JsTimeProvider, WasmRpcClient};

#[cfg(not(target_arch = "wasm32"))]
pub mod ffi_native;

#[cfg(target_arch = "wasm32")]
pub mod test_api;

pub fn new_protocol_dispatcher()
-> Result<monero_ffi_protocol::RuntimeDispatcher, monero_ffi_protocol::ProtocolError> {
    let mut dispatcher = monero_ffi_protocol::RuntimeDispatcher::new();
    dispatcher.mount(wallet2_facade::Wallet2Facade::new())?;
    dispatcher.mount(legacy_signal_facade::LegacySignalFacade::new())?;
    Ok(dispatcher)
}
