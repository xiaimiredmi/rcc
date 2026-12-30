// Runtime object cache and dead-code pruning for the built-in C library.
//
// Compiling the built-in <rcc-runtime> C source is the most expensive part of a
// static link: preprocess, parse, codegen and assemble roughly four thousand
// lines of C on every invocation. The result only depends on the target ABI,
// the compiler version and the set of symbols the program actually needs, so it
// is cached on disk between runs. Pruning first keeps the cached object small
// and keeps every produced executable small too: a program that only calls
// printf no longer carries the whole C library.

use crate::assembler::{
    FixKind, Fixup, Object, SEC_BSS, SEC_DATA, SEC_RODATA, SEC_TBSS, SEC_TDATA, SEC_TEXT,
};
use crate::ast::{InitItem, Node, NodeKind, Program, Stmt};
use crate::types::Abi;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::PathBuf;

/// 64-bit FNV-1a, used only to name cache entries and to notice source edits.
pub fn hash64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn abi_tag(abi: Abi) -> &'static str {
    match abi {
        Abi::SysV => "sysv",
        Abi::Win64 => "win64",
        Abi::Win32 => "win32",
        Abi::I386 => "i386",
        Abi::A64 => "a64",
        Abi::Darwin => "darwin",
        Abi::DarwinA64 => "darwin-a64",
        Abi::Arm7 => "arm7",
    }
}

/// Where cached runtime objects live. `RCC_CACHE_DIR` overrides the location and
/// `RCC_NO_CACHE=1` turns the cache off entirely; any failure to write is
/// ignored, since the cache only ever saves time.
fn cache_dir() -> Option<PathBuf> {
    if std::env::var_os("RCC_NO_CACHE").is_some() {
        return None;
    }
    if let Some(d) = std::env::var_os("RCC_CACHE_DIR") {
        return Some(PathBuf::from(d));
    }
    #[cfg(windows)]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            return Some(PathBuf::from(local).join("rcc").join("cache"));
        }
        std::env::var_os("TEMP").map(|t| PathBuf::from(t).join("rcc-cache"))
    }
    #[cfg(not(windows))]
    {
        if let Some(x) = std::env::var_os("XDG_CACHE_HOME") {
            return Some(PathBuf::from(x).join("rcc"));
        }
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache").join("rcc"))
    }
}

fn cache_path(abi: Abi, src_hash: u64, needed: &BTreeSet<String>) -> Option<PathBuf> {
    let dir = cache_dir()?;
    // The symbol set is part of the key: the cached object holds exactly the
    // functions the previous program needed, so a different program needs a
    // different object.
    let mut key = String::with_capacity(64);
    key.push_str(abi_tag(abi));
    key.push('-');
    key.push_str(&format!("{:016x}", src_hash));
    for n in needed {
        key.push('\x1f');
        key.push_str(n);
    }
    let name = format!("rt-{:016x}.obj", hash64(key.as_bytes()));
    Some(dir.join(name))
}

fn put_u32(w: &mut Vec<u8>, v: u32) {
    w.extend_from_slice(&v.to_le_bytes());
}
fn put_u64(w: &mut Vec<u8>, v: u64) {
    w.extend_from_slice(&v.to_le_bytes());
}
fn put_bytes(w: &mut Vec<u8>, b: &[u8]) {
    put_u64(w, b.len() as u64);
    w.extend_from_slice(b);
}
fn put_str(w: &mut Vec<u8>, s: &str) {
    put_bytes(w, s.as_bytes());
}

