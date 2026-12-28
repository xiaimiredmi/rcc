# C23-MATRIX - rcc conformance matrix for ISO C23

Rolling document. Status legend:

- `PASS` implemented, covered by a regression test, and diffed against `gcc -std=c23` (or `-std=c2x`)
- `PART` partial, with the known difference spelled out
- `BLOCK` not supported, but an explicit English diagnostic stops the build
- `SILENT` not supported and silently ignored (counted as a defect, to be fixed)

Reference compiler: Ubuntu 26.04 `gcc 15.2.0 -std=c23`. Regression host: Ubuntu 24.04 `gcc 13.3.0` (55+3 green).

---

## P0 - syntax and preprocessor

| Feature | State | Status | Test | Diff |
|---|---|---|---|---|
| `bool` / `true` / `false` keywords without stdbool.h | implemented under `-std=c23` | PASS | `tests/t57_c23_bool.c` | `1 0 1` matches |
| `nullptr` (type `nullptr_t`) | implemented: `nullptr` constant plus the `nullptr_t` type name in `<stddef.h>` | PASS | `tests/t58_c23_nullptr.c`, `t66_c23_nullptr_t.c` | `1 8` / `1 8` match |
| `constexpr` (objects and functions) | objects: block and file scope. Functions: C23 has no constexpr function, so gcc semantics are followed with the explicit diagnostic `constexpr requires an initialized data declaration` | PASS | `t73`, `t92`, `tests/c23/neg_constexpr_fn.c` | `ten/five/5 10`, `ten/5 10` match |
| `typeof` / `typeof_unqual` with qualifier stripping | `typeof` present; `typeof_unqual` resolves as an alias; qualifiers are not modelled, so stripping is implicit | PART | `t47_compound_typeof`, `t71_c23_typeof_unqual` | diff passes; `const` on globals is not tracked (the difference is `typeof(const)` assignment, not unqual) |
| `auto` type inference (C23 meaning) | implemented (`auto name = expr` with inference and decay) | PASS | `tests/t72_c23_auto.c` | `6 42 104` matches; `*`, `[]` and multiple declarators are blocked explicitly |
| `_BitInt(N)` / `unsigned _BitInt(N)` for N <= 64 | implemented on x86-64: 1/2/4/8 byte storage rounded up from N, every operation wraps at N bits, covering locals, globals, structs, unions, arrays, parameters and return values | PASS | `tests/c23/bitint_t3.c` | 17 output lines match clang 18 `-std=c23` line by line |
| `_BitInt(N)` for N > 64 | blocked with an explicit diagnostic (E0400: `N > 64 is not implemented in this build`) | BLOCK | handwritten negative case | only a single 64-bit limb exists; refusing beats silent wrapping at 64 bits |
| `[[attribute]]` standard attribute syntax | syntax accepted; `[[deprecated]]` warns at use sites; `[[noreturn]]` calls suppress the missing-return warning; `[[maybe_unused]]` suppresses the `-Wall` unused-variable warning; `[[nodiscard]]` warns when the result is discarded | PASS | `t74_c23_deprecated.c`, `t75_c23_attr_syntax.c`, `t98_c23_attrs.c`, `t100_c23_nodiscard.c` | diff passes (stderr wording differences are not compared) |
| `static_assert` keyword form | supported (`_Static_assert` and `static_assert` both work) | PASS | `t99_c23_static_assert.c` | `ok` matches |
| Binary literals `0b1010` and digit separators `1'000'000` | implemented in the lexer | PASS | `tests/t60_c23_binary_literals.c`, `t61_c23_digit_sep.c` | `10 3 15` / `1000000 65535 128` match |
| `u8` character literals typed `unsigned char` | implemented (lexer and types) | PASS | `tests/t67_c23_u8_char.c` | `97 1 4` matches (`sizeof(u8'a')==1`) |
| `__VA_OPT__` | implemented (empty argument elision and content substitution) | PASS | `tests/t68_c23_va_opt.c` | `42 / 1 2 / done / 5 11` match |
| `#elifdef` / `#elifndef` | implemented | PASS | `tests/t62_c23_elifdef.c` | `1 4` matches |
| `#warning` | present (prints a warning and continues) | PASS | `tests/t70_c23_warning.c` | diff passes (stdout matches) |
| Declaration after a label (C23 relaxing rule) | verified working | PASS | `tests/t63_c23_relaxations.c` | `0 0 3 3 7` matches |
| Empty initializer `{}` | verified working | PASS | `tests/t63_c23_relaxations.c` | same as above |
| Unnamed parameters `int f(int, int)` | verified working | PASS | `tests/t63_c23_relaxations.c` | same as above |
| `()` normalised to `(void)` (extra arguments rejected) | implemented: under `-std=c23` both `()` and `(void)` reject extra arguments with an explicit error | PASS | `t69_c23_void_sig.c` plus `tests/c23/neg_*_extra.c` | rejected like gcc |
| K&R function definitions (removed in C23, still accepted by GCC) | blocked with an explicit diagnostic | BLOCK | `tests/c23/neg_knr.c` | E0204 `expected a type specifier` |

