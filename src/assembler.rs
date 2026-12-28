// Built-in assembler: translate the AT&T-syntax assembly rcc emits into x86-64 machine code.
// Only covers the instruction subset codegen.rs actually emits (plus a few instructions convenient for writing the runtime library).
// Instruction length is independent of symbol values (jumps uniformly use rel32), so addresses can be determined in a single pass.

use std::collections::{BTreeMap, BTreeSet};

pub const SEC_TEXT: u8 = 0;
pub const SEC_RODATA: u8 = 1;
pub const SEC_DATA: u8 = 2;
pub const SEC_BSS: u8 = 3;
/// Thread-local initialised data: copied into each thread's TLS block.
pub const SEC_TDATA: u8 = 4;
/// Thread-local zero-initialised data: zeroed in each thread's TLS block.
pub const SEC_TBSS: u8 = 5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FixKind {
    Abs64,
    /// 32-bit absolute address (i386's mov $imm32 / .long)
    Abs32,
    Pc32,
    /// Call an external function: written as R_X86_64_PLT32 in the object file so PIE linking does not fail.
    Plt32,
    /// AArch64: bl
    A64Call26,
    /// AArch64: the page offset of adrp
    A64AdrpHi21,
    /// AArch64: the low 12 bits of add
    A64AddLo12,
    /// ARMv7: the 24-bit relative offset of bl/blx
    ArmCall24,
    /// 32-bit ARM: movw + movt to load a symbol address (low 16 bits in the first word, high 16 bits in the second word).
    ArmAddr16,
    /// x86-64 thread-local offset: the value stored is `symbol_offset - tls_block_size`,
    /// the displacement a `%fs:` access needs under the local-exec model.
    TpOff32,
}

#[derive(Clone, Debug)]
pub struct Fixup {
    pub sec: u8,
    pub off: u64,
    pub sym: String,
    pub kind: FixKind,
    pub addend: i64,
}

#[derive(Debug, Default, Clone)]
pub struct Object {
    pub text: Vec<u8>,
    pub rodata: Vec<u8>,
    pub data: Vec<u8>,
    pub bss: Vec<u8>,
    pub tdata: Vec<u8>,
    pub tbss: Vec<u8>,
    /// Largest alignment requested inside each TLS section, so the linker can
    /// place the whole section without breaking object alignment.
    pub tdata_align: u64,
    pub tbss_align: u64,
    pub labels: BTreeMap<String, (u8, u64)>,
    pub globals: BTreeSet<String>,
    pub fixups: Vec<Fixup>,
    /// Source file name carried by a `.file "..."` directive (from `-g`).
    pub file_name: Option<String>,
    /// (offset into .text, source line) pairs carried by `.loc <line>`.
    pub line_info: Vec<(u64, u64)>,
}

impl Object {
    fn sec(&self, s: u8) -> &Vec<u8> {
        match s {
            SEC_TEXT => &self.text,
            SEC_RODATA => &self.rodata,
            SEC_DATA => &self.data,
            SEC_TDATA => &self.tdata,
            SEC_TBSS => &self.tbss,
            _ => &self.bss,
        }
    }
    fn sec_mut(&mut self, s: u8) -> &mut Vec<u8> {
        match s {
            SEC_TEXT => &mut self.text,
            SEC_RODATA => &mut self.rodata,
            SEC_DATA => &mut self.data,
            SEC_TDATA => &mut self.tdata,
            SEC_TBSS => &mut self.tbss,
            _ => &mut self.bss,
        }
    }
    pub fn sec_len(&self, s: u8) -> u64 {
        self.sec(s).len() as u64
    }
}

#[derive(Clone, Debug)]
struct Mem {
    disp: i64,
    base: Option<u8>,
    index: Option<u8>,
    scale: u8,
    rip: bool,
    sym: Option<String>,
    /// The `%fs:` segment override, used for thread-local accesses.
    fs: bool,
}

#[derive(Clone, Debug)]
enum Op {
    Reg(u8, u8),
    Imm(i64),
    Mem(Mem),
    Label(String),
    /// x87 stack slot: %st, %st(0) .. %st(7)
    St(u8),
}

struct FixInfo {
    pos: usize,
    sym: String,
    kind: FixKind,
    addend: i64,
}

struct St {
    obj: Object,
    cur: u8,
    line: usize,
    uid: usize,
}

impl St {
    /// Local labels (starting with .L) collide across object files and must get a unique prefix.
    fn mangle(&self, name: &str) -> String {
        if name.starts_with(".L") {
            format!(".__rcc{}_{}", self.uid, name)
        } else {
            name.to_string()
        }
    }
}

pub fn assemble(src: &str) -> Result<Object, String> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(1);
    let uid = NEXT.fetch_add(1, Ordering::Relaxed);
    let mut st = St {
        obj: Object::default(),
        cur: SEC_TEXT,
        line: 0,
        uid,
    };
    for (i, raw) in src.lines().enumerate() {
        st.line = i + 1;
        let mut s = strip_comment(raw);
        while let Some((name, rest)) = split_label(s) {
            st.define_label(name);
            s = rest;
        }
        let s = s.trim();
        if s.is_empty() {
            continue;
        }
        if s.starts_with('.') {
            st.directive(s)?;
        } else {
            st.insn(s)?;
        }
    }
    Ok(st.obj)
}

fn strip_comment(s: &str) -> &str {
    match s.find('#') {
        Some(i) => &s[..i],
        None => s,
    }
}

fn split_label(s: &str) -> Option<(&str, &str)> {
    let p = s.find(':')?;
    let name = s[..p].trim();
    if name.is_empty() || name.split_whitespace().count() != 1 {
        return None;
    }
    if name.starts_with('"') || name.contains('"') {
        return None;
    }
    Some((name, &s[p + 1..]))
}

fn parse_int(s: &str) -> Option<i64> {
    let t = s.trim();
    let (neg, t) = if let Some(r) = t.strip_prefix('-') {
        (true, r.trim())
    } else if let Some(r) = t.strip_prefix('+') {
        (false, r.trim())
    } else {
        (false, t)
    };
    // The magnitude is parsed as u64 so that -2^63 and the high half of the
    // unsigned range survive; the sign is applied with wrapping arithmetic
    let mag = if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        u64::from_str_radix(h, 16).ok()?
    } else if let Some(b) = t.strip_prefix("0b").or_else(|| t.strip_prefix("0B")) {
        u64::from_str_radix(b, 2).ok()?
    } else {
        t.parse::<u64>().ok()?
    };
    Some(if neg {
        (0u64.wrapping_sub(mag)) as i64
    } else {
        mag as i64
    })
}

