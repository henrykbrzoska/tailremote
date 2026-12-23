//! Text shared between two computers that both run this client.
//!
//! Computers are paired once with a six-digit code and then stay connected
//! while both clients run. Texts live in memory only; one written while the
//! other computer is away is delivered when it comes back.

mod peers;
mod wire;

use std::collections::HashMap;
use std::io;
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;

use peers::{Identity, Peers, id_of};
use wire::{Channel, Message, Mode, Role};

/// TCP port the clients use between themselves.
pub const PORT: u16 = 7445;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// Time to read the code on one computer and type it on the other.
const PAIRING_TIMEOUT: Duration = Duration::from_secs(120);
/// Pause after a failed pairing, so that codes cannot be guessed quickly.
const PAIRING_COOLDOWN: Duration = Duration::from_secs(3);
const PING_INTERVAL: Duration = Duration::from_secs(15);
const SILENCE_LIMIT: Duration = Duration::from_secs(45);
const RECONNECT_INTERVAL: Duration = Duration::from_secs(20);
const MAX_UNVERIFIED: usize = 16;
const MAX_HISTORY: usize = 100;
const MAX_NAME: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Entry {
    pub id: u64,
    pub mine: bool,
    pub text: String,
    pub delivered: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PeerStatus {
    pub id: String,
    pub name: String,
    pub online: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Opened {
    Connected { peer: String },
    /// The other computer now shows a code; pass it to [`TextService::pair`].
    CodeNeeded { name: String },
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// The list of paired computers or their state changed.
    Peers,
    Received { peer: String },
    Delivered { peer: String },
    /// Another computer wants to pair. Show the code to the user.
    PairingRequest { name: String, code: String },
    PairingClosed,
}

pub struct Config<'a> {
    pub dir: &'a Path,
    pub name: String,
    pub listen: SocketAddr,
    /// Port used to reach other computers; [`PORT`] outside of tests.
    pub dial_port: u16,
    /// Whether the server accepts connections and reconnects to peers.
    pub enabled: bool,
}

#[derive(Clone)]
pub struct TextService {
    inner: Arc<Inner>,
}

struct Inner {
    identity: Identity,
    id: String,
    name: String,
    dial_port: u16,
    peers: Peers,
    state: Mutex<State>,
    enabled: AtomicBool,
    listener_bound: AtomicBool,
    unverified: AtomicUsize,
    on_event: Box<dyn Fn(Event) + Send + Sync>,
}

#[derive(Default)]
struct State {
    last_id: u64,
    links: HashMap<String, Vec<Link>>,
    history: HashMap<String, Vec<Entry>>,
    /// Connection of the computer that is being shown a code request.
    incoming: Option<TcpStream>,
    /// Connection waiting for the user to type the code.
    outgoing: Option<(TcpStream, String)>,
}

struct Link {
    id: u64,
    outbox: mpsc::Sender<Message>,
    stream: TcpStream,
}

impl State {
    /// Time based, so ids stay unique after a restart.
    fn next_id(&mut self) -> u64 {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
        self.last_id = now.max(self.last_id + 1);
        self.last_id
    }

    fn add(&mut self, peer: &str, entry: Entry) {
        let history = self.history.entry(peer.to_owned()).or_default();
        history.push(entry);
        if history.len() > MAX_HISTORY {
            history.remove(0);
        }
    }
}

/// Name of this computer as shown on others.
pub fn computer_name() -> String {
    gethostname::gethostname().to_string_lossy().into_owned()
}

impl TextService {
    pub fn start(config: Config, on_event: impl Fn(Event) + Send + Sync + 'static) -> Result<Self, String> {
        let identity = Identity::load_or_create(&config.dir.join("text-key.json"))?;
        let peers = Peers::load(config.dir.join("text-peers.json"))?;
        let service = Self {
            inner: Arc::new(Inner {
                id: id_of(&identity.public_key),
                identity,
                name: clean_name(&config.name),
                dial_port: config.dial_port,
                peers,
                state: Mutex::default(),
                enabled: AtomicBool::new(config.enabled),
                listener_bound: AtomicBool::new(false),
                unverified: AtomicUsize::new(0),
                on_event: Box::new(on_event),
            }),
        };
        if config.enabled {
            service.bind_and_listen(config.listen)?;
        }
        let reconnecting = service.clone();
        thread::spawn(move || {
            loop {
                reconnecting.reconnect();
                thread::sleep(RECONNECT_INTERVAL);
            }
        });
        Ok(service)
    }

    /// Whether the server accepts connections and reconnects to peers.
    pub fn enabled(&self) -> bool {
        self.inner.enabled.load(Ordering::Relaxed)
    }

    /// Turns the server on or off. Turning it off drops every connection and
    /// stops accepting new ones; turning it on binds the listen address again.
    /// The flag is set only when the bind succeeds, so a failed start leaves
    /// the server off.
    pub fn set_enabled(&self, on: bool, listen: SocketAddr) -> Result<(), String> {
        if on == self.enabled() {
            return Ok(());
        }
        if on {
            self.bind_and_listen(listen)?;
            self.inner.enabled.store(true, Ordering::Relaxed);
            self.reconnect();
        } else {
            self.inner.enabled.store(false, Ordering::Relaxed);
            let mut state = self.state();
            if let Some(stream) = state.incoming.take() {
                let _ = stream.shutdown(Shutdown::Both);
            }
            state.outgoing = None;
            for links in state.links.values_mut() {
                for link in links.drain(..) {
                    let _ = link.stream.shutdown(Shutdown::Both);
                }
            }
            state.links.clear();
        }
        self.emit(Event::Peers);
        Ok(())
    }

    fn bind_and_listen(&self, listen: SocketAddr) -> Result<(), String> {
        // The listener thread keeps the port bound while the server is off
        // (it just drops connections), so only the first start binds.
        if self.inner.listener_bound.swap(true, Ordering::Relaxed) {
            return Ok(());
        }
        match TcpListener::bind(listen) {
            Ok(listener) => {
                let listening = self.clone();
                thread::spawn(move || listening.listen(listener));
                Ok(())
            }
            Err(e) => {
                self.inner.listener_bound.store(false, Ordering::Relaxed);
                Err(format!("Shared text is off: port {} cannot be used ({e}).", listen.port()))
            }
        }
    }

    pub fn peers(&self) -> Vec<PeerStatus> {
        let peers = self.inner.peers.all();
        let state = self.state();
        let on = self.enabled();
        peers
            .into_iter()
            .map(|p| PeerStatus { online: on && state.links.contains_key(&p.id), id: p.id, name: p.name })
            .collect()
    }

    pub fn history(&self, peer: &str) -> Vec<Entry> {
        self.state().history.get(peer).cloned().unwrap_or_default()
    }

    /// Connects to the client at `address` (host name or IP) and starts pairing
    /// when the two computers do not know each other yet.
    pub fn open(&self, address: &str) -> Result<Opened, String> {
        if !self.enabled() {
            return Err("Shared text server is off. Turn it on to share text.".into());
        }
        if let Some(peer) = self.connect_known(address)? {
            return Ok(Opened::Connected { peer });
        }
        let pair = || -> io::Result<(TcpStream, Vec<u8>)> {
            let mut stream = self.dial(address)?;
            wire::write_header(&mut stream, Mode::Pair)?;
            wire::write_frame(&mut stream, self.inner.name.as_bytes())?;
            let answer = wire::read_frame(&mut stream)?;
            Ok((stream, answer))
        };
        let (stream, answer) = pair().map_err(|e| unreachable_message(address, &e))?;
        if answer.is_empty() {
            return Err("The other computer is already pairing. Try again in a moment.".into());
        }
        self.state().outgoing = Some((stream, address.to_owned()));
        Ok(Opened::CodeNeeded { name: clean_name(&String::from_utf8_lossy(&answer)) })
    }

    /// Finishes pairing with the code shown on the other computer.
    pub fn pair(&self, code: &str) -> Result<String, String> {
        let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
        if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
            return Err("The code has 6 digits.".into());
        }
        let (mut stream, address) =
            self.state().outgoing.take().ok_or("Pairing has expired. Start again.")?;
        let pair = || -> io::Result<Channel> {
            let key = wire::exchange_code(&mut stream, Role::Initiator, &code)?;
            wire::handshake(stream, Role::Initiator, &self.inner.identity.private_key, Some(key))
        };
        let channel = pair().map_err(|_| "Pairing failed: the code was wrong or has expired. Start again.")?;
        let greeted = self.greet(channel, &address, Role::Initiator, true).map_err(|e| e.to_string())?;
        greeted.ok_or_else(|| "The other computer refused to pair.".into())
    }

    /// Drops a pairing in progress, on whichever side it is.
    pub fn cancel_pairing(&self) {
        let mut state = self.state();
        state.outgoing = None;
        if let Some(stream) = state.incoming.take() {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }

    /// Adds a text. It is delivered at once or when the computer is back.
    pub fn send(&self, peer: &str, text: String) -> Result<(), String> {
        if !self.enabled() {
            return Err("Shared text server is off. Turn it on to share text.".into());
        }
        if text.trim().is_empty() {
            return Err("There is no text to send.".into());
        }
        if text.len() > wire::MAX_TEXT {
            return Err("The text is too long. The limit is 1 MB.".into());
        }
        if !self.inner.peers.contains(peer) {
            return Err("This computer is no longer paired.".into());
        }
        let mut state = self.state();
        let id = state.next_id();
        state.add(peer, Entry { id, mine: true, text: text.clone(), delivered: false });
        if let Some(link) = state.links.get(peer).and_then(|links| links.last()) {
            let _ = link.outbox.send(Message::Text { id, text });
        }
        Ok(())
    }

    pub fn forget(&self, peer: &str) -> Result<(), String> {
        self.inner.peers.remove(peer)?;
        let mut state = self.state();
        state.history.remove(peer);
        for link in state.links.remove(peer).unwrap_or_default() {
            let _ = link.stream.shutdown(Shutdown::Both);
        }
        Ok(())
    }

    /// `None` means that at least one side does not know the other.
    fn connect_known(&self, address: &str) -> Result<Option<String>, String> {
        let connect = || -> io::Result<Channel> {
            let mut stream = self.dial(address)?;
            wire::write_header(&mut stream, Mode::Known)?;
            wire::handshake(stream, Role::Initiator, &self.inner.identity.private_key, None)
        };
        let channel = connect().map_err(|e| unreachable_message(address, &e))?;
        if id_of(&channel.remote_key) == self.inner.id {
            return Err("This is the computer you are using now.".into());
        }
        self.greet(channel, address, Role::Initiator, false).map_err(|e| unreachable_message(address, &e))
    }

    fn dial(&self, address: &str) -> io::Result<TcpStream> {
        let mut last_error = io::Error::from(io::ErrorKind::NotFound);
        for target in (address, self.inner.dial_port).to_socket_addrs()? {
            match TcpStream::connect_timeout(&target, CONNECT_TIMEOUT) {
                Ok(stream) => {
                    stream.set_nodelay(true)?;
                    stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT))?;
                    stream.set_write_timeout(Some(HANDSHAKE_TIMEOUT))?;
                    return Ok(stream);
                }
                Err(e) => last_error = e,
            }
        }
        Err(last_error)
    }

    fn reconnect(&self) {
        if !self.enabled() {
            return;
        }
        let offline: Vec<_> = {
            let peers = self.inner.peers.all();
            let state = self.state();
            peers.into_iter().filter(|p| !state.links.contains_key(&p.id)).collect()
        };
        thread::scope(|scope| {
            for peer in &offline {
                scope.spawn(|| {
                    let _ = self.connect_known(&peer.address);
                });
            }
        });
    }

    fn listen(&self, listener: TcpListener) {
        for stream in listener.incoming() {
            let Ok(stream) = stream else {
                thread::sleep(Duration::from_millis(100));
                continue;
            };
            if self.inner.unverified.fetch_add(1, Ordering::Relaxed) >= MAX_UNVERIFIED {
                self.inner.unverified.fetch_sub(1, Ordering::Relaxed);
                continue;
            }
            let service = self.clone();
            thread::spawn(move || {
                let _ = service.accept(stream);
                service.inner.unverified.fetch_sub(1, Ordering::Relaxed);
            });
        }
    }

    fn accept(&self, mut stream: TcpStream) -> io::Result<()> {
        if !self.enabled() {
            return Ok(());
        }
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT))?;
        stream.set_write_timeout(Some(HANDSHAKE_TIMEOUT))?;
        let address = stream.peer_addr()?.ip().to_string();
        let pairing = wire::read_header(&mut stream)? == Mode::Pair;
        let channel = if pairing {
            self.accept_pairing(stream)?
        } else {
            wire::handshake(stream, Role::Responder, &self.inner.identity.private_key, None)?
        };
        self.greet(channel, &address, Role::Responder, pairing)?;
        Ok(())
    }

    fn accept_pairing(&self, mut stream: TcpStream) -> io::Result<Channel> {
        let name = clean_name(&String::from_utf8_lossy(&wire::read_frame(&mut stream)?));
        let code = new_code()?;
        let control = stream.try_clone()?;
        let busy = {
            let mut state = self.state();
            let busy = state.incoming.is_some();
            if !busy {
                state.incoming = Some(control);
            }
            busy
        };
        if busy {
            wire::write_frame(&mut stream, &[])?;
            return Err(io::ErrorKind::WouldBlock.into());
        }

        self.emit(Event::PairingRequest { name, code: code.clone() });
        let mut pair = || -> io::Result<Channel> {
            wire::write_frame(&mut stream, self.inner.name.as_bytes())?;
            stream.set_read_timeout(Some(PAIRING_TIMEOUT))?;
            let key = wire::exchange_code(&mut stream, Role::Responder, &code)?;
            stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT))?;
            wire::handshake(stream.try_clone()?, Role::Responder, &self.inner.identity.private_key, Some(key))
        };
        let result = pair();
        self.emit(Event::PairingClosed);
        if result.is_err() {
            let _ = stream.shutdown(Shutdown::Both);
            thread::sleep(PAIRING_COOLDOWN);
        }
        self.state().incoming = None;
        result
    }

    /// Exchanges names over a verified channel and puts it to use. The
    /// responder speaks first, so that its refusal always arrives.
    fn greet(&self, mut channel: Channel, address: &str, role: Role, pairing: bool) -> io::Result<Option<String>> {
        let id = id_of(&channel.remote_key);
        let accepted = id != self.inner.id && (pairing || self.inner.peers.contains(&id));
        let hello = Message::Hello { name: self.inner.name.clone() };
        if role == Role::Responder {
            channel.sender.send(if accepted { &hello } else { &Message::NotPaired })?;
        }
        if !accepted {
            return Ok(None);
        }
        let Message::Hello { name } = channel.receiver.receive()? else { return Ok(None) };
        if role == Role::Initiator {
            channel.sender.send(&hello)?;
        }
        self.inner
            .peers
            .save(&id, &clean_name(&name), address, role == Role::Initiator)
            .map_err(io::Error::other)?;
        self.run(channel, id.clone())?;
        Ok(Some(id))
    }

    fn run(&self, channel: Channel, peer: String) -> io::Result<()> {
        let Channel { mut sender, mut receiver, .. } = channel;
        receiver.stream.set_read_timeout(Some(SILENCE_LIMIT))?;
        let (outbox, queue) = mpsc::channel();
        let link_id = {
            let mut state = self.state();
            let id = state.next_id();
            for entry in state.history.get(&peer).into_iter().flatten().filter(|e| e.mine && !e.delivered) {
                let _ = outbox.send(Message::Text { id: entry.id, text: entry.text.clone() });
            }
            let link = Link { id, outbox: outbox.clone(), stream: receiver.stream.try_clone()? };
            state.links.entry(peer.clone()).or_default().push(link);
            id
        };
        self.emit(Event::Peers);

        let writing = receiver.stream.try_clone()?;
        thread::spawn(move || {
            loop {
                let message = match queue.recv_timeout(PING_INTERVAL) {
                    Ok(message) => message,
                    Err(RecvTimeoutError::Timeout) => Message::Ping,
                    Err(RecvTimeoutError::Disconnected) => break,
                };
                if sender.send(&message).is_err() {
                    break;
                }
            }
            let _ = writing.shutdown(Shutdown::Both);
        });

        let service = self.clone();
        thread::spawn(move || {
            while let Ok(message) = receiver.receive() {
                service.handle(&peer, message, &outbox);
            }
            let _ = receiver.stream.shutdown(Shutdown::Both);
            {
                let mut state = service.state();
                if let Some(links) = state.links.get_mut(&peer) {
                    links.retain(|link| link.id != link_id);
                    if links.is_empty() {
                        state.links.remove(&peer);
                    }
                }
            }
            service.emit(Event::Peers);
        });
        Ok(())
    }

    fn handle(&self, peer: &str, message: Message, outbox: &mpsc::Sender<Message>) {
        match message {
            Message::Text { id, text } if text.len() <= wire::MAX_TEXT => {
                let is_new = {
                    let mut state = self.state();
                    // A text is sent again when its confirmation got lost.
                    let known = state.history.get(peer).is_some_and(|h| h.iter().any(|e| !e.mine && e.id == id));
                    if !known {
                        state.add(peer, Entry { id, mine: false, text, delivered: true });
                    }
                    !known
                };
                let _ = outbox.send(Message::Ack { id });
                if is_new {
                    self.emit(Event::Received { peer: peer.to_owned() });
                }
            }
            Message::Ack { id } => {
                if let Some(entry) = self
                    .state()
                    .history
                    .get_mut(peer)
                    .and_then(|history| history.iter_mut().find(|e| e.mine && e.id == id))
                {
                    entry.delivered = true;
                }
                self.emit(Event::Delivered { peer: peer.to_owned() });
            }
            _ => {}
        }
    }

    /// Must not be called while the state is locked: the handler may call back.
    fn emit(&self, event: Event) {
        (self.inner.on_event)(event);
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.inner.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn new_code() -> io::Result<String> {
    let number = getrandom::u64().map_err(|e| io::Error::other(e.to_string()))? % 1_000_000;
    Ok(format!("{number:06}"))
}

fn clean_name(name: &str) -> String {
    let name: String = name.chars().filter(|c| !c.is_control()).take(MAX_NAME).collect();
    match name.trim() {
        "" => "Unnamed computer".into(),
        name => name.into(),
    }
}

fn unreachable_message(address: &str, error: &io::Error) -> String {
    format!(
        "Could not reach TailRemote Client on {address}. It has to be running there, and the firewall has to allow port {PORT}. ({error})"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    struct Computer {
        service: TextService,
        events: mpsc::Receiver<Event>,
    }

    fn free_port() -> u16 {
        TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
    }

    fn start(name: &str, listen: u16, dial_port: u16) -> Computer {
        let dir = std::env::temp_dir().join(format!("tailremote-text-{name}-{listen}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (sender, events) = mpsc::channel();
        let config = Config { dir: &dir, name: name.into(), listen: ([127, 0, 0, 1], listen).into(), dial_port, enabled: true };
        let service = TextService::start(config, move |event| {
            let _ = sender.send(event);
        })
        .unwrap();
        Computer { service, events }
    }

    fn two_computers() -> (Computer, Computer) {
        let (a, b) = (free_port(), free_port());
        (start("A", a, b), start("B", b, a))
    }

    fn wait_for(what: &str, condition: impl Fn() -> bool) {
        let start = Instant::now();
        while !condition() {
            assert!(start.elapsed() < Duration::from_secs(10), "timed out: {what}");
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn shown_code(computer: &Computer) -> String {
        loop {
            match computer.events.recv_timeout(Duration::from_secs(10)).unwrap() {
                Event::PairingRequest { code, .. } => return code,
                _ => continue,
            }
        }
    }

    fn pair(a: &Computer, b: &Computer) -> (String, String) {
        assert_eq!(a.service.open("127.0.0.1").unwrap(), Opened::CodeNeeded { name: "B".into() });
        let b_id = a.service.pair(&shown_code(b)).unwrap();
        wait_for("B sees A", || b.service.peers().iter().any(|p| p.online));
        (b.service.peers()[0].id.clone(), b_id)
    }

    #[test]
    fn both_computers_see_texts_from_either_side() {
        let (a, b) = two_computers();
        let (a_id, b_id) = pair(&a, &b);

        let long = "zażółć \u{1}\n".repeat(60_000);
        a.service.send(&b_id, long.clone()).unwrap();
        wait_for("B has the text", || b.service.history(&a_id).len() == 1);
        assert_eq!(b.service.history(&a_id)[0].text, long);
        wait_for("A knows it arrived", || a.service.history(&b_id)[0].delivered);

        b.service.send(&a_id, "reply".into()).unwrap();
        wait_for("A has the reply", || a.service.history(&b_id).len() == 2);
        assert!(!a.service.history(&b_id)[1].mine);

        assert!(a.service.send(&b_id, " \n".into()).is_err());
        assert!(a.service.send(&b_id, "x".repeat(wire::MAX_TEXT + 1)).is_err());
    }

    #[test]
    fn a_wrong_code_does_not_pair() {
        let (a, b) = two_computers();
        a.service.open("127.0.0.1").unwrap();
        let wrong = if shown_code(&b) == "123456" { "654321" } else { "123456" };
        assert!(a.service.pair(wrong).is_err());
        assert!(a.service.peers().is_empty());
        assert!(b.service.peers().is_empty());
        assert!(a.service.pair(wrong).is_err(), "a code can be tried only once");
    }

    #[test]
    fn a_text_written_while_offline_arrives_once_after_reconnecting() {
        let (a, b) = two_computers();
        let (a_id, b_id) = pair(&a, &b);
        for link in &a.service.state().links[&b_id] {
            link.stream.shutdown(Shutdown::Both).unwrap();
        }
        wait_for("both are offline", || {
            !a.service.peers()[0].online && !b.service.peers()[0].online
        });

        a.service.send(&b_id, "later".into()).unwrap();
        assert!(!a.service.history(&b_id)[0].delivered);
        assert_eq!(a.service.open("127.0.0.1").unwrap(), Opened::Connected { peer: b_id.clone() });
        a.service.open("127.0.0.1").unwrap();
        wait_for("delivered", || a.service.history(&b_id)[0].delivered);
        thread::sleep(Duration::from_millis(200));
        assert_eq!(b.service.history(&a_id).len(), 1);
    }

    #[test]
    fn a_forgotten_computer_has_to_pair_again() {
        let (a, b) = two_computers();
        let (a_id, _) = pair(&a, &b);
        b.service.forget(&a_id).unwrap();
        wait_for("A is disconnected", || !a.service.peers()[0].online);
        assert!(matches!(a.service.open("127.0.0.1").unwrap(), Opened::CodeNeeded { .. }));
        assert!(b.service.peers().is_empty());
    }

    #[test]
    fn turning_the_server_off_drops_connections_and_stops_sharing() {
        let (a, b) = two_computers();
        let (a_id, b_id) = pair(&a, &b);
        let b_listen: SocketAddr = ([127, 0, 0, 1], b.service.inner.dial_port).into();

        a.service.set_enabled(false, b_listen).unwrap();
        assert!(!a.service.enabled());
        wait_for("B sees A offline", || !b.service.peers()[0].online);
        assert!(a.service.send(&b_id, "while off".into()).is_err());
        assert!(a.service.open("127.0.0.1").is_err());

        a.service.set_enabled(true, b_listen).unwrap();
        assert!(a.service.enabled());
        wait_for("B sees A online again", || b.service.peers()[0].online);
        a.service.send(&b_id, "back on".into()).unwrap();
        wait_for("B has the text", || b.service.history(&a_id).len() == 1);
    }

    #[test]
    fn a_computer_does_not_pair_with_itself() {
        let port = free_port();
        let a = start("Self", port, port);
        assert!(a.service.open("127.0.0.1").unwrap_err().contains("you are using"));
    }
}
