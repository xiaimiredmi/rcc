# rcc - a self-contained C compiler

rcc compiles C straight to a native executable. Lexing, preprocessing, parsing,
type checking, code generation, assembly and linking are all built in, so there
is no `cc`, no `as`, no `ld` and no libc development package involved.

```
 rcc 1.4.21
   source.c ---> lexer ---> preprocessor ---> parser/typer
            ---> codegen (x86-64 | i386 | AArch64 | armv7 | Win64 PE | Win32 PE32)
            ---> built-in assembler ---> built-in linker ---> a.out / a.exe
```

## Install

Debian, Ubuntu, Kylin, Deepin, Raspberry Pi OS:

```
sudo dpkg -i rcc_1.4.22-1_amd64.deb      # or _arm64 / _i386 / _armhf
rcc --version
rcc --where                             # /usr/lib/rcc/1.4.22
```

The package installs into a versioned library directory instead of dumping
files into `~/` or `/opt`:

| Platform | Binary | Headers | Entry point |
|---|---|---|---|
| Debian/Ubuntu | `/usr/lib/rcc/1.4.21/rcc` | same directory | `/usr/bin/rcc` symlink |
| Linux, no root | `~/.local/lib/rcc/1.4.21/rcc` | same directory | `~/.local/bin/rcc` |
| Termux | `$PREFIX/lib/rcc/1.4.21/rcc` | same directory | `$PREFIX/bin/rcc` |
| Windows | `C:\ProgramData\rcc\1.4.21\rcc.exe` | same directory | that folder on PATH |
| Windows, no admin | `%LOCALAPPDATA%\rcc\1.4.21\rcc.exe` | same directory | that folder on PATH |

The versioned directory means an upgrade never overwrites a working install,
and the location is one a user does not normally browse, so an accidental
delete is unlikely.

Windows installer: `install.bat` (right click, Run as administrator). No admin?
`set RCC_NOADMIN=1` first. `check.bat` runs a full self test and prints every
step's exit code.

Upgrading is a fresh `install.bat`: it installs side by side, then
`rcc-path.ps1` drops every other `\rcc\<version>` entry from PATH, puts the new
one first, removes machine-wide leftovers when run elevated, and deletes the
older version folders. Run `rcc-path.ps1 -PruneOnly` to repair an install that
already collected several version folders.

## Use

```
rcc hello.c                     # -> a.out (a.exe on Windows)
rcc -O2 demo.c -o demo
rcc -c lib.c                    # object file
rcc -S prog.c                   # assembly text
rcc -E prog.c                   # preprocessed source
rcc --target=windows app.c      # Win64 PE (PE32+)
rcc --target=win32 app.c        # Win32 PE32 (32-bit)
rcc --target=aarch64 lib.c      # ARM64 ELF
rcc --target=i386 app.c         # 32-bit ELF
rcc --target=armv7 app.c        # 32-bit ARM ELF
```

The `.c` suffix is optional: an input is C source unless it is an object
(`.o`), an archive (`.a`) or assembly (`.s`), so `rcc hello`, `rcc hello.txt`
and `rcc hello.c` all compile the same file. File-system errors are printed in
English whatever the console language is (`cannot read 'nosuch': NotFound (os
error 2)`), so a localized Windows never puts its own text into the output.

> **PowerShell note:** Windows PowerShell does not search the current directory
> for executables, so run a freshly built program as `.\a.exe` (or `.\c.exe`).
> Typing just `a.exe` reports "the term 'a.exe' is not recognized". Plain
> `cmd.exe` does not need the `.\` prefix.

`-S` output is rewritten to the dialect of the selected target:

* Linux: `.text` / `.data` / `.bss` / `.section .rodata`, `.type f, @function`,
  `.note.GNU-stack`
* Windows: COFF, `.rdata` for string literals, no `.type`

## XYZ

`rcc` also compiles **XYZ**, a small language it carries itself: Rust shape with
the ceremony removed - no type annotations, no semicolons, no `mut`, no `!`, no
`#include`, and reading a line of input is just `input()`.

```
rcc hello.xyz -o hello            # compile
rcc -xyz hello.c -o hello.xyz     # rewrite C into XYZ
rcc -xyz hello.xyz -o hello.c     # rewrite XYZ into C
```

The front end lowers XYZ in memory, so no temporary `.c` file and no external
compiler is involved, and a diagnostic still points at the `.xyz` line that is
wrong. See [docs/xyz.md](docs/xyz.md) for the whole language, or
`examples/xyz-hello.xyz`, `examples/xyz-tour.xyz`, `examples/xyz-loops.xyz` and
`examples/xyz-torture.xyz` (every feature in one program: sorting, recursion,
floats, strings, file round trip).

## Targets

| Target | Status |
|---|---|
| linux/x86-64 (SysV) | 54 passed / 0 failed / 0 skipped; t50 `__int128` PASS, t51/t52/t53 PASS, t54 asm membit MATCH, t55 layout MATCH |
| linux/i386 (cdecl) | 45 passed / 0 failed / 7 skipped; t07/t08/t10 ILP32, t46 asm x64-only, t50 `__int128` not supported, t54 asm membit, t55 layout; t51/t52/t53 PASS |
| linux/aarch64 (AAPCS64) | 49 passed / 0 failed / 3 skipped; t46 asm x64-only, t50 `__int128` not supported, t54 asm membit; t51/t52/t53 PASS, t55 layout MATCH |
| linux/armv7 (AAPCS hardfloat) | 45 passed / 0 failed / 7 skipped; t07/t08/t10 ILP32, t46 asm x64-only, t50 `__int128` not supported, t54 asm membit, t55 layout; t51/t52/t53 PASS |
| windows/x86-64 (PE32+) | 49 passed / 0 failed / 3 skipped under wine64; t46 asm x64-only, t50 `__int128` not supported, t54 asm membit; t51/t52/t53 PASS, t55 layout MATCH |
| windows/i386 (PE32) | SKIP all: no libwine:i386 in this sandbox; products compiled/linked but not executed |

Compiler hosts: x86-64 (static glibc), i686, aarch64 and armv7 (static musl),
plus win64 and win32.

Win32 PE32 details: machine `0x14C`, optional-header magic `0x10B`, 32-bit IAT.
The import table links `kernel32.dll` directly; wine 6.0's `msvcrt` does not
forward the required APIs, which matches the win64 layout, and the resulting
PE32 is valid on real Windows. The 32-bit host `rcc.exe` passes the wine32
smoke test (compile and run a hello-level program); a real 32-bit Windows
machine is still pending. The full PE32 suite was validated by running the
Linux host `rcc --target=win32` and executing the output under wine32.

1.3.1 fixes three A32 encoder defects in the armv7 backend: immediate
rotation encoding, the half-word store write-back bit, and signed loads. The
armv7 host now reports the arm ABI by default and the former `a.c` hang
(stored zlib block malformed by the half-word write-back bit) is resolved.

