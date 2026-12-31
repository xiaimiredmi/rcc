#![allow(dead_code)]
// Driver: command-line parsing + preprocess/compile/assemble/link pipeline
// Deliberately compatible with the common GCC/Clang argument forms, so it can be used directly as CC.

mod a32;
mod a64;
mod asmstyle;
mod assembler;
mod codegen_386;
mod codegen_a64;
mod codegen_arm;
mod opt;
mod ast;
mod codegen;
mod diag;
mod lexer;
mod link;
mod rtcache;
mod macho;
mod parser;
mod preprocess;
use std::io::IsTerminal;
mod runtime;
mod x86;
mod types;
mod xyz;

use codegen::{Abi, Codegen};
use codegen_386::Codegen386;
use codegen_a64::CodegenA64;
use codegen_arm::CodegenArm;
use parser::Parser;
use preprocess::Preprocessor;
use std::path::{Path, PathBuf};
use types::set_ptr_size;
use std::process::Command;

#[derive(Clone, Copy, PartialEq)]
enum Emit {
    Link,
    Object,
    Asm,
    Preprocess,
}

#[derive(Clone, Copy, PartialEq)]
enum DepsMode {
    None,
    M,
    MM,
    MD,
    MMD,
}

/// Source-to-source conversion between the XYZ language and C.
#[derive(Clone, Copy, PartialEq)]
enum Conv {
    None,
    XyzToC,
    CToXyz,
}

struct Opts {
    inputs: Vec<String>,
    output: Option<String>,
    emit: Emit,
    include_dirs: Vec<PathBuf>,
    defines: Vec<String>,
    undefs: Vec<String>,
    includes: Vec<String>,
    link_args: Vec<String>,
    nostdlib: bool,
    /// -static: link the built-in C runtime and write a self-contained executable
    /// instead of the default dynamically linked ELF
    static_link: bool,
    host_headers: bool,
    verbose: bool,
    freestanding: bool,
    abi: Abi,
    deps: DepsMode,
    wall: bool,
    werror: bool,
    wenable: Vec<String>,
    wdisable: Vec<String>,
    /// C standard level: 199901 (C99), 201112 (C11), 201710 (C17), 202311 (C23)
    std_ver: u32,
    /// true = use our own assembler + linker (default); false = delegate to as/clang/ld
    internal: bool,
    /// Optimization level: 0 off, 1 peephole, 2 peephole + multiple rounds
    opt: u8,
    /// `-g`: emit DWARF .debug_line (x86-64 ELF only)
    debug: bool,
    /// force the XYZ front end even when the input does not end in .xyz
    xyz: bool,
    /// source-to-source XYZ <-> C conversion instead of compiling
    conv: Conv,
}

impl Default for Opts {
    fn default() -> Self {
        Opts {
            inputs: Vec::new(),
            output: None,
            emit: Emit::Link,
            include_dirs: Vec::new(),
            defines: Vec::new(),
            undefs: Vec::new(),
            includes: Vec::new(),
            link_args: Vec::new(),
            nostdlib: false,
            static_link: false,
            host_headers: false,
            verbose: false,
            freestanding: false,
            abi: default_abi(),
            deps: DepsMode::None,
            wall: false,
            werror: false,
            wenable: Vec::new(),
            wdisable: Vec::new(),
            std_ver: 201710,
            internal: true,
            opt: 1,
            debug: false,
            xyz: false,
            conv: Conv::None,
        }
    }
}

/// Map a --std= value to the ISO C version macro (0 = unknown).
fn std_version(s: &str) -> Option<u32> {
    let s = s.to_ascii_lowercase();
    let s = s.strip_prefix("gnu").unwrap_or(&s);
    Some(match s {
        "c99" | "c9x" => 199901,
        "c11" | "c1x" => 201112,
        "c17" | "c18" => 201710,
        "c2x" | "c23" => 202311,
        _ => return None,
    })
}

fn warn_active(o: &Opts, name: &str) -> bool {
    let on = o.wall || o.wenable.iter().any(|w| w == name);
    on && !o.wdisable.iter().any(|w| w == name)
}

/// Seed the predefined macros every translation unit sees. Values follow what
/// gcc reports for the matching target and `--std` level; macros we cannot
/// truthfully claim (e.g. `__STDC_IEC_559__`) are intentionally NOT defined.
fn predefine(pp: &mut Preprocessor, abi: Abi, std_ver: u32, freestanding: bool, host: bool) {
    pp.define("__STDC__", "1");
    pp.define("__STDC_VERSION__", &std_ver.to_string());
    pp.define("__STDC_HOSTED__", if freestanding { "0" } else { "1" });
    pp.define("__rcc__", "1");
    pp.define("__rcc_version__", "10425");
    if abi == Abi::Win64 {
        // The bundled headers need to know that unnamed arguments walk the
        // shadow slots in eight-byte steps.
        pp.define("__rcc_win64_abi__", "1");
    }
    if matches!(abi, Abi::I386 | Abi::Win32 | Abi::Arm7) {
        // Stack-passed arguments in four-byte slots, eight-byte aligned pairs.
        pp.define("__rcc_ilp32_abi__", "1");
    }
    pp.define("__CHAR_BIT__", "8");
    pp.define("__BYTE_ORDER__", "1234");
    pp.define("__ORDER_LITTLE_ENDIAN__", "1234");
    pp.define("__ORDER_BIG_ENDIAN__", "4321");
    pp.define("__ORDER_PDP_ENDIAN__", "3412");

    let ptr_size: u32 = match abi {
        Abi::SysV | Abi::A64 | Abi::Win64 | Abi::Darwin | Abi::DarwinA64 => 8,
        Abi::I386 | Abi::Arm7 | Abi::Win32 => 4,
    };
    pp.define("__SIZEOF_POINTER__", &ptr_size.to_string());

    match abi {
        Abi::SysV => {
            pp.define("__linux__", "1");
            pp.define("__unix__", "1");
            pp.define("__ELF__", "1");
            pp.define("__x86_64__", "1");
            pp.define("__LP64__", "1");
        }
        Abi::I386 => {
            pp.define("__linux__", "1");
            pp.define("__unix__", "1");
            pp.define("__ELF__", "1");
            pp.define("__i386__", "1");
        }
        Abi::A64 => {
            pp.define("__linux__", "1");
            pp.define("__unix__", "1");
            pp.define("__ELF__", "1");
            pp.define("__aarch64__", "1");
            pp.define("__LP64__", "1");
        }
        Abi::Arm7 => {
            pp.define("__linux__", "1");
            pp.define("__unix__", "1");
            pp.define("__ELF__", "1");
            pp.define("__arm__", "1");
        }
        Abi::Win64 => {
            pp.define("_WIN32", "1");
            pp.define("_WIN64", "1");
            if host { pp.define("_M_X64", "100"); }
            if host { pp.define("_M_AMD64", "100"); }
            if host { pp.define("_MSC_VER", "1944"); }
            if host { pp.define("_MSC_FULL_VER", "194435207"); }
            if host { pp.define("_MSC_BUILD", "0"); }
            if host { pp.define("_MSC_EXTENSIONS", "1"); }
            if host { pp.define("_CRT_SECURE_NO_WARNINGS", "1"); }
            if host { pp.define("_CRT_NONSTDC_NO_WARNINGS", "1"); }
            if host { pp.define("_NO_CRT_STDIO_INLINE", "1"); }
        }
        Abi::Win32 => {
            pp.define("_WIN32", "1");
            if host { pp.define("_M_IX86", "600"); }
            if host { pp.define("_MSC_VER", "1944"); }
            if host { pp.define("_CRT_SECURE_NO_WARNINGS", "1"); }
            if host { pp.define("_CRT_NONSTDC_NO_WARNINGS", "1"); }
            if host { pp.define("_NO_CRT_STDIO_INLINE", "1"); }
        }
        Abi::Darwin | Abi::DarwinA64 => {
            pp.define("__APPLE__", "1");
            pp.define("__MACH__", "1");
        }
    }
}