fn reg_of(name: &str) -> Option<(u8, u8)> {
    let n = name.trim().trim_start_matches('%').to_ascii_lowercase();
    const R64: [&str; 16] = [
        "rax", "rcx", "rdx", "rbx", "rsp", "rbp", "rsi", "rdi", "r8", "r9", "r10", "r11", "r12",
        "r13", "r14", "r15",
    ];
    const R32: [&str; 16] = [
        "eax", "ecx", "edx", "ebx", "esp", "ebp", "esi", "edi", "r8d", "r9d", "r10d", "r11d",
        "r12d", "r13d", "r14d", "r15d",
    ];
    const R16: [&str; 16] = [
        "ax", "cx", "dx", "bx", "sp", "bp", "si", "di", "r8w", "r9w", "r10w", "r11w", "r12w",
        "r13w", "r14w", "r15w",
    ];
    if let Some(rest) = n.strip_prefix("xmm") {
        if let Ok(k) = rest.parse::<u8>() {
            if k < 16 {
                return Some((k, 16));
            }
        }
    }
    const R8: [&str; 16] = [
        "al", "cl", "dl", "bl", "spl", "bpl", "sil", "dil", "r8b", "r9b", "r10b", "r11b", "r12b",
        "r13b", "r14b", "r15b",
    ];
    for (i, v) in R64.iter().enumerate() {
        if *v == n {
            return Some((i as u8, 8));
        }
    }
    for (i, v) in R32.iter().enumerate() {
        if *v == n {
            return Some((i as u8, 4));
        }
    }
    for (i, v) in R16.iter().enumerate() {
        if *v == n {
            return Some((i as u8, 2));
        }
    }
    for (i, v) in R8.iter().enumerate() {
        if *v == n {
            return Some((i as u8, 1));
        }
    }
    None
}

fn parse_op(s: &str, line: usize) -> Result<Op, String> {
    let mut t = s.trim();
    // AT&T indirect addressing form: call *%rax / call *foo(%rip)
    if let Some(rest) = t.strip_prefix('*') {
        t = rest.trim();
    }
    if t.is_empty() {
        return Err(format!("line {}: empty operand", line));
    }
    if let Some(rest) = t.strip_prefix('$') {
        return match parse_int(rest) {
            Some(v) => Ok(Op::Imm(v)),
            None => Err(format!("line {}: bad immediate '{}'", line, t)),
        };
    }
    // Thread-local access carries the %fs segment override: %fs:0 holds the
    // thread pointer, and %fs:sym@tpoff reaches one TLS variable.
    let mut fs = false;
    if let Some(rest) = t.strip_prefix("%fs:") {
        fs = true;
        t = rest.trim();
        if !t.contains('(') {
            let disp = parse_int(t);
            let sym = if disp.is_none() { Some(t.to_string()) } else { None };
            if disp.is_none() && sym.is_none() {
                return Err(format!("line {}: bad %fs operand '{}'", line, s));
            }
            return Ok(Op::Mem(Mem {
                disp: disp.unwrap_or(0),
                base: None,
                index: None,
                scale: 1,
                rip: false,
                sym,
                fs,
            }));
        }
    }
    // x87 stack reference: %st or %st(n)
    if let Some(rest) = t.strip_prefix("%st") {
        let rest = rest.trim();
        if rest.is_empty() {
            return Ok(Op::St(0));
        }
        if let Some(num) = rest.strip_prefix('(').and_then(|r| r.strip_suffix(')')) {
            if let Ok(k) = num.trim().parse::<u8>() {
                if k < 8 {
                    return Ok(Op::St(k));
                }
            }
        }
        return Err(format!("line {}: bad x87 register '{}'", line, t));
    }
    if t.starts_with('%') && !t.contains('(') {
        let (n, sz) =
            reg_of(t).ok_or_else(|| format!("line {}: unknown register '{}'", line, t))?;
        return Ok(Op::Reg(n, sz));
    }

    if let Some(p) = t.find('(') {
        let pre = t[..p].trim();
        let inner = t[p + 1..]
            .trim_end()
            .strip_suffix(')')
            .ok_or_else(|| format!("line {}: missing ')' in '{}'", line, t))?;
        let mut mem = Mem {
            disp: 0,
            base: None,
            index: None,
            scale: 1,
            rip: false,
            sym: None,
            fs,
        };
        if !pre.is_empty() {
            match parse_int(pre) {
                Some(v) => mem.disp = v,
                None => mem.sym = Some(pre.to_string()),
            }
        }
        let parts: Vec<&str> = inner.split(',').map(|x| x.trim()).collect();
        if !parts.is_empty() && !parts[0].is_empty() {
            if parts[0].eq_ignore_ascii_case("%rip") {
                mem.rip = true;
                if mem.sym.is_none() {
                    return Err(format!("line {}: rip-relative needs a symbol", line));
                }
            } else {
                let (n, _) = reg_of(parts[0])
                    .ok_or_else(|| format!("line {}: bad base register '{}'", line, parts[0]))?;
                mem.base = Some(n);
            }
        }
        if parts.len() >= 2 && !parts[1].is_empty() {
            let (n, _) = reg_of(parts[1])
                .ok_or_else(|| format!("line {}: bad index register '{}'", line, parts[1]))?;
            mem.index = Some(n);
            if parts.len() >= 3 && !parts[2].is_empty() {
                mem.scale = parts[2]
                    .parse::<u8>()
                    .map_err(|_| format!("line {}: bad scale '{}'", line, parts[2]))?;
            }
        }
        return Ok(Op::Mem(mem));
    }
    Ok(Op::Label(t.to_string()))
}

fn split_ops(rest: &str, line: usize) -> Result<Vec<Op>, String> {
    if rest.trim().is_empty() {
        return Ok(Vec::new());
    }
    let mut v = Vec::new();
    for part in rest.split(',') {
        v.push(parse_op(part, line)?);
    }
    Ok(v)
}

fn rex(w: bool, r: u8, x: u8, b: u8) -> Option<u8> {
    let v = 0x40u8
        | ((w as u8) << 3)
        | (((r >> 3) & 1) << 2)
        | (((x >> 3) & 1) << 1)
        | ((b >> 3) & 1);
    if v == 0x40 {
        None
    } else {
        Some(v)
    }
}

/// rip-relative addressing is relative to the "next instruction"; if an immediate follows the disp,
/// it must be counted into the tail length during relocation, otherwise the result is off by `tail` bytes.
fn fix_tail(f: &mut FixInfo, insn_len: usize) {
    if matches!(f.kind, FixKind::Pc32 | FixKind::Plt32) {
        let tail = insn_len as i64 - (f.pos as i64 + 4);
        if tail > 0 {
            f.addend -= tail;
        }
    }
}

