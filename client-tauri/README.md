# TailRemote client (Tauri)

This is the **TailRemote client** — the viewer side of TailRemote, living in
the TailRemote repository next to the hosts (`windows/`, `linux/`, `macos/`)
and the shared engine (`tailrtc/`). It is not a separate program and not part
of any development tooling: it is the app a person runs on their own computer
or phone to connect to a TailRemote host.

Prototype of a desktop client. It lists computers running TailRemote and opens
each session in its own window. The session is the web UI served by the host,
so hosts need no changes.

## Status

- Finds hosts on the local network (mDNS) and in the tailnet (`tailscale status`).
- Connects by address or by pasted sign-in link, and remembers hosts.
- Shares text between two computers that both run the client (see below).
- Only tried on Windows so far. Linux, macOS and Android are untested; there is
  no Android project yet.
- The passcode is entered on the host's own page. The client does not store it;
  the sign-in cookie stays in the WebView profile.

## Shared text

Press **Text** next to a computer and enter the six-digit code it shows. After
that, text pasted on either computer appears on both. The client has to be
running on both, and the firewall has to allow TCP port 7445.

The shared text server can be turned off with the **Shared text server**
switch on the host list. While it is off, the client accepts no connections,
does not reconnect to paired computers and cannot send text; paired computers
and history stay on disk. The switch is remembered across restarts
(`text-settings.json` in the app's config directory).

- Paired computers reconnect on their own. Text shared while one is offline is
  delivered once both clients run again.
- Texts are kept in memory only and disappear when the client is closed. The
  limit is 1 MB per text.
- The connection is encrypted (Noise XX); the code is checked with SPAKE2, so it
  is never sent and each code allows one attempt.
- The device key and the paired computers are in `text-key.json` and
  `text-peers.json` in the app's config directory.

To try it on one machine, run the app and
`cargo run -p tailremote-client-core --example text_peer`, then enter
`127.0.0.2` in the app and press **Text**.

## Clipboard in sessions

Browsers hide the clipboard from plain HTTP pages, which Direct Network uses.
On Windows the client lifts this for the host being opened, in a separate
WebView2 profile per host. WebView2 still asks before a page reads the
clipboard. On other systems the limitation remains.

## Layout

- `core/`: addresses, discovery, saved hosts, shared text. No UI dependencies.
- `app/`: Tauri application and session windows.
- `ui/`: the host list, plain HTML/CSS/JS without a build step.

Session windows show pages from other computers, so they get no access to app
commands: `app/build.rs` lists the commands and `app/capabilities/main.json`
grants them to the host list only. Add new commands in both places.

## Build

Needs Rust and, on Windows, the MSVC build tools and WebView2.

```sh
cargo run -p tailremote-client    # run
cargo test --workspace            # test
cd app && npx @tauri-apps/cli@2 build    # installer, in target/release/bundle
```
