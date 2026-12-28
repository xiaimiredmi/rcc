#!/bin/sh
# ------------------------------------------------------------
#  build-setup.sh - build the two Windows installers (NSIS) from the
#  trees that build-all.sh already staged in dist/.
#
#  Needs makensis (NSIS 3.x) on PATH. Nothing is compiled here.
#
#  output (in dist/):
#     rcc-<ver>-windows-x64-setup.exe
#     rcc-<ver>-windows-win32-setup.exe
# ------------------------------------------------------------
set -e

ROOT=$(cd "$(dirname "$0")/.." && pwd)
OUT="$ROOT/dist"
VER=$(sed -n 's/^const VERSION: &str = "\(.*\)";/\1/p' "$ROOT/src/main.rs" | head -1)
[ -n "$VER" ] || { echo "cannot read VERSION from src/main.rs"; exit 1; }
command -v makensis >/dev/null 2>&1 || { echo "makensis not found"; exit 1; }

for pair in "win64 x64" "win32 win32"; do
    set -- $pair
    dir="$OUT/$1"
    tag="$2"
    [ -d "$dir" ] || { echo "missing $dir; run packaging/build-all.sh first"; exit 1; }
    cp "$ROOT/packaging/rcc-setup.nsi" "$dir/rcc-setup.nsi"
    [ -f "$dir/rcc-unpath.ps1" ] || cp "$ROOT/packaging/rcc-unpath.ps1" "$dir/"
    ( cd "$dir" && makensis -V2 -NOCD \
        -DOUTFILE="$OUT/rcc-$VER-windows-$tag-setup.exe" \
        -DEXEFILE=rcc.exe rcc-setup.nsi )
    rm -f "$dir/rcc-setup.nsi"
    echo "built $OUT/rcc-$VER-windows-$tag-setup.exe"
done