## P0 - predefined macros

| Macro | Status | Note |
|---|---|---|
| `__STDC__` = 1 | PASS | injected |
| `__STDC_VERSION__` = 201710L / 202311L | PASS | follows `-std`; `-std=c23` reports 202311L like gcc 15 (see `tests/c23/t01_version.c`) |
| `__STDC_HOSTED__` = 1, or 0 under `-ffreestanding` | PASS | injected |
| `__STDC_IEC_559__` and friends | PASS (left undefined) | no false claims |
| `__linux__` `__unix__` `__x86_64__` `__i386__` `__aarch64__` `__arm__` `_WIN32` `_WIN64` `__LP64__` `__SIZEOF_POINTER__` `__BYTE_ORDER__` `__CHAR_BIT__` | PASS | injected per ABI |
| `__GNUC__` and friends | PASS (not forged) | the compiler defines its own `__rcc__`=1 and `__rcc_version__`=10407 |
| `__FILE__` `__LINE__` `__DATE__` `__TIME__` `__COUNTER__` `__BASE_FILE__` | PASS | dynamic expansion; `__TIME__` reports UTC where gcc reports local time, format matches |
| `__func__` | PASS | the enclosing function name inside a body |
| `#line` actually changes line and file name | PASS | `tests/t65_c23_line.c`; after `#line 500 "virt.c"` both `__LINE__` and `__FILE__` match gcc |
| `__has_include` / `__has_attribute` / `__has_builtin` / `__has_c_attribute` | PASS | `tests/t64_c23_has_feature.c`; `__has_attribute` answers 1 only for aligned/packed, `__has_c_attribute` is always 0 because `[[attr]]` is syntax only so far |

## P1 - C23 library

| Header / function | Status | Note |
|---|---|---|
| `<stdbit.h>` | PASS | `stdc_leading/trailing_zeros`, `leading/trailing_ones`, `count_ones/zeros`, `first_leading/trailing_zero/one`, `bit_width/floor/ceil`, `has_single_bit` (`unsigned` version plus `_ul`/`_ull` variants); bit positions are 1-based |
| `<stdckdint.h>` | PART | `ckd_add/sub/mul` implemented with `__builtin_choose_expr` and `__builtin_types_compatible_p` generics for int/unsigned int/long/unsigned long; other types fall through to an undefined symbol and fail loudly at link time |
| `<stdatomic.h>` | PART | atomic types plus load/store/exchange/fetch_*/compare_exchange/flag/fence; every read-modify-write is a locked compare-and-swap loop in the runtime, so int- and long-sized objects are lock-free and safe between threads (`tests/t106_atomic.c`: four threads, no mutex, exact total); `memory_order` is accepted and documented as saturating to sequentially consistent on x86-64; the `_Atomic` type qualifier is not implemented; the helpers exist for both x86-64 calling conventions, so the header works on Windows too |
| `<string.h>` `strdup/strndup/memccpy` | PASS | `t76_c23_string.c`, `t88_c23_str_stdlib.c`, `t89_c23_qsort_strtok.c` (strchr/strrchr/strstr/memchr/strncat/strtok/strerror also added) |
| `<stdlib.h>` `free_sized/free_aligned_sized/aligned_alloc` | PART | `t77/t88/t89/t90/t91`; `aligned_alloc` only honours align <= 8; `strtoul/strtoll/strtoull/strtod/atof/qsort/bsearch/atexit/getenv` added; `getenv` works on x64 only and returns NULL elsewhere, as documented; `system` returns -1 because there is no fork/exec, stated explicitly |
| `<math.h>` | PART | new header: `sqrt`/`fabs` as SSE builtins plus `floor/ceil/trunc/round/fmod/pow/exp/log/sin/cos/tan/asin/acos/atan/atan2/sinh/cosh/tanh` from self-contained series, about 1e-12 accurate for |x| < 2^63 |
| `<stdio.h>` `fprintf/fseek/ftell/rewind/setvbuf` | PART | `fprintf` (x64 shim), `fseek`, `ftell`, `rewind`, `setvbuf` added (`t79`); printf `%.Nf` up to 17 digits, `%e`, `%+d`, `%#x`/`%#o`, `%g`/`%G` fixed (`t96`); `%n`, `%a` and `*` width/precision are still missing |
| `<time.h>` | PART | `time`/`clock`/`timespec_get` via real syscalls on x64; other backends return -1/0 as documented |
| `<stddef.h>` `nullptr_t`, `unreachable` | PASS | `nullptr_t` lives in `<stddef.h>` behind the C23 gate; `unreachable()` maps to `__builtin_unreachable()` (`t98`) and traps when reached |

