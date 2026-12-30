#!/usr/bin/env python3
"""Compare rcc output against a reference gcc build, one test at a time."""
import os, subprocess, sys, glob, time, shutil

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RCC = os.environ.get("RCC_BIN") or os.path.join(ROOT, "target", "debug", "rcc")
INC = os.path.join(ROOT, "include")
# RCC_TARGET=windows uses the PE32+ backend, win32 the PE32 backend; both run under wine
TARGET = os.environ.get("RCC_TARGET", "")
WIN = TARGET in ("windows", "win32")
WIN32 = TARGET == "win32"
# windows (64-bit) uses wine64; win32 uses 32-bit wine with its own wineprefix
if WIN32:
    WINE = os.environ.get("WINE_BIN", "/usr/lib/wine/wine")
    WINEPREFIX = os.environ.get("WINEPREFIX", os.path.expanduser("~/.wineprefix32"))
else:
    WINE = os.environ.get("WINE_BIN", "/usr/lib/wine/wine64")
    WINEPREFIX = os.environ.get("WINEPREFIX", os.path.expanduser("~/.wineprefix"))
# cross targets: RCC_RUNNER names the executor (qemu-aarch64-static / qemu-i386)
RUNNER = [x for x in os.environ.get("RCC_RUNNER", "").split() if x]
OPT = os.environ.get("RCC_OPT", "")
EXTRA = (["--target=" + TARGET] if TARGET else []) + (["-O" + OPT] if OPT else [])


# On i386 / win32 (ILP32) long and pointers are 4 bytes, so output differs from a 64-bit gcc reference by construction:
#   t07 prints 1234567890123 (long overflow), t08 compares sizeof, t10 relies on 64-bit long shifts
# those cases are skipped on 32-bit targets (verify them there with gcc -m32 instead)
ILP32_SKIP = {"t07_global", "t08_types", "t10_bits", "t55_layout",
              "t58_c23_nullptr", "t66_c23_nullptr_t", "t83_c23_stdckdint",
              "t100_llp64",
              } if (TARGET.startswith("i386") or WIN32 or TARGET.startswith("armv7")) else set()
# Blocked pending backend codegen; listed here so the baseline stays green while
# the case is kept as the gcc reference for the in-progress feature.
# t50 __int128: native x64 runs the full signed/unsigned 128 cross-check
# (add/sub/mul/div/mod/shift/compare/global-init); non-x64 backends still emit
# an explicit "__int128 not supported on this target" diagnostic and are skipped.
IS_NATIVE_X64 = not (WIN or TARGET)
BLOCKED = set()
INT128_SKIP = {"t50_int128"} if not IS_NATIVE_X64 else set()
# inline asm codegen exists only on the x64 backend (rep;bsf/bsr and memory bit ops); other backends swallow it, so t46/t54 skip
ASM_SKIP = {"t46_asm_bitops", "t54_asm_membit"} if (WIN or TARGET) else set()
# t56 divide-by-zero trap: the scalar guard is emitted only by the native x64
# codegen and routes to the built-in runtime helper. Cross/PE targets skip.
DIVZERO_SKIP = {"t56_divzero"} if (WIN or TARGET) else set()
# x64-SysV-only features: __x86_64__ macro, time()/clock()/timespec_get(),
# and fseek()/ftell()/rewind() are backed by x86-64 Linux syscalls; other
# backends return documented error values (see C23-MATRIX.md). Cross/PE skip.
X64_SYSV_SKIP = {"t59_c23_predef", "t78_c23_time", "t79_c23_stdio", "t91_c23_getenv"} if (WIN or TARGET) else set()
# pthreads and real thread-local storage are provided by the system library,
# which only the dynamic Linux x86-64 target links against. Cross and PE
# targets report an explicit diagnostic instead.
PTHREAD_SKIP = {"t105_pthread", "t106_atomic"} if (WIN or TARGET) else set()
# _Thread_local and the <stdatomic.h> helpers are provided for the x86-64
# targets only: the helpers are locked compare-and-swap loops written for that
# instruction set, and TLS needs the thread pointer to be set up by the CRT.
# On i386/aarch64/armv7 a thread-local object is refused with an explicit
# diagnostic and an atomic operation stays an undefined symbol, so the cases
# that exercise them are skipped there instead of failing.
CROSS_TARGET = TARGET.startswith("i386") or TARGET.startswith("aarch64") \
    or TARGET.startswith("armv7")
TLS_SKIP = {"t104_tls", "t87_c23_tls"} if CROSS_TARGET else set()
ATOMIC_HELPER_SKIP = {"t86_c23_atomic"} if CROSS_TARGET else set()
# long double is the x87 80-bit type on x86 and plain double on the ARM
# targets, where a reference compiler has a 128-bit type, so the case only
# compares equal on x86.
LONG_DOUBLE_SKIP = {"t101_long_double"} if CROSS_TARGET else set()
# armv7 variadic-ABI limit: passing a double to printf in the same call as
# several integer args exceeds the backend's register budget.
ARM7_FLOAT_SKIP = {"t85_c23_scanf"} if TARGET.startswith("armv7") else set()
# Linux x86-64 links dynamically by default and takes printf from the system
# library. rcc passes `long double` arguments by reference (its documented
# convention), while a system printf reads them from the stack, so %Lf differs.
# The same case passes with the built-in runtime (-static or a cross target).
# i386 uses x87 now, so the floating point cases run there too
# printf %f exists only in the x86-64 Unix runtime (crt saves xmm0..7)
if False:
    ILP32_SKIP |= {"t25_printf_float"}

