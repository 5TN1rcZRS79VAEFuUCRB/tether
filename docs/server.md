# Running a Tether server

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

## Push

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

A phone rings only for the people in a conversation that its owner began,
accepted or has written in. Until then a call is told of like a message, so
nobody can make a stranger's phone ring. In a group that's always so: there, a
phone only rings when somebody in the call rings its owner.

## Trying it from a terminal

```sh
cargo build -p tether-cli
tether-cli --server http://127.0.0.1:8095 --data alice register alice
tether-cli --server http://127.0.0.1:8095 --data bob register bob
tether-cli --data alice dm bob
tether-cli --data alice send bob hello
tether-cli --data bob read alice
tether-cli --data alice add-emoji toast toast.png   # from now on she can write :toast:
tether-cli --data bob username bobby   # a new username, once a week at most
tether-cli --data bob recovery-key     # a key that brings his account back
tether-cli --server http://127.0.0.1:8095 --data new restore bobby   # reads that key; his other devices are signed out
```

### Bots

`tether-cli --data DIR rpc` lets another program drive a device: one
JSON-RPC 2.0 object per line on stdin and stdout. It can list chats, send
texts and files, fetch files, react, make emojis, show typing and accept requests, and
after `watch.subscribe` new messages arrive as `message` notifications. The
methods are listed at the top of [`tools/cli/src/rpc.rs`](../tools/cli/src/rpc.rs).
