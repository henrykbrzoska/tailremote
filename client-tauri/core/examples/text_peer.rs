//! A second computer for trying shared text on one machine:
//!
//! ```sh
//! cargo run -p tailremote-client-core --example text_peer
//! ```
//!
//! It listens on 127.0.0.2, so type that address in the app and press Text.
//! Pairing codes and received texts are printed; every line typed here is sent.
//! `/open` connects to the app on 127.0.0.1 and `/pair CODE` finishes pairing.

use tailremote_client_core::text::{Config, PORT, TextService};

fn main() -> Result<(), String> {
    let dir = std::env::temp_dir().join("tailremote-text-peer");
    let config =
        Config { dir: &dir, name: "Test peer".into(), listen: ([127, 0, 0, 2], PORT).into(), dial_port: PORT, enabled: true };
    let service = TextService::start(config, |event| println!("{event:?}"))?;
    println!("ready");
    for line in std::io::stdin().lines() {
        let line = line.map_err(|e| e.to_string())?;
        if line == "/open" {
            println!("{:?}", service.open("127.0.0.1"));
        } else if let Some(code) = line.strip_prefix("/pair ") {
            println!("{:?}", service.pair(code));
        } else {
            for peer in service.peers() {
                println!("{:?} {:?}", service.send(&peer.id, line.clone()), service.history(&peer.id));
            }
        }
    }
    Ok(())
}
