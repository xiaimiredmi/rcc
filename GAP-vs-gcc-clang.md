# rcc versus GCC and Clang - the open gap list

Evidence markers: **[measured]** ran the command on this machine; **[audit]** confirmed by reading the sources; **[doc]** the project's own README/SPEC states it.
All measurements used `target/release/rcc` from this tree (build 2026-12-13 or later).

## 0. One paragraph

Single-file, self-contained, teaching-grade C programs work. Replacing a system compiler
still needs six bridges crossed: **predefined macros, libc coverage, ABI interoperability,
linking (.a/.so), inline assembly, and optimisation plus debug info**.

---

## 1. Preprocessor (largest blast radius, cheapest to fix)

| Gap | State |
|---|---|
| `__STDC__` / `__STDC_VERSION__` / `__STDC_HOSTED__` | injected from `-std`: `-std=c23` gives 202311L; `-ffreestanding` gives HOSTED=0 [measured] |
| `__linux__` / `__unix__` / `__x86_64__` / `__i386__` / `__aarch64__` / `__arm__` / `_WIN32` / `_WIN64` / `__LP64__` / `__SIZEOF_POINTER__` / `__BYTE_ORDER__` / `__CHAR_BIT__` | injected per ABI; `__GNUC__` is not forged, the compiler defines `__rcc__`=1 and `__rcc_version__`=10407 instead [measured] |
| `__FILE__` / `__LINE__` / `__DATE__` / `__TIME__` / `__COUNTER__` / `__func__` / `__BASE_FILE__` | implemented (`__func__` is a function-scope predefined identifier); `__TIME__` reports UTC where gcc reports local time [measured] |
| `_Pragma("...")` | unsupported, E0204 [measured] |
| `#include_next` | unsupported, unknown directive [measured] |
| `#pragma once` | implemented with include-once deduplication [measured] |
| `#pragma pack(N)` | blocked by an explicit E0400 instead of being ignored [measured] |
| `#pragma message` | prints a warning instead of staying silent [measured] |
| `#line` | works: it changes the line number and logical file name, and `__LINE__`/`__FILE__` follow [measured] |
| `__has_include` / `__has_builtin` / `__has_attribute` / `__has_feature` | `__has_include`, `__has_builtin`, `__has_attribute` and `__has_c_attribute` work; `__has_feature` is missing [measured] |
| `__VA_OPT__` | supported (empty-argument elision and content substitution) [measured] |
| `#elifdef` / `#elifndef` | supported [measured] |
| Function-like macros inside `#if` (e.g. the kernel's `IS_ENABLED(x)`) | unsupported, which is why the nlattr.c selection fails [measured] |
| `-M` / `-MM` / `-MD` / `-MMD` dependency output | implemented (`-M`/`-MM` print make rules, `-MD`/`-MMD` write `.d` and keep compiling, `-MM` excludes system headers) [measured] |

Consequence: any real project that branches on `#ifdef __x86_64__` or `#if __STDC_VERSION__ >= ...`
used to take the wrong branch. That was the single largest cause of "does not compile" and
"compiles but behaves wrongly".

## 2. Language features

**C11**
- `_Generic`: implemented (type selection plus default; the controlling expression is not evaluated; arrays and functions decay) [measured]
- `_Atomic`: swallowed as a qualifier with no atomic semantics; `<stdatomic.h>` now provides real operations (fetch_add/sub/or/and/xor, exchange, compare_exchange and flag are `lock cmpxchg` loops, fences are `mfence`), so int- and long-sized atomics are usable from several threads; the helpers follow both x86-64 calling conventions (System V and Windows); `memory_order` is accepted and treated as sequentially consistent [measured]
- `_Thread_local` / `__thread`: real ELF TLS on x86-64 System V (`.tdata`/`.tbss`, `@tpoff`, `PT_TLS`, `arch_prctl(ARCH_SET_FS)` in crt0), offsets equal to what `ld` derives; `-c` objects carry `SHF_TLS` sections and `R_X86_64_TPOFF32`, so gcc can link them; blocked with E0400 on the other backends [measured]
- `_Complex` / `<complex.h>`: absent [audit]
- `_Static_assert`: supported
- `_Alignof`: supported; `_Alignas`: unsupported (E0204) [measured]

**C17**: the core syntax is essentially complete (VLA, compound literals, designated initializers, anonymous members, flexible array members, `_Noreturn`)

**C23**
- `bool` / `true` / `false` keywords: no stdbool.h needed under `-std=c23`; `nullptr` works (`sizeof(nullptr)==8`) and the `nullptr_t` type name with its `<stddef.h>` typedef exists [measured]
- `constexpr`: objects only (block and file scope scalars, constant initializers, usable as array lengths and case labels); C23 has no constexpr functions, so gcc semantics are followed with an explicit diagnostic [measured]
- `auto` inference: `auto name = expr` including array and function decay; `*`, `[]` and multiple declarators are blocked explicitly [measured]
- `typeof_unqual`: parsed as a `typeof` alias; rcc does not model qualifiers, so stripping is implicit (the untracked-`const`-global difference is recorded separately) [measured]
- `#embed`: absent
- `[[attribute]]` syntax: accepted before a declaration, trailing, and on statements; `[[deprecated]]` warns at use sites; a `[[noreturn]]` call suppresses the missing-return warning; `[[maybe_unused]]` suppresses the `-Wall` unused warning [measured]
- `_BitInt(N)` for N <= 64: implemented on x86-64, storage rounded up to 1/2/4/8 bytes, every operation wraps at N bits, covering locals, globals, struct and union members, arrays, parameters and return values; `tests/c23/bitint_t3.c` matches clang 18 `-std=c23` line by line [measured]
- `_BitInt(N)` for N > 64: blocked by an explicit E0400 (`N > 64 is not implemented in this build`); the backend has one 64-bit limb only, so computing at 64 bits would wrap silently, and refusing beats computing wrongly [measured]
- `static_assert` keyword form: supported (`_Static_assert` and `static_assert` both work)
- `0b1010` binary literals and `1'000` digit separators: implemented in the lexer, including the floating-point separator [measured]
- `<stdbit.h>`: implemented

**GNU extensions**
- Old-style K&R definitions: blocked by an explicit E0204 (`expected a type specifier`) [measured]
- `__builtin_alloca` / `__builtin_trap`: undefined [measured]; `__builtin_unreachable`: implemented through the `unreachable()` macro, which traps when reached
- `__attribute__((section("...")))`: parsed and dropped, no output section is produced [measured: no .foo section]
- constructor / destructor / weak / alias / visibility / format / noreturn attributes: parsed, no effect
- Supported: aligned and packed (which really affect layout), statement expressions, `typeof`, case ranges, `##` pasting, `__builtin_expect/constant_p/choose_expr/types_compatible_p/offsetof/memcpy/memset/memcmp`, and `__attribute__` parsing in every position

**Type model limits**
- `long double` is a true 80-bit x87 value (16 bytes) on x86-64 System V and matches gcc bit for bit through arithmetic, comparisons and conversions [measured: `tests/t101_long_double.c`]. On Win64, i386/win32, aarch64 and armv7 it stays a `double` alias with a parse-time warning
- `long double` limits on x86-64: a prototyped argument or a return value travels as a pointer to a 16-byte copy (the private struct convention), so it does not interoperate with gcc-built objects, while a variadic argument follows the System V MEMORY class and does; a floating literal is rounded to double before conversion, so bits past 53 of a literal are zero; the built-in printf narrows to double when printing, glibc printf does not [doc + measured]
- `_Float128` / `__float128`: absent
- Bit-fields wider than their base type are rejected instead of truncated [doc]
- `__int128`: complete on x64 only; Win64 128-bit division is unmapped; i386/a64/armv7/win32 recognise the type but emit no code [doc + audit]
- LLP64: on Win64/Win32 `long` is 4 bytes while `long long` and the pointer-sized typedefs stay 8 bytes, matching MSVC and mingw; other targets keep LP64 [measured: `tests/t100_llp64.c`]

## 3. ABI interoperability (the most serious gap)

- **Structs passed and returned by value use a private convention**: the caller passes a pointer to a copy and the callee copies it into its own frame. Self-consistent, but **passing a struct to a system library function will be wrong** because SysV, AAPCS and Win64 all do something else [doc]
- **va_list is not the real ABI**: only a "pointer on the stack" model, with no SysV register save area and no Win64 shadow space. A variadic function of your own called from outside code reads the wrong arguments, and `printf` is rcc's own implementation, not glibc [doc + audit]
- **setjmp/longjmp work on x86-64 System V** in the contexts C allows (the controlling expression of `if` and `switch`, and an expression statement): the built-in stub saves the callee-saved registers, the stack pointer and the return address, and in the default dynamic build glibc provides the pair instead, with a `jmp_buf` wide enough for both. Other backends still emit no pair [measured: `tests/t103_setjmp.c`]
- `long double` ABI incompatible: the value is correct inside rcc code, but it crosses a call boundary as a pointer rather than in the x87 MEMORY class gcc uses
- x87 text output uses the AT&T mnemonic order (subp/subrp, divp/divrp are reversed against Intel), which is what gas encodes, so -S files re-assemble correctly, and %Lf printed through glibc printf by that path matches gcc as well
- Bit-field ABI details not fully aligned with GCC
- No weak/alias semantics (the linker now resolves duplicate globals as "last definition wins" so a user object can override a libc symbol); TLS relocations exist for the x86-64 ELF writers only, so the other backends still lack them
- Consequence of mixed linking: an rcc `.o` links fine under gcc (good), but not the other way round (see section 4)

## 4. Linking and object files

- **Static libraries `.a` unsupported**: `rcc m.c libl.a` gives `undefined symbol` [measured]
- **No `.so` output**: `-shared` and `-fPIC` are accepted silently and do nothing. Executables are dynamically linked by default on x86-64 Linux, but an rcc-built DSO is still unsupported [measured]
- ~~External `.o` files cannot be consumed by the rcc linker~~ now an rcc-produced ELF object for x86-64, i386, AArch64 or ARMv7 is read back by the builtin linker (`.symtab`, `.bss`, `.tdata`, REL and RELA), and `rcc a.o b.o -o prog` infers the target from the object. A gcc-compiled `.o` is still rejected with a clear English error [measured]
- The reverse direction works: an rcc `.o` is a GNU-compatible ELF relocatable and gcc links it normally [measured]
- No PIE, no LTO, no `--gc-sections`, no symbol versions or version scripts, no complete `.init_array` semantics
- Output traits: `-static` products have no PT_INTERP and no section header table; the default dynamic product carries PT_INTERP, PT_DYNAMIC and PT_TLS as needed [measured]
- `.s` assembles with the built-in assembler; a `-T` link script exists in embryo for freestanding work

## 5. Libraries (libc / libm)

**Completely absent**
- ~~`<math.h>` / libm~~ now present: `sqrt`/`fabs` as SSE builtins plus `floor`/`ceil`/`trunc`/`round`/`fmod`/`exp`/`log`/`sin`/`cos`/`tan`/`asin`/`acos`/`atan`/`atan2`/`sinh`/`cosh`/`tanh`/`pow` from self-contained series (precision and range in the matrix); `ldexp`/`frexp`/`hypot` and friends are still missing

**Functions missing relative to glibc**
- stdio: `tmpfile` (`fprintf`/`fseek`/`ftell`/`rewind`/`setvbuf` are in; `fprintf` has a variadic shim on x64 only and returns -1 elsewhere)
- string: `strtok` and `strerror` are in, as are `strdup`/`strndup`/`memccpy`/`strchr`/`strrchr`/`strstr`/`memchr`/`strncat`
- stdlib: `system` returns -1 because there is no fork/exec, stated explicitly (`aligned_alloc`/`free_sized`/`free_aligned_sized`/`strtoul`/`strtoll`/`strtoull`/`strtod`/`atof`/`qsort`/`bsearch`/`atexit`/`getenv` are in; `aligned_alloc` honours align <= 8 only and `getenv` works on x64 only)
- time: `sleep`, `usleep` (`time`/`clock`/`timespec_get` exist, real syscalls on x64, error values elsewhere)
- POSIX: `open`/`read`/`write`/`close`/`stat`/`mmap` and friends (internal `__sys_*` helpers exist but are not exported)
- Networking, signals and wide characters: absent. `<locale.h>` now exists but only the `C` locale is implemented (`setlocale` returns `0` for anything else); `<wchar.h>`/`<uchar.h>` are type-only and no `wcs` function exists; `<complex.h>`/`<fenv.h>`/`<signal.h>`/`<wctype.h>`/`<tgmath.h>` are not shipped. Threads are available through `<pthread.h>`/`<threads.h>` in the default dynamic build only
- `setjmp`/`longjmp` are implemented on all six targets as of this round; the value passed to `longjmp` arrives from `setjmp` and a jump out of a nested call is supported. `sigsetjmp`, `_setjmp` and the signal mask are not

**Present**: printf/sprintf/snprintf/puts/putchar/getchar/scanf/sscanf/fscanf/fopen/fclose/fgetc/fputc/fgets/fputs/fread/fwrite/feof/fflush/remove/rename/perror, malloc/calloc/realloc/free/exit/abort/atoi/atol/strtol/abs/rand/srand, strlen/strcpy/strncpy/strcat/strcmp/strncmp/memcpy/memmove/memset/memcmp, assert/ctype/stdint/stddef/stdbool/stdbit/stdarg

**printf defects measured**
- ~~`%.10f` printed only 9 decimals~~ fixed, now up to 17
- ~~`%.15f` also stopped at 9~~ fixed
- ~~`%e` unimplemented, fell back to `%f`~~ implemented (`3.333333e-01` matches glibc)
- ~~`%+d` dropped the plus sign~~ fixed
- ~~`%#x` dropped the `0x` prefix~~ fixed, `%#o` with it
- `%.Nf` may differ from glibc in the last digit exactly at a .5 boundary (stated in the docs)

**scanf defects measured**
- ~~only `%d` / `%s` / `%c`~~ now also `%u/%x/%o/%i/%f/%lf/%e/%g` with width, `*` and length modifiers; `%i` detects the base and floats accept a fraction and an exponent
- `%p`, `%[` scansets and `%n` are still missing (explicit diagnostic)

**Fixed earlier**: calloc multiplication overflow guard, realloc going through the free list

## 6. Inline assembly

- **x64 only**; i386/aarch64/armv7/win32 all stop with `asm not supported on this target`
- A whitelist of about 21 mnemonic families: `bsf bsr bt bts btr btc or and xor lock sbb cmovz cmovnz cmove cmovne setc setnc setb setae sete setne` [audit]
- **Single-line** templates only; multiple lines, `call`, `jmp`, `jnz`/`jz` are all rejected [audit]
- `asm goto`: labels are not bound, which is why bitmap.c fails with E0400 [measured]
- ALTERNATIVE patch blocks have no model: memweight.c takes a "software no-op fallback", so it compiles but **is not functionally complete patch semantics**
- No numeric local labels `1f`/`1b`, no early-clobber `=&r`, no asm passthrough on other backends
- Clobbers cover the usual call-saved set only, and clobbering rbp is rejected explicitly

## 7. Optimisation and debugging

- Optimisation is peephole only at `-O0/-O1/-O2`; **no register allocation, no loop optimisation, no inlining beyond static-inline reachability pruning, no vectorisation**
- `-O3` / `-Os` / `-Oz` / `-Ofast` / `-flto` are accepted silently and do nothing [measured]
- **DWARF is partial**: `-g` emits `.debug_line` (a function-level line table) on x86-64 ELF, decodable with `readelf --debug-dump=decodedline`, and gdb can break on functions; there is **no `.debug_info`, no variables, no types**, and the i386/aarch64/armv7/PE backends emit no debug sections [measured]
  - so statement-level stepping, `print var` and `info locals` still do not work
- No ASan/UBSan/TSan, no coverage, no PGO
- `-W` switches: `-Wall` (unused variables, missing returns, format argument counts, implicit truncation), `-Werror`, `-Wno-*` and `-W<name>` all work [measured]
- No precompiled headers, no complete `-save-temps` flow

## 8. Backends and platforms

- Present: linux x86-64, linux i386 (musl), linux aarch64 (musl), linux armv7 (musleabihf), win64 PE32+, win32 PE32
- `-c` writes a relocatable object for every one of those targets: ELF64 (x86-64, AArch64), ELF32 (i386, ARMv7, with REL entries and ARM attributes) and COFF (win64, win32), all written by rcc itself [measured]
- Absent: macOS (excluded by design), C++/ObjC (excluded by design), RISC-V / PowerPC / MIPS / s390x / wasm / SPARC, and big-endian targets
- win32 PE32 has **never actually executed** (no wine32 in the sandbox); only compile and link were verified [doc]
- Feature scope by target, verified through QEMU at user level with no root: thread-local storage and the `<stdatomic.h>` read-modify-write helpers exist for the x86-64 targets only, so `_Thread_local` on i386/aarch64/armv7 is refused with an explicit diagnostic and an atomic operation is rejected with an explicit diagnostic naming the missing helper (`atomic operations are not implemented for this target`). `long double` is the x87 80-bit type on x86 and plain `double` on the ARM targets. On i386/armv7/Win32 `long` and pointers are 4 bytes, so the LP64 cases of the suite are skipped there rather than compared against a 64-bit reference.
- Regression counts after the QEMU setup: linux x86-64 112/0, i386 88/0 (22 ILP32 skips), aarch64 96/0 (14 skips), armv7 87/0 (23 skips) [measured]
- Freestanding support is a `-T` script in embryo

## 9. Real-code validation (40-file selection from Linux 3.10.0)

- **21 passed / 0 swallowed / 19 failed, 52.5%** (final13)
- The 19 failures break down as 18 `cannot dereference a non-pointer value` errors (nested list_head member resolution, the deref cluster), one bitmap.c `asm goto label outputs are not bound`, one nlattr.c `#if: IS_ENABLED(...)` function-like macro, and two E0204 hits on shim lines in percpu_counter.c and random32.c
- Both older kernels, 3.16.56 and 3.2.78, pass their 13-case smoke sets
- **The whole kernel still does not build**; some files passing is not the kernel building

## 10. What already matches GCC (to avoid underestimating it)

- Integer and floating-point code generation on all six backends with zero FAILs (x64 112, i386 88, a64 96, armv7 87, win64 49, win32 compile and link)
- Dynamic linking on Linux x86-64: the default output is a real dynamically linked ET_EXEC with PT_INTERP, a GNU hash table, a PLT/GOT and .rela.plt, importing libc and libm from the system; -static keeps the self-contained image. The native Linux suite is 115 pass / 0 fail / 0 skip
- Struct pass-by-value and return (private convention, functionally correct)
- Designated initializers, statement expressions, `typeof`, case ranges, `##`, `_Static_assert`, `__attribute__((aligned/packed))`
- The full x64 `__int128` set including division and modulo, two-slot returns and global initialization; t50 is 23/23 and matches gcc line by line
- Diagnostic quality: error code, line and column, a gutter with the source line, a caret that spans the offending token, the token highlighted inside the line, help and note lines, ANSI colours, `--fix` and `--fix-json`
- The gold standard `a.c` to PNG is 49,348 B with md5 `3c82f8660d32ea15986552e7e81427aa`, identical on all five targets

## 11. Suggested order of work for whoever takes over

1. ~~Predefined macros plus `__FILE__`/`__LINE__`~~ landed; ~~working `#line`, `__has_include`/`__has_*`~~ landed except `__has_feature`
2. printf precision, `%e`, `%+`, `%#`; scanf `%f/%x/%u`
3. ~~`<math.h>` plus libm~~ landed; the dynamic build imports the system libm automatically
4. `.a` static libraries and linking external `.o` files
5. Struct and va_list ABI alignment with the platform
6. Inline assembly: jcc, multiple lines, asm goto, ALTERNATIVE
7. The 18-file deref cluster in the selection
8. `_Generic`, `_Thread_local`, C23 `bool`/`nullptr`/`_Alignas`
9. DWARF debug information
10. ~~setjmp/longjmp~~ landed on all six targets: i386 and win32 through the 32-bit emitter, win64, aarch64 and armv7 through their CRTs, x86-64 System V through text assembly; a jump out of a nested call returns to the caller of `setjmp` [measured]
11. ~~`long double` as real 80-bit x87: type system, x87 arithmetic, MEMORY-class argument passing and `%Lf` formatting~~ landed on x86-64 System V, including the variadic MEMORY-class call boundary; a prototyped argument or return value still uses the private pointer convention
