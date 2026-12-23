//! Encrypted connection between two clients.
//!
//! Every connection starts with a plain header (magic + mode) and then runs a
//! Noise XX handshake, which proves the long-term key of both sides. When
//! pairing, the handshake is also bound to a key that SPAKE2 derives from the
//! code the user typed, so someone in the middle gets a single guess.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use snow::StatelessTransportState;
use spake2::{Ed25519Group, Identity, Password, Spake2};

const MAGIC: &[u8; 4] = b"TRT1";
const MAX_FRAME: usize = u16::MAX as usize;
const TAG: usize = 16;
/// Plaintext per frame: one byte says whether more frames follow.
const MAX_CHUNK: usize = MAX_FRAME - TAG - 1;
/// Longest text that can be sent.
pub const MAX_TEXT: usize = 1024 * 1024;
/// JSON escapes can make a text up to six times longer.
const MAX_MESSAGE: usize = MAX_TEXT * 6 + 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Known = 0,
    Pair = 1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Initiator,
    Responder,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Message {
    Hello { name: String },
    NotPaired,
    Text { id: u64, text: String },
    Ack { id: u64 },
    Ping,
}

pub fn write_header(stream: &mut TcpStream, mode: Mode) -> io::Result<()> {
    let mut header = MAGIC.to_vec();
    header.push(mode as u8);
    stream.write_all(&header)
}

pub fn read_header(stream: &mut TcpStream) -> io::Result<Mode> {
    let mut header = [0; 5];
    stream.read_exact(&mut header)?;
    match header.split_last() {
        Some((0, magic)) if magic == MAGIC => Ok(Mode::Known),
        Some((1, magic)) if magic == MAGIC => Ok(Mode::Pair),
        _ => Err(invalid("not a TailRemote client")),
    }
}

pub fn write_frame(stream: &mut TcpStream, data: &[u8]) -> io::Result<()> {
    let length = u16::try_from(data.len()).map_err(invalid)?;
    let mut frame = Vec::with_capacity(data.len() + 2);
    frame.extend_from_slice(&length.to_be_bytes());
    frame.extend_from_slice(data);
    stream.write_all(&frame)
}

pub fn read_frame(stream: &mut TcpStream) -> io::Result<Vec<u8>> {
    let mut length = [0; 2];
    stream.read_exact(&mut length)?;
    let mut data = vec![0; u16::from_be_bytes(length).into()];
    stream.read_exact(&mut data)?;
    Ok(data)
}

/// Turns the pairing code into a strong key shared by both sides.
pub fn exchange_code(stream: &mut TcpStream, role: Role, code: &str) -> io::Result<[u8; 32]> {
    let password = Password::new(code.as_bytes());
    let initiator = Identity::new(b"tailremote-text-initiator");
    let responder = Identity::new(b"tailremote-text-responder");
    let (state, message) = match role {
        Role::Initiator => Spake2::<Ed25519Group>::start_a(&password, &initiator, &responder),
        Role::Responder => Spake2::<Ed25519Group>::start_b(&password, &initiator, &responder),
    };
    write_frame(stream, &message)?;
    let answer = read_frame(stream)?;
    let key = state.finish(&answer).map_err(|e| invalid(format!("{e:?}")))?;
    key.try_into().map_err(|_| invalid("unexpected key length"))
}

/// `code_key` is present only while pairing.
pub fn handshake(
    mut stream: TcpStream,
    role: Role,
    private_key: &[u8],
    code_key: Option<[u8; 32]>,
) -> io::Result<Channel> {
    let pattern = match code_key {
        Some(_) => "Noise_XXpsk0_25519_ChaChaPoly_BLAKE2s",
        None => "Noise_XX_25519_ChaChaPoly_BLAKE2s",
    };
    let mut builder = snow::Builder::new(pattern.parse().map_err(invalid)?)
        .local_private_key(private_key)
        .map_err(invalid)?
        .prologue(MAGIC)
        .map_err(invalid)?;
    if let Some(key) = &code_key {
        builder = builder.psk(0, key).map_err(invalid)?;
    }
    let mut noise = match role {
        Role::Initiator => builder.build_initiator(),
        Role::Responder => builder.build_responder(),
    }
    .map_err(invalid)?;

    let mut buffer = vec![0; MAX_FRAME];
    while !noise.is_handshake_finished() {
        if noise.is_my_turn() {
            let length = noise.write_message(&[], &mut buffer).map_err(invalid)?;
            write_frame(&mut stream, &buffer[..length])?;
        } else {
            let frame = read_frame(&mut stream)?;
            noise.read_message(&frame, &mut buffer).map_err(invalid)?;
        }
    }
    let remote_key = noise.get_remote_static().ok_or_else(|| invalid("no remote key"))?.to_vec();
    let transport = Arc::new(noise.into_stateless_transport_mode().map_err(invalid)?);
    Ok(Channel {
        remote_key,
        sender: Sender { transport: transport.clone(), stream: stream.try_clone()?, nonce: 0 },
        receiver: Receiver { transport, stream, nonce: 0 },
    })
}

pub struct Channel {
    pub remote_key: Vec<u8>,
    pub sender: Sender,
    pub receiver: Receiver,
}

pub struct Sender {
    transport: Arc<StatelessTransportState>,
    stream: TcpStream,
    nonce: u64,
}

impl Sender {
    pub fn send(&mut self, message: &Message) -> io::Result<()> {
        let data = serde_json::to_vec(message)?;
        let mut chunks = data.chunks(MAX_CHUNK).peekable();
        let mut buffer = vec![0; MAX_FRAME];
        while let Some(chunk) = chunks.next() {
            let mut plain = Vec::with_capacity(chunk.len() + 1);
            plain.push(u8::from(chunks.peek().is_some()));
            plain.extend_from_slice(chunk);
            let length = self.transport.write_message(self.nonce, &plain, &mut buffer).map_err(invalid)?;
            self.nonce += 1;
            write_frame(&mut self.stream, &buffer[..length])?;
        }
        Ok(())
    }
}

pub struct Receiver {
    transport: Arc<StatelessTransportState>,
    pub stream: TcpStream,
    nonce: u64,
}

impl Receiver {
    pub fn receive(&mut self) -> io::Result<Message> {
        let mut data = Vec::new();
        let mut buffer = vec![0; MAX_FRAME];
        loop {
            let frame = read_frame(&mut self.stream)?;
            let length = self.transport.read_message(self.nonce, &frame, &mut buffer).map_err(invalid)?;
            self.nonce += 1;
            let (more, chunk) = buffer[..length].split_first().ok_or_else(|| invalid("empty frame"))?;
            if data.len() + chunk.len() > MAX_MESSAGE {
                return Err(invalid("message too long"));
            }
            data.extend_from_slice(chunk);
            if *more == 0 {
                return Ok(serde_json::from_slice(&data)?);
            }
        }
    }
}

fn invalid(error: impl ToString) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error.to_string())
}