1.3.2 fixes the incomplete-array initializer: the brace-list length of an
unsized array `T arr[] = {…}` is now deduced on the global, local and `static`
paths, so `.data` and local stack slots are sized correctly. A tiny-AES-c
v1.0.0 AES-128-CBC NIST vector check (key `2b7e1516…`, first ciphertext block
`7649abac8119b246cee98e9b12e9197d`) matches byte-for-byte on all six targets.
The `--help` target list no longer mentions macOS / Mach-O.

1.4.0 lands a batch of GCC kernel-compatibility extensions and a win32 exit-code
fix: `#warning` with isolated inactive branches, header-guard loop short-circuit,
a top-level bare semicolon, `__signed__`, `_Bool`, built-in `stdbool`/`stdarg`,
`-include`, GNU-range designated initializers, statement expressions, `typeof`/
`typeof_unqual`, nine `__builtin_*`, `_Static_assert`, empty structs / flexible
arrays / anonymous members, attributes in all positions, and `asm` parsing that
emits an explicit warning but no instruction. Also fixed: the armv7 `fopen`
permission bits (the open stub sets `r2=0666`, products are 644), `__alignof__`/
`_Alignof`, `__builtin_popcount`/`popcountl`/`popcountll` and
`bswap16`/`bswap32`/`bswap64` (constant-folded; non-constant forms are on the
gap list), multi-level `offsetof`, stricter `types_compatible_p`, `$` lexer
tolerance, ignored kernel annotations such as `__bitwise`/`__force`/`__user`/
`__iomem`, pp-number lexing, `__memory_barrier`, and a hex-literal `e/E`
misread-as-float regression. The win32 exit code no longer clobbers EDX (the
flush-saved EDX is now saved on the stack).

1.4.1 adds another round of GNU/kernel-level grammar coverage and runtime
helpers: GNU declaration-specifier synonyms (`__inline__`/`__inline`/`__const__`/
`__volatile__`/`__restrict__`/`__extension__` in all four alignments),
`case lo...hi` range labels, skipping of kernel annotation macros
(`__printf`/`__nonnull`/`__noreturn`/`__cold`/`__hot`/`__malloc`/`__pure`/
`__deprecated`), `asm goto` parsing (still swallowed with an English warning, no
instruction), declarator-level qualifiers such as `int * __restrict__ p`, a
runtime helper for non-constant `popcount`, a non-constant expression tree for
`bswap16/32`, a re-verified armv7 open permission path (0666 -> 644), and a
multi-level re-check of `alignof`/`offsetof`. The shim supplies the three
`__GNUC__` macros. Regression cases t42-t45 cover these.

1.4.2 starts inline asm codegen on the x64 backend: real `rep;bsf`/`bsr`
instructions are emitted under the matching `"0"` constraint gate, and the
produced objects match a gcc reference byte-for-byte. Unreachable inline asm is
pruned by reachability, and an unsupported-asm warning is gated at instantiation
(GCC semantics: an unreferenced inline is neither emitted nor warned; an asm
actually emitted with an unsupported form still warns). E0204 main path is
fixed (`__scanf` annotation whitelist, trailing `*` after `typeof`, compound
literals and designated initializers), `##` token pasting works (including the
hex-UL collapse fix), 32-bit multiplication truncation and a self-move peephole
are fixed. Regression cases t46-t49 cover these.

1.4.4 adds ANSI color diagnostics (`--color=auto|never|always`, honors
`NO_COLOR`, tty detection), a `scanf`/`sscanf`/`fscanf` family with `%d`/`%s`/`%c`
(unsupported conversions raise an explicit diagnostic), and an extraction-level
package smoke probe (`packaging/smoke-extract.sh`) that classifies PE vs ELF by
magic bytes so a PE product is never exec'd directly on an ELF host. Regression
cases t51 (color diagnostic) and t52 (scanf assertion) cover these.

1.4.5 wires out the remaining stdio/stdlib runtime gaps and closes most of the
x64 `__int128` codegen: `remove`/`rename` on every backend, plus `feof`,
`fgetc`, `getchar`, `fputc`, `fgets`, `fputs`, `calloc`, `realloc`, `abort`,
`atol`, `strtol`, `rand`, `srand`. The half-finished `fprintf`, `fseek`, `ftell`
declarations are removed from the headers and parser mapping so unimplemented
symbols still fail the link with an explicit E0102 diagnostic. The Win64 stack
argument cursor for multi-slot parameters is fixed. Regression case t53 covers
the `scanf` filename → fopen → fclose → remove → reopen-NULL flow; t50 the
`__int128` cross-check now matches gcc 23/23. The 1.4.5 x64 128 divide/modulo,
double-slot return and global initializers are landed; only Win64 128 division
is still explicitly blocked.

1.4.6 extends the x64 inline-asm operand binder and closes the struct layout
and constant-initializer gaps: the asm binder now accepts `r`/`rm`/`m`/`=m`/
`+m`/`g`/`I` operand classes, the matching `"0"` constraint, and clobber
save/restore; `bts`/`btr`/`btc` memory-immediate forms, `lock bts`, and `orb`/
`andb`/`xorb` byte `+m` read-modify-write are emitted (t54 gcc cross-check
8/8 MATCH). E0302 is fixed for function-pointer addresses and nested pointer
arrays used as static constant aggregate initializers, which unlocks
`rbtree.c` and `string_helpers.c` in the selection. `aligned(N)`/`packed` now
affect the real struct layout: offsets, alignment, tail padding, nesting and
unions (t55 layout cross-check MATCH byte-for-byte on x64/a64/win64). `bswap64`
on 32-bit backends no longer silently truncates; it raises an explicit E0400
block. Selection final12: 19 REAL_PASS / 1 ASM_SWALLOW / 20 FAIL (47.5%);
dual-kernel r10: 3.16.56 and 3.2.78 each 13/13, zero regression against r9.

1.4.9 makes threads real on x86-64 System V. `_Thread_local` and `__thread`
were silently treated as ordinary globals; the assembler now knows the
`.tdata`/`.tbss` sections and the `%fs:` operand form, `@tpoff` becomes a
dedicated relocation, and the linker writes a `PT_TLS` segment in both the
static and the dynamic writer, with the thread pointer installed by crt0
(`arch_prctl(ARCH_SET_FS)`) in static mode. The offset rule matches what ld
computes, `tpoff = offset - align_up(memsz, align)`, which was confirmed with
gcc probes and with a `-S` + `as` + gcc link of the same source. `<pthread.h>`
and `<threads.h>` declare the glibc ABI (correct struct sizes for mutex, cond,
rwlock, attr, barrier), `<errno.h>` routes `errno` through
`__errno_location`, and `<stdatomic.h>` read-modify-write operations are
`lock cmpxchg` loops in the runtime, so four threads can share a counter
without a mutex and each thread keeps its own TLS block. `-static` still has
no threads and says so; the regression suite is 111 cases (t104 tiles TLS,
t105 pthreads, t106 atomics). A `-c` object keeps thread-local objects as `.tdata`/`.tbss` plus
`R_X86_64_TPOFF32` relocations, so an outside linker such as gcc links it, and
an object that uses `<stdatomic.h>` carries its own local copy of the locked
helpers. The same release makes the `.c` suffix optional
(any input that is not `.o`, `.a` or `.s` is compiled as C) and prints
file-system errors in English regardless of the console language.

