#!/usr/bin/env bash
# Builds the Android APK of Twin Karumba: target/android-apk/twin-karumba.apk
#
# The game itself is the normal Rust code, built as a library (the
# `twin_karumba_android` example target in Cargo.toml, assets packed in with
# --features embed). The Java side is miniquad's own MainActivity (taken from the
# miniquad crate in use, so it always matches), plus android/java/TkPad.java for
# game controllers and full screen. No Gradle: javac, d8, aapt2, zipalign and
# apksigner from the Android SDK do the packing.
#
# Needs: ANDROID_HOME (SDK with build-tools and a platform), ANDROID_NDK_HOME (NDK
# r25 or newer), a JDK, zip, python3, and `rustup target add aarch64-linux-android`.
# GitHub's ubuntu runners have all of it except the Rust target.
#
# Signing: ANDROID_KEYSTORE (path to a .jks / .p12), ANDROID_KEYSTORE_PASS and
# ANDROID_KEY_ALIAS (default twinkarumba). Without them a throwaway key is made:
# fine for a test, but a phone can only update an installed app signed with the
# same key, so releases need the real one.
set -euo pipefail
cd "$(dirname "$0")/.."

SDK=${ANDROID_HOME:-${ANDROID_SDK_ROOT:?set ANDROID_HOME to the Android SDK}}
NDK=${ANDROID_NDK_HOME:-${ANDROID_NDK_LATEST_HOME:?set ANDROID_NDK_HOME to the Android NDK}}
# newest stable build-tools and platform (a preview platform like android-37.2-beta3
# would make an APK that only installs on preview phones)
BT=$(ls -d "$SDK"/build-tools/* | grep -E '/[0-9]+\.[0-9]+\.[0-9]+$' | sort -V | tail -1)
PLATFORM=$(ls -d "$SDK"/platforms/android-* | grep -E 'android-[0-9]+$' | sort -V | tail -1)
ANDROID_JAR=$PLATFORM/android.jar
TARGET_SDK=${PLATFORM##*android-}
MIN_SDK=26 # Android 8.0: AAudio (sound) needs it
TC=$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin
PKG=nz.ogilvie.twinkarumba
LIB=twin_karumba_android
VERSION=$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -1)
# a phone only updates to a higher (or equal) version code: the CI run number grows
CODE=${ANDROID_VERSION_CODE:-${GITHUB_RUN_NUMBER:-1}}
W=target/android-apk
echo "SDK build-tools $(basename "$BT"), platform $TARGET_SDK, NDK $(basename "$NDK"), version $VERSION ($CODE)"

# ---- the game, as libtwin_karumba_android.so for 64-bit ARM phones ----
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=$TC/aarch64-linux-android$MIN_SDK-clang
export CC_aarch64_linux_android=$TC/aarch64-linux-android$MIN_SDK-clang
export AR_aarch64_linux_android=$TC/llvm-ar
cargo build --release --features embed --example $LIB --target aarch64-linux-android
SO=target/aarch64-linux-android/release/examples/lib$LIB.so

# ---- Java: miniquad's activity, filled in for this app ----
rm -rf "$W"
mkdir -p "$W/src/${PKG//.//}" "$W/src/quad_native" "$W/obj" "$W/dex" "$W/apk/lib/arm64-v8a"
MQ=$(cargo metadata --format-version 1 | python3 -c 'import json,sys,os; m=json.load(sys.stdin); print(os.path.dirname([p["manifest_path"] for p in m["packages"] if p["name"]=="miniquad"][0]))')
ACT="$W/src/${PKG//.//}/MainActivity.java"
sed -e "s/TARGET_PACKAGE_NAME/$PKG/" \
    -e "s/LIBRARY_NAME/$LIB/" \
    -e 's|//% MAIN_ACTIVITY_BODY|static native void tkSetPaused(boolean paused); public void tkOpen(String page) { TkPad.open(this, page); }|' \
    -e 's|//% MAIN_ACTIVITY_ON_CREATE|TkPad.immersive(this); TkPad.saveDeviceName(this); TkPad.volumeKeys(this);|' \
    -e 's|//% MAIN_ACTIVITY_ON_PAUSE|tkSetPaused(true);|' \
    -e 's|//% MAIN_ACTIVITY_ON_RESUME|tkSetPaused(false); TkPad.immersive(this);|' \
    -e 's|setOnKeyListener(this);|setOnKeyListener(this); setOnGenericMotionListener(new TkPad());|' \
    -e 's|public boolean onKey(View v, int keyCode, KeyEvent event) {|public boolean onKey(View v, int keyCode, KeyEvent event) { if (TkPad.systemKey(keyCode)) return false; keyCode = TkPad.remap(keyCode);|' \
    -e 's|super.onBackPressed();|// Back pauses the game (a key event for the game), it does not close the app|' \
    -e 's|^[[:space:]]*//%.*$||' \
    "$MQ/java/MainActivity.java" > "$ACT"
# every hook must have landed, or the miniquad Java changed under us
for want in tkSetPaused tkOpen TkPad.systemKey TkPad.volumeKeys TkPad.immersive TkPad.saveDeviceName TkPad.remap 'new TkPad()' "package $PKG" "loadLibrary(\"$LIB\")"; do
  grep -qF "$want" "$ACT" || { echo "MainActivity.java: '$want' not patched in"; exit 1; }
done
if grep -q 'super.onBackPressed' "$ACT"; then echo "MainActivity.java: onBackPressed not patched"; exit 1; fi
cp "$MQ/java/QuadNative.java" "$W/src/quad_native/"
cp android/java/TkPad.java "$W/src/${PKG//.//}/"
javac -nowarn -source 8 -target 8 -bootclasspath "$ANDROID_JAR" -classpath "$ANDROID_JAR" -d "$W/obj" $(find "$W/src" -name '*.java')
"$BT/d8" --release --min-api $MIN_SDK --lib "$ANDROID_JAR" --output "$W/dex" $(find "$W/obj" -name '*.class')

# ---- resources, manifest, and the package ----
sed -e "s/@VERSION_CODE@/$CODE/" -e "s/@VERSION_NAME@/$VERSION/" android/AndroidManifest.xml > "$W/AndroidManifest.xml"
"$BT/aapt2" compile --dir android/res -o "$W/res.zip"
"$BT/aapt2" link -o "$W/unsigned.apk" -I "$ANDROID_JAR" --manifest "$W/AndroidManifest.xml" \
    --min-sdk-version $MIN_SDK --target-sdk-version "$TARGET_SDK" "$W/res.zip"
(cd "$W/dex" && zip -q ../unsigned.apk classes.dex)
cp "$SO" "$W/apk/lib/arm64-v8a/"
(cd "$W/apk" && zip -q -r ../unsigned.apk lib)
"$BT/zipalign" -p -f 4 "$W/unsigned.apk" "$W/aligned.apk"

# ---- signing ----
if [ -n "${ANDROID_KEYSTORE:-}" ]; then
  KS=$ANDROID_KEYSTORE; PASS=${ANDROID_KEYSTORE_PASS:?set ANDROID_KEYSTORE_PASS}; ALIAS=${ANDROID_KEY_ALIAS:-twinkarumba}
else
  echo "warning: no ANDROID_KEYSTORE, signing with a throwaway key (test builds only)"
  KS=$W/throwaway.jks; PASS=throwaway; ALIAS=twinkarumba
  keytool -genkeypair -keystore "$KS" -storepass $PASS -keypass $PASS -alias $ALIAS \
      -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Twin Karumba test build" >/dev/null 2>&1
fi
"$BT/apksigner" sign --ks "$KS" --ks-pass "pass:$PASS" --key-pass "pass:$PASS" --ks-key-alias "$ALIAS" \
    --out "$W/twin-karumba.apk" "$W/aligned.apk"
"$BT/apksigner" verify "$W/twin-karumba.apk"
ls -la "$W/twin-karumba.apk"