## P1 - types and semantics

| Feature | Status | Note |
|---|---|---|
| `long double` as x86-64 80-bit x87 (`sizeof==16`) | PASS | real 80-bit values on x86-64 System V: x87 add/sub/mul/div, comparisons, negation, `++`/`--`, casts in both directions, 16-byte objects in locals, globals, arrays, struct and union members, by-pointer parameters and returns, `L` suffixed literals and `%Lf`/`%Le`/`%Lg`; `tests/t101_long_double.c` matches gcc 15 line by line, including the low mantissa byte of `1.0L/3.0L`. Other targets keep the documented `double` alias with a parse-time warning |
| `long` under the Windows LLP64 model | PASS | on Win64/Win32 `long` is 4 bytes while `long long`, `size_t`, `ptrdiff_t`, `intptr_t`, `uintptr_t`, `int64_t` and `uint64_t` stay 8 bytes; `tests/t100_llp64.c` pins sizes, offsets, wrapping, negative division and vararg printing against the reference compiler |
| `_Float128` / `_Decimal32/64/128` / `_Float16/32/64` | BLOCK | explicit E0400 diagnostic (`unsupported type: '_Float128' is not implemented`), `tests/c23/neg_float128.c` |
| Bit-field layout matching GCC | PART | mostly aligned, over-wide bit-fields still need checking |
| `_Generic` | PASS | `tests/t84_c23_generic.c` (type selection plus default, including array-to-pointer decay) |
| `_Thread_local` / `__thread` | PASS | real thread-local storage on x86-64 System V: the assembler emits `.tdata`/`.tbss` with `@tpoff` offsets through `%fs`, the linker writes `PT_TLS` for both the static and the dynamic writer, and crt0 installs the thread pointer with `arch_prctl(ARCH_SET_FS)`; offsets match `ld` (`tests/t104_tls.c`, identical output in both link modes). `-c` objects carry `.tdata`/`.tbss` and `R_X86_64_TPOFF32`, so gcc can link them. Other backends still report E0400 |

## P2 - diagnostics and toolchain

| Feature | Status | Note |
|---|---|---|
| `-W` warning families (at least `-Wall`) | PART | `-Wall` covers unused variables, missing returns, format argument counts and implicit truncation (narrowing without a cast); argument truncation at call sites is still pending, implicit declarations are already errors |
| `-Werror` / `-Wno-*` | PASS | `-Werror` turns warnings into errors; `-Wno-<name>` silences one warning; `-W<name>` enables one |
| `-std=c23` really switches semantics | PASS | keywords and `__STDC_VERSION__` switch; the remaining semantics follow feature by feature |
| `-M/-MM/-MD/-MMD` dependency output | PASS | `-M`/`-MM` print make rules; `-MD`/`-MMD` write a `.d` file and keep compiling; `-MM` excludes system headers |
| `-g` DWARF line table | PART | x86-64 ELF emits `.debug_line` (function-level table, `t97`, decodable with `readelf --debug-dump=decodedline`); the i386, aarch64, armv7 and PE backends emit no debug sections yet |