# negative gate: constructs blocked by an explicit diagnostic must fail to compile with that English diagnostic
NEG_CASES = [
    ("neg_bitint", "unsupported type: _BitInt(N) with N > 64"),
    ("neg_constexpr_fn", "constexpr requires an initialized data declaration"),
    ("neg_empty_extra", "too many arguments"),
    ("neg_float128", "unsupported type: '_Float128'"),
    ("neg_knr", "expected a type specifier"),
    ("neg_void_extra", "too many arguments"),
]

def neg_gate(ok, fail):
    for base, needle in NEG_CASES:
        src = os.path.join(ROOT, "tests", "c23", base + ".c")
        rc, so, se = run([RCC] + EXTRA + ["--std=c23", "-o", os.path.join(OUT, base + ".neg"), src])
        if rc == 0:
            fail += 1
            print(f"  FAIL  {base} (expected a diagnostic, compiled clean)")
        elif needle not in se:
            fail += 1
            print(f"  FAIL  {base} (diagnostic missing '{needle}'):\n{se.strip()[:300]}\n")
        else:
            ok += 1
            print(f"  PASS  {base} (explicit diagnostic)")
    # The thread features are x86-64 only, so the gates that pin their
    # diagnostics are checked on the targets that must refuse them.
    if CROSS_TARGET:
        for base, needle in [("neg_tls", "thread-local storage is not implemented for this target"),
                             ("neg_atomic", "atomic operations are not implemented for this target")]:
            src = os.path.join(ROOT, "tests", "c23", base + ".c")
            rc, so, se = run([RCC] + EXTRA + ["--std=c23", "-o", os.path.join(OUT, base + ".neg"), src])
            if rc == 0:
                fail += 1
                print(f"  FAIL  {base} (expected a diagnostic, compiled clean)")
            elif needle not in se:
                fail += 1
                print(f"  FAIL  {base} (diagnostic missing '{needle}'):\n{se.strip()[:300]}\n")
            else:
                ok += 1
                print(f"  PASS  {base} (explicit diagnostic)")
    return ok, fail


def runt(bin_path):
    return RUNNER + [bin_path]
EXT = ".exe" if WIN else ""
OUT = "/tmp/rcc-tests"
os.makedirs(OUT, exist_ok=True)

WINE_ENV = None
if WIN:
    WINE_ENV = dict(os.environ)
    WINE_ENV["WINEPREFIX"] = WINEPREFIX
    WINE_ENV["WINEDEBUG"] = "-all"

def run(cmd, inp=None, cwd=None):
    env = WINE_ENV if (WIN and cmd and cmd[0] == WINE) else None
    try:
        p = subprocess.run(cmd, capture_output=True, text=True, errors="replace",
                           input=inp, cwd=cwd, timeout=15, env=env)
    except subprocess.TimeoutExpired:
        return 124, "", "timeout(15s)"
    return p.returncode, p.stdout, p.stderr

def _wine_server_fault(rc, err):
    # retry only when the wine launcher cannot reach the local wineserver; never retry a real PE exit code
    return WIN and rc == 1 and ("cannot connect" in err or "wine server" in err)

def run_product(rbin):
    if not WIN:
        return run(runt(rbin))
    last = (None, "", "")
    for attempt in range(3):
        rc, out, err = run([WINE, rbin])
        last = (rc, out, err)
        if not _wine_server_fault(rc, err):
            return rc, out, err
        # leftover or dead wineserver: kill it, the next client starts a fresh one
        try:
            subprocess.run(["wineserver", "-k"], env=WINE_ENV, timeout=10, capture_output=True)
        except Exception:
            pass
        time.sleep(1)
    return last

def one(src, tag):
    name = os.path.splitext(os.path.basename(src))[0]
    rbin = os.path.join(OUT, name + ".rcc" + EXT)
    gbin = os.path.join(OUT, name + ".gcc")
    rc, so, se = run([RCC] + EXTRA + ["-o", rbin, src])
    if rc != 0:
        return (name, False, "rcc compile failed: " + se.strip()[:600])
    gc, _, ge = run(["gcc", "-std=gnu99", "-w", "-I", INC,
             "-Wno-error=implicit-function-declaration",
             "-Wno-error=incompatible-pointer-types",
             "-o", gbin, src, "-lm"])
    if gc != 0:
        return (name, False, "reference gcc compile failed (test itself is broken): " + ge.strip()[:600])
    ra, rso, rse = run_product(rbin)
    ga, gso, gse = run([gbin])
    if ra != ga:
        return (name, False, f"exit code differs: rcc={ra} gcc={ga}\nrcc err={rse[:300]}")
    if rso != gso:
        return (name, False, f"output differs:\n--- rcc ---\n{rso[:800]}\n--- gcc ---\n{gso[:800]}")
    return (name, True, "")

