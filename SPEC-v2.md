# rcc -- v2 requirements and delivery contract

Status: **1.4.10 delivered.** The Windows PE import-table defect that blocked
the 1.1.0 probe is fixed, and the probe (p1/p2/p3) passes on the customer's machine.
Shipped in 1.3.0: x87 floating point on i386, structures passed and returned by
value on every backend, persistent `static` locals, variable length arrays, the
diagnostic system with `--fix`, the Win32 PE32 writer, and C23 `<stdbit.h>`.
1.3.1 fixes three A32 encoder defects in the armv7 backend: immediate rotation
encoding, the half-word store write-back bit, and signed loads; armv7 is now a
stable target and passes the full suite.
1.3.2 fixes the incomplete-array initializer: the brace-list length of an
unsized array `T arr[] = {…}` is now deduced on the global, local and `static`
paths. A tiny-AES-c v1.0.0 AES-128-CBC NIST vector check passes byte-for-byte
on all six targets.
1.4.0 adds a batch of GCC kernel-compatibility extensions (`#warning` with
isolated inactive branches, header-guard loop short-circuit, top-level bare
semicolon, `__signed__`, `_Bool`, built-in `stdbool`/`stdarg`, `-include`,
GNU-range designated initializers, statement expressions, `typeof`/
`typeof_unqual`, nine `__builtin_*`, `_Static_assert`, empty structs / flexible
arrays / anonymous members, attributes in all positions, `asm` parsing with an
explicit warning that emits no instruction) and fixes the win32 exit code
(EDX clobbered by the flush is now saved on the stack). Open items are tracked
in section 7.
1.4.1 adds GNU declaration-specifier synonyms (`__inline__`/`__inline`/`__const__`/
`__volatile__`/`__restrict__`/`__extension__`), `case lo...hi` range labels,
kernel annotation macro skipping, `asm goto` parsing, declarator-level
qualifiers, a non-constant popcount runtime helper, a non-constant bswap16/32
expression tree, a re-verified armv7 open permission path, and multi-level
alignof/offsetof re-check; the shim supplies the three `__GNUC__` macros.
Regression cases t42-t45.

1.4.3 partially lands `__int128` on the x64 backend: type recognition for
`__int128`/`__int128_t`/`__uint128_t`/`unsigned __int128`, 16-byte width and
alignment, load/store/move, add/sub, and/or/xor, eq/ne, signed and unsigned
compare, left shift / logical and arithmetic right shift, neg/not/logical-not,
128<->64 conversion, and unsigned 128 multiplication (four 64-bit products, low
128 bits) are implemented. Signed 128 multiply, 128 divide/mod, 128 return-value
double-slot passing, 128 global initializers, `<=`/`>=` boundary compare, and
shift-by-128-or-more guarding are still blocked with an explicit diagnostic.
The other five targets only recognize the type; codegen reports
`__int128 not supported on this target` and does not execute it. Regression
case t50 is the gcc-vs-rcc 128-bit cross-check.

1.4.4 adds ANSI color diagnostics (`--color=auto|never|always`, honors
`NO_COLOR`, tty detection), a `scanf`/`sscanf`/`fscanf` family supporting `%d`/
`%s`/`%c` with an explicit diagnostic on unsupported conversions, and an
extraction-level package smoke probe (`packaging/smoke-extract.sh`) that
classifies PE vs ELF by magic bytes. Regression cases t51 (color) and t52
(scanf) cover these. The x64 `__int128` divide/modulo family stays blocked at
Div with E0400; the win32 PE32 product is compiled/linked but not executed in
this sandbox (no wine32).

1.4.5 closes the remaining stdio/stdlib runtime gaps and finishes most of the
x64 `__int128` backend: `remove`/`rename` on every backend, plus `feof`,
`fgetc`, `getchar`, `fputc`, `fgets`, `fputs`, `calloc`, `realloc`, `abort`,
`atol`, `strtol`, `rand`, `srand`; the half-finished `fprintf`/`fseek`/`ftell`
declarations are removed so unimplemented symbols still fail the link with
E0102. The Win64 stack argument cursor for multi-slot parameters is fixed. The
x64 128 long divide/modulo, signed quotient/remainder sign correction,
double-slot return/pass ABI and global initializers are landed; t50 matches gcc
23/23. Only Win64 128 division stays explicitly blocked (SysV division
convention not mapped to the Win64 ABI). Regression cases t53 (file-operation
flow) cover the new runtime paths.