struct Reader<'a> {
    d: &'a [u8],
    p: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if self.p + n > self.d.len() {
            return None;
        }
        let s = &self.d[self.p..self.p + n];
        self.p += n;
        Some(s)
    }
    fn u32(&mut self) -> Option<u32> {
        let b = self.take(4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn u64(&mut self) -> Option<u64> {
        let b = self.take(8)?;
        Some(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }
    fn bytes(&mut self) -> Option<Vec<u8>> {
        let n = self.u64()? as usize;
        Some(self.take(n)?.to_vec())
    }
    fn string(&mut self) -> Option<String> {
        String::from_utf8(self.bytes()?).ok()
    }
}

const MAGIC: &[u8] = b"RCCRTOBJ1";

fn kind_code(k: FixKind) -> u8 {
    match k {
        FixKind::Abs64 => 0,
        FixKind::Abs32 => 1,
        FixKind::Pc32 => 2,
        FixKind::Plt32 => 3,
        FixKind::A64Call26 => 4,
        FixKind::A64AdrpHi21 => 5,
        FixKind::A64AddLo12 => 6,
        FixKind::ArmCall24 => 7,
        FixKind::ArmAddr16 => 8,
        FixKind::TpOff32 => 9,
    }
}

fn kind_from(code: u8) -> Option<FixKind> {
    Some(match code {
        0 => FixKind::Abs64,
        1 => FixKind::Abs32,
        2 => FixKind::Pc32,
        3 => FixKind::Plt32,
        4 => FixKind::A64Call26,
        5 => FixKind::A64AdrpHi21,
        6 => FixKind::A64AddLo12,
        7 => FixKind::ArmCall24,
        8 => FixKind::ArmAddr16,
        9 => FixKind::TpOff32,
        _ => return None,
    })
}

pub fn load(abi: Abi, src_hash: u64, needed: &BTreeSet<String>) -> Option<Object> {
    let path = cache_path(abi, src_hash, needed)?;
    let d = std::fs::read(path).ok()?;
    if d.len() < MAGIC.len() || &d[..MAGIC.len()] != MAGIC {
        return None;
    }
    let mut r = Reader {
        d: &d,
        p: MAGIC.len(),
    };
    let mut o = Object::default();
    o.text = r.bytes()?;
    o.rodata = r.bytes()?;
    o.data = r.bytes()?;
    o.bss = r.bytes()?;
    o.tdata = r.bytes()?;
    o.tbss = r.bytes()?;
    o.tdata_align = r.u64()?;
    o.tbss_align = r.u64()?;
    let nl = r.u64()? as usize;
    for _ in 0..nl {
        let name = r.string()?;
        let sec = r.take(1)?[0];
        let off = r.u64()?;
        o.labels.insert(name, (sec, off));
    }
    let ng = r.u64()? as usize;
    for _ in 0..ng {
        o.globals.insert(r.string()?);
    }
    let nf = r.u64()? as usize;
    for _ in 0..nf {
        let sec = r.take(1)?[0];
        let off = r.u64()?;
        let sym = r.string()?;
        let kind = kind_from(r.take(1)?[0])?;
        let addend = r.u64()? as i64;
        o.fixups.push(Fixup {
            sec,
            off,
            sym,
            kind,
            addend,
        });
    }
    let has_file = r.take(1)?[0] != 0;
    if has_file {
        o.file_name = Some(r.string()?);
    }
    let nli = r.u64()? as usize;
    for _ in 0..nli {
        let off = r.u64()?;
        let line = r.u64()?;
        o.line_info.push((off, line));
    }
    Some(o)
}

pub fn store(abi: Abi, src_hash: u64, needed: &BTreeSet<String>, o: &Object) {
    let path = match cache_path(abi, src_hash, needed) {
        Some(p) => p,
        None => return,
    };
    let mut w: Vec<u8> = Vec::with_capacity(o.text.len() + 4096);
    w.extend_from_slice(MAGIC);
    put_bytes(&mut w, &o.text);
    put_bytes(&mut w, &o.rodata);
    put_bytes(&mut w, &o.data);
    put_bytes(&mut w, &o.bss);
    put_bytes(&mut w, &o.tdata);
    put_bytes(&mut w, &o.tbss);
    put_u64(&mut w, o.tdata_align);
    put_u64(&mut w, o.tbss_align);
    put_u64(&mut w, o.labels.len() as u64);
    for (name, (sec, off)) in o.labels.iter() {
        put_str(&mut w, name);
        w.push(*sec);
        put_u64(&mut w, *off);
    }
    put_u64(&mut w, o.globals.len() as u64);
    for g in o.globals.iter() {
        put_str(&mut w, g);
    }
    put_u64(&mut w, o.fixups.len() as u64);
    for f in o.fixups.iter() {
        w.push(f.sec);
        put_u64(&mut w, f.off);
        put_str(&mut w, &f.sym);
        w.push(kind_code(f.kind));
        put_u64(&mut w, f.addend as u64);
    }
    match &o.file_name {
        Some(f) => {
            w.push(1);
            put_str(&mut w, f);
        }
        None => w.push(0),
    }
    put_u64(&mut w, o.line_info.len() as u64);
    for (off, line) in o.line_info.iter() {
        put_u64(&mut w, *off);
        put_u64(&mut w, *line);
    }
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // Write to a temporary name first so two compilers running at once cannot
    // read a half-written object.
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    let ok = std::fs::File::create(&tmp)
        .and_then(|mut f| f.write_all(&w))
        .is_ok();
    if ok {
        let _ = std::fs::rename(&tmp, &path);
    } else {
        let _ = std::fs::remove_file(&tmp);
    }
}

// ---------------------------------------------------------------------------
// Reachability over the parsed runtime program
// ---------------------------------------------------------------------------

fn node_names(n: &Node, out: &mut Vec<String>) {
    match &n.kind {
        NodeKind::Global(name) | NodeKind::FuncAddr(name) => out.push(name.clone()),
        NodeKind::Call { name, args, .. } => {
            out.push(name.clone());
            for a in args {
                node_names(a, out);
            }
        }
        NodeKind::CallInd { callee, args, .. } => {
            node_names(callee, out);
            for a in args {
                node_names(a, out);
            }
        }
        NodeKind::Assign { lhs, rhs } => {
            node_names(lhs, out);
            node_names(rhs, out);
        }
        NodeKind::Bin { lhs, rhs, .. } => {
            node_names(lhs, out);
            node_names(rhs, out);
        }
        NodeKind::Un { e, .. }
        | NodeKind::Cast(e)
        | NodeKind::Member { base: e, .. }
        | NodeKind::Deref(e)
        | NodeKind::Addr(e)
        | NodeKind::IncDec { e, .. } => node_names(e, out),
        NodeKind::Cond { c, a, b } => {
            node_names(c, out);
            node_names(a, out);
            node_names(b, out);
        }
        NodeKind::Comma(a, b) | NodeKind::LogAnd(a, b) | NodeKind::LogOr(a, b) => {
            node_names(a, out);
            node_names(b, out);
        }
        NodeKind::StmtExpr { body, result } => {
            for s in body {
                stmt_names(s, out);
            }
            if let Some(r) = result {
                node_names(r, out);
            }
        }
        NodeKind::Num(_) | NodeKind::Float(_) | NodeKind::Str(_) | NodeKind::Local(_) => {}
        NodeKind::Unreachable => {}
    }
}

fn stmt_names(s: &Stmt, out: &mut Vec<String>) {
    match s {
        Stmt::Expr(n) => node_names(n, out),
        Stmt::Asm(a) => {
            for o in a.outputs.iter().chain(a.inputs.iter()) {
                if let Some(e) = &o.expr {
                    node_names(e, out);
                }
            }
        }
        Stmt::Return(n) => {
            if let Some(n) = n {
                node_names(n, out);
            }
        }
        Stmt::If { c, t, e } => {
            node_names(c, out);
            stmt_names(t, out);
            if let Some(e) = e {
                stmt_names(e, out);
            }
        }
        Stmt::While { c, body } => {
            node_names(c, out);
            stmt_names(body, out);
        }
        Stmt::DoWhile { body, c } => {
            stmt_names(body, out);
            node_names(c, out);
        }
        Stmt::For {
            init,
            cond,
            inc,
            body,
        } => {
            if let Some(i) = init {
                stmt_names(i, out);
            }
            if let Some(c) = cond {
                node_names(c, out);
            }
            if let Some(i) = inc {
                node_names(i, out);
            }
            stmt_names(body, out);
        }
        Stmt::Block(v) => {
            for s in v {
                stmt_names(s, out);
            }
        }
        Stmt::Switch { c, body, .. } => {
            node_names(c, out);
            stmt_names(body, out);
        }
        Stmt::Break
        | Stmt::Continue
        | Stmt::Case(_)
        | Stmt::Label(_)
        | Stmt::Goto(_)
        | Stmt::Null => {}
    }
}

/// Drop every top-level function and variable of `prog` that cannot be reached
/// from `needed`. `needed` holds the names the user objects and the crt refer to;
/// those are exactly the runtime symbols the link can end up calling.
///
/// Code generation adds calls that never appear in the parsed source: a divide
/// emits a call to `__rcc_divzero`, a struct copy may emit `memcpy`, and the
/// `__rcc_*` helpers are all emitted by the compiler itself. Those names are
/// therefore always kept, whatever the reachability walk says.
pub fn prune(prog: &mut Program, needed: &BTreeSet<String>) {
    // Names the backends emit themselves, so no AST reference exists for them.
    const ALWAYS: [&str; 4] = ["__rcc_divzero", "__rcc_udiv128", "__rcc_sdiv128", "__rcc_vla"];
    let mut deps: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for f in prog.funcs.iter() {
        let mut names = Vec::new();
        stmt_names(&f.body, &mut names);
        deps.insert(f.name.clone(), names);
    }
    for g in prog.globals.iter() {
        if let Some(init) = &g.init {
            let mut names = Vec::new();
            for (_, item) in init.items.iter() {
                if let InitItem::Sym(s) = item {
                    names.push(s.clone());
                }
            }
            deps.insert(g.name.clone(), names);
        }
    }
    let mut keep: BTreeSet<String> = BTreeSet::new();
    let mut work: Vec<String> = needed.iter().cloned().collect();
    for n in ALWAYS {
        work.push(n.to_string());
    }
    while let Some(n) = work.pop() {
        if !keep.insert(n.clone()) {
            continue;
        }
        if let Some(d) = deps.get(&n) {
            for x in d {
                if !keep.contains(x) {
                    work.push(x.clone());
                }
            }
        }
    }
    prog.funcs.retain(|f| keep.contains(&f.name));
    prog.globals.retain(|g| keep.contains(&g.name));
}

/// Section constants are re-exported so callers do not need the assembler crate.
pub const SECTIONS: [u8; 6] = [SEC_TEXT, SEC_RODATA, SEC_DATA, SEC_BSS, SEC_TDATA, SEC_TBSS];
