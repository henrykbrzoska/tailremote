//! This device's key and the computers it is paired with.

use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};

use crate::store::{read_json, write_json};

#[derive(Serialize, Deserialize)]
pub struct Identity {
    pub private_key: Vec<u8>,
    pub public_key: Vec<u8>,
}

impl Identity {
    pub fn load_or_create(path: &Path) -> Result<Self, String> {
        if let Some(identity) = read_json(path)? {
            return Ok(identity);
        }
        let pattern = "Noise_XX_25519_ChaChaPoly_BLAKE2s".parse().expect("valid pattern");
        let pair = snow::Builder::new(pattern)
            .generate_keypair()
            .map_err(|e| format!("Could not create a key: {e}"))?;
        let identity = Self { private_key: pair.private, public_key: pair.public };
        write_json(path, &identity)?;
        Ok(identity)
    }
}

/// The public key in hex identifies a computer.
pub fn id_of(public_key: &[u8]) -> String {
    public_key.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Peer {
    pub id: String,
    pub name: String,
    /// Host name or IP address it was last reached at.
    pub address: String,
}

pub struct Peers {
    path: PathBuf,
    list: Mutex<Vec<Peer>>,
}

impl Peers {
    pub fn load(path: PathBuf) -> Result<Self, String> {
        let list = read_json(&path)?.unwrap_or_default();
        Ok(Self { path, list: Mutex::new(list) })
    }

    pub fn all(&self) -> Vec<Peer> {
        self.lock().clone()
    }

    pub fn contains(&self, id: &str) -> bool {
        self.lock().iter().any(|p| p.id == id)
    }

    /// Adds a computer or updates its name and address. `dialed` tells whether
    /// the address is one this device connected to: those may replace anything,
    /// while the IP of an incoming connection never replaces a host name.
    pub fn save(&self, id: &str, name: &str, address: &str, dialed: bool) -> Result<(), String> {
        let mut list = self.lock();
        let mut updated = list.clone();
        match updated.iter_mut().find(|p| p.id == id) {
            Some(peer) => {
                peer.name = name.to_owned();
                if dialed || peer.address.parse::<IpAddr>().is_ok() {
                    peer.address = address.to_owned();
                }
            }
            None => updated.push(Peer { id: id.into(), name: name.into(), address: address.into() }),
        }
        if *list != updated {
            write_json(&self.path, &updated)?;
            *list = updated;
        }
        Ok(())
    }

    pub fn remove(&self, id: &str) -> Result<(), String> {
        let mut list = self.lock();
        let mut updated = list.clone();
        updated.retain(|p| p.id != id);
        write_json(&self.path, &updated)?;
        *list = updated;
        Ok(())
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Peer>> {
        self.list.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
