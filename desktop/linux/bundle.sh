#!/bin/sh
# Makes the archive for Linux of a release, with Docker:
#
#   desktop/linux/bundle.sh              # target/Tether-0.2.49-linux-x86_64.tar.gz
#
# Built in Debian 13 (see Dockerfile), it runs on that and anything newer.
# People unpack it and run its install.sh; a Tether that's installed like
# that then updates itself with the archives of later releases.
set -eu
cd "$(dirname "$0")/../.."

# Kept between builds, apart from this computer's own.
cache=${XDG_CACHE_HOME:-$HOME/.cache}/tether-linux
mkdir -p "$cache"
docker build -q -t tether-linux-build - < desktop/linux/Dockerfile > /dev/null
# What SQLCipher uses of OpenSSL, by the names the Dockerfile gave it.
renamed=
for name in ERR_error_string ERR_get_error EVP_CIPHER_CTX_free EVP_CIPHER_CTX_new EVP_CIPHER_CTX_set_padding \
    EVP_CIPHER_get_block_size EVP_CIPHER_get_iv_length EVP_CIPHER_get_key_length EVP_CIPHER_get_nid \
    EVP_CipherFinal_ex EVP_CipherInit_ex EVP_CipherUpdate EVP_MAC_CTX_free EVP_MAC_CTX_new EVP_MAC_fetch \
    EVP_MAC_final EVP_MAC_free EVP_MAC_init EVP_MAC_update EVP_MD_get_size EVP_aes_256_cbc EVP_sha1 \
    EVP_sha256 EVP_sha512 OBJ_nid2sn OpenSSL_version PKCS5_PBKDF2_HMAC RAND_add RAND_bytes; do
    renamed="$renamed -D$name=tether_$name"
done
docker run --rm --network host -u "$(id -u):$(id -g)" -v "$PWD:/src:ro" -v "$cache:/cache" -w /src \
    -e HOME=/cache -e CARGO_HOME=/cache/cargo -e CARGO_TARGET_DIR=/cache/target -e LIBSQLITE3_FLAGS="$renamed" \
    tether-linux-build sh -euc '
        cargo build --locked --release -p tether-desktop
        newest=$(find "$CARGO_TARGET_DIR/release" -name "liblibsqlite3_sys*.rlib" -exec ls -t {} + | head -1)
        others=$(nm --undefined-only --format=just-symbols "$newest" 2> /dev/null | grep -xFf /opt/crypto/original || true)
        [ -z "$others" ] || { echo "SQLCipher uses more of OpenSSL, to be listed in bundle.sh:" $others >&2; exit 1; }'

name=Tether-$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)-linux-x86_64
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/$name"
cp "$cache/target/release/tether" "$cache/target/release/tether-sound" desktop/linux/install.sh \
    desktop/data/tether.svg desktop/data/xyz._3500000.Tether.desktop.in LICENSE "$work/$name"
# Those of the letters, the signs and the noise removal.
cp desktop/data/fonts/OFL.txt "$work/$name/LICENSE-Bricolage-Grotesque.txt"
cp design/icons/LICENSE-Lucide.txt "$work/$name"
cp voice/model/LICENSE-MIT "$work/$name/LICENSE-DeepFilterNet.txt"
strip "$work/$name/tether" "$work/$name/tether-sound"
mkdir -p target
tar -czf "target/$name.tar.gz" --owner=0 --group=0 -C "$work" "$name"
echo "target/$name.tar.gz"