fn build_rm(
    reg_field: u8,
    rm: &Op,
    line: usize,
) -> Result<(u8, u8, Vec<u8>, Option<FixInfo>), String> {
    let mut buf = Vec::new();
    match rm {
        Op::Reg(n, _) => {
            buf.push(0xC0 | ((reg_field & 7) << 3) | (n & 7));
            Ok((n & 0x8, 0, buf, None))
        }
        Op::Mem(m) => {
            if m.rip {
                buf.push(((reg_field & 7) << 3) | 0x05);
                let pos = buf.len();
                buf.extend_from_slice(&[0, 0, 0, 0]);
                return Ok((
                    0,
                    0,
                    buf,
                    Some(FixInfo {
                        pos,
                        sym: m.sym.clone().unwrap(),
                        kind: FixKind::Pc32,
                        addend: m.disp,
                    }),
                ));
            }
            let mut rex_b = 0u8;
            let mut rex_x = 0u8;
            let needs_sib = match m.base {
                None => true,
                Some(b) => (b & 7) == 4 || m.index.is_some(),
            };
            let (modbits, disp) = if m.sym.is_some() {
                // A symbol displacement always takes a full 32-bit field.
                (2u8, m.disp)
            } else {
                match m.base {
                    None => (0u8, m.disp),
                    Some(b) => {
                        if m.disp == 0 && (b & 7) != 5 {
                            (0u8, 0i64)
                        } else if m.disp >= -128 && m.disp <= 127 {
                            (1u8, m.disp)
                        } else {
                            (2u8, m.disp)
                        }
                    }
                }
            };
            let rm_bits = if needs_sib { 4u8 } else { m.base.unwrap() & 7 };
            buf.push((modbits << 6) | ((reg_field & 7) << 3) | rm_bits);
            if needs_sib {
                let idx = m.index.unwrap_or(4);
                let base_bits = match m.base {
                    None => 5u8,
                    Some(b) => {
                        rex_b = b & 8;
                        b & 7
                    }
                };
                if let Some(ix) = m.index {
                    rex_x = ix & 8;
                }
                let log_scale = match m.scale {
                    1 => 0u8,
                    2 => 1,
                    4 => 2,
                    8 => 3,
                    _ => return Err(format!("line {}: bad scale {}", line, m.scale)),
                };
                buf.push((log_scale << 6) | ((idx & 7) << 3) | base_bits);
                rex_b |= if m.base.is_none() { 0 } else { 0 };
            } else if let Some(b) = m.base {
                rex_b = b & 8;
            }
            let fix_pos = buf.len();
            match modbits {
                1 => buf.push(disp as u8),
                2 => buf.extend_from_slice(&(disp as i32).to_le_bytes()),
                _ => {
                    if m.base.is_none() {
                        buf.extend_from_slice(&(disp as i32).to_le_bytes());
                    }
                }
            }
            let fix = match &m.sym {
                Some(s) => {
                    let (name, kind) = match s.strip_suffix("@tpoff") {
                        Some(n) => (n.to_string(), FixKind::TpOff32),
                        None => (s.clone(), FixKind::Abs32),
                    };
                    Some(FixInfo {
                        pos: fix_pos,
                        sym: name,
                        kind,
                        addend: m.disp,
                    })
                }
                None => None,
            };
            Ok((rex_b, rex_x, buf, fix))
        }
        _ => Err(format!("line {}: operand cannot be encoded here", line)),
    }
}

fn is_i8(v: i64) -> bool {
    v >= -128 && v <= 127
}

/// Split a mnemonic into (base name, explicit width). Only base + b/w/l/q
/// counts as a suffix, otherwise "sub" would be misread as the 8-bit "subb".
fn split_mn(mn: &str) -> (&str, Option<u8>) {
    const BASES: [&str; 26] = [
        "mov", "lea", "add", "adc", "sub", "sbb", "cmp", "test", "and", "or", "xor", "imul", "mul", "div",
        "idiv", "neg", "not", "inc", "dec", "shl", "sal", "shr", "sar", "push",
        "bsf", "bsr",
    ];
    for b in BASES.iter() {
        if mn == *b {
            return (mn, None);
        }
        if let Some(tail) = mn.strip_prefix(b) {
            let w = match tail {
                "b" => 1u8,
                "w" => 2,
                "l" => 4,
                "q" => 8,
                _ => 0,
            };
            if w != 0 {
                return (&mn[..b.len()], Some(w));
            }
        }
    }
    let w = match mn {
        "callq" => Some(8u8),
        "jmpq" => Some(8),
        "retq" => Some(8),
        "popq" => Some(8),
        "pushq" => Some(8),
        _ => None,
    };
    match w {
        Some(x) => (&mn[..mn.len() - 1], Some(x)),
        None => (mn, None),
    }
}

impl St {
    fn define_label(&mut self, name: &str) {
        let off = self.obj.sec_len(self.cur);
        let n = self.mangle(name);
        self.obj.labels.insert(n, (self.cur, off));
    }

    fn push_bytes(&mut self, buf: &[u8], fix: Option<FixInfo>) {
        let sec = self.cur;
        let base = self.obj.sec_len(sec);
        let v = self.obj.sec_mut(sec);
        v.extend_from_slice(buf);
        if let Some(f) = fix {
            self.obj.fixups.push(Fixup {
                sec,
                off: base + f.pos as u64,
                sym: self.mangle(&f.sym),
                kind: f.kind,
                addend: f.addend,
            });
        }
    }

    fn directive(&mut self, s: &str) -> Result<(), String> {
        let mut it = s.splitn(2, char::is_whitespace);
        let d = it.next().unwrap();
        let arg = it.next().unwrap_or("").trim();
        match d {
            ".text" => self.cur = SEC_TEXT,
            ".data" => self.cur = SEC_DATA,
            ".bss" => self.cur = SEC_BSS,
            ".tdata" => self.cur = SEC_TDATA,
            ".tbss" => self.cur = SEC_TBSS,
            ".section" | ".pushsection" => {
                if arg.contains("note") {
                    // ignore
                } else if arg.contains("tdata") {
                    self.cur = SEC_TDATA;
                } else if arg.contains("tbss") {
                    self.cur = SEC_TBSS;
                } else if arg.contains("rodata") {
                    self.cur = SEC_RODATA;
                } else if arg.contains("bss") {
                    self.cur = SEC_BSS;
                } else if arg.contains("data") {
                    self.cur = SEC_DATA;
                } else if arg.contains("text") {
                    self.cur = SEC_TEXT;
                }
            }
            ".globl" | ".global" => {
                self.obj.globals.insert(arg.to_string());
            }
            ".file" => {
                let name = arg
                    .trim_matches('"')
                    .trim();
                if !name.is_empty() {
                    self.obj.file_name = Some(name.to_string());
                }
            }
            ".loc" => {
                let n = parse_int(arg)
                    .ok_or_else(|| format!("line {}: bad .loc '{}'", self.line, arg))?;
                if n > 0 {
                    self.obj
                        .line_info
                        .push((self.obj.sec_len(self.cur), n as u64));
                }
            }
            ".type" | ".size" | ".ident" | ".local" | ".weak" | ".hidden" | ".popsection" => {}
            ".balign" | ".align" | ".p2align" => {
                let n = arg
                    .split(',')
                    .next()
                    .and_then(parse_int)
                    .ok_or_else(|| format!("line {}: bad alignment '{}'", self.line, arg))?
                    .max(1) as u64;
                let len = self.obj.sec_len(self.cur);
                let pad = ((n - (len % n)) % n) as usize;
                let sec = self.cur;
                let v = self.obj.sec_mut(sec);
                for _ in 0..pad {
                    v.push(0);
                }
                match sec {
                    SEC_TDATA => self.obj.tdata_align = self.obj.tdata_align.max(n),
                    SEC_TBSS => self.obj.tbss_align = self.obj.tbss_align.max(n),
                    _ => {}
                }
            }
            ".zero" | ".space" | ".skip" => {
                let n = parse_int(arg)
                    .ok_or_else(|| format!("line {}: bad .zero '{}'", self.line, arg))?
                    .max(0) as usize;
                let sec = self.cur;
                let v = self.obj.sec_mut(sec);
                v.resize(v.len() + n, 0);
            }
            ".byte" => {
                let mut vals = Vec::new();
                for p in arg.split(',') {
                    let p = p.trim();
                    if p.is_empty() {
                        continue;
                    }
                    let v = parse_int(p)
                        .ok_or_else(|| format!("line {}: bad .byte '{}'", self.line, p))?;
                    vals.push(v as u8);
                }
                let sec = self.cur;
                let v = self.obj.sec_mut(sec);
                v.extend_from_slice(&vals);
            }
            ".quad" | ".long" | ".4byte" | ".8byte" => {
                let wide = d != ".long" && d != ".4byte";
                let sec = self.cur;
                for p in arg.split(',') {
                    let p = p.trim();
                    if p.is_empty() {
                        continue;
                    }
                    if let Some(v) = parse_int(p) {
                        let bytes: Vec<u8> = if wide {
                            v.to_le_bytes().to_vec()
                        } else {
                            (v as u32).to_le_bytes().to_vec()
                        };
                        let v2 = self.obj.sec_mut(sec);
                        v2.extend_from_slice(&bytes);
                    } else if wide {
                        let off = self.obj.sec_len(sec);
                        let v2 = self.obj.sec_mut(sec);
                        v2.extend_from_slice(&[0u8; 8]);
                        let nm = self.mangle(p);
                        self.obj.fixups.push(Fixup {
                            sec,
                            off,
                            sym: nm,
                            kind: FixKind::Abs64,
                            addend: 0,
                        });
                    } else {
                        return Err(format!("line {}: symbol not allowed here", self.line));
                    }
                }
            }
            ".ascii" | ".asciz" | ".string" => {
                let body = arg.trim();
                let inner = body.trim_matches('"');
                let mut out = Vec::new();
                let mut chars = inner.chars();
                while let Some(c) = chars.next() {
                    if c == '\\' {
                        match chars.next() {
                            Some('n') => out.push(10u8),
                            Some('t') => out.push(9u8),
                            Some('r') => out.push(13u8),
                            Some('0') => out.push(0u8),
                            Some('\\') => out.push(b'\\'),
                            Some('"') => out.push(b'"'),
                            Some(o) => out.push(o as u8),
                            None => {}
                        }
                    } else {
                        out.push(c as u8);
                    }
                }
                if d != ".ascii" {
                    out.push(0);
                }
                let sec = self.cur;
                let v = self.obj.sec_mut(sec);
                v.extend_from_slice(&out);
            }
            _ => return Err(format!("line {}: unknown directive '{}'", self.line, d)),
        }
        Ok(())
    }

