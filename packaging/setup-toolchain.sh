#!/bin/sh
# ------------------------------------------------------------
#  setup-toolchain.sh - install everything this repo needs to build and
#  test rcc, on whatever Linux this happens to be, then build the binaries.
#
#  Usage:
#     sh packaging/setup-toolchain.sh              install deps + build
#     sh packaging/setup-toolchain.sh --deps       dependencies only
#     sh packaging/setup-toolchain.sh --build      build only
#     sh packaging/setup-toolchain.sh --test       build, then run all suites
#
#  Supported package managers: apt (Debian/Ubuntu), dnf (Fedora/RHEL 8+),
#  yum (RHEL 7/CentOS), pacman (Arch/Manjaro), zypper (openSUSE),
#  apk (Alpine/postmarketOS), pkg (Termux).
# ------------------------------------------------------------
set -e

ROOT=$(cd "$(dirname "$0")/.." && pwd)
DO_DEPS=1
DO_BUILD=1
DO_TEST=0

for a in "$@"; do
    case "$a" in
        --deps)  DO_BUILD=0 ;;
        --build) DO_DEPS=0 ;;
        --test)  DO_TEST=1 ;;
        --help|-h)
            sed -n '2,15p' "$0"; exit 0 ;;
        *) echo "unknown option: $a"; exit 2 ;;
    esac
done

SUDO=""
if [ "$(id -u)" != "0" ] && command -v sudo >/dev/null 2>&1; then
    SUDO="sudo"
fi

say() { printf '\n== %s\n' "$*"; }

install_deps() {
    say "installing build dependencies"
    if command -v apt-get >/dev/null 2>&1; then
        # mingw-w64 for the Windows builds, qemu-user-static to run the
        # aarch64/i386 output, wine to smoke test the PE output
        $SUDO apt-get update -qq
        $SUDO DEBIAN_FRONTEND=noninteractive apt-get install -y \
            build-essential curl ca-certificates git \
            mingw-w64 qemu-user-static zip dpkg-dev xz-utils
        # wine is optional and heavy; try, but do not fail the install
        $SUDO DEBIAN_FRONTEND=noninteractive apt-get install -y wine64 || true
    elif command -v dnf >/dev/null 2>&1; then
        $SUDO dnf install -y gcc make curl git \
            mingw64-gcc mingw32-gcc qemu-user-static zip dpkg || true
    elif command -v yum >/dev/null 2>&1; then
        $SUDO yum install -y gcc make curl git \
            mingw64-gcc mingw32-gcc qemu-user-static zip || true
    elif command -v pacman >/dev/null 2>&1; then
        $SUDO pacman -Sy --noconfirm --needed base-devel curl git \
            mingw-w64-gcc qemu-user-static zip
    elif command -v zypper >/dev/null 2>&1; then
        $SUDO zypper install -y gcc make curl git \
            cross-x86_64-w64-mingw32-gcc cross-i686-w64-mingw32-gcc \
            qemu-linux-user zip || true
    elif command -v apk >/dev/null 2>&1; then
        $SUDO apk add --no-cache build-base curl git zip
        # Alpine has no mingw; the Windows build is skipped there
        $SUDO apk add --no-cache qemu-x86_64 qemu-aarch64 qemu-i386 2>/dev/null || true
    else
        echo "no known package manager; install rust + mingw-w64 by hand"
    fi

    if ! command -v cargo >/dev/null 2>&1; then
        say "installing rust"
        curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs |
            sh -s -- -y --profile minimal
        # shellcheck disable=SC1091
        . "$HOME/.cargo/env"
    fi

    say "adding rust targets"
    rustup target add \
        x86_64-unknown-linux-gnu \
        i686-unknown-linux-musl \
        aarch64-unknown-linux-musl \
        armv7-unknown-linux-musleabihf \
        x86_64-pc-windows-gnu \
        i686-pc-windows-gnu || true
}