const VERSION: &str = "1.4.25";
const BUILD_ID: &str = "2026-12-31";

fn abi_name(abi: Abi) -> &'static str {
    match abi {
        Abi::Win64 => "windows/x86-64 (Win64 ABI)",
        Abi::A64 => "linux/aarch64 (AAPCS64)",
        Abi::I386 => "linux/i386 (cdecl)",
        Abi::Arm7 => "linux/armv7 (AAPCS hardfloat)",
        Abi::Darwin => "unsupported target",
        Abi::DarwinA64 => "unsupported target",
        Abi::SysV => "linux/x86-64 (SysV ABI)",
        Abi::Win32 => "windows/i386 (PE32, cdecl)",
    }
}

fn version_line() -> String {
    format!(
        "rcc {} (build {})\nC compiler, default target: {}",
        VERSION,
        BUILD_ID,
        abi_name(default_abi())
    )
}

fn install_root() -> String {
    match std::env::current_exe() {
        Ok(p) => match p.parent() {
            Some(d) => d.to_string_lossy().to_string(),
            None => p.to_string_lossy().to_string(),
        },
        Err(_) => "unknown".to_string(),
    }
}

fn usage() {
    println!(
        "{}\n\n         usage: rcc [options] file...\n\n         common options:\n  \
         -o <file>          write output to <file>\n  \
         -c                 compile to an object file (.o)\n  \
         -S                 emit assembly (.s)\n  \
         -E                 preprocess only, to stdout\n  \
         -I <dir>           add an include search directory\n  \
         -D <name>[=value]  define a macro\n  \
         -U <name>          undefine a macro\n  \
         -O0 / -O1 / -O2    optimisation level (default -O1)\n  \
         -g                 keep symbols and source file names\n  \
         --target=<t>       target: linux, windows, aarch64,\n                     i386, armv7, win32\n  \
         --std=<c89..c23>   language standard\n  \
         -static            link the built-in C runtime and write a self-contained executable\n  \
-dynamic           link against the system C library (default on linux x86-64)\n  \
-nostdlib          do not link the C runtime\n  \
         -ffreestanding     freestanding environment\n  \
         -Wl,<arg>          pass <arg> to the linker\n  \
         -T <script>        linker script (bare metal)\n  \
         -l<lib> / -L<dir>  libraries and library paths\n  \
         -v, --version      print version and build id\n  \
         --verbose          show the commands being run\n  \
         --where            print the installed root directory\n  \
         -dumpversion       print the bare version number\n\n         \
         xyz options:\n  \
         -xyz               compile input as XYZ regardless of its suffix;\n  \
         \x20                  with an output ending in .xyz or .c it converts instead\n  \
         -xyz2c             rewrite XYZ source into C source\n  \
         -c2xyz             rewrite C source into XYZ source (refuses what XYZ\n  \
         \x20                  cannot express, such as struct, typedef or ->)\n  \
         XYZ is Rust-shaped with the ceremony removed: types and semicolons are\n  \
         optional, `mut` and `#include` are not needed, print/println work out the\n  \
         format from the argument types, and input()/input_int()/input_float()\n  \
         read one line each. A .xyz input is compiled in memory and left untouched.\n\n         \
         an input file is C source unless it is .o, .a or .s, so the .c suffix is optional.\n         \
         -S output is rewritten per target: Linux ELF, Windows COFF.",
        version_line()
    );
}

/// `-xyz2c` / `-c2xyz`: rewrite one source file into the other language.
fn run_convert(o: &Opts, from_xyz: bool) -> Result<(), String> {
    if o.inputs.len() != 1 {
        return Err("conversion takes exactly one input file".to_string());
    }
    let input = &o.inputs[0];
    let src = std::fs::read_to_string(input)
        .map_err(|e| format!("cannot read '{}': {}", input, io_text(&e)))?;
    let text = if from_xyz {
        xyz::to_c(&src, input)?
    } else {
        xyz::from_c(&src, input)?
    };
    match &o.output {
        Some(p) => std::fs::write(p, text).map_err(|e| io_text(&e)),
        None => {
            print!("{}", text);
            Ok(())
        }
    }
}

fn sys_include_dir() -> PathBuf {
    if let Ok(p) = std::env::var("RCC_INCLUDE") {
        let pb = PathBuf::from(p);
        if pb.is_dir() {
            return pb;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            // Mind the order: for /usr/bin/rcc, ../include is /usr/include, which holds glibc's headers,
            // and must never be used, so ../include is placed after the system directories.
            for cand in [
                dir.join("include"),
                dir.join("../lib/rcc/include"),
            ] {
                if cand.is_dir() {
                    if let Ok(c) = cand.canonicalize() {
                        return c;
                    }
                    return cand;
                }
            }
        }
    }
    // System install locations: deb / rpm install to /usr/share/rcc/include, manual make install to /usr/local/lib/rcc
    for sys_dir in [
        "/usr/share/rcc/include",
        "/usr/local/share/rcc/include",
        "/usr/lib/rcc/include",
        "/usr/local/lib/rcc/include",
    ] {
        let p = PathBuf::from(sys_dir);
        if p.is_dir() {
            return p;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let cand = dir.join("../include");
            if cand.is_dir() {
                if let Ok(c) = cand.canonicalize() {
                    return c;
                }
                return cand;
            }
        }
    }
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("include");
    if manifest.is_dir() {
        return manifest;
    }
    PathBuf::from("/usr/share/rcc/include")
}

/// Split a search-path environment variable into directories. The separator is
/// the platform one, so a Windows PATH-style list works there and a colon list
/// works on Unix.
fn split_path_list(var: &str) -> Vec<PathBuf> {
    let value = match std::env::var(var) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let sep = if cfg!(windows) { ';' } else { ':' };
    value
        .split(sep)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .collect()
}