    fn enc(&mut self, w: u8, opcodes: &[u8], reg_field: u8, rm: &Op) -> Result<(), String> {
        let (rb, rx, rmbuf, fix) = build_rm(reg_field, rm, self.line)?;
        let mut buf = Vec::new();
        if matches!(rm, Op::Mem(m) if m.fs) {
            buf.push(0x64);
        }
        if w == 2 {
            buf.push(0x66);
        }
        if let Some(r) = rex(w == 8, reg_field, rx, rb) {
            buf.push(r);
        }
        buf.extend_from_slice(opcodes);
        let off = buf.len();
        buf.extend_from_slice(&rmbuf);
        let f = fix.map(|mut f| {
            f.pos += off;
            fix_tail(&mut f, buf.len());
            f
        });
        self.push_bytes(&buf, f);
        Ok(())
    }

    fn enc_imm(
        &mut self,
        w: u8,
        opcode: u8,
        ext: u8,
        rm: &Op,
        imm: i64,
        imm_w: u8,
    ) -> Result<(), String> {
        let (rb, rx, rmbuf, fix) = build_rm(ext, rm, self.line)?;
        let mut buf = Vec::new();
        if matches!(rm, Op::Mem(m) if m.fs) {
            buf.push(0x64);
        }
        if w == 2 {
            buf.push(0x66);
        }
        if let Some(r) = rex(w == 8, 0, rx, rb) {
            buf.push(r);
        }
        buf.push(opcode);
        let off = buf.len();
        buf.extend_from_slice(&rmbuf);
        match imm_w {
            1 => buf.push(imm as u8),
            2 => buf.extend_from_slice(&(imm as u16).to_le_bytes()),
            4 => buf.extend_from_slice(&(imm as i32).to_le_bytes()),
            _ => buf.extend_from_slice(&imm.to_le_bytes()),
        }
        let f = fix.map(|mut f| {
            f.pos += off;
            fix_tail(&mut f, buf.len());
            f
        });
        self.push_bytes(&buf, f);
        Ok(())
    }

    fn rel32(&mut self, opcodes: &[u8], sym: &str) -> Result<(), String> {
        self.rel32_kind(opcodes, sym, FixKind::Pc32)
    }

    /// bt / bts / btr / btc: register or memory base operand.
    /// AT&T order: `bit, base`. reg field carries the bit-position register.
    fn encode_bitop(&mut self, base: &str, ops: &[Op]) -> Result<(), String> {
        let w = 8;
        if ops.len() != 2 {
            return Err(format!("line {}: {} needs 2 operands", self.line, base));
        }
        let opc_reg: u8 = match base {
            "bt" => 0xA3,
            "bts" => 0xAB,
            "btr" => 0xB3,
            "btc" => 0xBB,
            _ => return Err(format!("line {}: unknown bitop '{}'", self.line, base)),
        };
        let ext: u8 = match base {
            "bt" => 4,
            "bts" => 5,
            "btr" => 6,
            "btc" => 7,
            _ => 0,
        };
        match (&ops[0], &ops[1]) {
            (Op::Reg(bn, _), Op::Reg(_, _)) => self.enc(w, &[0x0F, opc_reg], *bn, &ops[1]),
            (Op::Reg(bn, _), Op::Mem(_)) => self.enc(w, &[0x0F, opc_reg], *bn, &ops[1]),
            (Op::Imm(v), Op::Reg(_, _)) | (Op::Imm(v), Op::Mem(_)) => {
                let (rb, rx, rmbuf, fix) = build_rm(ext, &ops[1], self.line)?;
                let mut buf = Vec::new();
                if let Some(r) = rex(true, 0, rx, rb) {
                    buf.push(r);
                }
                buf.extend_from_slice(&[0x0F, 0xBA]);
                let off = buf.len();
                buf.extend_from_slice(&rmbuf);
                buf.push((*v as u8) & 0x3F);
                let f = fix.map(|mut f| {
                    f.pos += off;
                    fix_tail(&mut f, buf.len());
                    f
                });
                self.push_bytes(&buf, f);
                Ok(())
            }
            _ => Err(format!("line {}: unsupported {} form", self.line, base)),
        }
    }

    /// cmovcc: `cmovz %src, %dst` / `cmovnz %src, %dst`.
    fn encode_cmov(&mut self, cc: u8, ops: &[Op]) -> Result<(), String> {
        let w = ops
            .iter()
            .find_map(|o| match o {
                Op::Reg(_, sz) => Some(*sz),
                _ => None,
            })
            .unwrap_or(8);
        if ops.len() != 2 {
            return Err(format!("line {}: cmov needs 2 operands", self.line));
        }
        match (&ops[0], &ops[1]) {
            (Op::Reg(_, _), Op::Reg(dn, _)) => self.enc(w, &[0x0F, cc], *dn, &ops[0]),
            (Op::Reg(sn, _), Op::Mem(_)) => self.enc(w, &[0x0F, cc], *sn, &ops[1]),
            _ => Err(format!("line {}: unsupported cmov form", self.line)),
        }
    }