def host_headers_one(src):
    """Compile a test with --host-headers, so rcc parses this machine's real
    system headers instead of the bundled ones, and compare with gcc on the very
    same source. Silent disagreements show up as a diff."""
    name = os.path.splitext(os.path.basename(src))[0]
    rbin = os.path.join(OUT, name + ".rcc" + EXT)
    gbin = os.path.join(OUT, name + ".gcc")
    rc, so, se = run([RCC] + EXTRA + ["--host-headers", "-o", rbin, src])
    if rc != 0:
        return (name, False, "rcc --host-headers compile failed: " + se.strip()[:600])
    gc, _, ge = run(["gcc", "-std=gnu99", "-w", "-o", gbin, src, "-lm"])
    if gc != 0:
        return (name, False, "reference gcc compile failed (test itself is broken): " + ge.strip()[:600])
    ra, rso, rse = run_product(rbin)
    ga, gso, gse = run([gbin])
    if ra != ga:
        return (name, False, f"exit code differs: rcc={ra} gcc={ga}\nrcc err={rse[:300]}")
    if rso != gso:
        return (name, False, f"output differs:\n--- rcc ---\n{rso[:800]}\n--- gcc ---\n{gso[:800]}")
    return (name, True, "")

def _probe_c23_std():
    """Return the gcc spelling for the C23 reference (-std=c23 on gcc>=14,
    -std=c2x on gcc 13), or None when neither is accepted."""
    for s in ("c23", "c2x"):
        p = subprocess.run(
            ["gcc", "-std=" + s, "-x", "c", "-", "-o", os.devnull],
            input="int main(void){return 0;}\n", capture_output=True, text=True)
        if p.returncode == 0:
            return s
    return None

C23_STD = _probe_c23_std()

def c23_one(src):
    """Compile a C23 feature test: rcc --std=c23 vs gcc -std=c23 (or c2x)."""
    name = os.path.splitext(os.path.basename(src))[0]
    rbin = os.path.join(OUT, name + ".rcc" + EXT)
    gbin = os.path.join(OUT, name + ".gcc")
    rc, so, se = run([RCC] + EXTRA + ["--std=c23", "-o", rbin, src])
    if rc != 0:
        return (name, False, "rcc compile failed: " + se.strip()[:600])
    gc, _, ge = run(["gcc", "-std=" + C23_STD, "-w", "-I", INC,
             "-Wno-error=incompatible-pointer-types",
             "-o", gbin, src])
    if gc != 0:
        return (name, False, "reference gcc compile failed (test itself is broken): " + ge.strip()[:600])
    ra, rso, rse = run_product(rbin)
    ga, gso, gse = run([gbin])
    if ra != ga:
        return (name, False, f"exit code differs: rcc={ra} gcc={ga}\nrcc err={rse[:300]}")
    if rso != gso:
        return (name, False, f"output differs:\n--- rcc ---\n{rso[:800]}\n--- gcc ---\n{gso[:800]}")
    return (name, True, "")

def run_t97(src):
    """`-g` test: the DWARF .debug_line table is emitted only by the x86-64 ELF
    linker, so the executable output is cross-checked on every target but the
    section presence is asserted (via readelf) only on native x86-64."""
    name = os.path.splitext(os.path.basename(src))[0]
    rbin = os.path.join(OUT, name + ".rcc" + EXT)
    gbin = os.path.join(OUT, name + ".gcc")
    rc, so, se = run([RCC] + EXTRA + ["-g", "-o", rbin, src])
    if rc != 0:
        return (name, False, "rcc -g compile failed: " + se.strip()[:600])
    gc, _, ge = run(["gcc", "-std=gnu99", "-w", "-g", "-I", INC, "-o", gbin, src])
    if gc != 0:
        return (name, False, "reference gcc compile failed (test itself is broken): " + ge.strip()[:600])
    ra, rso, rse = run_product(rbin)
    ga, gso, gse = run([gbin])
    if ra != ga:
        return (name, False, f"exit code differs: rcc={ra} gcc={ga}\nrcc err={rse[:300]}")
    if rso != gso:
        return (name, False, f"output differs:\n--- rcc ---\n{rso[:400]}\n--- gcc ---\n{gso[:400]}")
    if not (WIN or TARGET):
        rc, so, se = run(["readelf", "-S", rbin])
        if rc != 0 or ".debug_line" not in so:
            return (name, False, "rcc -g binary lacks a .debug_line section:\n" + (so or se)[:400])
    return (name, True, "")

def run_t98(src):
    """`[[maybe_unused]]` + `unreachable()`: with -Wall these must suppress the
    unused-variable and control-reaches-end warnings, and the run output must
    match gcc."""
    name = os.path.splitext(os.path.basename(src))[0]
    rbin = os.path.join(OUT, name + ".rcc" + EXT)
    gbin = os.path.join(OUT, name + ".gcc")
    rc, so, se = run([RCC] + EXTRA + ["--std=c23", "-Wall", "-o", rbin, src])
    if rc != 0:
        return (name, False, "rcc compile failed: " + se.strip()[:600])
    if "unused" in se.lower():
        return (name, False, "rcc still warns unused for [[maybe_unused]]:\n" + se.strip()[:400])
    if "control reaches end" in se:
        return (name, False, "rcc still reports control reaches end for unreachable():\n" + se.strip()[:400])
    gc, _, ge = run(["gcc", "-std=" + C23_STD, "-w", "-I", INC,
             "-Wno-error=incompatible-pointer-types",
             "-o", gbin, src])
    if gc != 0:
        return (name, False, "reference gcc compile failed (test itself is broken): " + ge.strip()[:600])
    ra, rso, rse = run_product(rbin)
    ga, gso, gse = run([gbin])
    if ra != ga:
        return (name, False, f"exit code differs: rcc={ra} gcc={ga}\nrcc err={rse[:300]}")
    if rso != gso:
        return (name, False, f"output differs:\n--- rcc ---\n{rso[:400]}\n--- gcc ---\n{gso[:400]}")
    return (name, True, "")