/// Header directories that belong to the host rather than to rcc: the search
/// list exported by the environment (`CPATH`, `C_INCLUDE_PATH`, `INCLUDE`) plus
/// the conventional system locations. They are searched after rcc's own
/// headers, so `<stdio.h>` still comes from rcc while a header rcc does not
/// carry, such as `<zlib.h>`, can be found on a machine that has it.
///
/// This is also why rcc does not need another compiler to be installed: an
/// SDK that merely shipped headers (a Windows SDK, a distribution's libc-dev)
/// is enough for the include search, and `INCLUDE` from `vcvars64.bat` is
/// honoured when a full Visual Studio environment is present.
fn system_include_dirs(abi: Abi) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut add = |p: PathBuf| {
        if p.is_dir() {
            let dup = out.iter().any(|q| q == &p);
            if !dup {
                out.push(p);
            }
        }
    };
    for var in ["CPATH", "C_INCLUDE_PATH", "RCC_SYSTEM_INCLUDE", "INCLUDE"] {
        for p in split_path_list(var) {
            add(p);
        }
    }
    if matches!(abi, Abi::Win64 | Abi::Win32) {
        for p in windows_sdk_include_dirs() {
            add(p);
        }
    } else {
        for p in [
            "/usr/local/include",
            "/usr/include",
            "/usr/include/x86_64-linux-gnu",
            "/usr/include/aarch64-linux-gnu",
            "/usr/include/arm-linux-gnueabihf",
            "/usr/include/i386-linux-gnu",
        ] {
            add(PathBuf::from(p));
        }
    }
    out
}

/// Newest-first probe of the two header trees a Visual Studio / Windows SDK
/// install leaves behind (MSVC's own C++/C headers and the UCRT/UM headers).
/// Everything here is optional: a machine without either simply searches fewer
/// directories.
fn windows_sdk_include_dirs() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut push = |p: PathBuf| {
        if p.is_dir() && !out.iter().any(|q| q == &p) {
            out.push(p);
        }
    };
    let roots: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)"]
        .iter()
        .filter_map(|v| std::env::var(v).ok())
        .map(PathBuf::from)
        .collect();
    for root in &roots {
        for ed in ["Community", "Professional", "Enterprise", "BuildTools", "Preview"] {
            for year in ["2022", "2019"] {
                let msvc = root
                    .join("Microsoft Visual Studio")
                    .join(year)
                    .join(ed)
                    .join("VC")
                    .join("Tools")
                    .join("MSVC");
                if let Ok(rd) = std::fs::read_dir(&msvc) {
                    let mut vers: Vec<PathBuf> = rd.filter_map(|e| e.ok()).map(|e| e.path()).collect();
                    vers.sort();
                    vers.reverse();
                    for v in vers {
                        push(v.join("include"));
                    }
                }
            }
        }
        let kits = root.join("Windows Kits").join("10").join("Include");
        if let Ok(rd) = std::fs::read_dir(&kits) {
            let mut vers: Vec<PathBuf> = rd.filter_map(|e| e.ok()).map(|e| e.path()).collect();
            vers.sort();
            vers.reverse();
            for v in vers {
                for sub in ["ucrt", "shared", "um", "winrt"] {
                    push(v.join(sub));
                }
            }
        }
    }
    out
}

fn base_name(p: &str) -> String {
    let path = Path::new(p);
    path.file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "out".to_string())
}

fn replace_ext(p: &str, ext: &str) -> String {
    Path::new(p)
        .with_extension(ext)
        .to_string_lossy()
        .to_string()
}

/// Report an OS error in English whatever the console language is: the message
/// the system would localize is replaced by the error kind and the raw code, so
/// a non-English Windows locale never puts its own text into rcc output.
pub fn io_text(e: &std::io::Error) -> String {
    match e.raw_os_error() {
        Some(code) => format!("{:?} (os error {})", e.kind(), code),
        None => format!("{:?}", e.kind()),
    }
}

fn dep_rule(target: &str, input: &str, included: &[String], mm: bool, sys_dir: &Path) -> String {
    let mut parts: Vec<String> = vec![input.to_string()];
    for inc in included {
        if mm && Path::new(inc).starts_with(sys_dir) {
            continue;
        }
        if !parts.contains(inc) {
            parts.push(inc.clone());
        }
    }
    let mut s = format!("{}:", target);
    for p in parts {
        s.push(' ');
        s.push_str(&p);
    }
    s.push('\n');
    s
}

/// Host default ABI: Windows -> Win64 (the only PE writer), aarch64 -> A64,
/// a 32-bit host -> I386 so the output actually runs there, everything else
/// SysV. The i386 backend used to lack floating point, which is why the
/// default was pinned to x86-64; it now passes the whole suite, so a 32-bit
/// host produces 32-bit code by default.
fn default_abi() -> Abi {
    if cfg!(windows) {
        if cfg!(target_pointer_width = "32") {
            Abi::Win32
        } else {
            Abi::Win64
        }
    } else if cfg!(target_arch = "aarch64") {
        Abi::A64
    } else if cfg!(target_arch = "arm") {
        Abi::Arm7
    } else if cfg!(target_pointer_width = "32") {
        Abi::I386
    } else {
        Abi::SysV
    }
}

/// Target name -> ABI: aarch64 / arm64 map to A64, windows to Win64, win32 to PE32
fn pick_abi(t: &str) -> Abi {
    let t = t.to_ascii_lowercase();
    let is64arm = t.contains("aarch64") || t.contains("arm64");
    let darwin = t.contains("darwin") || t.contains("macos") || t.contains("osx")
        || t.contains("apple") || t.contains("macho");
    // 32-bit Windows must be decided before the generic i386 check: both pass arguments on the stack the same way, but the image format differs.
    // "windows-x86" names 32-bit too, but "windows-x86_64" / "windows-x86-64" mean the opposite, so they are excluded here on purpose.
    if t.contains("win32") || t.contains("i686-w64") || t.contains("i386-windows")
        || (t.contains("windows-x86") && !t.contains("x86_64") && !t.contains("x86-64"))
    {
        return Abi::Win32;
    }
    let i386 = t.contains("i386") || t.contains("i686") || t.contains("x86-32")
        || t.contains("x86_32");
    let is32arm = t.contains("armv7") || t.contains("armv6") || t.contains("arm-eabi")
        || t.contains("gnueabihf") || (t.contains("arm") && t.contains("linux"));
    if is64arm {
        if darwin { Abi::DarwinA64 } else { Abi::A64 }
    } else if is32arm {
        Abi::Arm7
    } else if i386 {
        Abi::I386
    } else if t.contains("windows") || t.contains("msvc") {
        Abi::Win64
    } else if darwin {
        Abi::Darwin
    } else {
        Abi::SysV
    }
}

fn host_cc_for(abi: Abi) -> &'static str {
    if let Ok(_v) = std::env::var("RCC_CC") {
        return "";
    }
    if cfg!(windows) {
        "clang"
    } else if abi == Abi::Win64 {
        "clang"
    } else {
        "cc"
    }
}