    fn rel32_kind(&mut self, opcodes: &[u8], sym: &str, kind: FixKind) -> Result<(), String> {
        let mut buf = opcodes.to_vec();
        let pos = buf.len();
        buf.extend_from_slice(&[0, 0, 0, 0]);
        self.push_bytes(
            &buf,
            Some(FixInfo {
                pos,
                sym: sym.to_string(),
                kind,
                addend: 0,
            }),
        );
        Ok(())
    }


    /// SSE2 subset: only serves double (xmm0/xmm1) and movq between xmm and general-purpose registers.
    /// Returns Ok(true) when this instruction has been handled.
    /// x87 instructions used by the 80-bit `long double` codegen. Returns
    /// false when the mnemonic is not one of them so the caller can fall
    /// through to the integer and SSE tables.
    fn x87(&mut self, mn: &str, ops: &[Op]) -> Result<bool, String> {
        match (mn, ops.len()) {
            ("fld1", 0) => {
                self.push_bytes(&[0xD9, 0xE8], None);
                return Ok(true);
            }
            ("fldz", 0) => {
                self.push_bytes(&[0xD9, 0xEE], None);
                return Ok(true);
            }
            ("fchs", 0) => {
                self.push_bytes(&[0xD9, 0xE0], None);
                return Ok(true);
            }
            // Arithmetic in the st(1) = st(1) op st(0) direction, then pop.
            ("faddp", 0) => {
                self.push_bytes(&[0xDE, 0xC1], None);
                return Ok(true);
            }
            // AT&T reverses sub and div: `fsubp` is st(1) = st(0) - st(1) and
            // `fsubrp` is st(1) = st(1) - st(0), the same convention gas and
            // every gcc x87 sequence use.
            ("fsubp", 0) => {
                self.push_bytes(&[0xDE, 0xE1], None);
                return Ok(true);
            }
            ("fsubrp", 0) => {
                self.push_bytes(&[0xDE, 0xE9], None);
                return Ok(true);
            }
            ("fmulp", 0) => {
                self.push_bytes(&[0xDE, 0xC9], None);
                return Ok(true);
            }
            ("fdivp", 0) => {
                self.push_bytes(&[0xDE, 0xF1], None);
                return Ok(true);
            }
            ("fdivrp", 0) => {
                self.push_bytes(&[0xDE, 0xF9], None);
                return Ok(true);
            }
            ("fadd", 2) => {
                if let (Op::St(0), Op::St(0)) = (&ops[0], &ops[1]) {
                    self.push_bytes(&[0xD8, 0xC0], None);
                    return Ok(true);
                }
                return Err(format!("line {}: fadd only supports %st, %st", self.line));
            }
            ("fucomip", 2) => {
                if let (Op::St(1), Op::St(0)) = (&ops[0], &ops[1]) {
                    self.push_bytes(&[0xDF, 0xE9], None);
                    return Ok(true);
                }
                return Err(format!(
                    "line {}: fucomip only supports %st(1), %st",
                    self.line
                ));
            }
            ("fstp", 1) => {
                if let Op::St(0) = &ops[0] {
                    self.push_bytes(&[0xDD, 0xD8], None);
                    return Ok(true);
                }
            }
            _ => {}
        }
        let (opc, ext): (u8, u8) = match mn {
            "fldt" => (0xDB, 5),
            "fstpt" => (0xDB, 7),
            "fldl" => (0xDD, 0),
            "fstpl" => (0xDD, 3),
            "fildq" => (0xDF, 5),
            "fisttpll" | "fisttpq" => (0xDD, 1),
            _ => return Ok(false),
        };
        if ops.len() != 1 {
            return Err(format!("line {}: {} needs one operand", self.line, mn));
        }
        match &ops[0] {
            Op::Mem(_) => {
                self.enc(0, &[opc], ext, &ops[0])?;
                Ok(true)
            }
            _ => Err(format!("line {}: {} needs a memory operand", self.line, mn)),
        }
    }