`-c` on the Windows target no longer shells out to an assembler: the builtin
assembler feeds a COFF writer, so the object is written by rcc itself (section
symbols with section definitions, `IMAGE_REL_AMD64_REL32`, `ADDR64` and `ADDR32`
relocations, `.bss` carried as size only). These objects link and run with both
`link.exe` and `lld-link`, from an object produced on Windows or cross-produced
on Linux with `--target=windows`. The atomic helpers also exist for the Windows
x64 calling convention (`%rcx`, `%rdx`, `%r8`), which fixes `<stdatomic.h>`
there: before, the helpers only followed System V, so a Windows program using
atomics failed to link, and an object that carried a local copy called a helper
that read the wrong registers.

`-c` now writes an object for every target rcc supports, not only x86-64. The
ELF writer covers 64-bit and 32-bit objects: `emachine` 62/183/3/40, RELA
entries for x86-64 and AArch64, REL entries with the addend stored in the
relocated field for i386 and ARM, 16-byte symbols and 40-byte section headers
in 32-bit objects, `e_flags` `0x05000400` plus `.ARM.attributes` for ARMv7,
and `R_AARCH64_ABS64` for pointers in data. `--target=windows -c` also writes a
32-bit COFF object for `win32`. The three binary backends (i386, AArch64, ARMv7)
used to accept `-c` and then write nothing; they now emit the object and exit 0.

The builtin linker reads those objects back: `rcc a.o b.o -o prog` parses
`.symtab`/`.strtab`, rebuilds labels, data fixups, `.bss` and `.tdata`, maps
each relocation back to its internal kind, and infers the target from the
object when `--target` is absent. Verified by linking `-c` output for x86-64,
i386, AArch64 and ARMv7 and running the result (i386/ARMv7 under
`qemu-i386-static` and `qemu-arm-static`, AArch64 under `qemu-aarch64-static`),
and by linking the same object with gcc on x86-64 to confirm the object itself
is well formed. Two defects surfaced and were fixed on the way: a REL entry
carrying the addend it had read from the relocated field instead of from the
section body, and ARM branch/MOVW relocations having their instruction word
overwritten with the addend. A third one was older and only visible once
objects were linked on a 32-bit target: the runtime was built with a 64-bit
`long` whenever no translation unit had been parsed, so `printf` walked its
variadic register save area with an 8-byte stride. The linker now sets the
pointer size from the target before it builds the runtime, and the variadic
output of an AArch64/ARMv7/i386 object matches the same source compiled
directly.

1.4.10 closed the two gaps that surfaced while using rcc on a real Windows box.
First, `unlink` and `_unlink` are real runtime entry points on every backend
(`DeleteFileA` on the Windows targets, the `unlink` syscall on POSIX), with
`<unistd.h>` and `<io.h>` supplying the declarations, so a source file that
includes `<io.h>` and calls `unlink` compiles and links exactly like it does
under clang-cl, and the same file still builds on Linux, aarch64, armv7 and
i386. Regression case t109 covers it on all four targets. Second, diagnostics
gained the pieces that make a failure locatable without counting characters:
the header is now `file:line:column`, the snippet is indented under a gutter
with the line number, the caret spans the whole offending token instead of
sitting on the first non-space column, the token itself is highlighted inside
the source line, punctuation errors point at the token the parser found, and an
undeclared standard function names the header that declares it. `--color=always`
now paints the location and gutter bold cyan, the level and caret bold red and a
suggested replacement bold green; `--fix-json` publishes the new `column` field
and t51 checks the palette.

1.4.11 makes two things behave the way a gcc user expects. `-v` is now the
version switch, printing the same line as `--version` and exiting 0, so
`rcc -v` answers the question people actually ask with it; the verbose switch
moved to `--verbose`. And the Windows installers claim PATH instead of
appending to it: the NSIS setup now runs `rcc-path.ps1` like `install.bat`
already did, which drops every stale entry whose directory still holds an
`rcc.exe` or matches `\rcc\<version>`, puts the directory being installed
first, removes machine-wide leftovers when the shell is elevated, and deletes
the version folders of older installs. Upgrading therefore can no longer leave
`where rcc` pointing at an abandoned 1.4.4. Regression case t110 checks that
`-v` and `--version` agree, including with an input file on the command line.

1.4.16 came out of an audit that used three things as the test bench: a real
graphical window, floating point arithmetic, and the C library. The biggest
find was on the Linux dynamic target: every program that touched `stdout` or
`stderr` crashed inside libc, because the executable imported those data symbols
without a `R_X86_64_COPY` relocation, so the loader never filled the eight bytes
the program read. The ELF writer now allocates a slot in bss for every imported
data object (`stdin`, `stdout`, `stderr`, `environ`, `optarg`, `optind`,
`opterr`, `optopt`, `tzname`, `timezone`), emits `DT_RELA`/`DT_RELASZ` with the
COPY entries, and marks those symbols `STB_GLOBAL|STT_OBJECT`. The Windows side
gained the same class of fixes: `argc`/`argv` are actually built from
`GetCommandLineA`, `fprintf` has a real Win64 vararg stub instead of an empty
body, `long` is 4 bytes wide in the runtime so `time_t`, `ldiv_t` and `timespec`
stop overlapping, and calling a function with an incompatible pointer argument
is a diagnosable error (`E0306`) instead of silent memory corruption.
`div`/`ldiv`/`lldiv` and `strtof`/`strtold` are now inline C over `strtod`, so a
struct return and a `long double` return no longer have to cross an ABI the two
sides disagree about, and unary minus on floating point flips the sign bit
instead of computing `0 - x`, which used to turn `-0.0` into `+0.0`. The
regression suite runs 116 cases, all passing.

1.4.16 supplies the character classification functions in the runtime instead of
leaving them to the target C library. `isalpha`, `isdigit`, `isalnum`,
`isspace`, `isupper`, `islower`, `isprint`, `ispunct`, `toupper` and `tolower`
were declared in `<ctype.h>` but defined nowhere on the Windows targets, so
`toupper('a')` failed to link while the same source built on Linux. All ten are
now ASCII implementations beside `isxdigit`, `isblank`, `iscntrl` and `isgraph`,
and `charclass.c` in `examples/` compiles on every target.