/// Assembly: SysV uses GNU as, Win64 uses clang cross-assembly
fn assemble(sfile: &str, obj: &str, abi: Abi, verbose: bool) -> Result<(), String> {
    if let Ok(prog) = std::env::var("RCC_AS") {
        let mut cmd = Command::new(prog);
        cmd.arg("-o").arg(obj).arg(sfile);
        return run_cmd(cmd, verbose);
    }
    if abi == Abi::SysV && !cfg!(windows) {
        let mut cmd = Command::new("as");
        cmd.arg("--64").arg("-o").arg(obj).arg(sfile);
        return run_cmd(cmd, verbose);
    }
    let mut cmd = Command::new("clang");
    if !cfg!(windows) {
        cmd.arg("--target=x86_64-pc-windows-gnu");
    }
    cmd.arg("-c").arg(sfile).arg("-o").arg(obj);
    run_cmd(cmd, verbose)
}

fn run_cmd(mut cmd: Command, verbose: bool) -> Result<(), String> {
    if verbose {
        eprintln!("+ {:?}", cmd);
    }
    let out = cmd.output().map_err(|e| format!("failed to spawn: {}", io_text(&e)))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "command failed ({}): {}",
            out.status,
            err.trim_end()
        ));
    }
    let err = String::from_utf8_lossy(&out.stderr);
    if !err.trim().is_empty() {
        eprint!("{}", err);
    }
    Ok(())
}

#[cfg(windows)]
fn setup_console() {
    // Make the console use UTF-8, otherwise the Chinese usage text is garbled under the GBK code page
    extern "system" {
        fn SetConsoleOutputCP(cp: u32) -> i32;
        fn SetConsoleCP(cp: u32) -> i32;
        fn GetStdHandle(which: u32) -> isize;
        fn GetConsoleMode(h: isize, mode: *mut u32) -> i32;
        fn SetConsoleMode(h: isize, mode: u32) -> i32;
    }
    // Turn on virtual terminal processing for the standard streams, so the ANSI
    // escapes of a colored diagnostic are interpreted instead of printed. Older
    // conhost windows ignore the call, which leaves the plain render intact only
    // when the color policy says plain, so this only ever helps.
    const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x0004;
    unsafe {
        SetConsoleOutputCP(65001);
        SetConsoleCP(65001);
        for which in [-11i32, -12i32] {
            let h = GetStdHandle(which as u32);
            let mut mode: u32 = 0;
            if GetConsoleMode(h, &mut mode) != 0 {
                SetConsoleMode(h, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
            }
        }
    }
}

#[cfg(not(windows))]
fn setup_console() {}

/// When launched by double-click (no arguments), don't let the window flash and disappear
fn pause_if_double_clicked() {
    if cfg!(windows) && std::env::args().count() <= 1 {
        println!("\nPress Enter to close this window ...");
        let mut s = String::new();
        let _ = std::io::stdin().read_line(&mut s);
    }
}

fn main() {
    setup_console();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        usage();
        pause_if_double_clicked();
        return;
    }
    // --explain CODE prints the long description of a diagnostic
    if let Some(pos) = args.iter().position(|a| a == "--explain") {
        let code = args.get(pos + 1).cloned().unwrap_or_default();
        match diag::explain(&code) {
            Some(text) => {
                println!("{}: {}", code, text);
                println!();
                println!("codes: E0000 generic, E01xx names and scopes, E02xx syntax,");
                println!("       E03xx types, E04xx target support, E05xx preprocessor");
            }
            None => {
                eprintln!("rcc: error: unknown diagnostic code '{}'", code);
                std::process::exit(2);
            }
        }
        return;
    }
    let json = args.iter().any(|a| a == "--fix-json");
    let fix_mode = json || args.iter().any(|a| a == "--fix");
    let rest: Vec<String> = args
        .iter()
        .filter(|a| *a != "--fix" && *a != "--fix-json")
        .cloned()
        .collect();
    if fix_mode {
        if let Err(e) = run_fix(&rest, json) {
            eprintln!("rcc: error: {}", e);
            std::process::exit(1);
        }
        return;
    }
    if let Err(e) = run(&args) {
        report_error(&args, &e, false);
        std::process::exit(1);
    }
}

fn first_source(args: &[String]) -> Option<String> {
    let mut skip_next = false;
    for a in args {
        if skip_next {
            skip_next = false;
            continue;
        }
        if a.starts_with('-') {
            // -I dir / -o out / --target=... take a value that is not source
            if matches!(a.as_str(), "-I" | "-o" | "-D" | "-l" | "-L" | "-include") {
                skip_next = true;
            }
            continue;
        }
        let lower = a.to_ascii_lowercase();
        // Anything that is not an object, an archive or assembly is C source,
        // so a diagnostic can point at `hello` just as well as at `hello.c`.
        if !lower.ends_with(".o") && !lower.ends_with(".a") && !lower.ends_with(".s") {
            return Some(a.clone());
        }
    }
    None
}

fn report_error(args: &[String], raw: &str, json: bool) {
    let file = first_source(args).unwrap_or_else(|| "<input>".to_string());
    let src = std::fs::read_to_string(&file).unwrap_or_default();
    let d = diag::build(raw, &src);
    if json {
        println!("{}", d.render_json(&file));
    } else if d.code == "E0000" {
        eprintln!("rcc: error: {}", raw);
    } else {
        eprint!("{}", d.render(&file, &src, resolve_color(args)));
    }
}

/// Resolve the diagnostic color policy: `--color=auto|never|always` on the
/// command line wins; NO_COLOR disables; otherwise auto falls back to whether
/// stderr is a terminal. Piped or redirected output stays plain by default.
fn resolve_color(args: &[String]) -> bool {
    let mut forced: Option<bool> = None;
    let mut i = 0usize;
    while i < args.len() {
        let a = args[i].as_str();
        if let Some(v) = a.strip_prefix("--color=") {
            forced = match v {
                "never" => Some(false),
                "always" => Some(true),
                _ => forced,
            };
        } else if a == "--color" {
            let next = args.get(i + 1).map(|s| s.as_str());
            forced = match next {
                Some("never") => Some(false),
                Some("always") => Some(true),
                Some("auto") => None,
                _ => forced,
            };
            if next.is_some() {
                i += 1;
            }
        }
        i += 1;
    }
    if let Some(f) = forced {
        return f;
    }
    if std::env::var("NO_COLOR").is_ok() {
        return false;
    }
    std::io::stderr().is_terminal()
}

