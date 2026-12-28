#!/bin/sh
# ------------------------------------------------------------
#  build-all.sh - assemble every distributable from the binaries that
#  cargo already produced. Nothing is compiled here; run the cargo
#  commands in setup-toolchain.sh first (or just run build.sh).
#
#  output (in dist/):
#     rcc_<ver>-1_{amd64,arm64,i386,armhf}.deb
#     rcc-win64.zip   rcc-win32.zip
#     rcc-linux.tar.gz rcc-termux.tar.gz
# ------------------------------------------------------------
set -e

ROOT=$(cd "$(dirname "$0")/.." && pwd)
T="$ROOT/target"
OUT="$ROOT/dist"
SRC="$ROOT/packaging"

VER=$(sed -n 's/^const VERSION: &str = "\(.*\)";/\1/p' "$ROOT/src/main.rs" | head -1)
[ -n "$VER" ] || { echo "cannot read VERSION from src/main.rs"; exit 1; }
echo "version: $VER"

# Pre-package CJK purity gate: shipped headers/examples/sources must be English.
sh "$ROOT/packaging/check_cjk_shipped.sh" || exit 1

have() { [ -f "$1" ] || { echo "missing binary: $1"; echo "build it first: sh packaging/setup-toolchain.sh"; exit 1; }; }

X64=$T/x86_64-unknown-linux-gnu/release/rcc
A64=$T/aarch64-unknown-linux-musl/release/rcc
I386=$T/i686-unknown-linux-musl/release/rcc
ARM7=$T/armv7-unknown-linux-musleabihf/release/rcc
W64=$T/x86_64-pc-windows-gnu/release/rcc.exe
W32=$T/i686-pc-windows-gnu/release/rcc.exe

have "$X64"; have "$A64"; have "$I386"; have "$ARM7"; have "$W64"; have "$W32"

# ---- Windows, both bitnesses ---------------------------------------------
win_pkg() {
    dir="$1"; exe="$2"; stub="$3"
    rm -rf "$dir"
    mkdir -p "$dir"
    cp "$exe" "$dir/rcc.exe"
    [ -f "$stub" ] && cp "$stub" "$dir/bcryptprimitives.dll"
    cp -r "$ROOT/include" "$dir/include"
    cp "$SRC/install.bat" "$SRC/HOWTO.txt" "$SRC/rcc-path.ps1" "$SRC/check.bat" "$SRC/rcc-unpath.ps1" "$dir/"
    cp "$SRC/hello.c" "$dir/"
    cp "$ROOT/README.md" "$dir/"
    cp -r "$ROOT/examples" "$dir/examples"
    printf '%s\n' "$VER" > "$dir/VERSION"
}

# Both Win64 (PE32+) and Win32 (PE32) are released. The stub dll beside the
# exe supplies ProcessPrng under wine 6.0; on real Windows the system dll wins.
win_pkg "$OUT/win64" "$W64" "$T/x86_64-pc-windows-gnu/release/bcryptprimitives.dll"
win_pkg "$OUT/win32" "$W32" "$T/i686-pc-windows-gnu/release/bcryptprimitives.dll"

# ---- Linux / Termux -------------------------------------------------------
unix_pkg() {
    dir="$1"; howto="$2"
    rm -rf "$dir"
    mkdir -p "$dir"
    cp "$X64"  "$dir/rcc-x86_64"
    cp "$A64"  "$dir/rcc-aarch64"
    cp "$ARM7" "$dir/rcc-armv7"
    cp "$I386" "$dir/rcc-i686"
    chmod 755 "$dir"/rcc-*
    cp -r "$ROOT/include" "$dir/include"
    cp "$SRC/install-termux.sh" "$dir/install.sh"
    cp "$SRC/$howto" "$dir/"
    cp "$ROOT/README.md" "$dir/"
    printf '%s\n' "$VER" > "$dir/VERSION"
}

unix_pkg "$OUT/linux"  HOWTO-linux.txt
unix_pkg "$OUT/termux" HOWTO-termux.txt

# ---- archives -------------------------------------------------------------
rm -f "$OUT/rcc-win64.zip" "$OUT/rcc-win32.zip" "$OUT/rcc-linux.tar.gz" "$OUT/rcc-termux.tar.gz"
( cd "$OUT/win64" && zip -qr "$OUT/rcc-win64.zip" . )
( cd "$OUT/win32" && zip -qr "$OUT/rcc-win32.zip" . )
( cd "$OUT" && tar czf rcc-linux.tar.gz linux )
( cd "$OUT" && tar czf rcc-termux.tar.gz termux )

# ---- debs -----------------------------------------------------------------
sh "$SRC/build-deb.sh"

# Optional extraction-level smoke: RCC_SMOKE=1 unpacks each package and runs
# the bundled binary through the format-matched launcher (wine for PE, host
# or qemu for ELF). PE products are never exec'd directly on an ELF host.
if [ "${RCC_SMOKE:-0}" = "1" ]; then
    echo
    echo "---- extraction smoke ----"
    sh "$SRC/smoke-extract.sh" "$OUT/linux" || exit 1
    sh "$SRC/smoke-extract.sh" "$OUT/rcc-win64.zip" || exit 1
    sh "$SRC/smoke-extract.sh" "$OUT/rcc-win32.zip" || exit 1
fi

echo
echo "---- dist ----"
ls -l "$OUT"/*.zip "$OUT"/*.tar.gz "$OUT"/deb/*.deb 2>/dev/null