    fn sse(&mut self, mn: &str, ops: &[Op]) -> Result<bool, String> {
        let is_xmm = |o: &Op| matches!(o, Op::Reg(_, 16));
        let need2 = |ops: &[Op]| -> Result<(), String> {
            if ops.len() != 2 {
                Err(format!("line {}: '{}' needs 2 operands", self.line, mn))
            } else {
                Ok(())
            }
        };
        // Prefix + REX + opcode + modrm; xmm uses reg_field, the R bit as needed.
        fn emit(
            st: &mut St,
            pfx: &[u8],
            rexw: bool,
            opc: &[u8],
            reg_field: u8,
            rm: &Op,
        ) -> Result<(), String> {
            let (rb, rx, rmbuf, _fix) = build_rm(reg_field, rm, st.line)?;
            let mut buf = Vec::new();
            buf.extend_from_slice(pfx);
            let need_rex = rexw || reg_field >= 8 || rb >= 8 || rx >= 8;
            if need_rex {
                let mut r = 0x40u8 | ((rexw as u8) << 3) | (((reg_field >> 3) & 1) << 2) | ((rx >> 3) & 1);
                if rb >= 8 {
                    r |= 1;
                }
                buf.push(r);
            }
            buf.extend_from_slice(opc);
            buf.extend_from_slice(&rmbuf);
            st.push_bytes(&buf, None);
            Ok(())
        }

        let arith: Option<u8> = match mn {
            "addsd" => Some(0x58),
            "subsd" => Some(0x5C),
            "mulsd" => Some(0x59),
            "divsd" => Some(0x5E),
            _ => None,
        };
        if let Some(op) = arith {
            need2(ops)?;
            // addsd %xmm1, %xmm0
            let (s, d) = (&ops[0], &ops[1]);
            if let (Op::Reg(si, 16), Op::Reg(di, 16)) = (s, d) {
                emit(self, &[0xF2], false, &[0x0F, op], *di, &Op::Reg(*si, 8))?;
                // Note: Op::Reg(si,8) only borrows the rm encoding of modrm; mod=3 ignores width.
                return Ok(true);
            }
            return Err(format!("line {}: bad '{}' form", self.line, mn));
        }

        if mn == "sqrtsd" || mn == "sqrtss" {
            // One operand: sqrtsd %xmm0, %xmm0
            if ops.len() == 2 {
                if let (Op::Reg(si, 16), Op::Reg(di, 16)) = (&ops[0], &ops[1]) {
                    let pfx: &[u8] = if mn == "sqrtsd" { &[0xF2] } else { &[0xF3] };
                    emit(self, pfx, false, &[0x0F, 0x51], *di, &Op::Reg(*si, 8))?;
                    return Ok(true);
                }
            }
            if ops.len() == 1 {
                if let Op::Reg(di, 16) = &ops[0] {
                    emit(self, &[0xF2], false, &[0x0F, 0x51], *di, &Op::Reg(*di, 8))?;
                    return Ok(true);
                }
            }
            return Err(format!("line {}: bad sqrtsd form", self.line));
        }

        if mn == "andpd" || mn == "andps" {
            need2(ops)?;
            if let (Op::Reg(si, 16), Op::Reg(di, 16)) = (&ops[0], &ops[1]) {
                let pfx: &[u8] = if mn == "andpd" { &[0x66] } else { &[] };
                emit(self, pfx, false, &[0x0F, 0x54], *di, &Op::Reg(*si, 8))?;
                return Ok(true);
            }
            return Err(format!("line {}: bad andpd form", self.line));
        }

        if mn == "comisd" || mn == "ucomisd" {
            need2(ops)?;
            let (s, d) = (&ops[0], &ops[1]);
            if let (Op::Reg(si, 16), Op::Reg(di, 16)) = (s, d) {
                let op = if mn == "comisd" { 0x2F } else { 0x2E };
                emit(self, &[0x66], false, &[0x0F, op], *di, &Op::Reg(*si, 8))?;
                return Ok(true);
            }
            return Err(format!("line {}: bad '{}' form", self.line, mn));
        }

        if mn == "xorpd" || mn == "xorps" {
            need2(ops)?;
            let (s, d) = (&ops[0], &ops[1]);
            if let (Op::Reg(si, 16), Op::Reg(di, 16)) = (s, d) {
                let pfx: &[u8] = if mn == "xorpd" { &[0x66] } else { &[] };
                emit(self, pfx, false, &[0x0F, 0x57], *di, &Op::Reg(*si, 8))?;
                return Ok(true);
            }
            return Err(format!("line {}: bad '{}' form", self.line, mn));
        }

        if mn == "cvtsi2sd" {
            need2(ops)?;
            // cvtsi2sd %rax, %xmm0
            if let (Op::Reg(si, sz), Op::Reg(di, 16)) = (&ops[0], &ops[1]) {
                if *sz != 8 {
                    return Err(format!("line {}: cvtsi2sd only supports a 64-bit integer source", self.line));
                }
                emit(self, &[0xF2], true, &[0x0F, 0x2A], *di, &Op::Reg(*si, 8))?;
                return Ok(true);
            }
            return Err(format!("line {}: bad cvtsi2sd form", self.line));
        }

        if mn == "cvttsd2si" {
            need2(ops)?;
            // cvttsd2si %xmm0, %rax
            if let (Op::Reg(si, 16), Op::Reg(di, sz)) = (&ops[0], &ops[1]) {
                if *sz != 8 {
                    return Err(format!("line {}: cvttsd2si only supports a 64-bit integer destination", self.line));
                }
                emit(self, &[0xF2], true, &[0x0F, 0x2C], *di, &Op::Reg(*si, 8))?;
                return Ok(true);
            }
            return Err(format!("line {}: bad cvttsd2si form", self.line));
        }

        if mn == "movq" {
            need2(ops)?;
            match (&ops[0], &ops[1]) {
                // movq %rax, %xmm0  /  movq %xmm0, %rax
                (Op::Reg(si, 8), Op::Reg(di, 16)) => {
                    emit(self, &[0x66], true, &[0x0F, 0x6E], *di, &Op::Reg(*si, 8))?;
                    return Ok(true);
                }
                (Op::Reg(si, 16), Op::Reg(di, 8)) => {
                    emit(self, &[0x66], true, &[0x0F, 0x7E], *si, &Op::Reg(*di, 8))?;
                    return Ok(true);
                }
                _ => return Ok(false),
            }
        }

        if mn == "movsd" {
            need2(ops)?;
            let (s, d) = (&ops[0], &ops[1]);
            // movsd %xmm1, %xmm0 / movsd mem, %xmm / movsd %xmm, mem
            match (is_xmm(s), is_xmm(d)) {
                (true, true) => {
                    if let (Op::Reg(si, _), Op::Reg(di, 16)) = (s, d) {
                        emit(self, &[0xF2], false, &[0x0F, 0x10], *di, &Op::Reg(*si, 8))?;
                        return Ok(true);
                    }
                }
                (false, true) => {
                    if let Op::Reg(di, 16) = d {
                        emit(self, &[0xF2], false, &[0x0F, 0x10], *di, s)?;
                        return Ok(true);
                    }
                }
                (true, false) => {
                    if let Op::Reg(si, 16) = s {
                        emit(self, &[0xF2], false, &[0x0F, 0x11], *si, d)?;
                        return Ok(true);
                    }
                }
                _ => {}
            }
            return Err(format!("line {}: bad movsd form", self.line));
        }

        Ok(false)
    }

