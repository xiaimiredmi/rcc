#!/bin/sh
# rcc install script (Linux / macOS)
#   sh install.sh              install into /usr/local (falls back to sudo when not writable)
#   PREFIX=~/.local sh install.sh   install into the given prefix
#   sh install.sh --test       run the test suite after installing
set -e

PREFIX="${PREFIX:-/usr/local}"
RUN_TEST=0
for a in "$@"; do
    case "$a" in
        --test) RUN_TEST=1 ;;
        --help|-h)
            echo "usage: sh install.sh [--test]"
            echo "the PREFIX environment variable sets the install prefix (default /usr/local)"
            exit 0
            ;;
    esac
done

cd "$(dirname "$0")"

# 1. locate cargo
if command -v cargo >/dev/null 2>&1; then
    CARGO=cargo
elif [ -x "$HOME/.cargo/bin/cargo" ]; then
    CARGO="$HOME/.cargo/bin/cargo"
else
    echo "error: cargo not found. Install Rust first:"
    echo "  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"
    exit 1
fi

echo "==> using $CARGO ($($CARGO --version))"

# 2. prefer the prebuilt binary, build only when it is missing
SRC=""
if [ -x dist/linux/rcc ]; then
    SRC=dist/linux/rcc
    echo "==> using the prebuilt binary dist/linux/rcc"
else
    echo "==> building rcc (release)"
    "$CARGO" build --release
    SRC=target/release/rcc
fi

# 3. choose the install method
need_sudo=""
if [ ! -w "$PREFIX" ] && [ "$(id -u)" != "0" ]; then
    if command -v sudo >/dev/null 2>&1; then
        need_sudo="sudo"
    else
        echo "error: $PREFIX is not writable and sudo is unavailable; use PREFIX=~/.local sh install.sh"
        exit 1
    fi
fi

echo "==> installing into $PREFIX"
$need_sudo mkdir -p "$PREFIX/bin" "$PREFIX/lib/rcc/include"
$need_sudo install -m 755 "$SRC" "$PREFIX/bin/rcc"
for h in include/*.h; do
    $need_sudo install -m 644 "$h" "$PREFIX/lib/rcc/include/"
done

# 4. verify
echo "==> verify"
"$PREFIX/bin/rcc" --version

TMPC=$(mktemp /tmp/rcc-check-XXXXXX.c)
TMPB=$(mktemp /tmp/rcc-check-XXXXXX)
cat > "$TMPC" <<'EOF'
#include <stdio.h>
int main(void) { printf("rcc install ok\n"); return 0; }
EOF
"$PREFIX/bin/rcc" -o "$TMPB" "$TMPC"
OUT=$("$TMPB")
rm -f "$TMPC" "$TMPB"
if [ "$OUT" != "rcc install ok" ]; then
    echo "error: self-check failed"
    exit 1
fi
echo "    $OUT"

# 5. optional tests
if [ "$RUN_TEST" = "1" ]; then
    echo "==> running the test suite (compared against gcc)"
    python3 tests/run_tests.py
fi

echo ""
echo "installed:$PREFIX/bin/rcc"
echo "header directory:$PREFIX/lib/rcc/include"
echo ""
echo "try it:"
echo "  echo 'int main(){return 0;}' > a.c && rcc a.c -o a && ./a"
echo "use it as CC:"
echo "  export CC=rcc"