---

## Landed work, 1.4.7 through the current tree

1. `-std=` parsing (c99/c11/c17/c23 plus the gnu prefix) with an explicit diagnostic for invalid values.
2. Predefined macros injected from the ABI and `-std`; own `__rcc__`/`__rcc_version__`, `__GNUC__` is never forged.
3. Dynamic macros `__FILE__`/`__LINE__`/`__DATE__`/`__TIME__`/`__COUNTER__`/`__BASE_FILE__`, plus `__func__`.
4. C23 keywords `bool`/`true`/`false`/`nullptr` under `-std=c23`.
5. New regressions: `tests/t57_c23_bool.c`, `t58_c23_nullptr.c`, `t59_c23_predef.c`, and the `tests/c23/` diff seeds (t01_version, t02_dynamic_macros).
6. Binary literals and digit separators (`t60`/`t61`); `#elifdef`/`#elifndef` (`t62`).
7. Working `#line` plus `__has_include`/`__has_attribute`/`__has_builtin`/`__has_c_attribute` (`t64`/`t65`).
8. `nullptr_t` type name (with the `<stddef.h>` typedef) and the `u8'c'` literal type (`t66`/`t67`).
9. `__VA_OPT__` (`t68`).
10. Extra-argument rejection for `()`/`(void)`, plus `#warning` and `typeof_unqual` diffs (`t69`/`t70`/`t71`).
11. `auto` inference (`t72`), and the whole `_BitInt(N)` path for N <= 64 (`tests/c23/bitint_t3.c`) with N > 64 blocked by E0400.
12. `constexpr` objects (block-scope scalars, `t73`).
13. Standard `[[attribute]]` syntax with use-site `[[deprecated]]` warnings (`t74`/`t75`).
14. `<string.h>` `strdup/strndup/memccpy` and `<stdlib.h>` `aligned_alloc/free_sized/free_aligned_sized` (`t76`/`t77`).
15. `<time.h>` `time`/`clock`/`timespec_get` (`t78`).
16. `<stdio.h>` `fprintf/fseek/ftell/rewind/setvbuf` (`t79`).
17. printf `%.Nf` precision fixed up to 17 digits (`t80`).
18. printf `%e`, `%+d`, `%#x`, `%#o` fixed (`t81`).
19. New `<math.h>`: floor/ceil/trunc/round/fmod/exp/log/sin/cos/tan/pow (`t82`).
20. New `<stdckdint.h>`: `ckd_add/sub/mul` overflow checks (`t83`).
21. `_Generic` selection expressions (`t84`).
22. Fixed the `for /r` enumeration bug in the Windows one-click self-check script, which could pick up `include\rcc.exe`.
23. Windows LLP64 data model for `long`, with 64-bit vararg slot widening and a dedicated regression (`tests/t100_llp64.c`).
24. `long double` as real 80-bit x87 on x86-64 System V: `Ty::LongDouble`, a memory value model with a 16-byte frame temporary area, x87 arithmetic and comparisons, `fisttpll`/`fildq`/`fstpl` conversions, `L` literals, 80-bit global initializers, and `%Lf` support in the built-in printf (`tests/t101_long_double.c`).
25. The test driver builds its gcc reference with `-Wno-error=implicit-function-declaration -Wno-error=incompatible-pointer-types -lm`, so gcc 14 and later keep accepting the reference sources instead of failing the gate.
26. The x87 text mnemonics follow the AT&T convention gas uses, where `fsubp` and `fdivp` are the reversed forms: rcc emits `fsubrp`/`fdivrp` for `lhs - rhs` and `lhs / rhs`, so a `-S` file assembled by real gas produces the same numbers as rcc's own assembler (`ldenc.c` probe: add/sub/mul/div, comparisons, casts, `++`, `-=` all agree with gcc).
27. Dynamically linked executables are the default for `--target=linux` (x86-64 System V). `link::write_elf_dynamic` emits the ELF header, `PT_PHDR`/`PT_INTERP`/two `PT_LOAD`/`PT_DYNAMIC`, a GNU hash table (glibc 2.39 and 2.43 no longer accept `DT_HASH`), `.dynstr`/`.dynsym`, `.rela.plt` jump slots, the classic 16-byte PLT with a `DT_FLAGS = DF_BIND_NOW` binding, and a 33-byte `_start` that hands `argc`/`argv` to `__libc_start_main`. Imports are exactly the referenced-but-undefined symbols, plus `__libc_start_main`; `DT_NEEDED` names `libc.so.6` and `libm.so.6`, so `<math.h>` needs no `-lm`. The whole program is still produced without `cc`, `as`, `ld` or any libc development package.
28. `-static`/`--static` restore the self-contained image (built-in runtime, no dynamic loader) and `-dynamic`/`--dynamic` set the default explicitly. `-nostdlib`, every non-SysV target (Win64, win32, i386, aarch64, armv7) and macOS keep the self-contained path.
29. In dynamic mode only the codegen helpers (`__rcc_divzero`, `__rcc_udiv128`, `__rcc_sdiv128`, `__rcc_popcount`, `__rcc_vla`) come from the built-in runtime; the C library is the system one. Because glibc keeps `atexit` in `libc_nonshared.a` and no longer exports it from `libc.so.6`, the helper object provides a shim that registers a single `__cxa_atexit` handler and runs the user handlers in reverse order. The same helper set also makes `printf("%f")`, `malloc`, `atexit` and the rest behave like gcc's output instead of the built-in runtime's approximations.
30. Partly initialized local aggregates now zero the part the initializer does not mention, as C requires: `int a[4] = {1, 2}` stores `1, 2, 0, 0` and `struct S s = {.a = 1}` zeroes the remaining members, on every backend. A stack slot left over from the dynamic loader made the missing zero-fill visible as garbage (`t32_array_init`).
31. The dynamic writer honours `-g` with the same minimal DWARF `.debug_line` section and section-header table the static writer uses, so `readelf --debug-dump=decodedline` and gdb can read it (`t97_c23_debug_line`).
32. A variadic `long double` is passed the way System V defines it: `plan_args` places the value in two consecutive stack slots (`ArgLoc::Stack(n)`, `ArgLoc::Stack(n+1)`) instead of handing over a pointer, and the call site pushes the low half first so the 16 bytes land in memory order. glibc and the built-in printf both read the 80-bit value from there, so `printf("%Lf")` matches gcc in the default dynamic build, with `-static`, and through `-S` plus gas (`tests/t101_long_double.c` now passes everywhere, with no skip).
33. The built-in printf reads integer varargs through two cursors, one over the saved registers and one over the stack slots, so a value-class argument sitting in memory no longer shifts the register positions behind it; `scanf` keeps the plain counter because it only ever receives pointers.
34. `setjmp`/`longjmp` work on x86-64 System V in every context C allows for them: the built-in stub saves the six callee-saved registers, the stack pointer and the return address, and `longjmp` restores them and re-enters the `setjmp` call with the stack exactly as it stood there. The saved return address is kept in the buffer rather than read back off the stack, because the slot the call pushed is scratch space that later calls reuse. `jmp_buf` is 32 `long`s so the default dynamic build can hand the same object to glibc, whose buffer is 200 bytes on this target; the stub itself touches only the first 64 (`tests/t103_setjmp.c`).

