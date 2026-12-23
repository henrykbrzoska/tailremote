# TailRemote client (Tauri)

This is the **TailRemote client** — the viewer side of TailRemote, living in
the TailRemote repository next to the hosts (`windows/`, `linux/`, `macos/`)
and the shared engine (`tailrtc/`). It is not a separate program and not part
of any development tooling: it is the app a person runs on their own computer
or phone to connect to a TailRemote host.

Prototype of a client for desktops and Android. It lists computers running
TailRemote and opens each session in its own window, or on Android in place of
the list. The session is the web UI served by the host, so hosts need no
changes.

## Status

- Finds hosts on the local network (mDNS) and in the tailnet (`tailscale status`).
- Connects by address or by pasted sign-in link, and remembers hosts.
- Each host has **QR** and **Copy link** buttons: the QR code and the copied
  link carry the host address (e.g. `http://192.168.1.5:7444`), so another
  device can connect by scanning or pasting it. The passcode is not in the
  link; it is entered on the host's own page.
- Tried on Windows and Android. Linux and macOS are untested.
- The passcode is entered on the host's own page. The client does not store it;
  the sign-in cookie stays in the WebView profile.

## Clipboard in sessions

Browsers hide the clipboard from plain HTTP pages, which Direct Network uses.
On Windows the client lifts this for the host being opened, in a separate
WebView2 profile per host. WebView2 still asks before a page reads the
clipboard. On other systems the limitation remains.

## Android

- Android does not let apps list the tailnet, so the Tailscale section stays
  empty. Turn on the Tailscale app and enter the computer's full name
  (`pc.tailnet.ts.net`) or paste its link. Hosts on the local network are found
  over mDNS as on desktops.
- From Android 17 on, the app asks for access to the local network. Without it,
  neither discovery nor connections to local addresses work.
- Back leaves full screen first, then the host, then the app.
- Plain HTTP is allowed, because Direct Network hosts have no certificate.

## Layout

- `core/`: addresses, discovery, saved hosts. No UI dependencies.
- `app/`: Tauri application and session windows.
- `app/gen/android/`: Android project. It holds changes made by hand, so do not
  run `tauri android init` over it.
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

### Android

Needs, besides Rust:

- JDK 17, with `JAVA_HOME` pointing at it
- Node.js: the Gradle build calls the Tauri CLI through `npx`
- Android SDK with platform 37 and an NDK (28.2.13676358 is known to work), with
  `ANDROID_HOME` and `NDK_HOME` set
- the Rust targets: `rustup target add aarch64-linux-android x86_64-linux-android`

```sh
cd app
npx @tauri-apps/cli@2 android build --debug --apk --target aarch64    # phone
npx @tauri-apps/cli@2 android build --debug --apk --target x86_64     # emulator
```

The APK lands in `app/gen/android/app/build/outputs/apk/universal/debug/`. Each
build replaces the previous one there. Install it with `adb install -r`.

Without `--debug` you get a release build in `universal/release/`. It is unsigned
and will not install until a key is set up. Create one once and keep a backup:
updates only install over a version signed with the same key.

```sh
keytool -genkeypair -v -keystore app/gen/android/release.jks -alias tailremote \
  -keyalg RSA -keysize 4096 -validity 10000
```

Then describe it in `app/gen/android/keystore.properties`. `storeFile` is relative
to that directory. Git ignores both files.

```properties
storeFile=release.jks
storePassword=...
keyAlias=tailremote
keyPassword=...
```

Before a release, raise the version in both `Cargo.toml` and
`app/tauri.conf.json`. Android takes it from the latter and refuses downgrades.