def run_t100(src):
    """`[[nodiscard]]`: a discarded call result must warn, the run output must
    still match gcc (compiled with -w so its own warning is suppressed)."""
    name = os.path.splitext(os.path.basename(src))[0]
    rbin = os.path.join(OUT, name + ".rcc" + EXT)
    gbin = os.path.join(OUT, name + ".gcc")
    rc, so, se = run([RCC] + EXTRA + ["--std=c23", "-o", rbin, src])
    if rc != 0:
        return (name, False, "rcc compile failed: " + se.strip()[:600])
    if "nodiscard" not in se.lower():
        return (name, False, "rcc does not warn about a discarded [[nodiscard]] result:\n" + se.strip()[:400])
    gc, _, ge = run(["gcc", "-std=" + C23_STD, "-w", "-I", INC,
             "-Wno-error=incompatible-pointer-types",
             "-o", gbin, src])
    if gc != 0:
        return (name, False, "reference gcc compile failed (test itself is broken): " + ge.strip()[:600])
    ra, rso, rse = run_product(rbin)
    ga, gso, gse = run([gbin])
    if ra != ga:
        return (name, False, f"exit code differs: rcc={ra} gcc={ga}\nrcc err={rse[:300]}")
    if rso != gso:
        return (name, False, f"output differs:\n--- rcc ---\n{rso[:400]}\n--- gcc ---\n{gso[:400]}")
    return (name, True, "")

def multi(name, srcs, extra_rcc=None, extra_gcc=None):
    rbin = os.path.join(OUT, name + ".rcc" + EXT)
    gbin = os.path.join(OUT, name + ".gcc")
    rc, _, se = run([RCC] + EXTRA + (extra_rcc or []) + ["-o", rbin] + srcs)
    if rc != 0:
        return (name, False, "rcc compile failed: " + se.strip()[:600])
    gc, _, ge = run(["gcc", "-std=gnu99", "-w", "-I", INC] + (extra_gcc or []) + ["-o", gbin] + srcs)
    if gc != 0:
        return (name, False, "reference gcc compile failed: " + ge.strip()[:600])
    ra, rso, rse = run_product(rbin)
    ga, gso, gse = run([gbin])
    if ra != ga or rso != gso:
        return (name, False, f"result differs: exit rcc={ra} gcc={ga}\nrcc out={rso[:400]}\ngcc out={gso[:400]}")
    return (name, True, "")

def color_check():
    """t51: diagnostic color policy. Piped default and --color=never and
    NO_COLOR must carry no ANSI escape; --color=always must carry the rustc
    palette (bold red for the level, the span and the carets, bold blue for
    the arrow, the line number and the gutter, bold cyan for the help tag) and
    the rustc shape (an arrow with file:line:column, a labelled caret, and a
    help line that says what to change). Runs in a non-tty harness, so auto
    resolves to plain."""
    src = os.path.join(ROOT, "tests", "t51", "color_bad.c")

    def run_color(extra, env=None):
        e = dict(os.environ)
        if env:
            e.update(env)
        p = subprocess.run([RCC] + EXTRA + extra + [src],
                           capture_output=True, text=True, errors="replace",
                           env=e, timeout=15)
        return p.returncode, p.stderr

    rc, err = run_color([])
    if rc == 0:
        return False, "t51: expected a diagnostic but compiled clean"
    if "\x1b[" in err:
        return False, "t51: default piped output contains ANSI escape"

    rc, err = run_color(["--color=always"])
    if "\x1b[1;31m" not in err:
        return False, "t51: always missing bold red (level/caret): " + err[:200]
    if "\x1b[1;34m" not in err:
        return False, "t51: always missing bold blue (arrow/gutter/line number): " + err[:200]
    if "\x1b[1;36m" not in err:
        return False, "t51: always missing bold cyan (help tag): " + err[:200]
    if "|" not in err or "^" not in err:
        return False, "t51: always missing the gutter or the caret: " + err[:200]
    if "-->" not in err:
        return False, "t51: always missing the file:line:column arrow: " + err[:200]
    if "not found in this scope" not in err:
        return False, "t51: always missing the span label: " + err[:200]
    if "declare '" not in err:
        return False, "t51: always missing the fix hint: " + err[:200]

    rc, err = run_color(["--color=never"])
    if "\x1b[" in err:
        return False, "t51: --color=never output contains ANSI escape"

    rc, err = run_color([], {"NO_COLOR": "1"})
    if "\x1b[" in err:
        return False, "t51: NO_COLOR output contains ANSI escape"

    return True, ""


