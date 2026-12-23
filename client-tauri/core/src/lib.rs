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
    /// Share link with the sign-in token, when the host handed it out
    /// (this computer's own host). Empty for hosts found on the network.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub share_link: String,
}
