# Tether

A small end-to-end encrypted messenger: texts, files, voice messages,
reactions and replies, and voice and video calls with screen sharing, sound
included, on Linux, Windows, Android and iPhone.

## Get Tether

- **iPhone and iPad**: on the [App Store](https://apps.apple.com/app/id6843773341).
- **Android** (8 or newer): the `.apk` of the
  [newest release](https://github.com/5TN1rcZRS79VAEFuUCRB/tether/releases/latest).
  Open it on the phone, and allow your browser to install apps when it asks.
- **Windows** (10 or 11): the `setup.exe` of the
  [newest release](https://github.com/5TN1rcZRS79VAEFuUCRB/tether/releases/latest).
- **Linux** (Debian 13, Ubuntu 25.04, Fedora 42, Arch or newer): the
  `linux-x86_64.tar.gz` of the
  [newest release](https://github.com/5TN1rcZRS79VAEFuUCRB/tether/releases/latest).
  Unpack it and run the `install.sh` in it.

Pick a username, and that's an account: no phone number, no email address.
From then on Tether updates itself. To use it on a second device, choose to
link it there rather than making another account; your history comes along.

Tether is young, but in daily use. Every app has chats, groups, voice messages,
voice and video calls and screen sharing (iPhones and iPads can watch one, but
not share theirs yet), and rings while closed. A recovery key restores your
account if you lose all your devices. You can change your username once a week;
the old one stays yours for 30 days, so nobody can pose as you.

See the [privacy policy](PRIVACY.md) for what the server keeps.

## How it works

- **Messages** are encrypted with [MLS](https://www.rfc-editor.org/rfc/rfc9420)
  (via [OpenMLS](https://github.com/openmls/openmls)). Every conversation,
  one-to-one or group, is an MLS group holding every device of every member.
  The server sees who talks to whom, but not what they say.
- **Accounts** have an identity key that signs a certificate for each device.
  A new device is linked by typing the 12-digit code it shows on one you
  already have. Half of the code never goes to the server: the two devices
  run a password check with it (SPAKE2), so the server can't step in
  between. The account page lists your devices and when each was last used. One
  you lost can be removed there: it's signed out at once, and everyone's
  conversations go on without it. You can sign out a device itself too, which
  erases what's on it. Compare safety
  numbers to be sure you're talking to the right person.
- **Group changes** are signed but not encrypted, so the server can check them
  and keep one order: the first change for each epoch wins, and the other
  device catches up and tries again. A device that missed a change can't read
  what comes after it. It finds that out by asking the server, and then asks
  the others, encrypted, to put it back in; what it had to say waits until
  then.
- **No connection?** Messages and files wait on the device and go by
  themselves, in order, once the server can be reached, for up to a day. A
  phone does that with the app closed, too (an iPhone when it sees fit).
  Any that still weren't sent say so, also in the chat list and with a
  notification, and one tap tries them again. Reactions, edits and deletions
  show at once and reach the others the same way, and a group you leave is
  left at once, on all your devices; the others hear of it when they can. When
  two of your devices edit a message or react to it at about the same time,
  the later one counts everywhere.
- **Files** are encrypted on the device before upload; the key travels inside
  the encrypted message. The app says how far a transfer is, and a download that
  broke off goes on from where it was. Photos and videos go without the place
  they were taken at, and otherwise as they are. A file can be 100 MB; phones
  make a longer video just small enough, in the ordinary colours if it was
  filmed in HDR. What you picked stays with its chat until you send it.
- **Calls** run through [LiveKit](https://livekit.io) with end-to-end
  encryption. The media key comes from the conversation's MLS state, and
  changes whenever members do. The server only hands call tokens to members.
  Your own picture sits in a corner you can drag it to, a shared screen gets
  the room by itself, and whoever is talking has a green ring. On a computer,
  keys of your choice mute and deafen you while a game has the keyboard. On
  Android, someone's picture stays in a small window when you go to another
  app.
- **On the device**, everything is kept in a SQLCipher database whose key lives
  in the platform's key store.
- **Notifications** say what a message says, show its photo and who it's from,
  and can be answered or marked as read where they are. They change when the
  message is edited, and go when it's deleted or read on another device.
  Reactions to your messages, and mentions in groups you muted, count too;
  what they show is up to you, on each device: name and message, just the
  name, or neither. A missed call offers to call back. On the desktop, Do Not
  Disturb (in the main menu, and the tray's) keeps them and the ringing away
  for a while, and on Windows only what's meant for you makes a sound while a
  game or a film has the whole screen. Push notifications
  only wake the app and carry nothing but ids.
- **Finding your way**: the box over the chats finds them by name or by who's
  in them, finds people from your groups (on the desktop), finds messages in
  all of them by their words, and starts a chat
  with a username you haven't talked to yet. Someone who isn't here can be
  sent an invitation from a new chat, or from the account page on the phones.
  What you were writing stays in its chat, also after the app was closed (in
  the same encrypted database), lines mark each day and what's new, a chat
  with a lot unread opens where you left off, and a chat's name at the top
  opens its details: who's in it, a search of just that chat, every photo,
  file and link in it, safety numbers, leaving and blocking.
  A chat can be muted for an hour, eight hours, a week, or until you turn it
  back on. Messages can be sent on to other chats, and photos and videos open
  on the whole screen, to swipe through and save. Typing `@` in a group offers
  the people in it, and a message's menu (on the desktop, pointing at a
  reaction) says who reacted. People you blocked are listed in the settings, to let back
  in, and a group you're no longer in can be deleted from the list.
  On the phones, hold a chat to pin it, mute it or mark it
  as unread, or drag it to the side to mark it as read or to mute it. Drag a message
  sideways to answer it (to the right on Android, to the left on iPhones and
  iPads), hold one to react, and tap one for its time. An answer can be text,
  pictures, files or a voice message. On Android, hold the microphone to record
  one and let go to send it: slide away to cancel, or up to let go without
  sending yet, as a tap does. Voice messages in a row play one after
  the other, up to twice as fast. What you pin, mute or mark
  as unread is kept on that device alone. Other Android apps can share
  pictures, files and text into a chat; the first few are in the share sheet itself. On the desktop,
  point at a message for its buttons, drop files on a chat to send them, and
  press Ctrl+? for the keyboard shortcuts.
  The list there says where there's a call to join and where someone mentioned you.
  Pinned chats go where you drag them.
  The chat that was open when you quit is open again the next time.
  Searching happens on the device, in its encrypted database: the server never
  hears what you look for.
- **Updates**: the apps ask their own Tether server about newer versions, not
  GitHub, every hour. On Windows and Linux a new one comes by itself and is
  put in place while the window is closed or nobody's at the computer, never
  in a call; a banner by the chats does it right away. On Android the banner
  gets and installs it, and Apple updates iPhones. An app
  only takes a version signed with the project's key, which neither the
  server nor GitHub has (`core/src/update.rs`).
- **Formatting**: messages are sent as typed, and shown with the part of
  Markdown that suits chat (`**bold**`, `*italic*`, `~~struck~~`, `` `code` ``,
  code blocks, `> ` quotes and lists). The core works it out
  (`core/src/markup.rs`), so every app shows it alike; previews and
  notifications leave the markers out.

## Layout

| Folder        | What                                                                 |
|---------------|----------------------------------------------------------------------|
| `proto/`      | Types shared by the server and clients: the HTTP API, device certificates |
| `server/`     | The server: accounts, delivery, attachments, call tokens (axum + SQLite) |
| `core/`       | The client core every app uses: keys, MLS, storage, sync, calls      |
| `tools/cli/`  | `tether-cli`, a terminal client for testing and for bots             |
| `voice/`      | Takes the noise out of the desktop app's microphone                  |
| `desktop/`    | The Linux and Windows app (GTK 4 + libadwaita)                       |
| `ffi/`        | The core for the phone apps, through UniFFI (Kotlin, Swift)          |
| `android/`    | The Android app (Kotlin + Jetpack Compose)                           |
| `ios/`        | The iPhone and iPad app (SwiftUI)                                    |

## Running the server

```sh
cp server/tether.example.toml tether.toml   # then edit it
cargo run --release -p tether-server -- --config tether.toml serve
```

Or with Docker:

```sh
docker build -f server/Dockerfile -t tether-server .
docker run -v ./tether.toml:/etc/tether/tether.toml:ro -v tether-data:/data -p 127.0.0.1:8095:8095 tether-server
```

A new version opens the old one's database and upgrades it. Stopping the
server (`docker stop`) lets it finish what it's doing.

Against spam, sign-ups are limited per address and per hour overall, a new
account can only start conversations with a few new people a day, and
strangers' first messages arrive as requests. An account that asks for far
more than the apps do has to wait, and for each device only so much is kept
(`inbox_items`, and 512 MB at most; the oldest messages go first). Admin
commands (`ban`, `unban`, `delete`, `reports`, `resolve`, `invite`,
`signups`, `recent`, `stats`):

```sh
tether-server --config tether.toml admin --help
```

## Trying it from a terminal

```sh
cargo build -p tether-cli
tether-cli --server http://127.0.0.1:8095 --data alice register alice
tether-cli --server http://127.0.0.1:8095 --data bob register bob
tether-cli --data alice dm bob
tether-cli --data alice send bob hello
tether-cli --data bob read alice
tether-cli --data bob username bobby   # a new username, once a week at most
```

### Bots

`tether-cli --data DIR rpc` lets another program drive a device: one
JSON-RPC 2.0 object per line on stdin and stdout. It can list chats, send
texts and files, fetch files, react, show typing and accept requests, and
after `watch.subscribe` new messages arrive as `message` notifications. The
methods are listed at the top of [`tools/cli/src/rpc.rs`](tools/cli/src/rpc.rs).

## The desktop app

It needs GTK 4.14+, libadwaita 1.7+, GStreamer, PipeWire, and clang to build
WebRTC (on Arch: `pacman -S gtk4 libadwaita gstreamer gst-plugins-base
gst-plugins-good gst-libav gst-plugin-pipewire pipewire clang`). Cameras and
sharing a single window need gst-plugins-good; playing videos needs gst-libav.

```sh
cargo run -p tether-desktop --release
```

To install it for your user, with a launcher entry and icon, run
`desktop/linux/install.sh` (it builds first; files go under `~/.local`).
Without building: releases have an archive for Linux (`linux-x86_64.tar.gz`)
to unpack and install with the `install.sh` in it. It runs on Debian 13,
Ubuntu 25.04, Fedora 42, Arch and anything newer. Installed either way, Tether
then updates itself. `desktop/linux/bundle.sh` makes that archive, with Docker.

The local database key is kept in the system keyring (GNOME Keyring, KWallet
or any Secret Service). To try several accounts on one machine, give each a
profile: `TETHER_PROFILE=second cargo run -p tether-desktop`. To use a server
of your own, start it with `TETHER_SERVER=http://127.0.0.1:8095`.

Files picked with the paperclip, or pictures and files pasted with Ctrl+V,
wait above the message box until you send; what you type goes with them as
their caption. The phone apps work the same way, also with GIFs and pictures
that come from the keyboard. GIFs move in the chat and on the whole screen,
unless animations are turned off on the device.

Calls use the microphone and speakers through PulseAudio or PipeWire: the
system's default ones, or those chosen in Settings, under Sound, where both can
be tried. A call that's on follows a change there, and while a chosen one isn't
plugged in, calls use the default. Ringing and the app's other sounds always
come from the default speakers.

Each call's media is encrypted with a key only the conversation's devices can
derive; a person whose device can't decrypt shows as "Can't decrypt" in the
call window. Click someone to make them large, or double-click for full
screen, where the buttons hide until the mouse moves. The shortcuts, such as
Ctrl+M to mute, are listed under Keyboard Shortcuts.

The microphone is cleaned of echo and noise, and brought to an even level, on
the computer itself. The noise is removed by
[DeepFilterNet](https://github.com/Rikorose/DeepFilterNet), a small neural
network built into the app; a computer too slow for it falls back to WebRTC's
simpler noise suppression. It takes music for noise too: to play some into a
call, through a virtual cable for instance, turn off Remove Background Noise in
Settings, Sound. Taking out the echo costs some of the voice while others
talk, so it's only done where the microphone really hears the speakers; with
headphones on, the voice is left as it is. Every packet of sound also carries
copies of the two before it, so a poor connection is heard much less.

Screen sharing goes through the desktop's screen-cast portal, so the system
asks which screen or window to share. The sound of every app on the computer
goes along with it, except Tether's own (so nobody hears themselves back). A
small helper, `tether-sound`, captures it from PipeWire; it's built alongside
`tether` and must sit next to it.

### On Windows

The same app builds with the MSVC toolchain. `desktop/windows/deps.ps1`
downloads and checks GTK 4 with libadwaita, GStreamer and a prebuilt WebRTC,
then sets up the environment for the current PowerShell session (it needs
the Visual Studio Build Tools):

```powershell
. desktop\windows\deps.ps1
cargo run -p tether-desktop --release
```

To make the installer, bundle the app with everything it loads, then build
it with [Inno Setup](https://jrsoftware.org/isinfo.php) 6. CI does this on
every push and keeps the result as a download on the run.

```powershell
desktop\windows\bundle.ps1
iscc /DVersion=0.2.52 desktop\windows\tether.iss
```

It installs for the current user, without an administrator prompt, and
upgrading or uninstalling keeps your account and messages.

`tools/sign-release.sh VERSION FILE...` signs the installer, the APK and the
archive for Linux. Publish a release with those three and their `.sig` files
at once (`gh release create` takes them all): a file without one opens in the
browser, where the app would have updated itself.

The database key is sealed with Windows' own data protection for your user
account. Screen sharing shows Tether's own list of screens and windows; the
sound of everything on the computer except Tether goes along with it. HDR
screens are shared at the brightness Windows shows ordinary windows at
(needs Direct3D 12; without it they come out too bright).

During a call, the few threads a voice goes through run before everything
else, so it also arrives whole behind a game that takes every processor, and
Windows is kept from slowing the app down while its window is out of sight.

## The Android app

It needs JDK 21, the Android SDK with NDK 28.2.13676358 and the
`android-37.1` platform, Rust's `aarch64-linux-android` and
`x86_64-linux-android` targets, and `cargo install cargo-ndk`. Then:

```sh
cd android
./gradlew assembleDebug
```

Gradle builds the Rust core for the phone and generates its Kotlin bindings
on the way. The database key is sealed by a key in the Android Keystore, so
it never leaves the phone.

APKs come out one per CPU type (`arm64-v8a` for phones, `x86_64` for the
emulator); `-PforEmulator` builds only the latter, in a third of the time. `./gradlew assembleRelease` signs with the key described in
`~/.config/tether-release/signing.properties` (`storeFile`, `storePassword`,
`keyAlias`, `keyPassword`); keep that key safe, since updates must be signed
with the same one.

### Push

Without push, Android only hears about messages and calls while Tether is
open. To wake it otherwise, create a Firebase project with an Android app
for `xyz.t3500000.tether`, then:

- put its `google-services.json` in `android/app/` (it stays out of git) or in
  `~/.config/tether-release/`, and
- give the server a service account key (Project settings → Service
  accounts → Generate new private key) with `fcm_credentials` under `[push]`
  in `tether.toml`.

Pushes carry nothing but "check your inbox" or "a call is ringing". The
phone then fetches and decrypts everything itself, so Google never sees who
wrote what, or to whom.

## The iPhone and iPad app

It needs a Mac with Xcode, Rust's iOS targets and
[XcodeGen](https://github.com/yonaskolb/XcodeGen):

```sh
sh ios/core.sh                      # the core and its Swift bindings
xcodegen --spec ios/project.yml     # then open ios/Tether.xcodeproj
bash ios/test.sh iPhone             # UI tests against a local server
```

CI builds it on every push to main and checks signing up and chatting on an
iPhone simulator. Before a release, `gh workflow run ios.yml -f full=true` runs
every test on an iPhone and an iPad and builds the app for real devices
(unsigned); `ios/testflight.py RUN_ID --upload` signs that build and sends it to
TestFlight, with keys that stay off GitHub, and
`ios/appstore.py VERSION NOTES.md` sends it on to App Store review. Calls ring
through CallKit, and notifications come through Apple's push service, which
carries ids only. A notification service extension (`ios/NotificationService`)
fetches and decrypts each message as its push arrives, even when Tether was
swiped away, and shows it with the sender's picture. It shares the account
with the app through the App Group `group.xyz.t3500000.tether`, so signing
needs a second profile, `notifications.mobileprovision`, for
`xyz.t3500000.tether.notifications`.

## Tests

```sh
cargo test --workspace
```

The integration tests in `core/tests/` start a real server on a temporary
database and check, among other things, that several people and devices can
all read each other, that racing group changes both land, that offline
devices catch up, and that no message text or file content can be found in
the server's files.

`core/tests/chaos.rs` has four people do things at random over connections
that lose requests and answers, on devices that get restarted and sometimes
miss a change to a group, and checks that everyone ends up with the same
chats. `CHAOS_SEED=7` has it do others,
`CHAOS_STEPS=500` more of them.

CI builds pushes to `main` on the project's own server: Linux and Android
jobs on runners labelled `tether-arch`, and the Windows build in a Windows
VM (`tether-win`) that is started for the one job and thrown away after.
Pull requests, which anyone can open, build on GitHub's machines, as do the
iPhone builds.

## License

Tether is free software under the [GNU Affero General Public License,
version 3](LICENSE) (AGPL-3.0-only). If you run a changed version of the
server for other people, you must offer them its source code.

## Contributing

By sending a contribution, you agree that it's licensed under the AGPL-3.0,
and that the project's owner may also publish it under other terms (for
example, so the apps can be offered in app stores).