    fn insn(&mut self, s: &str) -> Result<(), String> {
        let mut it = s.splitn(2, char::is_whitespace);
        let mn = it.next().unwrap().to_ascii_lowercase();
        let rest = it.next().unwrap_or("").trim();

        if mn == "rep" || mn == "repz" || mn == "repe" || mn == "repne" {
            let m2 = rest.to_ascii_lowercase();
            let bytes: &[u8] = match m2.as_str() {
                "movsb" => &[0xF3, 0xA4],
                "movsq" => &[0xF3, 0x48, 0xA5],
                "stosb" => &[0xF3, 0xAA],
                "stosq" => &[0xF3, 0x48, 0xAB],
                _ => return Err(format!("line {}: unsupported 'rep {}'", self.line, m2)),
            };
            self.push_bytes(bytes, None);
            return Ok(());
        }

        if mn == "lock" {
            // The prefix is emitted first, then the instruction it guards is
            // encoded by the regular path, so every read-modify-write form the
            // assembler knows also has a locked variant.
            let sub = rest.trim().to_string();
            if sub.is_empty() {
                return Err(format!("line {}: 'lock' needs an instruction", self.line));
            }
            self.push_bytes(&[0xF0], None);
            return self.insn(&sub);
        }

        let ops = split_ops(rest, self.line)?;

        if self.x87(&mn, &ops)? {
            return Ok(());
        }

        if self.sse(&mn, &ops)? {
            return Ok(());
        }

        let (base, sw) = split_mn(&mn);
        let reg_size = |ops: &[Op]| -> u8 {
            for o in ops.iter() {
                if let Op::Reg(_, sz) = o {
                    return *sz;
                }
            }
            8
        };

        match mn.as_str() {
            "ret" => {
                self.push_bytes(&[0xC3], None);
                return Ok(());
            }
            "leave" => {
                self.push_bytes(&[0xC9], None);
                return Ok(());
            }
            "nop" => {
                self.push_bytes(&[0x90], None);
                return Ok(());
            }
            "cqo" | "cltd" => {
                self.push_bytes(&[0x48, 0x99], None);
                return Ok(());
            }
            "cltq" | "cdqe" => {
                self.push_bytes(&[0x48, 0x98], None);
                return Ok(());
            }
            "syscall" => {
                self.push_bytes(&[0x0F, 0x05], None);
                return Ok(());
            }
            "int3" => {
                self.push_bytes(&[0xCC], None);
                return Ok(());
            }
            "ud2" => {
                self.push_bytes(&[0x0F, 0x0B], None);
                return Ok(());
            }
            "hlt" => {
                self.push_bytes(&[0xF4], None);
                return Ok(());
            }
            "mfence" => {
                self.push_bytes(&[0x0F, 0xAE, 0xF0], None);
                return Ok(());
            }
            "lfence" => {
                self.push_bytes(&[0x0F, 0xAE, 0xE8], None);
                return Ok(());
            }
            "pause" => {
                self.push_bytes(&[0xF3, 0x90], None);
                return Ok(());
            }
            "cld" => {
                self.push_bytes(&[0xFC], None);
                return Ok(());
            }
            _ => {}
        }

        if mn == "push" {
            return match ops.first() {
                Some(Op::Reg(n, _)) => {
                    let mut b = Vec::new();
                    if let Some(r) = rex(false, 0, 0, *n) {
                        b.push(r);
                    }
                    b.push(0x50 | (n & 7));
                    self.push_bytes(&b, None);
                    Ok(())
                }
                Some(Op::Imm(v)) => {
                    let mut b = vec![0x68];
                    b.extend_from_slice(&(*v as i32).to_le_bytes());
                    self.push_bytes(&b, None);
                    Ok(())
                }
                _ => Err(format!("line {}: bad push operand", self.line)),
            };
        }
        if mn == "pop" {
            return match ops.first() {
                Some(Op::Reg(n, _)) => {
                    let mut b = Vec::new();
                    if let Some(r) = rex(false, 0, 0, *n) {
                        b.push(r);
                    }
                    b.push(0x58 | (n & 7));
                    self.push_bytes(&b, None);
                    Ok(())
                }
                _ => Err(format!("line {}: bad pop operand", self.line)),
            };
        }

        if mn == "movabs" {
            if let (Some(Op::Imm(v)), Some(Op::Reg(n, _))) = (ops.first(), ops.get(1)) {
                let mut b = Vec::new();
                if let Some(r) = rex(true, 0, 0, *n) {
                    b.push(r);
                }
                b.push(0xB8 | (n & 7));
                b.extend_from_slice(&v.to_le_bytes());
                self.push_bytes(&b, None);
                return Ok(());
            }
            return Err(format!("line {}: bad movabs form", self.line));
        }

        if base == "xchg" || base == "cmpxchg" {
            let w = sw.unwrap_or_else(|| reg_size(&ops));
            if ops.len() != 2 {
                return Err(format!("line {}: {} needs 2 operands", self.line, base));
            }
            // AT&T order is `src, dst`. One operand is the register that the
            // modrm reg field carries, the other is the memory or register
            // operand encoded in modrm.
            let (reg, rmop) = match (&ops[0], &ops[1]) {
                (Op::Reg(n, _), Op::Mem(_)) => (*n, ops[1].clone()),
                (Op::Mem(_), Op::Reg(n, _)) => (*n, ops[0].clone()),
                (Op::Reg(n1, _), Op::Reg(n2, _)) => (*n2, Op::Reg(*n1, w)),
                _ => {
                    return Err(format!(
                        "line {}: {} needs a register operand",
                        self.line, base
                    ))
                }
            };
            let opcodes: &[u8] = if base == "xchg" {
                if w == 1 {
                    &[0x86]
                } else {
                    &[0x87]
                }
            } else if w == 1 {
                &[0x0F, 0xB0]
            } else {
                &[0x0F, 0xB1]
            };
            self.enc(w, opcodes, reg, &rmop)?;
            return Ok(());
        }

        if base == "lea" {
            let w = sw.unwrap_or(8);
            let n = match ops.get(1) {
                Some(Op::Reg(n, _)) => *n,
                _ => return Err(format!("line {}: lea destination must be register", self.line)),
            };
            self.enc(w, &[0x8D], n, &ops[0])?;
            return Ok(());
        }

        if base == "mov" {
            let w = sw.unwrap_or_else(|| reg_size(&ops));
            if ops.len() != 2 {
                return Err(format!("line {}: mov needs 2 operands", self.line));
            }
            let src = ops[0].clone();
            let dst = ops[1].clone();
            match (&src, &dst) {
                (Op::Imm(v), Op::Reg(n, _)) => {
                    let mut b = Vec::new();
                    if w == 2 {
                        b.push(0x66);
                    }
                    if let Some(r) = rex(w == 8, 0, 0, *n) {
                        b.push(r);
                    }
                    b.push(if w == 1 { 0xB0 } else { 0xB8 } | (n & 7));
                    match w {
                        1 => b.push(*v as u8),
                        2 => b.extend_from_slice(&(*v as u16).to_le_bytes()),
                        4 => b.extend_from_slice(&(*v as i32).to_le_bytes()),
                        _ => b.extend_from_slice(&v.to_le_bytes()),
                    }
                    self.push_bytes(&b, None);
                    Ok(())
                }
                (Op::Imm(v), Op::Mem(_)) => {
                    if w == 1 {
                        self.enc_imm(1, 0xC6, 0, &dst, *v, 1)
                    } else if w == 2 {
                        self.enc_imm(2, 0xC7, 0, &dst, *v, 2)
                    } else if w == 4 {
                        self.enc_imm(4, 0xC7, 0, &dst, *v, 4)
                    } else {
                        self.enc_imm(8, 0xC7, 0, &dst, *v, 4)
                    }
                }
                (Op::Reg(r, _), _) => {
                    let op = if w == 1 { 0x88 } else { 0x89 };
                    self.enc(w, &[op], *r, &dst)
                }
                (Op::Mem(_), Op::Reg(r, _)) => {
                    let op = if w == 1 { 0x8A } else { 0x8B };
                    self.enc(w, &[op], *r, &src)
                }
                _ => Err(format!("line {}: unsupported mov form", self.line)),
            }
        } else if base == "bsf" || base == "bsr" {
            let opc: u8 = if base == "bsf" { 0xBC } else { 0xBD };
            let w = sw.unwrap_or_else(|| reg_size(&ops));
            if ops.len() != 2 {
                return Err(format!("line {}: {} needs 2 operands", self.line, mn));
            }
            let src = ops[0].clone();
            let dst = match ops[1] {
                Op::Reg(n, _) => n,
                _ => return Err(format!("line {}: {} destination must be register", self.line, mn)),
            };
            self.enc(w, &[0x0F, opc], dst, &src)
        } else if base == "bt" || base == "bts" || base == "btr" || base == "btc" {
            self.encode_bitop(base, &ops)
        } else if mn == "cmovz" || mn == "cmove" {
            self.encode_cmov(0x44, &ops)
        } else if mn == "cmovnz" || mn == "cmovne" {
            self.encode_cmov(0x45, &ops)
        } else if base == "add"
            || base == "adc"
            || base == "sub"
            || base == "sbb"
            || base == "and"
            || base == "or"
            || base == "xor"
            || base == "cmp"
            || base == "test"
        {
            let w = sw.unwrap_or_else(|| reg_size(&ops));
            let (ext, op_r, op_rm) = match base {
                "add" => (0u8, 0x01u8, 0x03u8),
                "adc" => (2, 0x11, 0x13),
                "or" => (1, 0x09, 0x0B),
                "and" => (4, 0x21, 0x23),
                "sub" => (5, 0x29, 0x2B),
                "sbb" => (3, 0x19, 0x1B),
                "xor" => (6, 0x31, 0x33),
                "cmp" => (7, 0x39, 0x3B),
                _ => (0, 0x85, 0x85),
            };
            if ops.len() != 2 {
                return Err(format!("line {}: {} needs 2 operands", self.line, mn));
            }
            let src = ops[0].clone();
            let dst = ops[1].clone();
            match (&src, &dst) {
                (Op::Imm(v), Op::Reg(..)) | (Op::Imm(v), Op::Mem(_)) => {
                    if w == 1 {
                        self.enc_imm(1, 0x80, ext, &dst, *v, 1)
                    } else if is_i8(*v) {
                        self.enc_imm(w, 0x83, ext, &dst, *v, 1)
                    } else if w == 2 {
                        self.enc_imm(2, 0x81, ext, &dst, *v, 2)
                    } else {
                        self.enc_imm(w, 0x81, ext, &dst, *v, 4)
                    }
                }
                (Op::Reg(r, _), _) => self.enc(w, &[op_r], *r, &dst),
                (Op::Mem(_), Op::Reg(r, _)) => self.enc(w, &[op_rm], *r, &src),
                _ => Err(format!("line {}: unsupported {} form", self.line, mn)),
            }
        } else if base == "imul" || base == "mul" {
            let w = sw.unwrap_or_else(|| reg_size(&ops));
            match (ops.get(0), ops.get(1)) {
                (Some(Op::Reg(r, _)), Some(_)) => {
                    // imul src, dst  ->  0F AF /r  (reg=dst, rm=src)
                    let dst = ops[1].clone();
                    let _ = (r, dst);
                    if let Op::Reg(dn, _) = ops[1] {
                        self.enc(w, &[0x0F, 0xAF], dn, &ops[0])
                    } else {
                        Err(format!("line {}: bad imul form", self.line))
                    }
                }
                (Some(Op::Imm(v)), Some(Op::Reg(dn, _))) => {
                    // imul $imm, dst  ->  6B /r ib or 69 /r id
                    let v = *v;
                    let dst = ops[1].clone();
                    if (-128..=127).contains(&v) {
                        self.enc_imm(w, 0x6B, *dn, &dst, v, 1)
                    } else {
                        self.enc_imm(w, 0x69, *dn, &dst, v, 4)
                    }
                }
                (Some(_), None) => {
                    // F7 group: /4 = MUL, /5 = one-operand IMUL (rdx:rax).
                    let ext = if base == "mul" { 4u8 } else { 5u8 };
                    self.enc(w, &[0xF7], ext, &ops[0])
                }
                _ => Err(format!("line {}: bad imul form", self.line)),
            }
        } else if base == "idiv" || base == "div" {
            let w = sw.unwrap_or_else(|| reg_size(&ops));
            let ext = if base == "idiv" { 7 } else { 6 };
            self.enc(w, &[0xF7], ext, &ops[0])
        } else if base == "neg" || base == "not" {
            let w = sw.unwrap_or_else(|| reg_size(&ops));
            let ext = if base == "neg" { 3 } else { 2 };
            self.enc(w, &[0xF7], ext, &ops[0])
        } else if base == "inc" || base == "dec" {
            let w = sw.unwrap_or_else(|| reg_size(&ops));
            let ext = if base == "inc" { 0 } else { 1 };
            self.enc(w, &[0xFF], ext, &ops[0])
        } else if mn == "movsbl"
            || mn == "movsbq"
            || mn == "movsbw"
            || mn == "movswl"
            || mn == "movswq"
            || mn == "movslq"
            || mn == "movsxd"
            || mn == "movzbl"
            || mn == "movzbq"
            || mn == "movzbw"
            || mn == "movzwl"
            || mn == "movzwq"
            || mn == "movzwlq"
        {
            let (op0, op1) = match mn.as_str() {
                "movsbl" | "movsbq" | "movsbw" => (0x0Fu8, 0xBEu8),
                "movswl" | "movswq" => (0x0F, 0xBF),
                "movzbl" | "movzbq" | "movzbw" => (0x0F, 0xB6),
                "movzwl" | "movzwq" | "movzwlq" => (0x0F, 0xB7),
                _ => (0x00, 0x63),
            };
            let w = match ops.get(1) {
                Some(Op::Reg(_, sz)) => *sz,
                _ => 4,
            };
            if op0 == 0x00 {
                self.enc(w, &[0x63], {
                    if let Op::Reg(n, _) = ops[1] {
                        n
                    } else {
                        0
                    }
                }, &ops[0])
            } else {
                let n = if let Op::Reg(n, _) = ops[1] { n } else { 0 };
                self.enc(w, &[op0, op1], n, &ops[0])
            }
        } else if mn.starts_with("set") {
            let ext9 = match mn.as_str() {
                "sete" | "setz" => 0x94u8,
                "setne" | "setnz" => 0x95,
                "seta" => 0x97,
                "setae" | "setnb" | "setnc" => 0x93,
                "setb" | "setc" => 0x92,
                "setbe" => 0x96,
                "setg" => 0x9F,
                "setge" => 0x9D,
                "setl" => 0x9C,
                "setle" => 0x9E,
                "sets" => 0x98,
                "setns" => 0x99,
                "setp" | "setpe" => 0x9A,
                "setnp" | "setpo" => 0x9B,
                _ => return Err(format!("line {}: unknown setcc '{}'", self.line, mn)),
            };
            self.enc(1, &[0x0F, ext9], 0, &ops[0])
        } else if base == "shl" || base == "sal" || base == "shr" || base == "sar" {
            // Take the width from the destination operand: in `sar %cl, %rax` %cl is only the shift count.
            let w = sw.unwrap_or_else(|| match ops.get(1) {
                Some(Op::Reg(_, sz)) => *sz,
                _ => 8,
            });
            let ext = match base {
                "shl" | "sal" => 4u8,
                "shr" => 5,
                _ => 7,
            };
            match ops.first() {
                Some(Op::Reg(1, _)) => self.enc(w, &[0xD3], ext, &ops[1]),
                Some(Op::Imm(v)) => self.enc_imm(w, 0xC1, ext, &ops[1], *v, 1),
                _ => Err(format!("line {}: bad shift form", self.line)),
            }
        } else if base == "jmp" {
            match ops.first() {
                Some(Op::Label(l)) => self.rel32(&[0xE9], l),
                Some(Op::Reg(..)) | Some(Op::Mem(_)) => self.enc(8, &[0xFF], 4, &ops[0]),
                _ => Err(format!("line {}: bad jmp", self.line)),
            }
        } else if base == "call" {
            match ops.first() {
                Some(Op::Label(l)) => self.rel32_kind(&[0xE8], l, FixKind::Plt32),
                Some(Op::Reg(..)) | Some(Op::Mem(_)) => self.enc(8, &[0xFF], 2, &ops[0]),
                _ => Err(format!("line {}: bad call", self.line)),
            }
        } else {
            let cc = match mn.as_str() {
                "je" | "jz" => Some(0x84u8),
                "jne" | "jnz" => Some(0x85),
                "jb" | "jc" | "jnae" => Some(0x82),
                "jae" | "jnb" | "jnc" => Some(0x83),
                "jbe" | "jna" => Some(0x86),
                "ja" | "jnbe" => Some(0x87),
                "js" => Some(0x88),
                "jns" => Some(0x89),
                "jl" | "jnge" => Some(0x8C),
                "jge" | "jnl" => Some(0x8D),
                "jle" | "jng" => Some(0x8E),
                "jg" | "jnle" => Some(0x8F),
                _ => None,
            };
            match cc {
                Some(c) => match ops.first() {
                    Some(Op::Label(l)) => self.rel32(&[0x0F, c], l),
                    _ => Err(format!("line {}: bad {}", self.line, mn)),
                },
                None => Err(format!("line {}: unknown instruction '{}'", self.line, mn)),
            }
        }
    }
}
