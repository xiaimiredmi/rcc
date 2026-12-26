#!/bin/bash
# Line-level struct layout cross-check counter (packed / aligned / nested).
# Usage: ./diff-count.sh out-rcc.txt
#   MATCH   - rcc output byte-for-byte identical to gcc baseline
#   DIFFER  - value lines differ (diff removed/changed count reported)
#   BLOCKED - rcc emitted diagnostic / unsupported / not-supported markers
set -u
DIR="$(dirname "$0")"
GCC="$DIR/out-gcc.txt"
RCC="${1:?usage: diff-count.sh out-rcc.txt}"

if [ ! -f "$RCC" ]; then echo "STATUS=BLOCKED (no rcc output: $RCC)"; exit 2; fi

total=$(wc -l < "$GCC")
blocked=$(grep -cE 'error\[|unsupported|not-supported|not supported|blocked|diagnostic' "$RCC" || true)
removed=$(diff "$GCC" "$RCC" | grep -c '^<' || true)
added=$(diff "$GCC" "$RCC" | grep -c '^>' || true)

echo "baseline_lines=$total"
echo "rcc_lines=$(wc -l < "$RCC")"
echo "blocked_markers=$blocked"
echo "removed_or_changed_lines=$removed"
echo "added_lines=$added"

if [ "$blocked" -gt 0 ]; then
  echo "STATUS=BLOCKED"
elif [ "$removed" -eq 0 ] && [ "$added" -eq 0 ]; then
  echo "STATUS=MATCH (byte-for-byte identical)"
else
  echo "STATUS=DIFFER"
fi