35. Thread-local storage is real on x86-64 System V. `.tdata` and `.tbss` become assembler sections (`.section .tdata,"awT",@progbits`, `.type @tls_object`), a `%fs:` operand parses into `%fs:sym@tpoff`, and the linker merges the two fragments, aligns them to the largest TLS alignment, and writes a `PT_TLS` program header in both `write_elf_machine` and `write_elf_dynamic`. The thread pointer lands at the end of the padded block, so a symbol's offset is `offset - align_up(memsz, align)`, the same value `ld` computes; a `-S` + `as` + gcc link of the same source confirms it. In `-static` mode crt0 writes the TCB self pointer and calls `arch_prctl(ARCH_SET_FS)`. `tests/t104_tls.c` prints the same lines in both link modes.
36. `<pthread.h>` and `<threads.h>` are new headers declaring the glibc ABI for x86-64: `pthread_t` is `unsigned long`, and mutex/cond/rwlock/attr/barrier sizes are 40/48/56/56/32 bytes, cross-checked against gcc with `sizeof`. The C11 wrappers call the same `thrd_*`/`mtx_*`/`cnd_*`/`tss_*` entry points glibc exports. `<errno.h>` is new as well: `errno` expands to `*__errno_location()`; the dynamic build uses glibc's per-thread copy and the static runtime ships its own TLS-based one. `tests/t105_pthread.c` runs four threads over one mutex-protected counter and a per-thread TLS slot.
37. `<stdatomic.h>` read-modify-write operations are implemented: `atomic_fetch_add/sub/or/and/xor`, `atomic_exchange`, `atomic_compare_exchange_*` and `atomic_flag_test_and_set` call runtime helpers that are `lock cmpxchg` loops (32- and 64-bit variants chosen by `sizeof`), and `atomic_thread_fence` emits `mfence`. The assembler gained a general `lock` prefix, `xchg`, `cmpxchg`, `mfence`, `lfence` and `pause`. `tests/t106_atomic.c` sums 4000 increments from four threads with no mutex and checks the CAS/exchange/flag results.