1.4.17 makes the Windows and Linux C library agree with gcc on one test bench: a
single source file that walks all thirteen stdio topics in order (macros and
standard streams, character and string I/O, block I/O, file positioning,
printf family, scanf family, the v family through user-written wrappers,
buffering, error and status flags, temp files, rename and remove, freopen).
On Linux the output is now byte-identical to the same file built with gcc; on
Windows it is byte-identical to clang-cl apart from the platform macro values.
Getting there needed six runtime fixes and one codegen fix. A 32-bit
`SetFilePointer` call replaced the 64-bit one, because `long` is four bytes
on Windows and an eight-byte out parameter overlapped the neighbouring local.
`ReadFile` and `WriteFile` take a `DWORD` count through an `int *` for
the same reason; passing a `long *` left the upper four bytes of the count
uninitialised, so `fgetc` never saw EOF and looped forever. The FILE pool
recycles slots instead of bumping an index, so the fourteenth `fopen` no
longer fails. `fopen` shares the file for read and write, so a stream can be
reopened while still open, and `freopen` retargets the handle `printf`
actually writes to, which makes `freopen("CON", "w", stdout)` behave.
`perror` reports the text the C library reports instead of the bare word
`error`. On the codegen side, an assignment to a narrow integer now
sign-extends or zero-extends the stored value, so `while ((c = fgetc(fp)) !=
EOF)` terminates on every target instead of spinning forever. The bundled
`<stdio.h>` also gained the macros and declarations the file needs (`BUFSIZ`,
`FOPEN_MAX`, `FILENAME_MAX`, `L_tmpnam`, `TMP_MAX`, `_IOFBF` and the
rest), with the glibc values so Linux output matches gcc. The regression suite
runs 117 cases, all passing.
1.4.20 rewrites the diagnostic renderer so a failure reads like a rustc
failure and, wherever the compiler knows enough, says what to change. The level
and the code come first, an arrow carries `file:line:column`, the source line
sits behind a numbered gutter, and the carets under the offending token carry a
short label (`not found in this scope`, `expected ';' here`, `header not
found`). Below that come `= help:` and `= note:` lines; when a repair is
mechanical the help line spells it out: `replace 'countr' with 'counter' on
line 6`, `add ';' at the end of line 6`, `add '}' to close the block opened on
line 3`, `add #include <unistd.h> above the first use of 'unlink'`, `pass
-I<dir> for the directory that holds graphics.h`. Unknown names keep the
did-you-mean search, now limited to names of three characters or more so that a
one-letter field typo does not produce a random suggestion. A missing header
used to arrive without a location from the preprocessor; the renderer finds the
`#include` line itself, so `#include <graphics.h>` is underlined where it was
written. The palette follows rustc and is wider: bold red for the level, the
span and the carets, bold blue for the arrow, the line number and the gutter,
bold cyan for the `help` and `note` tags, bold green for a suggested name, bold
yellow for warnings. On Windows the console is switched into virtual terminal
mode before the first escape is written, so CMD and Windows Terminal render the
colours instead of printing the escape bytes. `--color=never`, `NO_COLOR` and a
redirected stderr still produce plain text with no escapes, and the regression
suite checks both policies.
1.4.20 also fixes `fpos_t`. The bundled `<stdio.h>` declared it as `long`, which
is four bytes while the Windows x64 C runtime writes an eight-byte position
through the pointer, so any `fgetpos` call smashed four bytes of the caller's
stack and the program died right after. `fpos_t` now matches the host runtime on
every target: a 64-bit integer on Windows x64, an offset-plus-multibyte-state
struct under glibc and musl, `long` on 32-bit Windows. `setvbuf`, `setbuf`,
`tmpnam`, `fread`, `fscanf`, the `v` family and `freopen` were exercised at the
same time with a 13-section stdio test program on both Windows and Linux; all
sections now run to the end with identical numbers on both sides.
1.4.20 supports `#pragma pack`. The preprocessor used to reject `pack(n)` for any
`n` below 8 and told the reader to write `__attribute__((packed))` instead, which
is not what the source says. `pack(n)`, `pack()`, `pack(push[, n])` and
`pack(pop[, n])` now take effect: each member is aligned to the smaller of its
natural alignment and the current level, the struct alignment is capped the same
way, and a packed struct nested in a packed struct keeps the outer level. Layout
now matches clang value for value (`pack(1)` 13, `pack(2)` 14, plain 16, and the
same offsets), and `offsetof` follows, because the bundled `<stddef.h>` shipped
`offsetof(type, member)` as a literal zero; it now expands to
`__builtin_offsetof`, which was already implemented and already honours
packing. The other fix is in `#if`: a header whose first directive is
`#ifndef X` / `#error` / `#endif` was mistaken for an include guard, so when the
caller happened to define `X` the whole file was skipped in silence and every
macro it exported went missing. A file now counts as guarded only when the
`#define` of the same name follows immediately, which is what makes glibc's
`<bits/libc-header-start.h>` and the `<stdio.h>` chain behind it work: `#if
__GLIBC_USE (ISOC23)` and `#if __GNUC_PREREQ (7, 0)` evaluate instead of
failing. When the macro really is undefined the message is now explicit and
carries the location (`error[E0504] ... --> file:line:col ... = help: define the
macro before this #if, or wrap the test in #ifdef`). The regression suite grows
the two cases (`t111_pragma_pack`, `t112_if_func_macro`) and drops the old
negative case that pinned the "not implemented" diagnostic; 117 cases pass on
Linux x86-64.

1.4.21 is about the system headers. With `--host-headers` rcc reads the machine's
own `<stdio.h>` and friends instead of the bundled copies, and that only works
when the compiler honours the `__need_*` protocol those headers use. Two pieces
were missing.
`<stdarg.h>` now answers `__need___va_list`: a caller may ask for the type
alone, get `__gnuc_va_list` for the current ABI and still receive the full set of
`va_start` / `va_arg` / `va_end` / `va_copy` macros from a later plain include.
glibc's `<stdio.h>` needs exactly that, because when `__GNUC__` is not defined it
falls back to `<stdarg.h>` and then declares `__gnuc_va_list __arg` in the
`vprintf` family.
`<stddef.h>` now answers `__need_size_t`, `__need_ptrdiff_t`, `__need_wchar_t`,
`__need_wint_t`, `__need_NULL`, `__need_max_align_t` and `__need_offsetof`. It
also gained `wchar_t` and `wint_t`, which it never had at all, so glibc's
`<stdlib.h>` could not get past `int mbtowc (wchar_t * restrict, ...)`. Each
definition carries its own macro, and `size_t` / `ptrdiff_t` pick their width
from the ABI instead of from `_WIN32` alone, so a 32-bit target no longer gets an
eight-byte `size_t`.
The include-guard detector needed one more rule: a header counts as guarded only
when the `#endif` that closes its `#ifndef` is the last directive in the file.
`<stddef.h>` opens with a section that serves `__need_*` and only then covers the
whole file, and the earlier rule would have skipped the whole file on a second
include, which is why `va_list` used to vanish after a `__need___va_list`
request.
Constant expressions accept the conditional operator, which is how glibc builds
the `_IS*` masks in `<ctype.h>`: `_ISupper = ((0) < 8 ? ((1 << 0) << 8) : ((1
<< 0) >> 8))` folded to a value before, now it evaluates, and only the arm that
is taken has to fold.
`_Float32`, `_Float32x`, `_Float64` and `_Float64x` are no longer refused as
keywords; they resolve to the typedefs the system headers provide, so `<math.h>`
parses. `_Float16`, `_Float128` and the `_Decimal` names still produce an
explicit diagnostic, because the host does not define them for a compiler that
does not claim `__GNUC__`.
The caret no longer lands inside a string literal. A name that also appears in a
format string, as in `printf("sqrtf %.6f\n", (double)sqrtf(a))`, used to be
underlined where the text is, not where the call is; string literals, character
literals and comments are now masked out of the search.
Measured with `--host-headers` on Ubuntu 26.04: `<stdio.h>`, `<stdlib.h>`,
`<string.h>`, `<math.h>`, `<stdarg.h>`, `<ctype.h>`, `<time.h>`, `<errno.h>`,
`<limits.h>` and `<unistd.h>` all compile and run, and a program that mixes
`vprintf`, `va_copy`, `vsnprintf`, `sqrt` / `pow` / `sin` / `log` / `fmod` /
`floor` / `ceil`, `strtol` and `strcat` prints the same lines as gcc. The
regression suite grows `t113_va_list` (varargs forwarding, `va_copy`, two passes
over the same list), `t114_host_headers` (the glibc comparison above, native
Linux only) and `t115_stddef_need` (the `__need_*` handshake on every target);
121 cases pass on Linux x86-64.
`sizeof(_Float32)` is still 8 where gcc says 4, and `sqrtf(2.0f)` still returns
2.000000 where gcc returns 1.414214: rcc stores `float` as an eight-byte double,
and the glibc headers now make that visible. This is the remaining item and it
needs a real four-byte float type in the backends, not a header change.



