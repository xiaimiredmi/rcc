#!/bin/sh
# Build and run the artifact corpus, then check that the outputs are real.
#
#   RCC_BIN=/usr/bin/rcc sh tests/artifacts.sh
#
# Every program writes a file; the file is validated for magic bytes, size and
# (when python3 is around) structural sanity. The total output size is reported
# and must stay above MIN_TOTAL, so a silent codegen regression that produces
# empty files cannot pass.
set -u

HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/.." && pwd)
RCC=${RCC_BIN:-$ROOT/target/release/rcc}
SRC="$HERE/corpus/artifacts"
OUT=${OUT_DIR:-$HERE/artifacts/out}
MIN_TOTAL=${MIN_TOTAL:-10485760}

[ -x "$RCC" ] || { echo "no rcc at $RCC"; exit 1; }
mkdir -p "$OUT"
rm -f "$OUT"/*

echo "rcc     : $RCC"
"$RCC" --version | sed 's/^/          /'
echo "output  : $OUT"
echo

fail=0
total=0

run_one() {
    name=$1
    exe="$OUT/$name"
    printf '%-10s ' "$name"
    if ! "$RCC" -O1 "$SRC/$name.c" -o "$exe" >"$OUT/$name.build.log" 2>&1; then
        echo "COMPILE FAILED"; sed 's/^/    /' "$OUT/$name.build.log" | head -5; fail=$((fail+1)); return
    fi
    if ( cd "$OUT" && "./$name" >"$name.run.log" 2>&1 ); then :; else
        echo "RUN FAILED"; sed 's/^/    /' "$OUT/$name.run.log" | head -5; fail=$((fail+1)); return
    fi
    echo "ok"
}

for p in art_png art_bmp art_wav art_csv art_zip; do run_one "$p"; done

echo
echo "---- outputs ----"
for f in "$OUT"/art_png.png "$OUT"/art_bmp.bmp "$OUT"/art_wav.wav "$OUT"/art_csv.csv "$OUT"/art_zip.zip; do
    [ -f "$f" ] || { echo "MISSING $(basename "$f")"; fail=$((fail+1)); continue; }
    sz=$(wc -c <"$f")
    total=$((total + sz))
    printf '  %-14s %10s bytes\n' "$(basename "$f")" "$sz"
done

echo
echo "---- structure ----"
if command -v python3 >/dev/null 2>&1; then
python3 - "$OUT" <<'PY'
import sys, os, struct, zlib, zipfile, wave
out = sys.argv[1]
bad = 0

def check(cond, msg):
    global bad
    print(("  ok   " if cond else "  FAIL ") + msg)
    if not cond:
        bad += 1

p = os.path.join(out, "art_png.png")
d = open(p, "rb").read()
check(d[:8] == b"\x89PNG\r\n\x1a\n", "png signature")
i, idat = 8, b""
while i < len(d):
    ln = struct.unpack(">I", d[i:i+4])[0]
    typ = d[i+4:i+8]
    if typ == b"IDAT":
        idat += d[i+8:i+8+ln]
    i += 12 + ln
check(len(idat) > 1000000, "png idat payload present")
raw = zlib.decompress(idat)
check(len(raw) == 1024 * (1 + 1024 * 3), "png zlib stream decompresses to the right size")

p = os.path.join(out, "art_bmp.bmp")
d = open(p, "rb").read()
check(d[:2] == b"BM", "bmp signature")
check(struct.unpack("<I", d[18:22])[0] == 1024, "bmp width 1024")
check(struct.unpack("<I", d[22:26])[0] == 1024, "bmp height 1024")
check(len(d) == 54 + 1024 * 1024 * 3, "bmp body size")

p = os.path.join(out, "art_wav.wav")
w = wave.open(p)
check(w.getframerate() == 44100, "wav sample rate")
check(w.getnchannels() == 1, "wav mono")
check(w.getnframes() == 44100 * 20, "wav 20 s of frames")
mx = max(abs(x) for x in struct.unpack("<1000h", w.readframes(1000)))
check(mx > 1000, "wav carries a real signal")

p = os.path.join(out, "art_csv.csv")
lines = sum(1 for _ in open(p, "rb"))
check(lines == 200001, "csv row count")

p = os.path.join(out, "art_zip.zip")
z = zipfile.ZipFile(p)
check(z.testzip() is None, "zip crc of every entry")
check(len(z.namelist()) == 3, "zip entry count")

sys.exit(1 if bad else 0)
PY
if [ $? -ne 0 ]; then fail=$((fail+1)); fi
else
    echo "  python3 not found, structural checks skipped"
fi

echo
echo "---- total ----"
echo "  artifacts: $total bytes"
if [ "$total" -lt "$MIN_TOTAL" ]; then
    echo "  FAIL below the $MIN_TOTAL byte floor"
    fail=$((fail+1))
else
    echo "  ok, above the $MIN_TOTAL byte floor"
fi

if command -v sha256sum >/dev/null 2>&1; then
    ( cd "$OUT" && sha256sum art_png.png art_bmp.bmp art_wav.wav art_csv.csv art_zip.zip > SHA256SUMS )
    echo "  hash manifest: $OUT/SHA256SUMS"
fi

echo
if [ "$fail" -eq 0 ]; then echo "ARTIFACTS PASS"; else echo "ARTIFACTS FAIL ($fail problems)"; fi
[ "$fail" -eq 0 ]