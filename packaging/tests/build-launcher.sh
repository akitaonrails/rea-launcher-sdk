#!/bin/sh
# Tests packaging/build-launcher.sh with a fake cargo, make and MinGW and a
# file:// libusb source package (no network): sh packaging/tests/build-launcher.sh
set -u
HERE=$(cd "$(dirname "$0")" && pwd -P)
BUILD=$HERE/../build-launcher.sh
T=$(mktemp -d "${TMPDIR:-/tmp}/rea-build-launcher-test.XXXXXX")
trap 'rm -rf "$T"' EXIT
fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }
has() { if grep -qF -- "$2" "$3"; then ok "$1"; else bad "$1: no '$2' in $(cat "$3")"; fi; }

# The fake tools: cargo writes down its arguments, rustflags and CMake prefix.
mkdir -p "$T/bin" "$T/up/libusb-1.0.30" "$T/repo"
cat > "$T/bin/cargo" <<SH
#!/bin/sh
echo "\$*" > "$T/cargo.args"
printf '%s\\n' "\${CARGO_ENCODED_RUSTFLAGS:-}" | tr '\\037' '\\n' > "$T/cargo.flags"
printf '%s\\n' "\${CMAKE_PREFIX_PATH_x86_64_pc_windows_gnu:-}" > "$T/cargo.prefix"
printf '%s\\n' "\${PKG_CONFIG_LIBDIR:-}" > "$T/cargo.pkgcfg"
SH
printf '#!/bin/sh\n' > "$T/bin/x86_64-w64-mingw32-gcc"
cat > "$T/bin/make" <<'SH'
#!/bin/sh
for arg; do
  if [ "$arg" = install ]; then
    prefix=$(cat .fake-prefix)
    mkdir -p "$prefix/bin" "$prefix/include/libusb-1.0" "$prefix/lib/pkgconfig"
    echo dll > "$prefix/bin/libusb-1.0.dll"
    echo '#define LIBUSB_API_VERSION 0x0100010A' > "$prefix/include/libusb-1.0/libusb.h"
    echo 'Name: libusb-1.0' > "$prefix/lib/pkgconfig/libusb-1.0.pc"
  fi
done
SH
cat > "$T/up/libusb-1.0.30/configure" <<'SH'
#!/bin/sh
prefix=''
for arg; do
  case $arg in --prefix=*) prefix=${arg#--prefix=} ;; esac
done
[ -n "$prefix" ] || exit 1
printf '%s\n' "$prefix" > .fake-prefix
SH
echo "LGPL-2.1" > "$T/up/libusb-1.0.30/COPYING"
chmod +x "$T/bin/cargo" "$T/bin/x86_64-w64-mingw32-gcc" "$T/bin/make" "$T/up/libusb-1.0.30/configure"
tar cjf "$T/up/libusb-1.0.30.tar.bz2" -C "$T/up" libusb-1.0.30
sum=$(sha256sum "$T/up/libusb-1.0.30.tar.bz2" | cut -d' ' -f1)
echo "libusb file://$T/up/libusb-1.0.30.tar.bz2 $sum" > "$T/sdl3.pins"
export PATH="$T/bin:$PATH" SDL3_PINS="$T/sdl3.pins" REA_NO_FETCH=1 PIN_CACHE=''
unset CARGO_TARGET_DIR CARGO_ENCODED_RUSTFLAGS CMAKE_PREFIX_PATH CMAKE_PREFIX_PATH_x86_64_pc_windows_gnu PKG_CONFIG_LIBDIR

out=$(sh "$BUILD" --root "$T/repo" linux initiald-launcher 2>&1) || bad "linux build: $out"
has "linux: release build of the package" "build --release --locked -p initiald-launcher --manifest-path $T/repo/Cargo.toml" "$T/cargo.args"
[ "$out" = "build-launcher: $T/repo/target/release/initiald-launcher" ] && ok "linux: prints the binary" || bad "linux: prints the binary: $out"

out=$(cd "$T/repo" && CARGO_TARGET_DIR=$T/tgt sh "$BUILD" windows wangan-launcher wangan-io 2>&1) || bad "windows build: $out"
has "windows: both packages for x86_64" "-p wangan-launcher -p wangan-io --target x86_64-pc-windows-gnu" "$T/cargo.args"
printf '%s\n' -C link-arg=-fuse-ld=lld > "$T/want.flags"
cmp -s "$T/want.flags" "$T/cargo.flags" && ok "windows: lld rustflags" || bad "windows: lld rustflags: $(cat "$T/cargo.flags")"
[ "$(cat "$T/cargo.prefix")" = "$T/repo/dist/sdl3/prefix" ] && ok "windows: CMake prefix points to MinGW libusb" || bad "windows: CMake prefix: $(cat "$T/cargo.prefix")"
[ "$(cat "$T/cargo.pkgcfg")" = "$T/repo/dist/sdl3/prefix/lib/pkgconfig" ] && ok "windows: pkg-config libdir points to MinGW libusb" || bad "windows: pkg-config libdir: $(cat "$T/cargo.pkgcfg")"

# A workspace whose path has a space: CMake prefix and rustflags stay intact.
mkdir -p "$T/my repo"
sh "$BUILD" --root "$T/my repo" windows x >/dev/null 2>&1 || bad "a path with a space builds"
[ "$(cat "$T/cargo.prefix")" = "$T/my repo/dist/sdl3/prefix" ] && ok "a path with a space keeps the prefix intact" || bad "a path with a space: $(cat "$T/cargo.prefix")"
[ "$(cat "$T/repo/dist/sdl3/libusb-1.0.dll" 2>/dev/null)" = dll ] && ok "windows: libusb-1.0.dll in dist/sdl3" || bad "windows: libusb-1.0.dll in dist/sdl3"
[ "$(cat "$T/repo/dist/sdl3/libusb-COPYING.txt" 2>/dev/null)" = "LGPL-2.1" ] && ok "windows: libusb-COPYING.txt in dist/sdl3" || bad "windows: libusb-COPYING.txt in dist/sdl3"
case $out in *"build-launcher: $T/tgt/x86_64-pc-windows-gnu/release/wangan-io.exe"*) ok "windows: prints each exe under CARGO_TARGET_DIR" ;; *) bad "windows: prints each exe: $out" ;; esac