## Kernel compatibility (3.x)

This section records how rcc behaves against real Linux 3.x kernel sources and
the two 3.x kernels measured on hardware. Numbers below are measured, not
projected.

### Linux 3.10 source selection (40 files, thirteen rounds)

One fixed 40-file selection compiled with `-D__KERNEL__ -D__x86_64__ -DCONFIG_64BIT
-DHZ=250`, across thirteen rounds (baseline, second through tenth, final9,
final10, final11). A real pass means `rcc -c` exits 0, writes a non-empty `.o`,
and emits no asm warning. An asm-swallowed file exits 0 with an `.o` but carries
inline-asm warnings, so the object is unreliable; these are listed separately and
are not counted as passes.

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
| Final10 | 17/40 | 1/40 | 22/40 | 42.5% |
| Final11 | 17/40 | 1/40 | 22/40 | 42.5% |
| Final12 | 19/40 | 1/40 | 20/40 | 47.5% |

final12 reaches 19 real passes, 1 asm-swallowed, 20 failures. Thirteen-round
evolution: 1 → 4 → 4 → 4 → 4 → 3 → 4 → 4 → 4 → 17 → 17 → 17 → 19.

Final real passes (17): `lib/ctype.c`, `lib/hexdump.c`, `lib/cmdline.c`,
`lib/bsearch.c`, `lib/kstrtox.c`, `lib/find_next_bit.c`, `lib/clz_tab.c`,
`lib/uuid.c`, `lib/gcd.c`, `lib/lcm.c`, `lib/rational.c`,
`lib/zlib_inflate/inflate.c`, `lib/string.c`, `lib/hweight.c`,
`lib/find_last_bit.c`, `lib/int_sqrt.c`, `lib/average.c`. The three bit-scan
files pass via reachability pruning of unreferenced inline bit operations (the
GCC rule that an unreferenced inline is not emitted); their object output
matches a gcc reference byte-for-byte. The single asm-swallowed file is
`lib/memweight.c` (two reachable alternatives warnings; object unreliable, not
counted as a pass).

Remaining blockers, counted by file:

| Rank | Count | Class |
|---|---|---|
| 1 | 16 | `#error` assertion still raised (word-length / HZ environment checks) |
| 2 | 18 | E0304 transient incomplete-Rc backfill: member access resolves to a stale empty-member Rc |
| 3 | 1 | E0101 / asm goto: undefined identifier `asm` and label output + C-label jump binding not modeled (`bitmap.c`) |
| 4 | 1 | nlattr.c `#if` CondParser: parenthesis / macro-expanded grouping not accepted (trailing `(`) |

The 1.4.5 E0302 non-constant global aggregate blockers (`rbtree.c`,
`string_helpers.c`) are unlocked in 1.4.6: function-pointer addresses and
nested pointer arrays now fold as static constant aggregate initializers.

### Dual-kernel on-device run (11/11, round r7)

Two real Debian guests were driven under qemu 6.2.0 TCG with a busybox
initramfs: Debian jessie `3.16.0-6-amd64` (kernel 3.16.56) and Debian wheezy
`3.2.0-4-amd64` (kernel 3.2.78). The static 1.4.3 rcc binary compiled and ran
eleven groups on each kernel on-site: hello (printf + recursive fib), floating
point, structures passed by value, `uint8_t` array initialisation and pointer
readback, tiny-AES128-CBC NIST vector with designated initialisers and statement
expressions, `typeof`, runtime popcount, runtime bswap16/32/64 round-trip, an
inline-asm bsf/bsr (`__ffs`/`__fls`) case that emits real `0F BC`/`0F BD`
instructions, and an unsigned `__int128` add/sub/mul/shift/compare with
128<->64 conversion. In r7 every group passes 11/11 on both kernels, with zero
regression against r6b and output identical to the host gcc baseline; the t11
128-bit lines match gcc line-for-line.

### Dual-kernel on-device run (13/13, round r9)

r9 re-runs the same two guests (3.16.56 and 3.2.78) with the 1.4.5 binary: 13/13
on each kernel, zero regression against r8. The added t13 group covers the
`remove`/`rename` file-operation smoke (fopen → fclose → remove → reopen and
check NULL); it matches the host baseline on both kernels.

### Dual-kernel on-device run (13/13, round r10)

r10 re-runs the same two guests (3.16.56 and 3.2.78) with the 1.4.6 binary:
13/13 on each kernel, zero regression against r9. The asm-membit and layout
groups (t54/t55) pass on the supported targets; no previously passing group
regressed.

### Honest scope note

Passing a subset of kernel files does **not** mean the kernel compiles. A
complete kernel build requires inline assembly code generation across the
board; rcc has only the x64 `rep;bsf`/`bsr` path so far, and other asm forms
are still swallowed with an English warning and no emitted instruction.

### `__int128` support matrix (1.4.6)

| Backend | Status |
|---|---|
| linux/x86-64 (SysV) | Largely complete: type recognition (`__int128`/`__int128_t`/`__uint128_t`/`unsigned __int128`), 16-byte width and alignment, load/store/move, add/sub, and/or/xor, eq/ne, signed and unsigned compare, left/right shift, neg/not/logical-not, 128<->64 conversion, signed and unsigned 128 multiply, unsigned 128 long division/modulo (restoring division, four halfwords in a struct return), signed quotient/remainder sign correction with `MIN/-1` and `MIN%-1` matching gcc, 128 return/pass double-slot ABI, 128 global initializers, and `<=`/`>=` boundary compare. t50: 23/23 MATCH, 0 BLOCKED, line-for-line against the gcc baseline. Divide-by-zero calls `_exit(131)` without an English stderr string yet. |
| Win64 PE32+ | Type recognition and most arithmetic codegen; 128 division remains blocked with an explicit diagnostic (the SysV division convention is not mapped to the Win64 ABI). |
| i386 / aarch64 / armv7 / win32 | Type recognition only; codegen reports `__int128 not supported on this target` and does not execute the operation. |

