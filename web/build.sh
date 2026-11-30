#!/bin/sh
# Builds the browser version of the game into dist/web/:
#
#   index.html          the page
#   twin-karumba.wasm   the game, with assets/ packed inside
#   twin-karumba.js     sound, high score and input glue (web/twin-karumba.js)
#   mq_js_bundle.js     macroquad's loader, copied from the macroquad version in Cargo.lock
#
# One-off: rustup target add wasm32-unknown-unknown
# Then:    web/build.sh && python3 -m http.server -d dist/web 8000
# and open http://localhost:8000 (the page must come from a web server: browsers
# won't load WebAssembly from a file:// address).
set -e
cd "$(dirname "$0")/.."

cargo build --release --target wasm32-unknown-unknown

out=dist/web
mkdir -p "$out"
cp target/wasm32-unknown-unknown/release/twin-karumba-rs.wasm "$out/twin-karumba.wasm"
cp web/index.html web/twin-karumba.js "$out/"

# the loader has to match the macroquad the game was built with
version=$(awk '/^name = "macroquad"$/ { getline; gsub(/[^0-9.]/, ""); print; exit }' Cargo.lock)
bundle=$(find "${CARGO_HOME:-$HOME/.cargo}/registry/src" -path "*/macroquad-$version/js/mq_js_bundle.js" | head -n 1)
if [ -z "$bundle" ]; then
    echo "can't find mq_js_bundle.js for macroquad $version in the cargo registry" >&2
    exit 1
fi
cp "$bundle" "$out/mq_js_bundle.js"

ls -l "$out"
