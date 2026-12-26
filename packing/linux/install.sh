#!/bin/sh
# Install the single-file build into DESTDIR, for the Arch and RPM packages.
# Run from the project folder, after `cargo build --release --features embed`:
#     sh packing/linux/install.sh DESTDIR
# Installs the game, its menu entry and its icons (the Android ones).
set -e
DESTDIR=${1:?usage: install.sh DESTDIR}
PREFIX=${PREFIX:-/usr}
SHARE=$DESTDIR$PREFIX/share

install -Dm755 "${CARGO_TARGET_DIR:-target}/release/twin-karumba-rs" "$DESTDIR$PREFIX/bin/twin-karumba"
install -Dm644 packing/linux/twin-karumba.desktop "$SHARE/applications/twin-karumba.desktop"
for i in mdpi:48 hdpi:72 xhdpi:96 xxhdpi:144 xxxhdpi:192; do
    size=${i#*:}
    install -Dm644 "android/res/mipmap-${i%:*}/ic_launcher.png" \
        "$SHARE/icons/hicolor/${size}x$size/apps/twin-karumba.png"
done