def version_check():
    """t110: -v must print the same version line as --version and exit 0.
    gcc treats -v as the version switch, so rcc does too; the verbose switch is
    --verbose. A trailing input file must not turn -v into a normal compile."""
    def call(args):
        p = subprocess.run([RCC] + EXTRA + args, capture_output=True, text=True,
                           errors="replace", timeout=15)
        return p.returncode, p.stdout.strip()

    rc, out = call(["--version"])
    if rc != 0 or not out.startswith("rcc "):
        return False, f"t110: --version gave rc={rc} out={out[:120]}"
    rc_v, out_v = call(["-v"])
    if rc_v != 0:
        return False, f"t110: -v exited {rc_v}"
    if out_v != out:
        return False, f"t110: -v differs from --version\n-v: {out_v[:200]}\n--version: {out[:200]}"
    rc_b, out_b = call(["-v", "does_not_exist.c"])
    if rc_b != 0 or out_b.splitlines()[:1] != out_v.splitlines()[:1]:
        return False, f"t110: -v with an input file gave rc={rc_b} out={out_b[:120]}"
    return True, ""


def run_t52(src):
    """t52: struct-array scanf five-way + fopen write. Feeds a fixed stdin
    fixture and compares both stdout and the written `stud` file against gcc."""
    name = "t52"
    inp_path = os.path.join(ROOT, "tests", "t52", "t52.in")
    inp = open(inp_path).read()
    rd = os.path.join(OUT, "t52r")
    gd = os.path.join(OUT, "t52g")
    shutil.rmtree(rd, ignore_errors=True)
    shutil.rmtree(gd, ignore_errors=True)
    os.makedirs(rd)
    os.makedirs(gd)
    rbin = os.path.join(rd, "a" + EXT)
    gbin = os.path.join(gd, "a")
    rc, _, se = run([RCC] + EXTRA + ["-o", rbin, src])
    if rc != 0:
        return (name, False, "rcc compile failed: " + se.strip()[:600])
    gc, _, ge = run(["gcc", "-std=gnu99", "-w", "-I", INC,
             "-Wno-error=implicit-function-declaration",
             "-Wno-error=incompatible-pointer-types",
             "-o", gbin, src, "-lm"])
    if gc != 0:
        return (name, False, "reference gcc compile failed: " + ge.strip()[:600])

    if WIN:
        ra, rso, rse = run([WINE, rbin], inp=inp, cwd=rd)
    else:
        ra, rso, rse = run(runt(rbin), inp=inp, cwd=rd)
    ga, gso, gse = run([gbin], inp=inp, cwd=gd)
    if ra != ga:
        return (name, False, f"exit code differs: rcc={ra} gcc={ga}\nrcc err={rse[:300]}")
    if rso != gso:
        return (name, False, f"output differs:\n--- rcc ---\n{rso[:800]}\n--- gcc ---\n{gso[:800]}")
    rf_path = os.path.join(rd, "stud")
    gf_path = os.path.join(gd, "stud")
    rf = open(rf_path).read() if os.path.exists(rf_path) else "<missing>"
    gf = open(gf_path).read() if os.path.exists(gf_path) else "<missing>"
    if rf != gf:
        return (name, False, f"stud file differs:\n--- rcc ---\n{rf[:400]}\n--- gcc ---\n{gf[:400]}")
    return (name, True, "")


def run_t50(src):
    """t50: __int128 signed/unsigned cross-check. Compiles the same driver with
    gcc native __int128 and rcc, then runs diff-count.sh for a line-level
    MATCH / DIFFER / BLOCKED verdict against tests/t50/out-gcc.txt."""
    name = "t50_int128"
    rbin = os.path.join(OUT, name + ".rcc" + EXT)
    gbin = os.path.join(OUT, name + ".gcc")
    rc, _, se = run([RCC] + EXTRA + ["-o", rbin, src])
    if rc != 0:
        return (name, False, "rcc compile failed: " + se.strip()[:600])
    gc, _, ge = run(["gcc", "-std=gnu99", "-w", "-I", INC,
             "-Wno-error=implicit-function-declaration",
             "-Wno-error=incompatible-pointer-types",
             "-o", gbin, src, "-lm"])
    if gc != 0:
        return (name, False, "reference gcc compile failed: " + ge.strip()[:600])
    ra, rso, rse = run_product(rbin)
    ga, gso, _ = run([gbin])
    if ra != ga:
        return (name, False, f"exit code differs: rcc={ra} gcc={ga}\nrcc err={rse[:300]}")
    t50dir = os.path.join(ROOT, "tests", "t50")
    rcc_out = os.path.join(t50dir, "out-rcc.txt")
    with open(rcc_out, "w") as f:
        f.write(rso)
    p = subprocess.run(["bash", os.path.join(t50dir, "diff-count.sh"), rcc_out],
                       capture_output=True, text=True)
    verdict = next((l for l in p.stdout.splitlines() if l.startswith("STATUS=")), "STATUS=DIFFER")
    ok = "MATCH" in verdict
    detail = p.stdout.strip()
    if not ok:
        detail += "\n--- rcc ---\n" + rso[:400]
    return (name, ok, detail)


