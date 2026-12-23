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
- Each host has **QR** and **Copy link** buttons: the QR code and the copied
  link carry the host address (e.g. `http://192.168.1.5:7444`), so another
  device can connect by scanning or pasting it. The passcode is not in the
  link; it is entered on the host's own page.
- Only tried on Windows so far. Linux, macOS and Android are untested; there is
  no Android project yet.
- The passcode is entered on the host's own page. The client does not store it;
  the sign-in cookie stays in the WebView profile.

## Clipboard in sessions

Browsers hide the clipboard from plain HTTP pages, which Direct Network uses.
On Windows the client lifts this for the host being opened, in a separate
WebView2 profile per host. WebView2 still asks before a page reads the
clipboard. On other systems the limitation remains.

## Layout

- `core/`: addresses, discovery, saved hosts. No UI dependencies.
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
