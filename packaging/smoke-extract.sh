#!/bin/sh
# ------------------------------------------------------------
#  smoke-extract.sh - extraction-level package smoke probe.
#
#  Unpacks a release archive (.zip / .tar.gz) or a packaged directory into
#  a scratch dir, then classifies every bundled executable by its magic
#  bytes and runs the right launcher:
#
#    PE  (MZ, 0x4D5A)  -> wine (wine64 / wine32 / $WINE_BIN)
#    ELF (7F 'E' 'L' 'F') -> host exec, or qemu-user-static by arch suffix
#
#  The previous wrapper launched the packaged rcc.exe straight on the host,
#  which returned "Exec format error" for PE products. Format detection here
#  prevents that; a PE product is never exec'd directly on an ELF host.
#
#  Usage:
#    sh packaging/smoke-extract.sh dist/win64
#    sh packaging/smoke-extract.sh dist/rcc-win64.zip
#    WINE_BIN=wine64 sh packaging/smoke-extract.sh dist/win32
#
#  Exit: 0 all detected products ran (or PE skipped because wine absent),
#        1 a detected product failed, 2 bad arguments.
# ------------------------------------------------------------
set -u

ROOT=$(cd "$(dirname "$0")/.." && pwd)
SRC=${1:-}
[ -n "$SRC" ] || { echo "usage: $0 <archive-or-dir>"; exit 2; }
[ -e "$SRC" ] || { echo "not found: $SRC"; exit 2; }

WORK=$(mktemp -d "${TMPDIR:-/tmp}/rcc-smoke.XXXXXX")
trap 'rm -rf "$WORK"' EXIT

# ---- unpack ---------------------------------------------------------------
case "$SRC" in
    *.zip)
        command -v unzip >/dev/null 2>&1 || { echo "unzip required"; exit 1; }
        unzip -q "$SRC" -d "$WORK"
        ;;
    *.tar.gz|*.tgz)
        tar xzf "$SRC" -C "$WORK"
        ;;
    *)
        cp -r "$SRC"/. "$WORK"/
        ;;
esac

classify() {
    # print "pe", "elf" or "other" for the file at $1
    f=$1
    magic=$(head -c 2 "$f" | od -An -tx1 | tr -d ' \n')
    case "$magic" in
        4d5a) echo pe; return ;;
    esac
    magic4=$(head -c 4 "$f" | od -An -tx1 | tr -d ' \n')
    case "$magic4" in
        7f454c46) echo elf; return ;;
    esac
    echo other
}

pe_bits() {
    # Read the PE Machine field: 0x014c (i386) = PE32/32-bit,
    # 0x8664 (amd64) = PE32+/64-bit. Falls back to 64 on any read error.
    f=$1
    lfanew=$(od -An -tu4 -j 60 -N 4 "$f" | tr -d ' \n')
    case "$lfanew" in ''|*[!0-9]*) echo 64; return ;; esac
    machine=$(od -An -tu2 -j $((lfanew + 4)) -N 2 "$f" | tr -d ' \n')
    [ "$machine" = "332" ] && { echo 32; return; }
    echo 64
}

qemu_for() {
    case "$1" in
        *aarch64|*arm64) echo qemu-aarch64-static ;;
        *armv7|*armhf)    echo qemu-arm-static ;;
        *i686|*i386)      echo qemu-i386-static ;;
        *) echo "" ;;
    esac
}

fail=0
ran=0
skipped=0

# collect candidate executables: rcc.exe and the rcc-<arch> ELF binaries
set +e
for f in $(find "$WORK" -type f \( -name 'rcc.exe' -o -name 'rcc-x86_64' \
        -o -name 'rcc-aarch64' -o -name 'rcc-armv7' -o -name 'rcc-i686' \) | sort); do
    cls=$(classify "$f")
    rel=${f#$WORK/}
    case "$cls" in
        pe)
            # PE32 (i386) must only go to wine32; a wine64 runtime cannot run a
            # PE32 image, so do not fall back to wine64/wine for it and count an
            # absent wine32 as SKIP, not FAIL. Bits are read from the PE header
            # because archive entry names do not carry the bitness.
            bits=$(pe_bits "$f")
            case "$bits" in
                32)
                    wine=${WINE_BIN:-}
                    [ -n "$wine" ] || { command -v wine32 >/dev/null 2>&1 && wine=wine32; }
                    ;;
                *)
                    wine=${WINE_BIN:-}
                    [ -n "$wine" ] || { command -v wine64 >/dev/null 2>&1 && wine=wine64; }
                    [ -n "$wine" ] || { command -v wine >/dev/null 2>&1 && wine=wine; }
                    ;;
            esac
            if [ -z "$wine" ]; then
                echo "SKIP  $rel (PE$bits; wine$bits not available in this environment)"
                skipped=$((skipped+1))
                continue
            fi
            echo "RUN   $rel (wine: $wine)"
            "$wine" "$f" --version >"$WORK/out.log" 2>&1
            rc=$?
            if [ $rc -ne 0 ]; then
                echo "FAIL  $rel (wine exit $rc)"; sed 's/^/      /' "$WORK/out.log" | head -5
                fail=$((fail+1))
            else
                sed 's/^/      /' "$WORK/out.log" | head -2
                ran=$((ran+1))
            fi
            ;;
        elf)
            q=$(qemu_for "$f")
            if [ -n "$q" ] && command -v "$q" >/dev/null 2>&1; then
                echo "RUN   $rel ($q)"
                "$q" "$f" --version >"$WORK/out.log" 2>&1
                rc=$?
            else
                echo "RUN   $rel (host)"
                "$f" --version >"$WORK/out.log" 2>&1
                rc=$?
                # Cross-arch ELF on a host without qemu returns 126 (Exec
                # format) / 127; that is an environment blocker, not a
                # product failure, so count it as skipped rather than failed.
                if { [ "$rc" -eq 126 ] || [ "$rc" -eq 127 ]; } && [ -n "$q" ]; then
                    echo "SKIP  $rel ($q not available in this environment)"
                    skipped=$((skipped+1))
                    continue
                fi
            fi
            if [ $rc -ne 0 ]; then
                echo "FAIL  $rel (exit $rc)"; sed 's/^/      /' "$WORK/out.log" | head -5
                fail=$((fail+1))
            else
                sed 's/^/      /' "$WORK/out.log" | head -2
                ran=$((ran+1))
            fi
            ;;
        *)
            echo "SKIP  $rel (not an executable: other format)"
            skipped=$((skipped+1))
            ;;
    esac
done
set -e

echo
echo "smoke-extract: ran=$ran skipped=$skipped fail=$fail"
[ "$fail" -eq 0 ]