def run_t55(src):
    """t55: struct layout cross-check (plain / packed / aligned(N) / nested /
    member-aligned / union). Compiles the same driver with gcc and rcc, then runs
    diff-count.sh for a line-level MATCH / DIFFER / BLOCKED verdict against
    tests/t55/out-gcc.txt."""
    name = "t55_layout"
    rbin = os.path.join(OUT, name + ".rcc" + EXT)
    gbin = os.path.join(OUT, name + ".gcc")
    rc, _, se = run([RCC] + EXTRA + ["-o", rbin, src])
    if rc != 0:
        return (name, False, "rcc compile failed: " + se.strip()[:600])
    gc, _, ge = run(["gcc", "-std=gnu99", "-w", "-I", INC,
             "-Wno-error=implicit-function-declaration",
             "-Wno-error=incompatible-pointer-types",
             "-o", gbin, src, "-lm"])
    if gc != 0:
        return (name, False, "gcc reference compile failed: " + ge.strip()[:600])
    ra, rso, rse = run_product(rbin)
    ga, gso, _ = run([gbin])
    if ra != ga:
        return (name, False, f"exit code differs: rcc={ra} gcc={ga}\nrcc err={rse[:300]}")
    t55dir = os.path.join(ROOT, "tests", "t55")
    rcc_out = os.path.join(t55dir, "out-rcc.txt")
    with open(rcc_out, "w") as f:
        f.write(rso)
    p = subprocess.run(["bash", os.path.join(t55dir, "diff-count.sh"), rcc_out],
                       capture_output=True, text=True)
    verdict = next((l for l in p.stdout.splitlines() if l.startswith("STATUS=")), "STATUS=DIFFER")
    ok = "MATCH" in verdict
    detail = p.stdout.strip()
    if not ok:
        detail += "\n--- rcc ---\n" + rso[:400]
    return (name, ok, detail)


def run_t54(src):
    """t54: inline-asm memory bit-op cross-check. Compiles the same driver with
    gcc native asm and rcc, then runs diff-count.sh for a line-level
    MATCH / DIFFER / BLOCKED verdict against tests/t54/out-gcc.txt."""
    name = "t54_asm_membit"
    rbin = os.path.join(OUT, name + ".rcc" + EXT)
    gbin = os.path.join(OUT, name + ".gcc")
    rc, _, se = run([RCC] + EXTRA + ["-o", rbin, src])
    if rc != 0:
        return (name, False, "rcc compile failed: " + se.strip()[:600])
    gc, _, ge = run(["gcc", "-std=gnu99", "-w", "-I", INC,
             "-Wno-error=implicit-function-declaration",
             "-Wno-error=incompatible-pointer-types",
             "-o", gbin, src, "-lm"])
    if gc != 0:
        return (name, False, "reference gcc compile failed: " + ge.strip()[:600])
    ra, rso, rse = run_product(rbin)
    ga, gso, _ = run([gbin])
    if ra != ga:
        return (name, False, f"exit code differs: rcc={ra} gcc={ga}\nrcc err={rse[:300]}")
    t54dir = os.path.join(ROOT, "tests", "t54")
    rcc_out = os.path.join(t54dir, "out-rcc.txt")
    with open(rcc_out, "w") as f:
        f.write(rso)
    p = subprocess.run(["bash", os.path.join(t54dir, "diff-count.sh"), rcc_out],
                       capture_output=True, text=True)
    verdict = next((l for l in p.stdout.splitlines() if l.startswith("STATUS=")), "STATUS=DIFFER")
    ok = "MATCH" in verdict
    detail = p.stdout.strip()
    if not ok:
        detail += "\n--- rcc ---\n" + rso[:400]
    return (name, ok, detail)


def run_t56(src):
    """t56: divide-by-zero trap. Three zero-division variants (signed div,
    signed mod, unsigned div) must exit 131 and carry the English diagnostic
    on stderr. Not compared against gcc (SIGFPE 136 differs from rcc 131)."""
    name = "t56_divzero"
    snippets = {
        "signed_div": "int main(void){ int a=42,b=0; return a/b; }\n",
        "signed_mod": "int main(void){ int a=42,b=0; return a%b; }\n",
        "unsigned_div": "unsigned int main(void){ unsigned int a=42,b=0; return a/b; }\n",
    }
    for label, code in snippets.items():
        csrc = os.path.join(OUT, name + "_" + label + ".c")
        with open(csrc, "w") as f:
            f.write(code)
        rbin = os.path.join(OUT, name + "_" + label + ".rcc" + EXT)
        rc, _, se = run([RCC] + EXTRA + ["-o", rbin, csrc])
        if rc != 0:
            return (name, False, f"{label}: rcc compile failed: " + se.strip()[:400])
        ra, rso, rse = run_product(rbin)
        if ra != 131:
            return (name, False, f"{label}: exit={ra}, expected 131; err={rse[:200]}")
        if "rcc: division by zero" not in rse:
            return (name, False, f"{label}: missing diagnostic on stderr: " + rse[:200])
    return (name, True, "")