build_all() {
    say "building"
    export PATH="$HOME/.cargo/bin:$PATH"
    cd "$ROOT"

    # static host binary: no glibc version dependency at all
    RUSTFLAGS="-C target-feature=+crt-static -C relocation-model=static \
-C link-arg=-static -C link-arg=-no-pie" \
        cargo build --release --target x86_64-unknown-linux-gnu
    cp target/x86_64-unknown-linux-gnu/release/rcc target/release/rcc

    RUSTFLAGS="-C linker=rust-lld -C link-self-contained=yes" \
        cargo build --release --target i686-unknown-linux-musl
    RUSTFLAGS="-C linker=rust-lld -C link-self-contained=yes" \
        cargo build --release --target aarch64-unknown-linux-musl
    RUSTFLAGS="-C linker=rust-lld -C link-self-contained=yes" \
        cargo build --release --target armv7-unknown-linux-musleabihf

    if command -v x86_64-w64-mingw32-gcc >/dev/null 2>&1; then
        CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc \
            cargo build --release --target x86_64-pc-windows-gnu
    else
        echo "mingw-w64 missing, skipping the Windows build"
    fi
    if command -v i686-w64-mingw32-gcc >/dev/null 2>&1; then
        # rustc links one symbol that old msvcrt does not export
        printf 'typedef unsigned short WCHAR;\nvoid* GetHostNameW(WCHAR*p,int n){return 0;}\n' > /tmp/rcc_ghn.c
        i686-w64-mingw32-gcc -c /tmp/rcc_ghn.c -o /tmp/rcc_ghn.o
        CARGO_TARGET_I686_PC_WINDOWS_GNU_LINKER=i686-w64-mingw32-gcc \
            CARGO_TARGET_I686_PC_WINDOWS_GNU_RUSTFLAGS="-C link-arg=/tmp/rcc_ghn.o" \
            cargo build --release --target i686-pc-windows-gnu
    fi

    # wine 6.0 lacks bcryptprimitives.dll!ProcessPrng; ship a xorshift shim next
    # to the PE so the compiler exe starts under wine.
    if command -v x86_64-w64-mingw32-gcc >/dev/null 2>&1; then
        x86_64-w64-mingw32-gcc -shared -O2 -s -static \
            -o "$T/x86_64-pc-windows-gnu/release/bcryptprimitives.dll" \
            "$ROOT/packaging/bcryptprimitives.c"
    fi
    if command -v i686-w64-mingw32-gcc >/dev/null 2>&1; then
        i686-w64-mingw32-gcc -shared -O2 -s -static -Wl,--kill-at \
            -o "$T/i686-pc-windows-gnu/release/bcryptprimitives.dll" \
            "$ROOT/packaging/bcryptprimitives.c"
    fi
}

run_tests() {
    say "tests"
    cd "$ROOT"
    RCC_BIN=target/release/rcc python3 tests/run_tests.py || true

    if command -v qemu-i386-static >/dev/null 2>&1; then
        RCC_BIN=target/i686-unknown-linux-musl/release/rcc RCC_TARGET=i386 \
            RCC_RUNNER=qemu-i386-static python3 tests/run_tests.py || true
    fi
    if command -v qemu-aarch64-static >/dev/null 2>&1; then
        printf '#!/bin/sh\nexec %s %s "$@"\n' \
            "$(command -v qemu-aarch64-static)" \
            "$ROOT/target/aarch64-unknown-linux-musl/release/rcc" > /tmp/rcc-a64.sh
        chmod +x /tmp/rcc-a64.sh
        RCC_BIN=/tmp/rcc-a64.sh RCC_TARGET=aarch64 RCC_RUNNER=qemu-aarch64-static \
            python3 tests/run_tests.py || true
    fi
    if command -v wine64 >/dev/null 2>&1; then
        WINEDEBUG=-all RCC_BIN=target/release/rcc RCC_TARGET=windows \
            WINE_BIN=$(command -v wine64) python3 tests/run_tests.py || true
    fi
    RCC_BIN=target/release/rcc sh tests/artifacts.sh || true
}

[ "$DO_DEPS" = "1" ] && install_deps
[ "$DO_BUILD" = "1" ] && build_all
[ "$DO_TEST" = "1" ] && run_tests

say "done"
echo "packages:  sh packaging/build-all.sh"