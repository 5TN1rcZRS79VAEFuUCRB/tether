# Building Tether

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
| `design/`     | Draws the icon, and makes the signs and letters the apps use         |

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
or any Secret Service). It's only made while there's no database: one that
isn't found later is in another keyring. To try several accounts on one machine, give each a
profile: `TETHER_PROFILE=second cargo run -p tether-desktop`. To use a server
of your own, start it with `TETHER_SERVER=http://127.0.0.1:8095`.

Files picked with the paperclip, or pictures and files pasted with Ctrl+V,
wait above the message box until you send; what you type goes with them as
their caption. So does a pasted text that's too long for one message: it turns
into a text file. The phone apps work the same way, also with GIFs and pictures
that come from the keyboard. GIFs move in the chat and when they're opened,
unless animations are turned off on the device.

Calls use the microphone and speakers through PulseAudio or PipeWire: the
system's default ones, or those chosen in Settings, under Calls, where both can
be tried. A call that's on follows a change there, and while a chosen one isn't
plugged in, calls use the default. Ringing and the app's other sounds always
come from the default speakers.

Each call's media is encrypted with a key only the conversation's devices can
derive; a person whose device can't decrypt shows as "Can't decrypt" in the
call window. Click someone's video to make it large, or double-click it for full
screen, where the buttons hide until the mouse moves. The shortcuts, such as
Ctrl+M to mute, are listed under Keyboard Shortcuts.