Remaining x64 hardening: a divide-by-zero English stderr diagnostic string. The
other non-x64 backends still recognize the type but do not generate 128-bit
arithmetic.

### Known gaps for kernel work

**Implemented and verified**

* Inline asm codegen on x64 for `bsf`/`bsr` (three forms), emitted under the
  matching `"0"` constraint gate; objects match a gcc reference byte-for-byte.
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
* `aligned(N)`/`packed` now affect the real struct layout: offsets, alignment,
  tail padding, nesting and unions; t55 layout cross-check MATCH byte-for-byte on
  x64/a64/win64.
* Reachability pruning of unreferenced inline bit operations (GCC semantics:
  an unreferenced inline is neither emitted nor warned about); the bit-scan
  file output matches gcc.

**Partial**

* Win64 `__int128`: recognized with most arithmetic codegen, but 128 division
  remains blocked with an explicit diagnostic (SysV division convention not
  mapped to the Win64 ABI).
* x64 `__int128`: divide-by-zero currently calls `_exit(131)` with no English
  stderr diagnostic string yet.
* `bswap64` on 32-bit targets: explicit E0400 block instead of silent truncation;
  register-pair reversal is deferred until an 8-byte scalar ABI exists.
* `calloc`: the `n*sz` multiplication has no overflow guard.
* `realloc`: the old block is not freed/recycled (free is a no-op; the old block
  leaks).

**Still unfinished**

* Other inline asm forms: `sbb`/CF, local-label `jnz`, `cmovzl`, early-clobber,
  alternatives patch model, `bswap` encoding, asm goto label binding, and
  cross-backend asm passthrough are not implemented.
* E0304 transient incomplete-Rc backfill: member access resolves to a stale
  empty-member Rc across 18 selection files.
* `bitmap.c` asm goto: label output (t_no) plus C-label jump binding not modeled.
* `nlattr.c` `#if` CondParser: parenthesis / macro-expanded grouping not
  accepted (trailing `(`).
* `_Generic` selection: no generic-selection grammar or type association
  resolution.
* `stdarg.h` / varargs ABI: only a stack `char*` model; SysV register save
  area / Win64 shadow space are not spilled or restored.
* `setjmp`/`longjmp`: implemented on all six targets; `sigsetjmp`,
  `_setjmp` and the signal mask are absent.
* `typeof_unqual` and `#embed` are not implemented.
* Remaining selection blockers: `#error` x16 (word-length/HZ assertions).

**Hard boundaries / not extended**

* `__int128` codegen on i386/aarch64/armv7/win32 is not implemented; those
  targets recognize the type only and do not execute 128-bit arithmetic.
* The win32 PE32 product is compiled and linked, but not executed in this
  sandbox (no libwine:i386); a real 32-bit Windows or wine32 runtime is still
  pending.
* No C++ frontend and no macOS Mach-O target, by design.

Golden record: `a.c` produces `mona_lisa.png` at 49,348 bytes, md5
`3c82f8660d32ea15986552e7e81427aa`, byte-identical on x86-64, i386,
aarch64, win32 and armv7.

Explicitly out of scope: the macOS Mach-O target and the C++ frontend. This is
a C compiler for the Linux and Windows targets above.

## Size

| Object (1.4.22, `printf("hello world\n")`, `return 0`) | Bytes |
|---|---|
| x86-64, default (dynamic) | 8,560 |
| x86-64, `-static` (self-contained) | 57,444 |
| Win64 PE32+ | 56,832 |
| Win32 PE32 | 51,200 |
| AArch64 `-static` | 65,584 |
| `examples/bench.c` (printf, malloc, qsort) | 60,416 |
| `examples/demo_max.c` (float, arrays, structs) | 77,824 |
| same hello as `gcc -O2 -static` | 900,320 |
| `gcc -O2 -static` stripped | 819,664 |

With `-static` there is no startup bloat, no libc and no dynamic loader: the
executable is just your code plus the part of the runtime it actually calls.
The default Linux x86-64 build is dynamically linked and about 8 KB, with the C
library imported from the system.

1.4.22 cut the self-contained image from 82,068 to 57,444 bytes on the same
program: the built-in libc is no longer linked in whole. Only the functions the
translation unit can reach are emitted, worked out from the symbol references in
your object files plus the four helpers the code generator emits on its own
(`__rcc_divzero`, `__rcc_udiv128`, `__rcc_sdiv128`, `__rcc_vla`). The pruned
result is cached, so this analysis costs nothing on the next compile.

## Compile time and the runtime cache

The runtime is ~4,000 lines of C. Parsing and assembling it from scratch on
every compile used to be most of the time spent. 1.4.22 builds it once per
(target, ABI, header set), prunes it to what is reachable, and keeps the object
files in a cache directory:

| Platform | Cache location |
|---|---|
| Windows | `%LOCALAPPDATA%\rcc\cache` |
| Linux, macOS | `$XDG_CACHE_HOME/rcc`, else `~/.cache/rcc` |

| Environment variable | Effect |
|---|---|
| `RCC_CACHE_DIR` | use this directory instead of the default |
| `RCC_NO_CACHE=1` | do not read or write the cache at all |

Measured on this Windows x64 machine, `examples/bench.c` (printf, malloc,
qsort, strtod):

| Compiler | Wall time |
|---|---|
| rcc, first compile (cache cold) | 188 ms |
| rcc, later compiles (cache warm) | 86 ms |
| clang 18, same file | 451 ms |

The cache holds only object files produced from rcc's own built-in runtime, keyed
by a hash of that runtime text and the target; a stale or corrupt entry is simply
ignored and rewritten. `RCC_NO_CACHE=1` is the safe setting for build systems that
must not touch anything outside the build directory.

## Linking on Linux x86-64

The default output for `--target=linux` is a dynamically linked ELF executable.
rcc writes the program headers, the GNU hash table, the PLT, the GOT and the
relocation tables itself, and the program imports `printf`, `malloc`, `memcpy`
and the rest of the C library from the running system at startup
(`DT_NEEDED libc.so.6` and `libm.so.6`, so `<math.h>` works without `-lm`).
No libc development package, `ld`, `as` or `cc` is involved in producing it;
only the shared objects every glibc system already has are needed at run time.

`-static` returns to the self-contained executable: the built-in runtime is
linked into the image and the binary carries its own libc. `-dynamic` is the
default and can be given explicitly. Every other target (Win64, win32, i386,
aarch64, armv7, macOS) always uses the self-contained path, and `-nostdlib`
stays freestanding.

## What works

* C89/C99 plus a good part of C11 and C17: declarations anywhere, `//`
  comments, designated initialisers, compound literals, `_Bool`, `long long`,
  `_Static_assert`, `_Generic`, `_Alignas`, anonymous struct members.
