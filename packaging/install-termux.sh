#!/usr/bin/env sh
# ------------------------------------------------------------
#  rcc installer for Termux (Android) and any Linux
#  everything lives in a versioned library directory that users do not
#  normally browse, so an accidental delete or upgrade cannot break it:
#     Termux          -> $PREFIX/lib/rcc/<ver>     link: $PREFIX/bin/rcc
#     Linux (root)    -> /usr/lib/rcc/<ver>        link: /usr/bin/rcc
#     Linux (no root) -> ~/.local/lib/rcc/<ver>    link: ~/.local/bin/rcc
#  layout:  <dir>/rcc  <dir>/include/*.h
#  usage:   sh install-termux.sh        (or: RCC_HOME=/some/dir sh install-termux.sh)
# ------------------------------------------------------------
set -e

HERE=$(cd "$(dirname "$0")" && pwd)
cd "$HERE"

echo "=============================================="
echo "  rcc installer - Termux / Linux"
echo "=============================================="
echo

ARCH=${RCC_ARCH:-$(uname -m)}
# Four static binaries, picked by uname -m:
#   aarch64/arm64  64-bit ARM (nearly every phone made today)
#   armv7l/armv8l  32-bit ARM (older phones, armhf boxes)
#   x86_64/amd64   64-bit intel (emulators, Chromebooks, ordinary Linux)
#   i686/i386/x86  32-bit intel (old machines, 32-bit emulators)
case "$ARCH" in
    aarch64|arm64)         BIN=rcc-aarch64 ;;
    armv7l|armv8l|armv7*)  BIN=rcc-armv7 ;;
    x86_64|amd64)          BIN=rcc-x86_64 ;;
    i686|i386|x86|i586)    BIN=rcc-i686 ;;
    *)                     echo "[ERROR] unsupported architecture: $ARCH"; exit 1 ;;
esac
echo "arch    : $ARCH  ->  $BIN"

# ---- target directories: versioned library dir + a link on PATH ----
RCCVER=$(cat "$HERE/VERSION" 2>/dev/null | tr -d '\r\n')
[ -n "$RCCVER" ] || RCCVER=$(sed -n 's/^const VERSION: &str = "\(.*\)";/\1/p' "$HERE/../src/main.rs" 2>/dev/null)
[ -n "$RCCVER" ] || RCCVER=1.4.15

if [ -n "$RCC_HOME" ]; then
    DEST="$RCC_HOME"
    LINK="${RCC_BIN:-$HOME/.local/bin}"
elif [ -n "$PREFIX" ] && [ -d "$PREFIX" ]; then
    DEST="$PREFIX/lib/rcc/$RCCVER"
    LINK="$PREFIX/bin"
elif [ "$(id -u)" = "0" ]; then
    DEST="/usr/lib/rcc/$RCCVER"
    LINK="/usr/bin"
else
    DEST="$HOME/.local/lib/rcc/$RCCVER"
    LINK="$HOME/.local/bin"
fi

case "$PREFIX" in
    *com.termux*) echo "termux  : yes (PREFIX=$PREFIX)" ;;
    *)            [ -n "$PREFIX" ] && echo "prefix  : $PREFIX" ;;
esac
echo "version : $RCCVER"
echo "install : $DEST"
echo "link    : $LINK/rcc"

if [ ! -f "$BIN" ]; then
    echo "[ERROR] $BIN not found in $HERE"
    echo "        unpack the whole archive, do not move files around."
    exit 1
fi

echo
echo "[1/3] binary  -> $DEST/rcc"
mkdir -p "$DEST"
cp "$BIN" "$DEST/rcc"
chmod 755 "$DEST/rcc"
mkdir -p "$LINK" 2>/dev/null || true
if ln -sf "$DEST/rcc" "$LINK/rcc" 2>/dev/null; then
    echo "      link    : $LINK/rcc -> $DEST/rcc"
else
    echo "      WARN: cannot create $LINK/rcc, call $DEST/rcc directly"
    LINK="$DEST"
fi

# ---- drop older version folders: an upgrade must not leave two rcc trees ----
LIBROOT=$(dirname "$DEST")
if [ -n "$RCC_KEEPOLD" ]; then
    :