The microphone is cleaned of echo and noise, and brought to an even level, on
the computer itself. The noise is removed by
[DeepFilterNet](https://github.com/Rikorose/DeepFilterNet), a small neural
network built into the app: `voice/model` has it as its author published it, the
build turns that into tables, and `voice/src/model` works with them. A computer
too slow for it falls back to WebRTC's simpler noise suppression. It takes music
for noise too, so what comes through a virtual cable (VB-Cable, Voicemeeter,
Voicemod and others, by their names in `desktop/src/cable.rs`) is sent as it is,
in stereo; Settings, Calls has switches of its own for that. Taking out the echo
costs some of the voice while others talk, so it's only done where the
microphone really hears the speakers; with headphones on, the voice is left as
it is. Every packet of sound also carries copies of the two before it, so a poor
connection is heard much less.

Screen sharing goes through the desktop's screen-cast portal, so the system
asks which screen or window to share. A portal that was started before anybody
logged in never finds the part of the desktop that does the asking; Tether has
systemd start it again then. The sound of every app on the computer goes along
with a share, except Tether's own (so nobody hears themselves back). A small
helper, `tether-sound`, captures it from PipeWire; it's built alongside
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
iscc /DVersion=0.3.10 desktop\windows\tether.iss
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

Windows has no pictures of a game's window while the game has the screen to
itself. Tether captures the screen then, and shows nothing of it as soon as
anything else can be seen there. Games that do that through OpenGL can't be
captured by any program since Windows 11 24H2: the others see a card that says
so (`design/cards/hidden-game.py` draws it), and whoever shares is told that a
borderless window helps.

The window has Windows' own frame around Tether's title bar, so it snaps to
halves and quarters of the screen, shows the layouts over its maximise button
and opens where it was last time (`desktop/src/frame.rs`).

Between 100 and 200 % GTK enlarges only the text there. The rest is done here:
sizes in the code are those at 100 % and go through `px()`
(`desktop/src/zoom.rs`), and so do those in the styles. What stands among
letters and is as large as them goes through `among_letters()`: people can have
those larger on Linux, too. Pango shows boxes for
some emoji (❤️, ☀️) on Windows; `desktop/src/fonts.rs` helps it.

During a call, the few threads a voice goes through run before everything
else, so it also arrives whole behind a game that takes every processor, and
Windows is kept from slowing the app down while its window is out of sight.

### How it looks

One line ties everybody together: on the first page, through a chat, round the
people in a call. `desktop/src/look/line.rs` moves it, `knot.rs` ties it round
the pictures, and `ios/Tether/Look` has the same for the iPhone, the folder
`look` of the Android app for Android. Everybody has two colours, one going over
into the other, with the main colour of their picture among them, or without one
those that go with their name (`core/src/hue.rs`). The line goes through the
colours of everybody it passes, straight from one's to the next one's: round the
circle of all colours it would look like a rainbow. The rest is dark and the
same for everyone, in `desktop/data/style.css`.

In a video call on a phone the line runs between the pictures. Where each of
them belongs, on any display and with whoever is there, the core says
(`core/src/call/panes.rs`), so that it's the same on both kinds of phones;
`Stage` in the folders above moves them there. When everybody goes on to the
line, or a shared screen onto the whole display, `CallPage` has them go on from
where they were (`ios/Tether/CallPage.swift`, `ui/CallPictures.kt`).

On computers, `desktop/src/look/moving.rs` paints whatever moves. GTK keeps the
shape of every path it has drawn for half a minute and longer, so a line that
sways would fill gigabytes. A `Moving` paints its lines anew for each frame,
several times as fast as GTK does. A line that stays as it is, is a `Lasting`,
and what only turns or goes elsewhere, as the knots do, a `Still`: painted once,
and then moved by the graphics card. Clippy allows GTK's own way only where it's
the very same path each time (`desktop/clippy.toml`).

Nothing is to jump there. What gets higher or lower is an `Eased` (`eased.rs`),
the mouse wheel glides (`wheel.rs`), and so do the chats in the list when their
order changes (`places.rs`). A picture that was waited for comes up gently
(`coming.rs`), and what you send flies over the chat into its place (`air.rs`).

The icon is a letter t whose bar is a line tied round it with a clove hitch.
`design/icons/mark.mjs` draws it, `draw.mjs` writes it for Linux together with
the name on the first page, `ico.mjs` for Windows in all its sizes, and
`phones.mjs` for phones. The small signs are [Lucide](https://lucide.dev)'s:
`make.mjs` turns them into shapes for GTK, and `signs.mjs` into symbols for the
iPhone and shapes for Android. The letters are
[Bricolage Grotesque](https://ateliertriay.github.io/bricolage/); phones and
Windows need it in fixed weights, which `design/fonts/cut.py` makes.

The people in the README's and the App Store's pictures are in `design/people`:
`draw.mjs` draws them, and `week.py` has them write to each other for a week, on
a server of its own. `ios/screenshots.sh` links the iPhone app to one of them and
takes the App Store's pictures (`gh workflow run ios-screenshots.yml`; with `-f look=true` also pictures of all kinds
of calls, to look at).

### Emojis

All there are, with their names, are in `core/data/emoji.txt`, which
`design/emoji/make.mjs` writes. What a name could be the start of and what takes
its place is the same everywhere, and in `core/src/emoji.rs`. Those that people
make are in `core/src/own.rs`. A GIF or a WebP that moves is made small enough
by `core/src/small.rs`, any other picture by the app.

In a text they stay their names, for whoever copies it and for screen readers,
and each app draws the pictures over it. On computers, only the first letter of
a name gets any room, and the picture lies on the label there
(`desktop/src/emojis/mod.rs`). On the iPhone it lies over a clear one that's in
the text (`Emojis.swift`), and on Android Compose has a place for such things
(`ui/Emojis.kt`). For one that moves the core gives the phones a sheet with all
of its pictures, so that they only have to show another part of it each time.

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
it never leaves the phone. Nor does the rest, then
(`res/xml/data_extraction_rules.xml`): it would be of no use elsewhere.

In calls, the phone itself or LiveKit's WebRTC takes echo and noise out of what
the microphone hears. How loud a voice goes out is up to Tether
(`calls/AutomaticVolume.kt`): WebRTC's own way for phones leaves quiet voices
quiet, squeezes the others and makes deep ones thin. The sound of a shared
screen (`calls/ScreenSound.kt`) comes after that, so that a game doesn't change
the voice. Both go out in one track, which stays on while somebody who shares
their screen is muted, only without the voice.

It also changes one call inside LiveKit as it's packed into the app, for the
order of a camera's sizes (`OrderSizes` in `app/build.gradle.kts`). If a new
version of LiveKit does it another way, the build stops and says so.

Pages slide over one another (`look/Turn.kt`): the new one is drawn once, with
everything on it, and then only moved, as a layer. A chat is read for that
before its page comes (`ui/Opening.kt`). While something moves, nothing else is
done: what's on a page asks `LocalPageNow` when it may go on. A picture that's
opened grows out of its place on the page and goes back into it
(`look/Flight.kt`): whatever shows one marks that place with `Modifier.origin`.
A call comes up over all of that and goes down into its bar (`look/Rise.kt`).
Whatever takes long in one, like opening the microphone or leaving, is done
beside the main thread, which couldn't draw meanwhile.

When something new is said, a chat's list isn't scrolled. It's at its end at
once, only drawn lower down, and climbs from there (`look/Climb.kt`), so nothing
is laid out while it moves. What you've written and the files you've picked fly
from the message box to their places meanwhile, by the same clock
(`look/Hops.kt`): copies that lie over the page until the chat shows its own.
What gets higher or lower, like the message box, does so gently
(`look/Eased.kt`, `look/AroundWords.kt`), and what changes in its place turns
into what it's like then (`look/Melts.kt`): how it looked before is kept as a
picture, which goes while the new one comes. The line of something that plays or
is recorded, and every slider, goes on with each picture of the screen
(`look/Along.kt`), however seldom the player says where it is. With Android's
animations off none of this is even begun.

At its start, Android's own picture with Tether's sign stays until there's a
first page to see (`HoldsBack` in `ui/App.kt`). Started by a notification,
that's its chat.

The keyboard belongs to one window at a time. So that a page doesn't move when a
menu or a question over it takes the keyboard, `look/Keyboard.kt` says how much
room it leaves for that, and windows with nothing to write in lie over it
(`OverKeyboard` in `look/Sheets.kt`).

Android compiles an app's code by and by, most of it only in a night on the
charger, and until then everything moves in jerks. What's compiled from the
start is in `app/src/main/baseline-prof.txt`. Tether hands Android that list
together with an update it installs (`Compiled.kt`, from Android 9 on); an APK
that somebody installs by hand does it at its first start, for the next night.
`adb shell dumpsys package dexopt` says how it is: `speed-profile` is compiled,
`verify` isn't.

APKs come out one per CPU type (`arm64-v8a` for phones, `x86_64` for the
emulator); `-PforEmulator` builds only the latter, in a third of the time. `./gradlew assembleRelease` signs with the key described in
`~/.config/tether-release/signing.properties` (`storeFile`, `storePassword`,
`keyAlias`, `keyPassword`); keep that key safe, since updates must be signed
with the same one.

Google Play gets a bundle: `./gradlew bundleRelease -PforPlay`. It updates its
apps itself and doesn't let them do that on their own, so whatever finds and
installs a newer Tether (`app/src/github`) isn't in there.

## The iPhone and iPad app

It needs a Mac with Xcode, Rust's iOS targets and
[XcodeGen](https://github.com/yonaskolb/XcodeGen):

```sh
sh ios/core.sh                      # the core and its Swift bindings
xcodegen --spec ios/project.yml     # then open ios/Tether.xcodeproj
bash ios/test.sh iPhone             # UI tests against a local server
```

With a `livekit-server` installed (`brew install livekit`), the tests also hold
calls, between two pretend people.

The logs end up in `ios/build/screenshots`, and with them what the app was doing
when a test failed (`iPhone-failed-TEST.txt`, a sample of all its threads).

A Mac with memory to spare can run them all at once, on an iPhone and an iPad and
on each version of iOS it has simulators for: `ios/everywhere.sh`.

A chat's list is Tether's own (SwiftUI's jumps, and can hang). Where its rows go
is worked out in `Scrolling.swift`, which knows nothing of views and is tested by
itself; `MessageList.swift` shows them, and `Hops.swift` lets what you've written
and the files you've picked fly from the message box to their places in the chat:
copies that lie over it until the rows are there to show their own. When
something comes out over the words of a message that's being changed, like emojis
to choose from, those words stay where they are, and the rows above make room.

CI builds it on every push to main and checks signing up, chatting and calls on
an iPhone simulator. Before a release, `gh workflow run ios.yml -f full=true`
runs every test on an iPhone and an iPad, on the last two versions of iOS, and
builds the app for real devices (unsigned);
`ios/testflight.py RUN_ID --upload` signs that build and sends it
to TestFlight, with keys that stay off GitHub, and
`ios/appstore.py VERSION NOTES.md` sends it on to App Store review, with new
pictures if they're given. Calls ring through CallKit, and notifications come
through Apple's push service, which carries ids only. A notification service
extension (`ios/NotificationService`) fetches and decrypts each message as its
push arrives, even when Tether was swiped away, and shows it with the sender's
picture. It shares the account with the app through the App Group
`group.xyz.t3500000.tether`, so signing needs a second profile,
`notifications.mobileprovision`, for `xyz.t3500000.tether.notifications`.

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

CI builds pushes to `main` on the project's own machines: Linux and Android
jobs on runners labelled `tether-arch`, the Windows build in a Windows VM
(`tether-win`) that is started for the one job and thrown away after, and the
iPhone tests on a Mac mini (`tether-mac`), which also takes runs started by
hand. Pull requests, which anyone can open, build on GitHub's machines, as does
the iPhone build that goes to Apple.