* Full preprocessor: object/function macros, `#` and `##`, variadic macros,
  `#include` with search paths, `#if`/`#elif` with `defined`, `#line`,
  `#pragma once`, include guards.
* Types: char/short/int/long/long long, signed and unsigned, pointers,
  arrays including multidimensional and arrays of pointers, structs, unions,
  enums, bit-fields, function pointers, typedefs, qualifiers.
* C23 `<stdbit.h>`: bit-width, count, lead/trail and bit-manipulation
  intrinsics; covered by `t31_bits` on all six targets. No `_Generic`
  generic names are used.
* float/double on every target, including 32-bit x86 through x87: literals,
  arithmetic, comparisons, int<->double conversion, `++`/`+=`, double
  parameters and return values, `sqrt`/`fabs`, `%f` and `%.Nf`.
* Structures and unions by value: arguments, return values, assignment,
  members of call results, nested calls, and arrays of structures.
* Variable length arrays: any element type, any rank, runtime lengths.
* `static` locals keep their value across calls, one instance per scope.
* Diagnostics: every error carries a stable code, a source position and a
  repair hint; `--fix` applies the safe ones in place.
* Aggregates by pointer, member access, `->`, `sizeof`, casts, `&`/`*`,
  comma, ternary, all assignment operators, `switch` with fall-through,
  `goto`, labels, `break`/`continue`.
* Storage: globals (initialised and zero-filled), `extern`, `static`,
  `const`, local arrays and structs, and real thread-local storage for
  `_Thread_local`/`__thread` (the assembler emits `.tdata`/`.tbss`, `%fs:`
  offsets carry `@tpoff`, and the linker writes a `PT_TLS` segment).
* Threads: `<pthread.h>` and `<threads.h>` are declared against the glibc
  ABI, so `pthread_create`/`pthread_join` and C11 `thrd_*`/`mtx_*`/`cnd_*`
  resolve in the shared C library; `<errno.h>` gives every thread its own
  `errno`, and `<stdatomic.h>` read-modify-write operations are locked
  compare-and-swap loops. t105 (mutex counter) and t106 (atomics only) run
  four threads and check both the totals and the per-thread slots.
* I/O: `fopen`/`fclose`/`fwrite`/`fread`/`fprintf`/`printf`/`sprintf`/
  `snprintf`/`puts`/`putchar`/`getchar`/`perror`, plus the string and memory
  functions.
* Linker: multi-file programs, static archives, `-l`/`-L`, symbol resolution,
  relocations for all supported targets.
* `setjmp`/`longjmp`: implemented in the runtime for every target, so a jump
  out of a nested call returns to the frame that called `setjmp`, with the
  value `longjmp` passed (`0` becomes `1`). The compiler keeps no assignment
  destination on the stack across a call, which is what makes the second
  return re-entrant: `int v = setjmp(env);` stores after the call, so the slot
  is not reused by whatever ran in between.

## Headers

29 headers ship with the compiler, so a machine without GCC, Clang, Python or
any other toolchain can still compile:

`assert.h ctype.h errno.h float.h inttypes.h io.h iso646.h limits.h locale.h
math.h pthread.h setjmp.h stdalign.h stdarg.h stdatomic.h stdbit.h stdbool.h
stdckdint.h stddef.h stdint.h stdio.h stdlib.h stdnoreturn.h string.h
threads.h time.h uchar.h unistd.h wchar.h`

* `<unistd.h>` and `<io.h>` cover the file-removal spelling of each platform:
  `unlink` is declared in both, plus `_unlink` in `<io.h>`, and all three names
  run the same runtime code (`DeleteFileA` on Windows, `unlink` on POSIX), so a
  source file written for clang on Windows or gcc on Linux compiles unchanged.
  `write` is declared in `<unistd.h>` only where the system C library provides
  it, because the self-contained Windows runtime does not implement it.

* `<float.h>` carries the IEEE binary32/binary64 constants, and the x87 80-bit
  constants on x86; the ARM targets set `LDBL_*` to the 64-bit values.
* `<inttypes.h>` gives `imaxdiv_t`, `imaxabs`, `strtoimax`, `strtoumax` and the
  `PRI*`/`SCN*` formats, with the 64-bit length modifier following the model
  (`l` on LP64, `ll` on LLP64 and ILP32).
* `<stdint.h>` adds `intmax_t`/`uintmax_t`, the least/fast widths, `INT*_MIN`
  and the `INT*_C` macros; `int64_t` is `long` only on LP64.
* `<locale.h>` declares `struct lconv`, `setlocale` and `localeconv`; only the
  `C` locale exists and `setlocale` returns `0` for any other name.
* `<wchar.h>` and `<uchar.h>` are type-only: `wchar.h` defines `wint_t`,
  `mbstate_t` and `WEOF` but no `wcs` functions, and `uchar.h` notes that
  `char16_t`/`char32_t` are keywords here rather than typedefs.
* `<complex.h>`, `<fenv.h>`, `<signal.h>`, `<tgmath.h>` and `<wctype.h>` are
  not provided.

Include lookup order: `-I` directories, then the compiler's own `include`
directory, then `RCC_INCLUDE` when set, then `CPATH`, `C_INCLUDE_PATH`,
`RCC_SYSTEM_INCLUDE` and `INCLUDE`. On Windows the `Microsoft Visual Studio`
and `Windows Kits` include trees are probed as well; elsewhere
`/usr/local/include`, `/usr/include` and the per-architecture
`/usr/include/<triple>` directories are searched.

These system directories are searched so that SDK headers can be found, not to
replace them: a glibc header such as `pwd.h` or `sys/socket.h` is located but
then refuses to compile, because glibc tests for `__GNUC__` and demands GCC's
builtin macros. rcc reports that as an ordinary error from the header rather
than pretending the include is missing.


## Diagnostics

| Code | Meaning | `--fix` |
|---|---|---|
| E0101 | undefined identifier | renames to the closest match |
| E0102 | undefined symbol | |
| E0103 | redefinition | |
| E0104 | implicit declaration | |
| E0201 | expected `;` | inserts the missing semicolon |
| E0202 | unbalanced parentheses | |
| E0203 | unbalanced braces | |
| E0204 | other missing token | |
| E0301 | type mismatch | |
| E0302 | initialiser is not constant | |
| E0303 | bad array length | |
| E0400 | target does not support this construct | |
| E0501 | unterminated literal or comment | |
| E0502 | include file not found | |

```
rcc bad.c                 # error[E0101]: undefined identifier 'unlink'
                          #  --> bad.c:4:5
                          #   |
                          # 4 |     unlink("x");
                          #   |     ^^^^^^ not found in this scope
                          #   |
                          #   = help: add #include <unistd.h> above the first use of 'unlink'
                          #   = note: 'unlink' is the POSIX spelling; include <unistd.h>, ...
rcc --fix bad.c           # applies the fix, then reports what is left
rcc --fix-json bad.c      # the same edits as JSON, for editors
rcc --explain E0101       # the long form of one code
```