## Known differences, with evidence

- `__TIME__`: rcc reports UTC where gcc reports local time; the format matches and `__DATE__` agrees with gcc.
- `long double` is a true 80-bit x87 value on x86-64 System V only. The documented limits are: a `long double` with a prototype crosses an rcc-internal call boundary as a pointer to a 16-byte copy (the same private convention structs use), so such an argument or return value is not interchangeable with gcc-compiled code; a *variadic* `long double` is the exception and travels by value in the two stack slots System V reserves for the MEMORY class, which is what glibc and the built-in printf both read; a floating literal is parsed as a double first, so digits beyond the 53rd mantissa bit of a literal are zero while every later arithmetic step is carried at 80 bits; and the built-in printf narrows the value to double before formatting, so its own digits stop at double precision even though the stored value keeps all 64 mantissa bits (the default dynamic build calls glibc printf and prints the full 80-bit value).
- Other targets (Win64, i386/win32, aarch64, armv7) keep `long double` as a `double` alias, which is what the Win64 and i386 ABIs define, and the parser says so once per translation unit.
- Assembly output is consistent with that: an rcc .s file assembled with real gas and linked against glibc prints `%Lf` arguments exactly like the same program built end to end by rcc, in both the dynamic and the `-static` modes.
- Threads exist only in the default dynamic build, because `pthread_*` is part of the shared C library. `-static` reports `error[E0102]: undefined symbol 'pthread_create'` with the hint that pthreads come from the shared C library, rather than producing a binary that would fail later; the built-in runtime stays single-threaded.
- `-c` objects now hold thread-local objects: `.tdata` (PROGBITS) and `.tbss` (NOBITS) carry `SHF_TLS`, the symbols are `STT_TLS`, and a `%fs:` access becomes an `R_X86_64_TPOFF32` relocation that the outside linker resolves. An object that uses `<stdatomic.h>` also carries a local copy of the locked helpers. Every backend other than x86-64 System V still rejects `_Thread_local` with E0400.
- `<stdatomic.h>` is lock-free for int- and long-sized objects and sequentially consistent; `memory_order` arguments are accepted but the implementation always uses `lock cmpxchg`/`mfence` strength. The helpers exist for both x86-64 calling conventions (System V uses `%rdi`/`%rsi`/`%rdx`, Windows uses `%rcx`/`%rdx`/`%r8`), so the same `<stdatomic.h>` works on the Windows target, including inside a `-c` object a Microsoft linker consumes. `_Atomic` as a type qualifier is still not parsed.
- `-c` for the Windows target writes the COFF object with the builtin assembler and a COFF writer (section symbols with section definitions, `IMAGE_REL_AMD64_REL32`/`ADDR64`/`ADDR32` relocations, `.bss` as size only), so no external assembler is spawned; the result links and runs with both `link.exe` and `lld-link`, whether produced on Windows or cross-produced on Linux with `--target=windows`.