def run_t53(src):
    """t53: remove()/unlinkat round-trip. A pre-seeded target file is read
    back by name (scanf), closed, removed, then reopened and must be NULL.
    Compare stdout and the post-condition (target gone) against gcc, byte-wise
    in isolated directories."""
    name = "t53"
    inp_path = os.path.join(ROOT, "tests", "t53", "t53.in")
    inp = open(inp_path).read()
    target = "drop.txt"
    rd = os.path.join(OUT, "t53r")
    gd = os.path.join(OUT, "t53g")
    shutil.rmtree(rd, ignore_errors=True)
    shutil.rmtree(gd, ignore_errors=True)
    os.makedirs(rd)
    os.makedirs(gd)
    for d in (rd, gd):
        with open(os.path.join(d, target), "w") as f:
            f.write("seeded payload\n")
    rbin = os.path.join(rd, "a" + EXT)
    gbin = os.path.join(gd, "a")
    rc, _, se = run([RCC] + EXTRA + ["-o", rbin, src])
    if rc != 0:
        return (name, False, "rcc compile failed: " + se.strip()[:600])
    gc, _, ge = run(["gcc", "-std=gnu99", "-w", "-I", INC,
             "-Wno-error=implicit-function-declaration",
             "-Wno-error=incompatible-pointer-types",
             "-o", gbin, src, "-lm"])
    if gc != 0:
        return (name, False, "reference gcc compile failed: " + ge.strip()[:600])

    if WIN:
        ra, rso, rse = run([WINE, rbin], inp=inp, cwd=rd)
    else:
        ra, rso, rse = run(runt(rbin), inp=inp, cwd=rd)
    ga, gso, gse = run([gbin], inp=inp, cwd=gd)
    if ra != ga:
        return (name, False, f"exit code differs: rcc={ra} gcc={ga}\nrcc err={rse[:300]}")
    if rso != gso:
        return (name, False, f"output differs:\n--- rcc ---\n{rso[:800]}\n--- gcc ---\n{gso[:800]}")
    r_gone = not os.path.exists(os.path.join(rd, target))
    g_gone = not os.path.exists(os.path.join(gd, target))
    if r_gone != g_gone:
        return (name, False, f"existence after deletion differs: rcc_gone={r_gone} gcc_gone={g_gone}")
    return (name, True, "")