# A download cut short last time wedges nothing: only the checked file counts.
rm -rf "$T/repo/dist"
mkdir -p "$T/repo/dist/sdl3"
echo partial > "$T/repo/dist/sdl3/libusb-1.0.30.tar.bz2"
sh "$BUILD" --root "$T/repo" libusb >/dev/null 2>&1 && [ -f "$T/repo/dist/sdl3/libusb-1.0.dll" ] \
  && ok "a partial download is fetched again" || bad "a partial download is fetched again"

echo "libusb file://$T/up/libusb-1.0.30.tar.bz2 0000000000000000000000000000000000000000000000000000000000000000" > "$T/bad.pins"
rm -rf "$T/repo/dist"
if SDL3_PINS=$T/bad.pins sh "$BUILD" --root "$T/repo" libusb >/dev/null 2>&1; then bad "a wrong checksum fails"; else ok "a wrong checksum fails"; fi
[ ! -e "$T/repo/dist/sdl3/libusb-1.0.dll" ] && ok "nothing unchecked is unpacked" || bad "nothing unchecked is unpacked"

if sh "$BUILD" --root "$T/repo" linux 'x;rm' >/dev/null 2>&1; then bad "an odd package name fails"; else ok "an odd package name fails"; fi
if sh "$BUILD" --root "$T/repo" linux >/dev/null 2>&1; then bad "no package fails"; else ok "no package fails"; fi
if sh "$BUILD" --root "$T/repo" mac x >/dev/null 2>&1; then bad "an unknown target fails"; else ok "an unknown target fails"; fi
# a PATH with only what the script runs before it looks for MinGW
mkdir "$T/min" && ln -s "$(command -v dirname)" "$T/min/dirname"
SH=$(command -v sh)
if PATH=$T/min "$SH" "$BUILD" --root "$T/repo" windows x >"$T/out" 2>&1; then bad "windows without MinGW fails"; else has "windows without MinGW fails" "MinGW" "$T/out"; fi

# The SDK's own pin is well formed (what launchers fetch).
(. "$HERE/../pins.sh"; PIN_FILE=$HERE/../sdl3.pins PIN_DIR='' pin_file libusb) | grep -qx 'libusb-1.0.30.tar.bz2' \
  && ok "the SDK's libusb pin" || bad "the SDK's libusb pin"

[ "$fails" = 0 ] && echo "all passed" || { echo "$fails failed"; exit 1; }
