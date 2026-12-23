//! UI-independent logic of the TailRemote client.

pub mod address;
pub mod lan;
pub mod probe;
pub mod share;
pub mod store;
pub mod tailnet;

use serde::Serialize;

/// A host found on the network, ready to be opened at `origin`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FoundHost {
    pub name: String,
    pub os: String,
    pub origin: String,
}