elif [ -d "$LIBROOT" ]; then
    for old in "$LIBROOT"/*; do
        [ -d "$old" ] || continue
        [ "$old" = "$DEST" ] && continue
        case "$(basename "$old")" in
            [0-9]*.[0-9]*) rm -rf "$old" && echo "      removed old version: $old" ;;
        esac
    done
fi

if [ -d "$HERE/include" ]; then
    echo "[2/3] headers -> $DEST/include"
    mkdir -p "$DEST/include"
    cp -f "$HERE"/include/*.h "$DEST/include"/ 2>/dev/null || true
else
    echo "[2/3] headers: built into the binary, skipped"
fi

echo "[3/3] self test"
if ! "$DEST/rcc" --version; then
    echo
    echo "[ERROR] the installed binary cannot run here."
    echo "        arch detected : $ARCH  (file: $BIN)"
    echo "        possible causes:"
    echo "          - wrong archive for your CPU"
    echo "          - exec blocked in that directory (Android restrictions)"
    echo "            try: cp $BIN \$HOME/rcc && chmod 755 \$HOME/rcc"
    exit 1
fi

TMPD="${TMPDIR:-/tmp}"
if [ ! -d "$TMPD" ]; then TMPD="$HOME"; fi
cat > "$TMPD/rcc_t.c" <<'EOF'
#include <stdio.h>
int main(void) {
    int i, s = 0;
    for (i = 1; i <= 10; i++) s += i;
    printf("rcc ok, sum=%d\n", s);
    return 0;
}
EOF

if "$DEST/rcc" -O2 -o "$TMPD/rcc_t" "$TMPD/rcc_t.c"; then
    echo "      compile ok: $TMPD/rcc_t"
    case "$ARCH" in
        x86_64|amd64)
            "$TMPD/rcc_t" && echo "      run ok"
            ;;
        *)
            echo "      NOTE: this is $ARCH, output is x86-64, cannot run here."
            echo "            to run it, install qemu-user-x86-64 in Termux:"
            echo "              pkg install qemu-user-x86-64"
            echo "              qemu-x86_64 $TMPD/rcc_t"
            ;;
    esac
    rm -f "$TMPD/rcc_t" "$TMPD/rcc_t.c"
else
    echo "[ERROR] self test failed, please report this output"
    exit 1
fi

# ---- PATH: append the target directory to the shell rc file (idempotent) ----
add_path() {
    f="$1"
    cr="$2"
    if [ ! -f "$f" ]; then
        [ "$cr" = "1" ] || return 0
        : > "$f"
    fi
    if grep -q "^# rcc:path:$LINK\$" "$f" 2>/dev/null; then
        return 0
    fi
    # Remove any block left by an earlier install (the marker may point at a
    # different directory if PREFIX changed), then append exactly one.
    if grep -q "^# rcc:path:" "$f" 2>/dev/null; then
        tmp="$f.rcc.tmp"
        awk 'BEGIN{skip=0} /^# rcc:path:/ {skip=1; next} skip==1 && /^export PATH=/ {skip=0; next} {skip=0; print}' "$f" > "$tmp" && mv "$tmp" "$f"
        echo "      stale PATH block replaced in $f"
    fi
    printf '\n# rcc:path:%s\nexport PATH="%s:$PATH"\n' "$LINK" "$LINK" >> "$f"
    echo "      PATH line appended to $f"
}

case ":${PATH}:" in
    *":$LINK:"*)
        echo
        echo "PATH    : already contains $LINK"
        ;;
    *)
        echo
        echo "PATH    : adding $LINK"
        add_path "$HOME/.bashrc" 1
        add_path "$HOME/.zshrc" 0
        add_path "$HOME/.profile" 1
        echo "          open a new shell, or run:  export PATH=\"$LINK:\$PATH\""
        ;;
esac

echo
echo "=============================================="
echo "  INSTALL OK   ->  $DEST"
echo "=============================================="
echo
echo "try:"
echo "    rcc hello.c -o hello"
echo "    rcc -O2 demo_max.c -o demo && ./demo            (x86_64 host only)"
echo "    rcc --target=aarch64 hello.c -o hello-arm64     (cross build a64 from Termux)"
echo "    rcc --target=windows -O2 hello.c -o hello.exe   (make a Windows exe)"
echo "    rcc -S hello.c                                  (asm only)"
echo
echo "uninstall:  rm -rf $DEST $LINK/rcc   (and drop the PATH line from your shell rc)"