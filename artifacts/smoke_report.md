# rcc 1.4.6 - package smoke report (final)

## Six-target suites (closure evidence; compiler not rerun this round)

| Target | Executor | Result | t50 | t51 | t52 | t53 | t54 | t55 |
|---|---|---|---|---|---|---|---|---|
| linux/x86-64 | native host ELF | 54/0/0 | MATCH | PASS | PASS | PASS | MATCH | MATCH |
| linux/i686 musl | qemu-i386-static | 45/0/7 | SKIP | PASS | PASS | PASS | SKIP | SKIP |
| linux/aarch64 musl | qemu-aarch64-static | 49/0/3 | SKIP | PASS | PASS | PASS | SKIP | MATCH |
| linux/armv7 musl | qemu-arm-static | 45/0/7 | SKIP | PASS | PASS | PASS | SKIP | SKIP |
| win64 PE32+ | wine64 (upstream full run) | 49/0/3 | SKIP | PASS | PASS | PASS | SKIP | MATCH |
| win32 PE32 | none | SKIP all | - | - | - | - | - | - |

i386/armv7 skips: t07_global, t08_types, t10_bits (ILP32), t46_asm_bitops,
t50_int128, t54_asm_membit, t55_layout. a64/win64 skips: t46_asm_bitops,
t50_int128, t54_asm_membit. Zero FAIL on the five executed targets. win32 PE32
was compiled and linked only; it was not executed in this environment (no
libwine:i386), so it carries no pass/fail tally.

## Per-package extraction smoke (smoke-extract.sh, this round)

The wrapper classifies PE vs ELF by magic bytes, then reads the PE Machine field
to route PE32 to wine32 only (no wine64 fallback). A missing wine runtime is
counted SKIP, not FAIL.

### rcc-linux.tar.gz / unpacked linux dir
- 4 ELF binaries ran: x86_64 host, aarch64 qemu-aarch64, armv7 qemu-arm,
  i686 qemu-i386; every `--version` reports `rcc 1.4.6 (build 2026-12-13)`.
- ran=4 skipped=0 fail=0.

### rcc-termux.tar.gz
- Same four ELF binaries via host/qemu; `--version` 1.4.6 on all.
- ran=4 skipped=0 fail=0.

### rcc-win64.zip (PE32+)
- SKIP: wine64 was rolled out of this round's sandbox image, so the PE32+ image
  is not executed at package level here. The 49/0/3 win64 tally is the upstream
  six-target run in closure_evidence_146.json.
- ran=0 skipped=1 fail=0.

### rcc-win32.zip (PE32)
- SKIP: wine32 not available in this environment. The PE32 image is not
  executed; recorded SKIP (not FAIL).

### Four debs (extracted, dpkg-deb -x)
- Control `Version: 1.4.6-1`, architecture matches; static binary 0755;
  postinst `KEEP=/usr/lib/rcc/1.4.6`; symlink and headers in place; no 1.4.5
  reference in control/postinst.
- amd64 native, arm64 qemu-aarch64, armhf qemu-arm, i386 qemu-i386 all report
  `rcc 1.4.6 (build 2026-12-13)`.

## Final checks (1.4.6)

- 0 Chinese: 16 shipped executables/DLLs, `strings -a -n 4` + CJK scan, 0 hits
  each; pre-package gate clean on 31 shipped source/header files.
- Corpus: five-file 15,343,902 bytes (full out dir 15,558,110 files bytes),
  above the 10,485,760-byte floor; PNG/BMP/WAV/CSV/ZIP structural checks pass.
- Golden record: `mona_lisa.png` 49,348 bytes, md5
  `3c82f8660d32ea15986552e7e81427aa`, regenerated this round and MATCH.
- Inner binaries match closure evidence by bytes and sha256
  (closure_evidence_146.json): host x64 2,710,640; i386 1,527,764;
  a64 1,593,432; armv7 1,567,304; win64 exe 2,246,064; win32 exe 2,186,097;
  win64 dll 12,800; win32 dll 11,776.
- Version consistency: package VERSION files and deb control are 1.4.6 /
  1.4.6-1. README/SPEC carry the Kernel compatibility (3.x) chapter with the
  measured final12 selection (19 REAL_PASS / 1 ASM_SWALLOW / 20 FAIL, 47.5%),
  dual-kernel r10 13/13 on 3.16.56 and 3.2.78 (zero regression vs r9), the
  `__int128` matrix and the four-group gap list.

## Manual verifier note

The verifier-hub CLI was absent in this sandbox; delivery validation used
equivalent manual checks: package format by suffix/magic, required archive
entries by zip/tar listing, deb control fields and postinst KEEP path, version
consistency across VERSION files and deb control, binary CJK strings scan, and
gold/corpus size+md5 comparison. See artifacts/deb_check.txt, check_chinese.txt,
corpus_size.txt, gold_md5.txt.