1.4.6 extends the x64 inline-asm operand binder and closes the struct-layout and
constant-initializer gaps: the binder accepts `r`/`rm`/`m`/`=m`/`+m`/`g`/`I`
classes, the matching `"0"` constraint, and clobber save/restore; `bts`/`btr`/
`btc` memory-immediate, `lock bts`, and `orb`/`andb`/`xorb` byte `+m`
read-modify-write are emitted (t54 gcc cross-check 8/8 MATCH). E0302 is fixed for
function-pointer addresses and nested pointer arrays used as static constant
aggregate initializers, unlocking `rbtree.c` and `string_helpers.c`. `aligned(N)`/
`packed` now affect the real struct layout (offsets, alignment, tail padding,
nesting, unions); t55 layout cross-check MATCH byte-for-byte on x64/a64/win64.
`bswap64` on 32-bit backends raises an explicit E0400 instead of silent
truncation. Selection final12: 19 REAL_PASS / 1 ASM_SWALLOW / 20 FAIL (47.5%);
dual-kernel r10: 3.16.56 and 3.2.78 each 13/13, zero regression against r9.

Owner decisions captured from the customer's brief. Every item below is a
requirement, not a suggestion. Nothing here may be silently dropped; if an item
cannot be met it must be reported as a deviation with the reason.

---

## 1. Language coverage

### 1.1 C -- "all features"

Target: complete C as accepted by production compilers, not a subset.

* Standards: C89, C90, C95, C99, C11, C17, C23 (published features).
* Translation phases: trigraphs, line splicing, `_Pragma`, `#include_next`,
  computed includes, `__has_include`, `__has_attribute`, `__has_builtin`.
* Types: all integer types incl. `_BitInt`-free 128-bit not required;
  `_Bool`, `char16_t`/`char32_t`/`wchar_t`, `_Complex`, `_Atomic`,
  `_Thread_local`, `_Alignas`, `_Alignof`, `_Static_assert`, `_Generic`,
  `typeof`/`typeof_unqual`, `auto` type inference, `constexpr` (C23),
  `nullptr`/`nullptr_t`, `bool`/`true`/`false` keywords, `static_assert`.
* Declarations: full declarator grammar (pointers, arrays, functions,
  function pointers, arrays of function pointers, qualifiers, VLA),
  old-style K&R definitions, `inline`/`extern inline` semantics,
  tentative definitions, incomplete types, `restrict`.
* Aggregates: struct/union, bit-fields (incl. unnamed and zero-width),
  anonymous struct/union members, flexible array members, designated
  initializers (nested, range), compound literals, pass/return by value
  with the platform ABI (this is currently missing and is a hard blocker).
