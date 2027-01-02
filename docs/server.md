# Running a Tether server

On a server of your own, you and your friends have your accounts, messages and
calls to yourselves. It can't read or hear any more than Tether's own server
can: nothing. People on it write to and call each other; those on other
servers can't be reached from there. Usernames are each server's own, so there
can be another @sam elsewhere.

## What it takes

- A computer with Linux that's always on, and
  [Docker](https://docs.docker.com/engine/install/) on it. For a group of
  friends, the smallest virtual server to be had is enough.
- A name that leads to it, such as `chat.example.org`: a domain or subdomain
  with its address, or that of the router it's behind.
- These ports, open and passed on by the router: 80 and 443 (TCP), and for
  calls 7881 (TCP) and 7882 (UDP).

## Setting it up

```sh
curl -O https://raw.githubusercontent.com/5TN1rcZRS79VAEFuUCRB/tether/main/server/setup.sh
sh setup.sh chat.example.org
```

It asks whether the server should be public, writes the settings to a new
folder `tether`, and starts three containers: the Tether server,
[LiveKit](https://livekit.io) for the calls, and [Caddy](https://caddyserver.com),
which gets the certificate and answers at that name. Then choose "Use Another
Server" in Tether, and type the name.

Everything below is done in that folder. `tether-server admin --help` lists all
the commands there are.

## Who can join

On a private server, everybody needs an invite code from you, which works once.
Tether asks for it when they make their account there:

```sh
docker compose exec tether tether-server admin invite
```

On a public one, anyone who knows its name can make an account.
`admin signups open` makes yours public, `admin signups invite-only` private
again. Accounts that are there stay.

Reports that people send you about others are listed by `admin reports`, and
`admin ban` and `admin delete` deal with an account. Against spam, sign-ups are
limited per address and per hour overall, a new account can only start
conversations with a few new people a day, and strangers' first messages arrive
as requests. An account that asks for far more than the apps do has to wait,
and for each device only so much is kept (`inbox_items`, and 512 MB at most;
the oldest messages go first).

## New versions

```sh
docker compose pull && docker compose up -d
```

A new version opens the old one's database and upgrades it. Calls end when
LiveKit gets a new one.

## Backups

The accounts, and what's waiting to be fetched, are in the volume
`tether_data`; the settings are in the folder itself. To copy the volume to a file:

```sh
docker compose stop tether
docker compose run --rm -T --entrypoint tar tether c -C /data . > backup.tar
docker compose start tether
```

On another computer, with a copy of the folder, this puts it back:

```sh
docker compose run --rm -T --entrypoint tar tether x -C /data < backup.tar
docker compose up -d
```

## Notifications

Apple and Google only let an app be woken by whoever made it, so your server
can't wake Tether on a phone by itself. It has Tether's own server do that:
`through` under `[push]` in `tether.toml`. Each phone gets a ticket there, and
your server shows that ticket whenever there's something new. Tether's server
then knows which phone to wake and whether it's for a call, but not whose phone
it is, who wrote, or what. Take the line out, and phones only hear about
messages and calls while Tether is open.

Pushes carry nothing but "check your inbox" or "a call is ringing". The phone
then fetches and decrypts everything itself, so Google and Apple don't see it
either.

A phone rings only for the people in a conversation that its owner began,
accepted or has written in. Until then a call is told of like a message, so
nobody can make a stranger's phone ring. In a group that's always so: there, a
phone only rings when somebody in the call rings its owner.

### Apps you've built yourself

Those can be woken by your server alone. For Android, create a Firebase project
with an Android app for `xyz.t3500000.tether`, then:

- put its `google-services.json` in `android/app/` (it stays out of git) or in
  `~/.config/tether-release/`, and
- give the server a service account key (Project settings → Service
  accounts → Generate new private key) with `fcm_credentials` under `[push]`
  in `tether.toml`.

## Behind a web server you have already

If something else answers on ports 80 and 443, take `caddy` out of
`compose.yml`, and have that one pass `/rtc` and what's below it on to
`127.0.0.1:7880`, and everything else to `127.0.0.1:8095`, WebSockets included.
It has to say who asks in `X-Forwarded-For`. Through a Cloudflare tunnel, put
`trust_cloudflare_ip` into `tether.toml` in place of `trust_proxy`.

Calls can't take that way: 7881 and 7882 have to lead to LiveKit directly.

## Without containers

```sh
cp server/tether.example.toml tether.toml   # then edit it
cargo run --release -p tether-server -- serve
```

For calls it needs a [LiveKit](https://docs.livekit.io/home/self-hosting/local/)
of your own. `docker build -f server/Dockerfile -t tether-server .` makes the
container from the code. Stopping the server lets it finish what it's doing.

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