/// Compile, repair what can be repaired safely, and repeat until the source
/// builds or no further fix is available.
fn run_fix(args: &[String], json: bool) -> Result<(), String> {
    let file = match first_source(args) {
        Some(f) => f,
        None => return Err("--fix needs a source file".to_string()),
    };
    let mut rounds = 0;
    loop {
        rounds += 1;
        let mut src = std::fs::read_to_string(&file)
            .map_err(|e| format!("cannot read {}: {}", file, io_text(&e)))?;
        match run(args) {
            Ok(()) => {
                if !json {
                    eprintln!("rcc: no further fixes needed after {} round(s)", rounds - 1);
                }
                return Ok(());
            }
            Err(e) => {
                let d = diag::build(&e, &src);
                if json {
                    println!("{}", d.render_json(&file));
                }
                if rounds > 8 {
                    eprint!("{}", d.render(&file, &src, resolve_color(args)));
                    return Err("too many fix rounds, giving up".to_string());
                }
                match diag::apply_fix(&d, &src) {
                    Some((fixed, what)) => {
                        if !json {
                            eprintln!("rcc: fix: {}", what);
                        }
                        std::fs::write(&file, fixed)
                            .map_err(|e| format!("cannot write {}: {}", file, io_text(&e)))?;
                        src.clear();
                    }
                    None => {
                        if !json {
                            eprint!("{}", d.render(&file, &src, resolve_color(args)));
                        }
                        return Err("no automatic fix is available for this error".to_string());
                    }
                }
            }
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    if args.is_empty() {
        usage();
        return Ok(());
    }

    let mut o = Opts::default();
    let mut i = 0usize;
    let mut target_given = false;
    let mut opt_given = false;
    while i < args.len() {
        let a = args[i].clone();
        if a == "-o" {
            i += 1;
            o.output = Some(
                args.get(i)
                    .cloned()
                    .ok_or_else(|| "-o requires an argument".to_string())?,
            );
        } else if a.starts_with("-o") && a.len() > 2 {
            o.output = Some(a[2..].to_string());
        } else if a == "-I" {
            i += 1;
            o.include_dirs.push(PathBuf::from(
                args.get(i)
                    .cloned()
                    .ok_or_else(|| "-I requires an argument".to_string())?,
            ));
        } else if a.starts_with("-I") {
            o.include_dirs.push(PathBuf::from(&a[2..]));
        } else if a == "-D" {
            i += 1;
            o.defines.push(
                args.get(i)
                    .cloned()
                    .ok_or_else(|| "-D requires an argument".to_string())?,
            );
        } else if a.starts_with("-D") {
            o.defines.push(a[2..].to_string());
        } else if a == "-U" {
            i += 1;
            o.undefs.push(
                args.get(i)
                    .cloned()
                    .ok_or_else(|| "-U requires an argument".to_string())?,
            );
        } else if a.starts_with("-U") {
            o.undefs.push(a[2..].to_string());
        } else if a == "-include" {
            i += 1;
            o.includes.push(
                args.get(i)
                    .cloned()
                    .ok_or_else(|| "-include requires an argument".to_string())?,
            );
        } else if a.starts_with("-include") {
            o.includes.push(a[8..].to_string());
        } else if a == "-c" {
            o.emit = Emit::Object;
        } else if a == "-S" {
            o.emit = Emit::Asm;
        } else if a == "-E" {
            o.emit = Emit::Preprocess;
        } else if a == "-M" {
            o.deps = DepsMode::M;
        } else if a == "-MM" {
            o.deps = DepsMode::MM;
        } else if a == "-MD" {
            o.deps = DepsMode::MD;
        } else if a == "-MMD" {
            o.deps = DepsMode::MMD;
        } else if a == "-static" || a == "--static" {
            o.static_link = true;
        } else if a == "-dynamic" || a == "--dynamic" {
            o.static_link = false;
        } else if a == "-nostdlib" || a == "-nostartfiles" || a == "-nodefaultlibs" {
            o.nostdlib = true;
        } else if a == "-ffreestanding" {
            o.freestanding = true;
        } else if a.starts_with("--std=") || a.starts_with("-std=") {
            let v = a.splitn(2, '=').nth(1).unwrap_or("");
            o.std_ver = std_version(v).ok_or_else(|| {
                format!("unsupported C standard '-std={}' (supported: c99, c11, c17, c23)", v)
            })?;
        } else if a == "--std" || a == "-std" {
            i += 1;
            let v = args.get(i).cloned().unwrap_or_default();
            o.std_ver = std_version(&v).ok_or_else(|| {
                format!("unsupported C standard '-std {}' (supported: c99, c11, c17, c23)", v)
            })?;
        } else if a.starts_with("--target=") || a.starts_with("-target=") {
            let t = a.splitn(2, '=').nth(1).unwrap_or("");
            o.abi = pick_abi(t);
            target_given = true;
        } else if a == "--target" || a == "-target" {
            i += 1;
            let t = args.get(i).cloned().unwrap_or_default();
            o.abi = pick_abi(&t);
            target_given = true;
        } else if a == "-O" {
            o.opt = 1;
            opt_given = true;
        } else if a.starts_with("-O") {
            o.opt = match &a[2..] {
                "0" => 0,
                "1" => 1,
                "2" => 2,
                "3" | "s" | "z" | "fast" => 2,
                _ => 1,
            };
            opt_given = true;
        } else if a == "-xyz" || a == "--xyz" {
            o.xyz = true;
        } else if a == "-xyz2c" || a == "--xyz2c" {
            o.xyz = true;
            o.conv = Conv::XyzToC;
        } else if a == "-c2xyz" || a == "--c2xyz" {
            o.conv = Conv::CToXyz;
        } else if a == "-g" || a == "-g0" || a == "-g1" || a == "-g2" || a == "-g3" || a == "-ggdb" {
            o.debug = true;
        } else if a == "--verbose" {
            o.verbose = true;
        } else if a == "--use-cc" || a == "--external" || a == "-fexternal" {
            o.internal = false;
        } else if a == "--host-headers" {
            o.host_headers = true;
        } else if a == "--internal" {
            o.internal = true;
        } else if a == "-v" || a == "--version" || a == "-version" {
            println!("{}", version_line());
            return Ok(());
        } else if a == "--where" {
            println!("{}", install_root());
            return Ok(());
        } else if a == "-dumpversion" {
            println!("{}", VERSION);
            return Ok(());
        } else if a == "-dumpmachine" {
            println!("x86_64-pc-linux-gnu");
            return Ok(());
        } else if a == "-h" || a == "--help" {
            usage();
            return Ok(());
        } else if a == "-T" {
            i += 1;
            let s = args
                .get(i)
                .cloned()
                .ok_or_else(|| "-T requires an argument".to_string())?;
            o.link_args.push("-T".to_string());
            o.link_args.push(s);
        } else if a.starts_with("-l")
            || a.starts_with("-L")
            || a.starts_with("-Wl,")
            || a == "-static"
            || a == "-shared"
            || a.starts_with("-T")
            || a.starts_with("-m")
            || a.starts_with("-z ")
        {
            o.link_args.push(a.clone());
        } else if a == "-Wall" {
            o.wall = true;
        } else if a == "-Werror" {
            o.werror = true;
        } else if a.starts_with("-Wno-") {
            o.wdisable.push(a[5..].to_string());
        } else if a.starts_with("-W") {
            let n = &a[2..];
            if n == "all" {
                o.wall = true;
            } else {
                o.wenable.push(n.to_string());
            }
        } else if a.starts_with('-') {
            // Ignore the remaining compiler options (-O2 -g -Wall -std=c11 -f... -W...)
        } else {
            o.inputs.push(a.clone());
        }
        i += 1;
    }

    if o.inputs.is_empty() {
        return Err("no input files".to_string());
    }

    // Source-to-source conversion between XYZ and C.
    if o.conv == Conv::None && o.xyz {
        // `-xyz` with a source output name rewrites instead of compiling:
        //   rcc -xyz prog.c  -o prog.xyz   C   -> XYZ
        //   rcc -xyz prog.xyz -o prog.c    XYZ -> C
        if let Some(out) = &o.output {
            let low = out.to_ascii_lowercase();
            if low.ends_with(".xyz") {
                o.conv = Conv::CToXyz;
            } else if low.ends_with(".c") {
                o.conv = Conv::XyzToC;
            }
        }
    }
    if o.conv != Conv::None {
        return run_convert(&o, o.conv == Conv::XyzToC);
    }

    // An XYZ unit is lowered as a whole, so several of them at once would
    // quietly lose all but one: refuse instead.
    let xyz_units = o
        .inputs
        .iter()
        .filter(|p| o.xyz || p.to_ascii_lowercase().ends_with(".xyz"))
        .count();
    if xyz_units > 1 {
        return Err("XYZ builds take one source file at a time".to_string());
    }

    // XYZ builds default to the size-oriented optimiser level; an explicit -O
    // on the command line still wins.
    let xyz_requested =
        o.xyz || o.inputs.iter().any(|p| p.to_ascii_lowercase().ends_with(".xyz"));
    if xyz_requested && !opt_given && o.opt < 2 {
        o.opt = 2;
    }

    // Linking objects alone: adopt the target the first object was built for,
    // so `rcc a.o` needs no --target
    if !target_given && o.emit == Emit::Link {
        let first_obj = o
            .inputs
            .iter()
            .find(|p| p.to_ascii_lowercase().ends_with(".o"));
        if let Some(p) = first_obj {
            if o.inputs.len() == 1 || o.inputs.iter().all(|x| x.to_ascii_lowercase().ends_with(".o")) {
                o.abi = link::object_abi(p)?;
            }
        }
    }

    let mut include_dirs = o.include_dirs.clone();
    let sys_inc = sys_include_dir();
    if o.host_headers {
        // The host's header trees come first: an SDK header shadows the copy we
        // ship. Our own headers stay on the path as a fallback for names the
        // host does not provide (unistd.h, io.h, windows.h on a bare install),
        // and a name found in neither place is a hard error.
        for d in system_include_dirs(o.abi) {
            if !include_dirs.iter().any(|q| q == &d) {
                include_dirs.push(d);
            }
        }
        include_dirs.push(sys_inc.clone());
    } else {
        include_dirs.push(sys_inc.clone());
        for d in system_include_dirs(o.abi) {
            if !include_dirs.iter().any(|q| q == &d) {
                include_dirs.push(d);
            }
        }
    }
    if std::env::var("RCC_AS").is_ok() || std::env::var("RCC_CC").is_ok() {
        o.internal = false;
    }
    if o.verbose {
        eprintln!(
            "rcc: include path: {:?} (linker: {})",
            include_dirs,
            if o.internal { "builtin" } else { "external" }
        );
    }
    let mut int_objs: Vec<assembler::Object> = Vec::new();
    // Set when any translation unit may print a floating point value; the
    // runtime then keeps its %e/%f/%g formatter. Programs that never do get a
    // markedly smaller executable.
    let mut want_pf_float = false;

    let tmp = std::env::temp_dir();
    let pid = std::process::id();
    let mut objects: Vec<String> = Vec::new();
    let mut c_count = 0usize;
    let mut tmp_seq = 0usize;
    let mut last_asm: Option<String> = None;
    let mut deps_rules: Vec<(String, String)> = Vec::new();

    for input in &o.inputs {
        // The suffix decides how an input is read, not what it may be called:
        // `.o`/`.a` are objects and archives, `.s` is assembly, and every other
        // name - with or without an extension - is C source. A file called
        // `hello`, `hello.txt` or `prog.c` therefore builds the same way.
        let lower = input.to_ascii_lowercase();
        let is_object = lower.ends_with(".o") || lower.ends_with(".a");
        let is_asm = lower.ends_with(".s");
        let is_xyz = o.xyz || lower.ends_with(".xyz");
        if !is_object && !is_asm {
            c_count += 1;

            let mut dirs = include_dirs.clone();
            if is_xyz {
                if let Some(p) = Path::new(input).parent() {
                    if !p.as_os_str().is_empty() {
                        dirs.push(p.to_path_buf());
                    }
                }
            }
            let mut pp = Preprocessor::new(dirs);
            predefine(&mut pp, o.abi, o.std_ver, o.freestanding, o.host_headers);
            for d in &o.defines {
                let (name, val) = match d.split_once('=') {
                    Some((n, v)) => (n.to_string(), v.to_string()),
                    None => (d.clone(), "1".to_string()),
                };
                pp.define(&name, &val);
            }
            for u in &o.undefs {
                pp.undef(u);
            }

            let mut tokens: Vec<lexer::Token> = Vec::new();
            for inc in &o.includes {
                let mut t = pp.preprocess(Path::new(inc))?;
                t.retain(|x| x.kind != lexer::TokKind::Eof);
                tokens.append(&mut t);
            }
            // XYZ source goes through rcc's own front end in memory: no
            // intermediate C file is written and no external C compiler runs.
            let mut main_tok = if is_xyz {
                let src = std::fs::read_to_string(input)
                    .map_err(|e| format!("cannot read '{}': {}", input, io_text(&e)))?;
                let lowered = xyz::front_end(&src, input)?;
                pp.preprocess_str(&lowered, input)?
            } else {
                pp.preprocess(Path::new(input))?
            };
            tokens.append(&mut main_tok);
            for w in &pp.warnings {
                if o.werror {
                    return Err(format!("warning treated as error: {}", w));
                }
                eprintln!("warning: {}", w);
            }
            let tokens = if o.host_headers {
                lexer::host_normalize(tokens)
            } else {
                tokens
            };

            if o.deps != DepsMode::None {
                let target = o
                    .output
                    .clone()
                    .unwrap_or_else(|| replace_ext(input, "o"));
                let mm = matches!(o.deps, DepsMode::MM | DepsMode::MMD);
                let rule = dep_rule(&target, input, &pp.included, mm, &sys_inc);
                if matches!(o.deps, DepsMode::M | DepsMode::MM) {
                    deps_rules.push((input.clone(), rule));
                    continue;
                }
                if matches!(o.deps, DepsMode::MD | DepsMode::MMD) {
                    deps_rules.push((input.clone(), rule));
                }
            }

            if o.emit == Emit::Preprocess {
                let mut text = String::new();
                for t in &tokens {
                    if t.kind == lexer::TokKind::Eof {
                        break;
                    }
                    if t.kind == lexer::TokKind::Str {
                        text.push('"');
                        text.push_str(&String::from_utf8_lossy(&t.bytes));
                        text.push_str("\"\n");
                    } else if t.kind == lexer::TokKind::Num {
                        text.push_str(&t.val.to_string());
                        text.push(' ');
                    } else {
                        text.push_str(&t.text);
                        if !t.at_bol {
                            text.push(' ');
                        } else {
                            text.push('\n');
                        }
                    }
                }
                match &o.output {
                    Some(p) if c_count > 1 => {
                        return Err("-E with -o is only valid for a single input".to_string())
                    }
                    Some(p) => std::fs::write(p, text).map_err(|e| io_text(&e))?,
                    None => print!("{}", text),
                }
                continue;
            }

            let is_x86_32 = matches!(o.abi, Abi::I386 | Abi::Win32);
            if is_x86_32 || o.abi == Abi::Arm7 {
                set_ptr_size(4);
            } else {
                set_ptr_size(8);
            }
            let program = Parser::new(tokens, o.abi, o.std_ver >= 202311)
                .warn_flags(
                    warn_active(&o, "unused-variable"),
                    warn_active(&o, "return-type"),
                    warn_active(&o, "format"),
                    warn_active(&o, "implicit-truncation"),
                )
                .parse_program()?;
            for w in &program.warnings {
                if o.werror {
                    return Err(format!("warning treated as error: {}", w));
                }
                eprintln!("warning: {}", w);
            }
            if !want_pf_float && crate::ast::wants_float_printf(&program) {
                want_pf_float = true;
                if o.verbose {
                    eprintln!("rcc: {} prints floating point values", input);
                }
            }

            if is_x86_32 {
                if o.emit == Emit::Asm {
                    return Err("32-bit x86 target has no text assembly output yet, use -o to emit an executable directly".into());
                }
                let obj = Codegen386::new()
                    .gen_program(&program)
                    .map_err(|e| format!("{}: {}", input, e))?;
                if o.emit == Emit::Object {
                    let dest = o.output.clone().unwrap_or_else(|| replace_ext(input, "o"));
                    if o.abi == Abi::Win32 {
                        link::write_rel_coff32(&obj, &dest)?;
                    } else {
                        link::write_rel_elf_machine(&obj, o.abi, &dest)?;
                    }
                    if o.verbose {
                        eprintln!("rcc: wrote {} (builtin object)", dest);
                    }
                    continue;
                }
                int_objs.push(obj);
                continue;
            }

            if o.abi == Abi::Arm7 {
                if o.emit == Emit::Asm {
                    return Err("armv7 target has no text assembly output yet, use -o to emit an executable directly".into());
                }
                let obj = CodegenArm::new()
                    .gen_program(&program)
                    .map_err(|e| format!("{}: {}", input, e))?;
                if o.emit == Emit::Object {
                    let dest = o.output.clone().unwrap_or_else(|| replace_ext(input, "o"));
                    link::write_rel_elf_machine(&obj, o.abi, &dest)?;
                    if o.verbose {
                        eprintln!("rcc: wrote {} (builtin object)", dest);
                    }
                    continue;
                }
                int_objs.push(obj);
                continue;
            }

            if o.abi == Abi::A64 || o.abi == Abi::DarwinA64 {
                if o.emit == Emit::Asm {
                    return Err("AArch64 target has no text assembly output yet, use -o to emit an executable directly".into());
                }
                let obj = CodegenA64::new()
                    .gen_program(&program)
                    .map_err(|e| format!("{}: {}", input, e))?;
                if o.emit == Emit::Object {
                    let dest = o.output.clone().unwrap_or_else(|| replace_ext(input, "o"));
                    link::write_rel_elf_machine(&obj, o.abi, &dest)?;
                    if o.verbose {
                        eprintln!("rcc: wrote {} (builtin object)", dest);
                    }
                    continue;
                }
                int_objs.push(obj);
                continue;
            }

            let mut cg = Codegen::new(o.abi);
            cg.set_nostdlib(o.nostdlib);
            if o.debug {
                cg.set_debug(input);
            }
            let mut asm = cg.gen_program(&program)?;
            if o.opt > 0 {
                let (opt_asm, removed) = opt::peephole(&asm, o.opt);
                if o.verbose {
                    eprintln!(
                        "rcc: {} -O{} peephole: {} instructions -> {}",
                        input,
                        o.opt,
                        removed,
                        opt_asm.lines().count()
                    );
                }
                asm = opt_asm;
            }

            if o.emit == Emit::Asm {
                let dest = o.output.clone().unwrap_or_else(|| replace_ext(input, "s"));
                let text = asmstyle::convert(&asm, o.abi, &program);
                std::fs::write(&dest, &text).map_err(|e| io_text(&e))?;
                last_asm = Some(dest);
                continue;
            }

            if o.internal && o.emit == Emit::Link {
                let obj =
                    assembler::assemble(&asm).map_err(|e| format!("{}: {}", input, e))?;
                int_objs.push(obj);
                continue;
            }

            // Built-in assembler plus the built-in object writers: -c needs no
            // external assembler on any target that has an object format
            if o.internal
                && o.emit == Emit::Object
                && matches!(o.abi, Abi::SysV | Abi::A64 | Abi::I386 | Abi::Arm7)
            {
                let mut obj =
                    assembler::assemble(&asm).map_err(|e| format!("{}: {}", input, e))?;
                // <stdatomic.h> operations are calls into the runtime, so when an
                // object uses them it carries a local copy of the helpers: an
                // outside linker then has everything it needs.  The helpers are
                // x86-64 machine code, so they are only folded in for that target;
                // on i386/aarch64/armv7 the reference stays undefined and the
                // link reports it instead of mixing in foreign instructions.
                if o.abi == Abi::SysV
                    && obj
                        .fixups
                        .iter()
                        .any(|f| f.sym.starts_with("__rcc_atomic_"))
                {
                    let extra = assembler::assemble(&runtime::atomic_asm_local(o.abi))
                        .map_err(|e| format!("atomics: {}", e))?;
                    link::absorb_text(&mut obj, extra);
                }
                let dest = o
                    .output
                    .clone()
                    .unwrap_or_else(|| replace_ext(input, "o"));
                link::write_rel_elf_machine(&obj, o.abi, &dest)?;
                if o.verbose {
                    eprintln!("rcc: wrote {} (builtin ET_REL)", dest);
                }
                continue;
            }

            // Same path for the Windows target: emit a COFF object ourselves
            if o.internal && o.emit == Emit::Object && o.abi == Abi::Win64 {
                let mut obj =
                    assembler::assemble(&asm).map_err(|e| format!("{}: {}", input, e))?;
                if obj
                    .fixups
                    .iter()
                    .any(|f| f.sym.starts_with("__rcc_atomic_"))
                {
                    let extra = assembler::assemble(&runtime::atomic_asm_local(o.abi))
                        .map_err(|e| format!("atomics: {}", e))?;
                    link::absorb_text(&mut obj, extra);
                }
                let dest = o
                    .output
                    .clone()
                    .unwrap_or_else(|| replace_ext(input, "o"));
                link::write_rel_coff(&obj, &dest)?;
                if o.verbose {
                    eprintln!("rcc: wrote {} (builtin COFF)", dest);
                }
                continue;
            }

            tmp_seq += 1;
            let sfile = tmp.join(format!("rcc-{}-{}.s", pid, tmp_seq));
            std::fs::write(&sfile, &asm).map_err(|e| io_text(&e))?;

            let obj = if o.emit == Emit::Object {
                o.output
                    .clone()
                    .unwrap_or_else(|| replace_ext(input, "o"))
            } else {
                tmp.join(format!("rcc-{}-{}.o", pid, tmp_seq))
                    .to_string_lossy()
                    .to_string()
            };

            let sfile_s = sfile.to_string_lossy().to_string();
            assemble(&sfile_s, &obj, o.abi, o.verbose)?;
            let _ = std::fs::remove_file(&sfile);

            if o.emit != Emit::Object {
                objects.push(obj);
            }
        } else if is_object {
            if o.internal {
                if lower.ends_with(".a") {
                    return Err(format!(
                        "{}: the builtin linker reads single .o objects, not archives",
                        input
                    ));
                }
                if lower.ends_with(".obj") {
                    return Err(format!(
                        "{}: the builtin linker reads ELF objects; link this COFF object with a Microsoft linker",
                        input
                    ));
                }
                if o.emit == Emit::Object {
                    return Err(format!(
                        "{}: -c needs a source file, not an object",
                        input
                    ));
                }
                let (obj, abi) =
                    link::read_rel_elf(input).map_err(|e| format!("{}: {}", input, e))?;
                if abi != o.abi {
                    return Err(format!(
                        "{}: object was built for {}, but the target is {}",
                        input,
                        abi_name(abi),
                        abi_name(o.abi)
                    ));
                }
                int_objs.push(obj);
                continue;
            }
            objects.push(input.clone());
        } else if is_asm {
            if o.internal && o.emit == Emit::Link {
                let src = std::fs::read_to_string(input).map_err(|e| io_text(&e))?;
                let obj = assembler::assemble(&src).map_err(|e| format!("{}: {}", input, e))?;
                int_objs.push(obj);
                continue;
            }
            tmp_seq += 1;
            let obj = tmp
                .join(format!("rcc-{}-{}.o", pid, tmp_seq))
                .to_string_lossy()
                .to_string();
            assemble(input, &obj, o.abi, o.verbose)?;
            objects.push(obj);
        }
    }

    if o.emit != Emit::Link {
        if let Some(a) = last_asm {
            if o.verbose {
                eprintln!("rcc: wrote {}", a);
            }
        }
        return Ok(());
    }

    if !o.internal && objects.is_empty() {
        return Err("nothing to link".to_string());
    }

    if o.deps == DepsMode::M || o.deps == DepsMode::MM {
        for (_, rule) in &deps_rules {
            print!("{}", rule);
        }
        return Ok(());
    }
    if o.deps == DepsMode::MD || o.deps == DepsMode::MMD {
        for (input, rule) in &deps_rules {
            let dfile = replace_ext(input, "d");
            std::fs::write(&dfile, rule).map_err(|e| format!("cannot write '{}': {}", dfile, io_text(&e)))?;
        }
    }

    let default_out = if matches!(o.abi, Abi::Win64 | Abi::Win32) { "a.exe" } else { "a.out" };
    let out = o.output.clone().unwrap_or_else(|| default_out.to_string());

    if o.internal {
        if int_objs.is_empty() {
            return Err("nothing to link (internal linker)".to_string());
        }
        // the type sizes of the runtime have to follow the target even when the
        // inputs are prebuilt objects and no translation unit was parsed
        match o.abi {
            Abi::I386 | Abi::Win32 | Abi::Arm7 => set_ptr_size(4),
            _ => set_ptr_size(8),
        }
        // Default on the Linux SysV target: a dynamically linked executable that
        // imports the C library instead of carrying a copy. -static, -nostdlib and
        // every other ABI keep the self-contained runtime.
        let dynamic = !o.nostdlib && !o.static_link && o.abi == Abi::SysV;
        // Symbols the translation units need from the C library. The runtime is
        // pruned to exactly these, so a program that never touches <string.h>
        // does not carry strcpy.
        let needed = {
            let mut defined: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
            for ob in int_objs.iter() {
                for name in ob.labels.keys() {
                    defined.insert(name.as_str());
                }
            }
            let mut set: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
            for ob in int_objs.iter() {
                for f in ob.fixups.iter() {
                    if !f.sym.starts_with(".L") && !defined.contains(f.sym.as_str()) {
                        set.insert(f.sym.clone());
                    }
                }
            }
            // Not a real symbol: it only tells the runtime whether the floating
            // point half of the formatter has to be compiled in. It is part of
            // the pruned-runtime cache key, so both variants stay apart.
            if want_pf_float {
                set.insert("__rcc_pf_float".to_string());
            }
            set
        };
        let mut all = if o.nostdlib {
            Vec::new()
        } else if dynamic {
            runtime::helpers(o.abi)?
        } else {
            runtime::objects(o.abi, &include_dirs, o.verbose, Some(&needed))?
        };
        all.append(&mut int_objs);
        let m = link::merge(&all)?;
        match o.abi {
            Abi::SysV => {
                if dynamic {
                    link::write_elf_dynamic(&m, "main", &out)?
                } else {
                    link::write_elf(&m, "_start", &out)?
                }
            }
            Abi::Win64 => link::write_pe(&m, "mainCRTStartup", &out)?,
            Abi::A64 => link::write_elf_machine(&m, "_start", &out, 0xB7)?,
            Abi::Darwin => crate::macho::write_macho(&m, "_start", &out, false)?,
            Abi::DarwinA64 => crate::macho::write_macho(&m, "_start", &out, true)?,
            Abi::I386 => link::write_elf32(&m, "_start", &out)?,
            Abi::Arm7 => link::write_elf_arm32(&m, "_start", &out)?,
            Abi::Win32 => link::write_pe32(&m, "mainCRTStartup", &out)?,
        }
        if o.verbose {
            eprintln!("rcc: linked (builtin) -> {}", out);
        }
        return Ok(());
    }

    let linker = std::env::var("RCC_CC").unwrap_or_else(|_| host_cc_for(o.abi).to_string());
    let mut cmd = if o.nostdlib && o.abi == Abi::SysV {
        let mut c = Command::new("ld");
        c.arg("-o").arg(&out);
        c
    } else {
        let mut c = Command::new(&linker);
        if o.abi == Abi::Win64 && !cfg!(windows) {
            c.arg("--target=x86_64-pc-windows-gnu");
        }
        c.arg("-o").arg(&out);
        c
    };
    for ob in &objects {
        cmd.arg(ob);
    }
    for a in &o.link_args {
        cmd.arg(a);
    }
    if o.nostdlib && o.abi == Abi::SysV {
        // Bare metal: default entry _start, unless the user specifies one
        if !o.link_args.iter().any(|a| a.as_str() == "-e" || a.starts_with("-e")) {
            cmd.arg("-e").arg("_start");
        }
    }
    run_cmd(cmd, o.verbose)?;

    for ob in &objects {
        if ob.contains(&format!("rcc-{}-", pid)) {
            let _ = std::fs::remove_file(ob);
        }
    }

    if o.verbose {
        eprintln!("rcc: linked -> {}", out);
    }
    Ok(())
}