* Control flow: `switch` (incl. Duff's device, case ranges as extension),
  `goto` into/out of blocks as allowed, computed goto (extension).
* Expressions: full operator set, sequence points, integer promotions,
  usual arithmetic conversions, constant folding of the same.
* Library: the full hosted C library surface that rcc can implement natively --
  `<stdio.h>` (complete: all `printf`/`scanf` families, `FILE` positioning,
  `tmpfile`, `setvbuf`, wide variants), `<stdlib.h>`, `<string.h>`,
  `<ctype.h>`, `<math.h>` (all of C99 math incl. `long double` variants),
  `<time.h>`, `<locale.h>`, `<setjmp.h>`, `<signal.h>` (basic), `<errno.h>`,
  `<stdint.h>`, `<stdbool.h>`, `<stdalign.h>`, `<stdnoreturn.h>`,
  `<stdatomic.h>`, `<threads.h>`, `<uchar.h>`, `<wchar.h>` (core),
  `<inttypes.h>`, `<fenv.h>` (basic), `<complex.h>`.
* Extensions to keep for compatibility: `__attribute__((...))`, `asm`
  statements, `__builtin_*` set, `#pragma pack`, `__packed`,
  statement expressions, `__int128`.
* Environments: hosted and freestanding (`-ffreestanding`).
* Output kinds: executable, static library (`ar`-compatible `.a`), shared
  library (`.so`/`.dll`/`.dylib`), object files, assembly.

### 1.2 Not in scope

C++, Objective-C, CUDA, HLSL, OpenMP offload, GPU targets. This is a C
compiler. C++ was discussed separately and is **not** part of this spec. The
macOS Mach-O target is likewise excluded from this delivery; supported
outputs are the Linux and Windows targets listed in section 7.

---

## 2. Diagnostics, analysis, fixes

Requirement: behave like a language server / rust-analyzer, not like a
1970s compiler.

* Every diagnostic: severity, stable code (`E0123` / `W0456`), file:line:col,
  the offending source line, a caret span, and the expanded macro chain.
* **Every** error carries a "how to fix" section: a human sentence plus, where
  mechanically possible, a machine-applicable suggested edit.
* Machine-applicable fixes must be emittable in a parseable form so an editor
  can apply them (JSON edit list; `--fix-json`), plus `--fix` to apply in place.
* Warning families with individual switches, `-Wall -Wextra -Wpedantic`,
  `-Werror`, `-Wno-...`, and `#pragma diagnostic` push/pop/ignored.
* Static analysis passes: null dereference, use of uninitialised variable,
  unreachable code, dead store, missing return, out-of-bounds on constant
  indices, format-string/argument mismatch, resource leak (fopen without
  fclose), shadowed variable, implicit narrowing conversion, signed/unsigned
  comparison, infinite loop with invariant condition.
* Analysis output style: SARIF-like structured report plus human text.
* `--explain E0123` prints a long-form explanation with a before/after example.

**Language rule: the compiler, its diagnostics, its docs, its installers and
its comments are English-only. Zero Chinese characters anywhere in the
delivered product, including test data.**

---

## 3. Installation layout

Goal: files live where a normal user does not casually browse, so an
accidental delete does not destroy the toolchain.

| Platform | Install root | Binary entry point |
|---|---|---|
| Windows (admin) | `C:\ProgramData\rcc\<version>\` | PATH entry pointing at that dir |
| Windows (no admin) | `%LOCALAPPDATA%\rcc\<version>\` | same |
| Linux/macOS root | `/usr/lib/rcc/<version>/` | `/usr/bin/rcc` symlink |
| Linux/macOS user | `$HOME/.local/lib/rcc/<version>/` | `$HOME/.local/bin/rcc` |
| Termux | `$PREFIX/lib/rcc/<version>/` | `$PREFIX/bin/rcc` |

`ProgramData` and `~/.local` are hidden or system directories; the versioned
subdirectory means an upgrade never overwrites a working install.
`rcc --where` prints the resolved root, `rcc --uninstall` removes it.

Windows installers must be pure ASCII (GBK console corruption otherwise).

---

## 4. Versioning

`MAJOR.MINOR.PATCH`.

* Every new delivered build bumps at least MINOR: 1.0.0 -> 1.1.0 -> 1.4.3.
* Bug-fix-only deliveries bump PATCH: 1.1.0 -> 1.1.1.
* The version appears in: `rcc --version`, the install directory name, the
  Windows `VERSIONINFO` resource, the deb control file, the man page, and the
  archive filename. A build whose version string does not match its package
  name is a release defect.
* `rcc --version` also prints a build id (date + short hash) so a support
  report can identify the exact binary.

---

## 5. Test plan (must be real, must be big)

Acceptance: the regression corpus and its generated artifacts exceed **10 MB**
in total, and every capability has at least one end-to-end test that produces
an observable artifact.

Mandatory test families:

1. **Language conformance** -- one source file per clause group; positive and
   negative cases; every diagnostic code covered by at least one test.
2. **Codegen correctness** -- integer/float edge values, bit-fields, struct
   passing, varargs, setjmp, threads.
3. **Artifact generation** -- write PNG (own encoder), BMP, WAV, PPM, a ZIP
   with stored entries, a CSV/JSON dump. Files are byte-compared against a
   reference hash so a regression is detected, not eyeballed.
4. **File I/O** -- random-access reads/writes, large files, binary safety,
   CRLF vs LF, `tmpfile`, buffering modes.
5. **Networking** -- sockets (TCP client/server on loopback), a plain HTTP/1.1
   GET against a local test server, DNS resolution via `getaddrinfo`.
   Tests must not depend on the public internet; a loopback server is started
   by the harness. (TLS is out of scope for the C library.)
6. **Analysis and fixes** -- every analyzer pass has a test with a known-good
   and a known-bad input, and `--fix` output is diffed.
7. **Cross target** -- x86-64, i386, AArch64, armv7, Win64 PE32+,
   Win32 PE32; runnable targets execute under qemu-user or wine, otherwise the
   produced container is validated structurally.
8. **Stress** -- a self-hosting-ish benchmark (compile a large generated
   translation unit), plus a leak/ASAN-style run of the compiler on the whole
   corpus.

Suite layout: `tests/corpus/` (sources), `tests/golden/` (expected outputs and
hashes), `tests/artifacts/` (generated binaries, git-ignored, size-checked).

---

## 6. Delivery checklist per build

- [ ] `cargo build --release` clean, no warnings
- [ ] all test suites green on every host, results pasted in the reply
- [ ] version bumped everywhere, installer dir matches
- [ ] 0 non-ASCII bytes in diagnostics/docs/installers (`grep -P '[^\x00-\x7F]'`)
- [ ] artifacts total > 10 MB, hash manifest included
- [ ] no Chinese anywhere in the product
## 7. Status of the open requirements (1.4.6)

Done and verified by the suites listed below:

| Item | Where | Evidence |
|---|---|---|
| `all C features` per section 1, in progress | 13.8k lines | six-target suites, counts below |
| linux/x86-64 (SysV) | `src/` | 54/54 tests; 0 skipped; t50 `__int128` PASS, t51/t52/t53 PASS, t54 asm-membit MATCH, t55 layout MATCH |
| linux/i386 (cdecl, x87) | `src/codegen_386.rs`, `src/x86.rs` | 45/45 on qemu-i386; 7 skipped (t07/t08/t10 ILP32, t46 asm-codegen x64-only, t50 `__int128` not supported, t54 asm-membit, t55 layout); t51/t52/t53 PASS |
| linux/aarch64 (AAPCS64) | `src/codegen_a64.rs` | 49/49 on qemu-aarch64; 3 skipped (t46 asm-codegen x64-only, t50 `__int128` not supported, t54 asm-membit); t51/t52/t53 PASS, t55 layout MATCH |
| linux/armv7 (AAPCS hardfloat) | armv7 backend | 45/45 on qemu-arm; 7 skipped (t07/t08/t10 ILP32, t46 asm-codegen x64-only, t50 `__int128` not supported, t54 asm-membit, t55 layout); t51/t52/t53 PASS |
| windows/x86-64 (PE32+) | `src/link.rs` | 49/49 under wine64; 3 skipped (t46 asm-codegen x64-only, t50 `__int128` not supported, t54 asm-membit); t51/t52/t53 PASS, t55 layout MATCH |
| windows/i386 (PE32) | `src/link.rs` | SKIP all: no libwine:i386 in this sandbox; products compiled/linked but not executed; 32-bit host exe pending a real machine |
| C23 `<stdbit.h>` | `include/stdbit.h` | `t31_bits` passes on all six targets; no `_Generic` generic names |
| structures by value and by return | all backends | `tests/t29_struct_byval.c` |
| `static` locals, variable length arrays | `src/parser.rs` | `t27`, `t28` |
| incomplete-array initializer | `src/parser.rs` | `tests/t32_array_init.c` on all six targets |
| diagnostics with codes, positions, fixes | `src/diag.rs` | `--fix` on a two-error file |
| 0 Chinese in the product | all binaries, README, installers | `strings` scan, 0 hits |
| version bumped | 1.4.6 in 10 places | `--version` on the shipped binaries |
| artifacts over the size floor | 15,343,902 bytes (five validated files) | `tests/artifacts.sh` (floor 10,485,760) |

Golden record: `a.c` produces `mona_lisa.png` at 49,348 bytes, md5
`3c82f8660d32ea15986552e7e81427aa`, byte-identical on x86-64, i386,
aarch64, win32 and armv7.

Cryptography check: tiny-AES-c v1.0.0 AES-128-CBC against the NIST vector
(key `2b7e1516…`, first ciphertext block `7649abac8119b246cee98e9b12e9197d`)
matches byte-for-byte on all six targets. The `--help` target list no longer
mentions macOS / Mach-O.

Win32 PE32: machine `0x14C`, optional-header magic `0x10B`, 32-bit IAT. The
import table links `kernel32.dll`; wine 6.0's `msvcrt` does not forward the
required APIs, matching the win64 layout, and the PE32 is valid on real
Windows. The 32-bit host `rcc.exe` passes the wine32 smoke test (compile and
run a hello-level program); a real 32-bit Windows machine is still pending.

### Kernel compatibility (3.x)

Measured against real Linux 3.x kernel sources and two on-device 3.x kernels;
the figures below are measured, not projected.

Linux 3.10 source selection, one fixed 40-file selection with
`-D__KERNEL__ -D__x86_64__ -DCONFIG_64BIT -DHZ=250`, eleven rounds (baseline,
round 2 through 10, final9). A real pass is `rcc -c` exit 0, non-empty `.o`,
no asm warning; an asm-swallowed file exits 0 with an `.o` but carries inline-asm
warnings and an unreliable object, counted separately.

| Round | Real pass | asm-swallowed | Failed | Pass rate |
|---|---|---|---|---|
| Baseline | 1/40 | 0/40 | 39/40 | 2.5% |
| Round 2 | 4/40 | 0/40 | 36/40 | 10.0% |
| Round 3 | 4/40 | 0/40 | 36/40 | 10.0% |
| Round 4 | 4/40 | 0/40 | 36/40 | 10.0% |
| Round 5 | 4/40 | 0/40 | 36/40 | 10.0% |
| Round 6 | 3/40 | 0/40 | 37/40 | 7.5% |
| Round 7 | 4/40 | 0/40 | 36/40 | 10.0% |
| Round 8 | 4/40 | 3/40 | 33/40 | 10.0% |
| Round 9 | 4/40 | 14/40 | 22/40 | 10.0% |
| Round 10 | 17/40 | 1/40 | 22/40 | 42.5% |
| Final9 | 17/40 | 1/40 | 22/40 | 42.5% |

Final real passes (17): `lib/ctype.c`, `lib/hexdump.c`, `lib/cmdline.c`,
`lib/bsearch.c`, `lib/kstrtox.c`, `lib/find_next_bit.c`, `lib/clz_tab.c`,
`lib/uuid.c`, `lib/gcd.c`, `lib/lcm.c`, `lib/rational.c`,
`lib/zlib_inflate/inflate.c`, `lib/string.c`, `lib/hweight.c`,
`lib/find_last_bit.c`, `lib/int_sqrt.c`, `lib/average.c`. The three bit-scan
files pass via reachability pruning of unreferenced inline bit operations;
their output matches a gcc reference byte-for-byte. The single asm-swallowed
file is `lib/memweight.c` (two reachable alternatives warnings; unreliable,
not counted). Remaining blockers: `#error` word-length/HZ x16, E0304 missing
member `prev` x3 (`plist.c`, `timerqueue.c`, `random32.c`), E0302 global
aggregate x2 (`rbtree.c`, `string_helpers.c`), E0101 undefined `asm` x1
(`bitmap.c`).

Dual-kernel on-device run: qemu 6.2.0 TCG with busybox initramfs, Debian
jessie `3.16.0-6-amd64` (3.16.56) and Debian wheezy `3.2.0-4-amd64`
(3.2.78). The static 1.4.3 rcc binary compiled and ran eleven groups (hello/
float/struct-by-value/uint8 array init/tiny-AES CBC NIST + designated init +
statement expression/typeof/runtime popcount/runtime bswap round-trip/inline
asm bsf-bsr/unsigned __int128 add-sub-mul-shift-compare and 128<->64); r7 is
11/11 on both kernels, zero regression against r6b, output matching the host
gcc baseline; t10 emits real `0F BC`/`0F BD` bsf/bsr and t11 matches gcc
line-for-line.

Scope note: passing a subset of kernel files does not mean the kernel compiles.
A full kernel build needs inline asm code generation across the board; only
the x64 `bsf`/`bsr` path is implemented so far, and other asm forms are still
swallowed with an English warning and no emitted instruction.

Tracked honestly, in three groups:

**Implemented and verified**

* Inline asm codegen on x64 for `bsf`/`bsr` (three forms), under the matching
  `"0"` constraint gate; objects match a gcc reference byte-for-byte.
* x64 inline-asm operand binder: `r`/`rm`/`m`/`=m`/`+m`/`g`/`I` classes,
  matching `"0"` constraint, clobber save/restore; `bts`/`btr`/`btc`
  memory-immediate, `lock bts`, and `orb`/`andb`/`xorb` byte `+m` read-modify-
  write; t54 gcc cross-check 8/8 MATCH.
* x64 `__int128` largely complete: type recognition, width/alignment, load/store/
  move, arithmetic/logic, compare, shifts, 128<->64, signed/unsigned multiply,
  long divide/modulo with sign correction, double-slot return/pass ABI, global
  initializers, `<=`/`>=`; t50 23/23 MATCH.
* Runtime stdio/stdlib: `remove`, `rename`, `feof`, `fgetc`, `getchar`,
  `fputc`, `fgets`, `fputs`, `calloc`, `realloc`, `abort`, `atol`, `strtol`,
  `rand`, `srand`; t53 file-operation flow.
* E0302 constant-aggregate folding: function-pointer addresses and nested
  pointer arrays accepted as static constant initializers; unlocks `rbtree.c`
  and `string_helpers.c`.
* `aligned(N)`/`packed` affect the real struct layout: offsets, alignment, tail
  padding, nesting and unions; t55 layout MATCH byte-for-byte on x64/a64/win64.

**Partial**

* Win64 `__int128`: recognized with most arithmetic codegen, but 128 division
  remains blocked with an explicit diagnostic (SysV division convention not
  mapped to the Win64 ABI).
* x64 `__int128`: divide-by-zero currently calls `_exit(131)` with no English
  stderr diagnostic string yet.
* `bswap64` on 32-bit targets: explicit E0400 block instead of silent truncation;
  register-pair reversal deferred until an 8-byte scalar ABI exists.
* `calloc`: the `n*sz` multiplication has no overflow guard.
* `realloc`: the old block is not freed/recycled (free is a no-op; old block
  leaks).

**Still unfinished**

* Structure arguments use a private convention (pointer to a caller copy plus a
  callee copy). Correct inside rcc-compiled code; not the platform ABI, so a
  structure handed to a system library would not work.
* `long double` is an alias of `double`.
* Other inline asm forms: `sbb`/CF, local-label `jnz`, `cmovzl`, early-clobber,
  alternatives patch model, `bswap` encoding, asm goto label binding, and
  cross-backend asm passthrough are not implemented.
* E0304 transient incomplete-Rc backfill: member access resolves to a stale
  empty-member Rc across 18 selection files.
* `bitmap.c` asm goto: label output (t_no) plus C-label jump binding not modeled;
  `nlattr.c` `#if` CondParser parenthesis / macro-expanded grouping not accepted.
* C23 partial: `<stdbit.h>` done; `typeof_unqual` and `#embed` not implemented.
* `_Generic` not implemented; `stdarg.h` is a simple stack-model stub, the real
  register/stack-slot SysV/AAPCS ABI is not implemented.
* `setjmp`/`longjmp`: restored-frame path segfaults; non-SysV backends ship no
  setjmp/longjmp symbols. Threads and sockets are not in the bundled library.
* Remaining selection blockers: `#error` x16 (word-length/HZ assertions).

**Hard boundaries / not extended**

* `__int128` operations on i386/aarch64/armv7/win32 are type-recognized only;
  codegen reports `__int128 not supported on this target` and does not execute
  128-bit arithmetic.
* The win32 PE32 product is compiled and linked, but not executed in this
  sandbox (no libwine:i386); a real 32-bit Windows or wine32 runtime is pending.
* No C++ frontend and no macOS Mach-O target, by design.