Every diagnostic carries `file:line:column`, repeats the source line under a
numbered gutter and underlines the exact token that failed (not merely the
first non-space column), with a label that names the problem. Tabs are expanded
before the carets are aligned, so the underline stays under the token in
tab-indented code. When the compiler can name the edit, a `= help:` line says
what to do in one sentence: the name to substitute, the line that is missing
its semicolon, the line whose block is never closed, the header to include, or
the `-I` directory to pass. Punctuation diagnostics underline the token the
parser actually found (`expected ';' but found 'printf'` underlines `printf`)
and point the fix at the statement that needs the semicolon.

Colours follow rustc and are enabled when stderr is a terminal (or with
`--color=always`); `--color=never`, `NO_COLOR` and redirected output stay
plain. Bold red marks the level, the underlined token and the carets; bold blue
marks the arrow, the line number and the gutter; bold cyan marks the `help` and
`note` tags; bold green marks a suggested name; warnings use bold yellow.

## Limits

These are known and tracked:

* No C++ frontend, and no macOS Mach-O target. Both are out of scope by
  decision; this is a C compiler for Linux and Windows.
* Structure arguments use a private convention: the caller passes a pointer to
  a copy and the callee copies it into its own frame. This is correct for code
  compiled by rcc, but a structure passed to a function from a system library
  would not follow the platform ABI.
* `long double` is a real 80-bit x87 value on x86-64 System V, and a `double`
  everywhere else. A prototyped argument or a return value uses the private
  convention above, so it does not interoperate with a gcc-built object; a
  variadic one follows the System V MEMORY class and does.
* `setjmp`/`longjmp` are real on every backend, and only in the contexts C
  allows (the controlling expression of `if` or `switch`, and an expression
  statement). A jump out of a nested call is supported.
* Threads need the dynamic link: `pthread_*`, `thrd_*` and `mtx_*` live in the
  shared C library, so `-static` reports `E0102` with that hint instead of
  linking a broken binary. Thread-local storage works in both link modes on the
  x86-64 targets, and a `-c` object carries `.tdata`/`.tbss` plus
  `R_X86_64_TPOFF32` relocations, so gcc can link it; when such an object uses
  `<stdatomic.h>` it also carries a local copy of the locked helpers, which
  is why it is about 1.4 KB larger than a plain object. On i386, aarch64 and
  armv7 a thread-local object is refused with an explicit diagnostic.
* Atomics are lock-free for int- and long-sized objects; `atomic_fetch_*` and
  `atomic_compare_exchange_*` are `lock cmpxchg` loops, so a plain `++` on a
  shared counter is still a race — use the atomic types. The helpers exist for
  both x86-64 ABIs (System V and Windows), and a `-c` object for either target
  carries the matching copy. On i386, aarch64 and armv7 an atomic
  read-modify-write is refused with an explicit diagnostic naming the missing
  helper.
* `typeof_unqual` and `#embed` are not implemented.
* `%.Nf` may differ from glibc in the last digit exactly on a .5 boundary.
* Bit-fields wider than their base type are rejected rather than truncated.
* On the 32-bit targets (i386, win32, armv7) there is no wider-than-pointer
  integer type: `long long` is four bytes there, exactly like `long`, so
  `sizeof(long long) == 4` and a shift by 32 or more is applied modulo 32.
  A program that needs 64-bit integers has to be built for a 64-bit target.
  The 64-bit targets (linux x86-64, windows x86-64, aarch64) are unaffected.

## Tests

```
python3 tests/run_tests.py                             # x86-64 host, 115/115, 0 skipped
RCC_TARGET=i386 RCC_RUNNER=qemu-i386-static \
  python3 tests/run_tests.py                           # 93/93, 22 skipped (ILP32 + t46/t50/t54/t55)
RCC_TARGET=aarch64 RCC_RUNNER=qemu-aarch64-static \
  python3 tests/run_tests.py                           # 101/101, 14 skipped (thread, atomic and long double cases)
RCC_TARGET=armv7 RCC_RUNNER=qemu-arm-static \
  python3 tests/run_tests.py                           # 92/92, 23 skipped (ILP32 + thread, atomic and long double cases)
RCC_TARGET=windows WINE_BIN=wine64 \
  python3 tests/run_tests.py                           # PE32+ under wine (last run before t107: 49/49, t46/t50/t54 skipped)
RCC_TARGET=win32 WINE_BIN=wine \
  python3 tests/run_tests.py                           # PE32 compile-link only; no wine32 in this sandbox
sh tests/artifacts.sh                                  # 15.5 MB of real output
```

The three cross-target runs need no root: an unpacked `qemu-user-static`
provides `qemu-i386-static`, `qemu-aarch64-static` and `qemu-arm-static`, and
the suites pass with zero failures on all of them. Cases that depend on a
64-bit `long`, on thread-local storage, on the x86-64 atomic helpers or on the
x87 80-bit `long double` are skipped there and say so in the run.

`tests/artifacts.sh` builds programs that produce a PNG, a BMP, a WAV, a
CSV and a ZIP, validates each file structurally (zlib stream, RIFF header,
zip CRCs), and fails if the total drops below 10 MiB. The corpus currently
holds 15,343,902 bytes (five validated files), above the 10,485,760-byte floor. It is the check that
catches "compiles fine, writes garbage" regressions.

### Running with no other compiler installed

To prove the compiler needs nothing else, a PATH was built that contains only
`ls cat od stat wc head sed grep cut tr dd` as symlinks, with no `gcc`, `cc`,
`clang`, `python3` or `sh` reachable (`command -v` finds zero compilers). From
that PATH, `rcc` built and ran:

| Program | Result |
|---|---|
| `printf` and string formatting | `plain 42` |
| `malloc`/`strcpy`/`strlen`/`free` | `heap 4` |
| `sqrt` and floating point | `9 7` |
| `pthread` + `_Thread_local` + `atomic_fetch_add`, 4 threads x 1000 | `counter 4000 tl 5` |
| `setjmp` in `main`, `longjmp` in another function | `jmp 7` |
| the same program for i386, aarch64 and armv7, run under QEMU | `plain 42` |

The compiler, its runtime, its headers and its linker are all that is needed;
the only external program involved is the kernel.

## Layout

```
src/main.rs         driver, CLI, include search
src/lexer.rs        tokens
src/preprocess.rs   macros and conditionals
src/parser.rs       AST and types
src/types.rs        type layout, ABI argument planning
src/codegen.rs      x86-64 (SysV / Win64)
src/codegen_386.rs 32-bit x86 (i386 ELF / Win32 PE32)
src/codegen_a64.rs  AArch64
src/asmstyle.rs     -S dialect rewriting per target
src/x86.rs          x86-64 encoder
src/assembler.rs    AT&T text -> object
src/a64.rs          AArch64 encoder
src/link.rs         ELF / PE writers, linker
src/macho.rs        Mach-O writer (retained; macOS target out of scope)
src/runtime.rs      crt0 + minimal C library, compiled by rcc itself
include/            headers shipped with the compiler
tests/              suites, corpus, artifact generators
packaging/          installers, deb builder, man page
```

## License

MIT.
