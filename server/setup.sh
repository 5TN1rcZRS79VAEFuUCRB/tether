#!/bin/sh
# Sets up a Tether server of your own, with calls, in a new folder "tether":
#   sh setup.sh chat.example.org
# What it needs, and what to do afterwards, is in docs/server.md.
set -eu

name=${1:-}
image=ghcr.io/5tn1rczrs79vaefuucrb/tether-server

stop() {
    echo "$*" >&2
    exit 1
}

case $name in
    *[!A-Za-z0-9.-]* | [.-]* | *[.-] | '') stop "Say which address it will have, like this: sh setup.sh chat.example.org" ;;
    *.*) ;;
    *) stop "It needs a whole address, like chat.example.org." ;;
esac
[ ! -e tether ] || stop "There's a \"tether\" here already. To set up another server, go to another folder first."
docker compose version > /dev/null 2>&1 || stop "It needs Docker with Compose: https://docs.docker.com/engine/install/"
docker info > /dev/null 2>&1 || stop "Docker doesn't answer. Is it running, and may you use it? It may need sudo."

echo "A private server only lets people in who have an invite code from you."
echo "On a public one, anyone who knows the address can make an account."
printf 'Should it be public? [y/N] '
read -r answer || answer=
case $answer in
    [Yy]*) invite_only=false ;;
    *) invite_only=true ;;
esac
secret=$(od -An -N32 -tx1 /dev/urandom | tr -d ' \n')

mkdir -m 700 tether
cd tether
umask 022

cat > compose.yml << END
# To update everything:  docker compose pull && docker compose up -d
x-every: &every
  network_mode: host
  restart: unless-stopped
  logging:
    options:
      max-size: 10m

services:
  tether:
    <<: *every
    image: $image
    volumes:
      - ./tether.toml:/etc/tether/tether.toml:ro,z
      - data:/data
  # Calls go through this one.
  livekit:
    <<: *every
    image: livekit/livekit-server:v1.14
    command: --config /etc/livekit.yaml
    volumes:
      - ./livekit.yaml:/etc/livekit.yaml:ro,z
  # It's what answers at https://$name, and gets the certificate for that.
  caddy:
    <<: *every
    image: caddy:2
    volumes:
      - ./Caddyfile:/etc/caddy/Caddyfile:ro,z
      - certificates:/data

volumes:
  data:
  certificates:
END

cat > Caddyfile << END
$name {
	reverse_proxy /rtc* 127.0.0.1:7880
	reverse_proxy 127.0.0.1:8095
}
END

cat > tether.toml << END
# All there is: https://github.com/5TN1rcZRS79VAEFuUCRB/tether/blob/main/server/tether.example.toml
listen = "127.0.0.1:8095"
data_dir = "/data"
trust_proxy = true

[signup]
invite_only = $invite_only

[livekit]
ws_url = "wss://$name"
api_url = "http://127.0.0.1:7880"
api_key = "tether"
api_secret = "$secret"

# Only whoever made an app can wake it, so Tether's own server does that.
[push]
through = "https://t.3500000.xyz"

[updates]
github_repo = "5TN1rcZRS79VAEFuUCRB/tether"
END

cat > livekit.yaml << END
port: 7880
bind_addresses:
  - 127.0.0.1
rtc:
  tcp_port: 7881
  udp_port: 7882
  use_external_ip: true
  # Phones on the same network as this computer needn't go around outside.
  advertise_internal_ip: true
logging:
  level: warn
keys:
  tether: $secret
END

docker compose up -d

# Whether a server answers at that address, given a minute.
answers() {
    for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20; do
        [ "$(docker compose exec -T caddy wget -q -T 5 -O - "$1/v1/health" 2> /dev/null)" != ok ] || return 0
        sleep 3
    done
    return 1
}

echo
answers http://127.0.0.1:8095 || stop "The server doesn't start. This says why: cd tether && docker compose logs tether"
if $invite_only; then
    code=$(docker compose exec -T tether tether-server admin invite)
fi
if answers "https://$name"; then
    echo "Your server is running."
else
    echo "Your server is running, but https://$name doesn't lead to it yet. Check that"
    echo "  - the name has the address of this computer, or of your router,"
    echo "  - ports 80 and 443 are open, and passed on by your router,"
    echo "  - nothing else uses them: cd tether && docker compose logs caddy"
    echo
    echo "Once it does:"
fi
echo "To make an account there, choose \"Use Another Server\" in Tether and type $name."
if $invite_only; then
    echo "You'll need an invite code, which works once. This one is for you: $code"
    echo "To make another: cd tether && docker compose exec tether tether-server admin invite"
fi
