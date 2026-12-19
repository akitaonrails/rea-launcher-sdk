#!/bin/sh
# rea-launcher-sdk packaging/build-launcher.sh: builds a native launcher's
# packages for Linux, or for x86_64 Windows with SDL3 statically linked and
# the SDK's pinned libusb-1.0.dll built for dynamic loading (Switch 2 Pro
# Controller over USB).
#
#   build-launcher.sh [--root DIR] linux PACKAGE...    target/release/PACKAGE
#   build-launcher.sh [--root DIR] windows PACKAGE...  target/x86_64-pc-windows-gnu/release/PACKAGE.exe
#                                                      (+ dist/sdl3/libusb-1.0.dll,
#                                                       dist/sdl3/libusb-COPYING.txt)
#   build-launcher.sh [--root DIR] libusb              only build libusb-1.0.dll into dist/sdl3
#
# DIR is the launcher's workspace (default: the current folder); target/
# is $CARGO_TARGET_DIR when set. libusb comes through pins.sh (checked by
# SHA-256, `.part` downloads, mirrors, the pin cache, REA_NO_FETCH) from
# sdl3.pins beside this script, or $SDL3_PINS. The Windows build needs
# MinGW-w64, LLD, CMake and Make; lld is passed here because
# CARGO_ENCODED_RUSTFLAGS (one flag per field, so a folder with spaces stays
# one argument) replaces .cargo/config.toml's rustflags. Prints each built
# file's path.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd -P)
. "$HERE/pins.sh"
die() { echo "build-launcher: $*" >&2; exit 1; }
usage() { die "usage: build-launcher.sh [--root DIR] linux|windows|libusb [PACKAGE...]"; }

root=$(pwd -P)
if [ "${1:-}" = --root ]; then
  [ $# -ge 2 ] || usage
  root=$(cd "$2" && pwd -P) || die "no folder $2"
  shift 2
fi
[ $# -ge 1 ] || usage
what=$1; shift
target_dir=${CARGO_TARGET_DIR:-$root/target}
TRIPLE=x86_64-pc-windows-gnu

# Fetches and cross-compiles the pinned libusb source into dist/sdl3/prefix
# and copies libusb-1.0.dll + libusb-COPYING.txt into dist/sdl3; prints the
# prefix folder for CMake and pkg-config.
build_libusb() {
  command -v x86_64-w64-mingw32-gcc >/dev/null 2>&1 || die "x86_64-w64-mingw32-gcc not found (MinGW-w64)"
  dir=$root/dist/sdl3
  archive=$(PIN_FILE=${SDL3_PINS:-$HERE/sdl3.pins} PIN_DIR='' pin_fetch libusb "$dir") \
    || die "libusb could not be fetched (see above)"
  version=$(basename "$archive" | sed -n 's/^libusb-\(.*\)\.tar\.bz2$/\1/p')
  [ -n "$version" ] || die "unexpected libusb archive name $(basename "$archive")"
  src=$dir/libusb-$version
  prefix=$dir/prefix
  if [ ! -f "$prefix/bin/libusb-1.0.dll" ] || [ ! -f "$prefix/include/libusb-1.0/libusb.h" ]; then
    rm -rf "$src" "$prefix"
    tar xjf "$archive" -C "$dir" || die "unpacking $archive"
    (
      cd "$src"
      CC=x86_64-w64-mingw32-gcc CFLAGS="-O2" LDFLAGS="-fuse-ld=lld -s" \
        ./configure --host=x86_64-w64-mingw32 --prefix="$prefix" \
        --enable-shared --disable-static >&2 || exit 1
      make -j"${JOBS:-4}" >&2 || exit 1
      make install >&2 || exit 1
    ) || die "building libusb from $archive"
  fi
  [ -f "$prefix/bin/libusb-1.0.dll" ] || die "no libusb-1.0.dll built from $archive"
  [ -f "$src/COPYING" ] || die "no COPYING in $archive"
  cp "$prefix/bin/libusb-1.0.dll" "$dir/libusb-1.0.dll"
  cp "$src/COPYING" "$dir/libusb-COPYING.txt"
  printf '%s\n' "$prefix"
}

pkgs=''
for p; do
  case $p in '' | -* | *[!A-Za-z0-9_-]*) die "bad package name '$p'" ;; esac
  pkgs="$pkgs -p $p"
done

case $what in
libusb)
  [ $# -eq 0 ] || usage
  build_libusb >/dev/null
  echo "build-launcher: $root/dist/sdl3/libusb-1.0.dll"
  ;;
linux)
  [ $# -ge 1 ] || usage
  # shellcheck disable=SC2086 # package names checked above
  cargo build --release --locked $pkgs --manifest-path "$root/Cargo.toml"
  for p; do echo "build-launcher: $target_dir/release/$p"; done
  ;;
windows)
  [ $# -ge 1 ] || usage
  prefix=$(build_libusb)
  # with --target, rustflags reach only the Windows build, not build scripts
  CARGO_ENCODED_RUSTFLAGS=$(printf '%s\037' -C link-arg=-fuse-ld=lld)
  CARGO_ENCODED_RUSTFLAGS=${CARGO_ENCODED_RUSTFLAGS%?}
  CMAKE_PREFIX_PATH=$prefix
  CMAKE_PREFIX_PATH_x86_64_pc_windows_gnu=$prefix
  PKG_CONFIG_LIBDIR=$prefix/lib/pkgconfig
  PKG_CONFIG_PATH=''
  export CARGO_ENCODED_RUSTFLAGS CMAKE_PREFIX_PATH CMAKE_PREFIX_PATH_x86_64_pc_windows_gnu \
    PKG_CONFIG_LIBDIR PKG_CONFIG_PATH
  # shellcheck disable=SC2086 # package names checked above
  cargo build --release --locked $pkgs --target "$TRIPLE" --manifest-path "$root/Cargo.toml"
  for p; do echo "build-launcher: $target_dir/$TRIPLE/release/$p.exe"; done
  ;;
*)
  die "unknown target '$what' (linux, windows or libusb)"
  ;;
esac