def main():
    files = sorted(glob.glob(os.path.join(ROOT, "tests", "t*.c")))
    # t114 needs this machine's own headers, so it runs through its own route
    # with --host-headers instead of the bundled include directory.
    host_files = [f for f in files if os.path.basename(f).startswith("t114_host_headers")]
    files = [f for f in files if not os.path.basename(f).startswith("t114_host_headers")]
    ok = fail = skip = 0
    # t51 color policy check (diagnostic only, no binary to compare)
    cok, cmsg = color_check()
    if cok:
        ok += 1
        print("  PASS  t51_color (diagnostic ANSI policy)")
    else:
        fail += 1
        print(f"  FAIL  t51_color\n{cmsg}\n")
    vok, vmsg = version_check()
    if vok:
        ok += 1
        print("  PASS  t110_version (-v prints the version line)")
    else:
        fail += 1
        print(f"  FAIL  t110_version\n{vmsg}\n")
    for f in host_files:
        base = os.path.splitext(os.path.basename(f))[0]
        if WIN or TARGET:
            skip += 1
            print(f"  SKIP  {base} (host headers belong to this machine)")
            continue
        name, good, msg = host_headers_one(f)
        if good:
            ok += 1
            print(f"  PASS  {name}")
        else:
            fail += 1
            print(f"  FAIL  {name}\n{msg}\n")
    for f in files:
        base = os.path.splitext(os.path.basename(f))[0]
        if base in ILP32_SKIP or base in BLOCKED:
            skip += 1
            why = "blocked" if base in BLOCKED else "ILP32 semantic difference"
            print(f"  SKIP  {base} ({why})")
            continue
        if base in INT128_SKIP:
            skip += 1
            print(f"  SKIP  {base} (__int128 not supported on this target)")
            continue
        if base in ASM_SKIP:
            skip += 1
            print(f"  SKIP  {base} (asm codegen x64-only)")
            continue
        if base in DIVZERO_SKIP:
            skip += 1
            print(f"  SKIP  {base} (divzero guard x64-native)")
            continue
        if base in X64_SYSV_SKIP:
            skip += 1
            print(f"  SKIP  {base} (x64-SysV syscall feature)")
            continue
        if base in PTHREAD_SKIP:
            skip += 1
            print(f"  SKIP  {base} (pthreads need the dynamic runtime)" )
            continue
        if base in TLS_SKIP:
            skip += 1
            print(f"  SKIP  {base} (thread-local storage is x86-64 only)")
            continue
        if base in ATOMIC_HELPER_SKIP:
            skip += 1
            print(f"  SKIP  {base} (atomic helpers are x86-64 only)")
            continue
        if base in LONG_DOUBLE_SKIP:
            skip += 1
            print(f"  SKIP  {base} (long double is 64-bit on these targets)")
            continue
        if base in ARM7_FLOAT_SKIP:
            skip += 1
            print(f"  SKIP  {base} (armv7 variadic float limit)")
            continue
        if base == "t56_divzero":
            name, good, msg = run_t56(f)
            if good:
                ok += 1
                print(f"  PASS  {name}")
            else:
                fail += 1
                print(f"  FAIL  {name}\n{msg}\n")
            continue
        if base == "t50_int128":
            name, good, msg = run_t50(f)
            if good:
                ok += 1
                print(f"  PASS  {name}")
            else:
                fail += 1
                print(f"  FAIL  {name}\n{msg}\n")
            continue
        if base == "t54_asm_membit":
            name, good, msg = run_t54(f)
            if good:
                ok += 1
                print(f"  PASS  {name}")
            else:
                fail += 1
                print(f"  FAIL  {name}\n{msg}\n")
            continue
        if base == "t55_layout":
            name, good, msg = run_t55(f)
            if good:
                ok += 1
                print(f"  PASS  {name}")
            else:
                fail += 1
                print(f"  FAIL  {name}\n{msg}\n")
            continue
        if base == "t52":
            name, good, msg = run_t52(f)
            if good:
                ok += 1
                print(f"  PASS  {name}")
            else:
                fail += 1
                print(f"  FAIL  {name}\n{msg}\n")
            continue
        if base == "t53":
            name, good, msg = run_t53(f)
            if good:
                ok += 1
                print(f"  PASS  {name}")
            else:
                fail += 1
                print(f"  FAIL  {name}\n{msg}\n")
            continue
        if base == "t97_c23_debug_line":
            name, good, msg = run_t97(f)
            if good:
                ok += 1
                print(f"  PASS  {name}")
            else:
                fail += 1
                print(f"  FAIL  {name}\n{msg}\n")
            continue
        if base == "t98_c23_attrs":
            name, good, msg = run_t98(f)
            if good:
                ok += 1
                print(f"  PASS  {name}")
            else:
                fail += 1
                print(f"  FAIL  {name}\n{msg}\n")
            continue
        if base == "t100_c23_nodiscard":
            name, good, msg = run_t100(f)
            if good:
                ok += 1
                print(f"  PASS  {name}")
            else:
                fail += 1
                print(f"  FAIL  {name}\n{msg}\n")
            continue
        if base.startswith("t114_host_headers"):
            skip += 1
            print(f"  SKIP  {base} (routed through --host-headers)")
            continue
        if "_c23_" in base:
            if C23_STD is None:
                skip += 1
                print(f"  SKIP  {base} (no gcc -std=c23/c2x reference)")
            else:
                name, good, msg = c23_one(f)
                if good:
                    ok += 1
                    print(f"  PASS  {name}")
                else:
                    fail += 1
                    print(f"  FAIL  {name}\n{msg}\n")
            continue
        name, good, msg = one(f, "")
        if good:
            ok += 1
            print(f"  PASS  {name}")
        else:
            fail += 1
            print(f"  FAIL  {name}\n{msg}\n")
    # multi-file link
    link_dir = os.path.join(ROOT, "tests", "link")
    name, good, msg = multi("link", [os.path.join(link_dir, "main.c"), os.path.join(link_dir, "util.c")],
                            ["-I", link_dir], ["-I", link_dir])
    if good:
        ok += 1; print("  PASS  link(multi-file)")
    else:
        fail += 1; print(f"  FAIL  link(multi-file)\n{msg}\n")

    # negative gate: diagnostics are parser level and target independent, so run them everywhere
    ok, fail = neg_gate(ok, fail)

    # freestanding: -nostdlib plus a hand-written _start (x86 Linux only; PE and cross targets skip)
    if WIN or TARGET:
        total = len(files) + 1 - skip + len(NEG_CASES)
        extra = f", {skip} ILP32 cases skipped" if skip else ""
        print(f"\n{ok} passed, {fail} failed, {total} total (freestanding skipped{extra})")
        sys.exit(1 if fail else 0)
    fs_dir = os.path.join(ROOT, "tests", "freestanding")
    name, good, msg = multi("freestanding",
                            [os.path.join(fs_dir, "boot.c"), os.path.join(fs_dir, "start.s")],
                            ["-nostdlib", "-ffreestanding"], ["-nostdlib", "-ffreestanding"])
    if good:
        ok += 1; print("  PASS  freestanding(-nostdlib)")
    else:
        fail += 1; print(f"  FAIL  freestanding\n{msg}\n")

    # object mode: rcc -c emits an ELF .o, gcc links it, the result must match a full gcc build
    srcs = [os.path.join(link_dir, "main.c"), os.path.join(link_dir, "util.c")]
    objs = []
    obj_ok = True
    err = ""
    for src in srcs:
        ob = os.path.join(OUT, "obj_" + os.path.splitext(os.path.basename(src))[0] + ".o")
        rc, _, se = run([RCC] + (["-O" + OPT] if OPT else []) + ["-c", "-I", link_dir, "-o", ob, src])
        if rc != 0:
            obj_ok = False; err = se.strip()[:400]; break
        objs.append(ob)
    if obj_ok:
        b = os.path.join(OUT, "obj_mode.bin")
        rc, _, se = run(["gcc", "-o", b] + objs)
        if rc != 0:
            obj_ok = False; err = "gcc failed to link an rcc-produced .o: " + se.strip()[:400]
        else:
            a, so, _ = run([b])
            gc, _, _ = run(["gcc", "-std=gnu99", "-w", "-I", link_dir, "-o", b + ".g"] + srcs)
            gso = run([b + ".g"])[1]
            if so != gso:
                obj_ok = False; err = f"output differs: rcc={so[:300]} gcc={gso[:300]}"
    if obj_ok:
        ok += 1; print("  PASS  object-mode(-c -> ELF .o -> gcc link)")
    else:
        fail += 1; print(f"  FAIL  object-mode\n{err}\n")

    total = len(files) + 6 + len(NEG_CASES)
    print(f"\n{ok} passed, {fail} failed, {total} total")
    sys.exit(1 if fail else 0)

main()
