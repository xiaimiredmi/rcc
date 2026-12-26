#!/bin/sh
# ------------------------------------------------------------
#  check_cjk_shipped.sh - pre-package CJK purity gate.
#
#  Every header, example and packaged source that ships in a release
#  (.h, .c, .bat, .txt, .sh) must contain no CJK / full-width non-ASCII text.
#  Messages and comments in the shipped surface stay English.
#
#  Exit status: 0 = clean, 1 = CJK hit (must fix before packaging).
# ------------------------------------------------------------
set -u

ROOT=$(cd "$(dirname "$0")/.." && pwd)

# CJK punctuation, hiragana/katana, CJK ext-A, CJK unified ideographs,
# halfwidth/fullwidth forms.
PAT='[\x{3000}-\x{303f}\x{3040}-\x{30ff}\x{3400}-\x{4dbf}\x{4e00}-\x{9fff}\x{ff00}-\x{ffef}]'

COUNT=0
HITS=""
find "$ROOT/include" "$ROOT/examples" "$ROOT/packaging" -type f \
    \( -name '*.h' -o -name '*.c' -o -name '*.bat' -o -name '*.txt' -o -name '*.sh' \) 2>/dev/null \
| while IFS= read -r f; do
    COUNT=$((COUNT + 1))
    if grep -qP "$PAT" "$f" 2>/dev/null; then
        echo "$f"
    fi
done > /tmp/check_cjk_hits.$$

HITS=$(cat /tmp/check_cjk_hits.$$ 2>/dev/null || true)
rm -f /tmp/check_cjk_hits.$$
COUNT=$(find "$ROOT/include" "$ROOT/examples" "$ROOT/packaging" -type f \
    \( -name '*.h' -o -name '*.c' -o -name '*.bat' -o -name '*.txt' -o -name '*.sh' \) 2>/dev/null | wc -l | tr -d ' ')

if [ -z "$COUNT" ] || [ "$COUNT" = "0" ]; then
    echo "check_cjk: no shipped files found under include/ examples/ packaging/"
    exit 1
fi

if [ -n "$HITS" ]; then
    echo "check_cjk: CJK characters found in shipped files:"
    echo "$HITS"
    exit 1
fi

echo "check_cjk: CJK scan clean ($COUNT shipped files)"
exit 0
