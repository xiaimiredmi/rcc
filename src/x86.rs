// 32-bit x86 (i386) machine-code encoder + crt0.
// Same approach as a64.rs: emit bytes directly, leave local labels as patches
// and external symbols as fixups.
// Only uses eax/ecx/edx (+ ebx/esi as temporaries), no register allocation;
// semantics copied from codegen_a64.

use crate::assembler::{FixKind, Fixup, Object, SEC_BSS, SEC_DATA, SEC_RODATA, SEC_TEXT};
use std::collections::{BTreeMap, BTreeSet};

pub const EAX: u32 = 0;
pub const ECX: u32 = 1;
pub const EDX: u32 = 2;
pub const EBX: u32 = 3;
pub const ESP: u32 = 4;
pub const EBP: u32 = 5;
pub const ESI: u32 = 6;
pub const EDI: u32 = 7;

pub const EQ: u8 = 4;
pub const NE: u8 = 5;
pub const LT: u8 = 12;
/// unsigned comparison (CF)
pub const B: u8 = 2;
pub const BE: u8 = 6;
pub const LE: u8 = 14;
pub const GT: u8 = 15;
pub const GE: u8 = 13;

enum Patch {
    Jmp { at: usize, sym: String },
    Jcc { at: usize, sym: String, cc: u8 },
    Call { at: usize, sym: String },
    Addr { at: usize, sym: String },
}

pub struct X86 {
    pub text: Vec<u8>,
    pub rodata: Vec<u8>,
    pub data: Vec<u8>,
    pub bss: Vec<u8>,
    labels: BTreeMap<String, u64>,
    pub globals: BTreeSet<String>,
    sec_of: BTreeMap<String, u8>,
    patches: Vec<Patch>,
    fixups: Vec<Fixup>,
}

impl X86 {
    pub fn new() -> Self {
        X86 {
            text: Vec::new(),
            rodata: Vec::new(),
            data: Vec::new(),
            bss: Vec::new(),
            labels: BTreeMap::new(),
            globals: BTreeSet::new(),
            sec_of: BTreeMap::new(),
            patches: Vec::new(),
            fixups: Vec::new(),
        }
    }

    pub fn b(&mut self, v: u8) {
        self.text.push(v);
    }
    pub fn d(&mut self, v: u32) {
        self.text.extend_from_slice(&v.to_le_bytes());
    }

    pub fn here(&self) -> u64 {
        self.text.len() as u64
    }

    pub fn label(&mut self, name: &str) {
        let off = self.text.len() as u64;
        self.labels.insert(name.to_string(), off);
        self.sec_of.insert(name.to_string(), SEC_TEXT);
    }

    pub fn global(&mut self, name: &str) {
        self.globals.insert(name.to_string());
    }

    pub fn unglobal(&mut self, name: &str) {
        self.globals.remove(name);
    }

    // ---------- basic encoding ----------

    /// modrm: register to register
    fn rr(&mut self, reg: u32, rm: u32) {
        self.b(0xC0 | ((reg as u8) << 3) | (rm as u8));
    }

    /// modrm + disp32, base register
    fn mem(&mut self, reg: u32, base: u32, off: i64) {
        self.b(0x80 | ((reg as u8) << 3) | (base as u8));
        if base == ESP {
            self.b(0x24); // SIB: base=esp, index=none
        }
        self.d(off as i32 as u32);
    }

    /// modrm + disp32, base is esp (SIB)
    fn mem_esp(&mut self, reg: u32, off: i64) {
        self.b(0x80 | ((reg as u8) << 3) | 0x04);
        self.b(0x24);
        self.d(off as i32 as u32);
    }

    pub fn mov_rr(&mut self, dst: u32, src: u32) {
        self.b(0x89);
        self.rr(src, dst);
    }

    pub fn mov_ri(&mut self, rd: u32, v: i32) {
        self.b(0xB8 + rd as u8);
        self.d(v as u32);
    }

    /// eax = symbol address (filled with a 32-bit absolute address at link time)
    pub fn addr_of(&mut self, rd: u32, sym: &str) {
        self.b(0xB8 + rd as u8);
        let at = self.text.len();
        self.d(0);
        self.patches.push(Patch::Addr { at, sym: sym.to_string() });
    }

    /// lea rd, [ebp + off]
    pub fn local_addr(&mut self, rd: u32, off: i64) {
        self.b(0x8D);
        self.mem(rd, EBP, off);
    }

    pub fn lea_esp(&mut self, rd: u32, off: i64) {
        self.b(0x8D);
        self.mem_esp(rd, off);
    }

    // read/write (size: 1/2/4; signed loads sign-extend)

    pub fn load(&mut self, rd: u32, base: u32, off: i64, size: u32) {
        match size {
            1 => {
                self.b(0x0F);
                self.b(0xBE);
                self.mem(rd, base, off);
            }
            2 => {
                self.b(0x0F);
                self.b(0xBF);
                self.mem(rd, base, off);
            }
            _ => {
                self.b(0x8B);
                self.mem(rd, base, off);
            }
        }
    }

    pub fn store(&mut self, src: u32, base: u32, off: i64, size: u32) {
        if size == 1 {
            self.b(0x88);
            self.mem(src, base, off);
        } else if size == 2 {
            self.b(0x66);
            self.b(0x89);
            self.mem(src, base, off);
        } else {
            self.b(0x89);
            self.mem(src, base, off);
        }
    }

    /// zero-extending load (unsigned types)
    pub fn load_u(&mut self, rd: u32, base: u32, off: i64, size: u32) {
        match size {
            1 => {
                self.b(0x0F);
                self.b(0xB6);
                self.mem(rd, base, off);
            }
            2 => {
                self.b(0x0F);
                self.b(0xB7);
                self.mem(rd, base, off);
            }
            _ => {
                self.b(0x8B);
                self.mem(rd, base, off);
            }
        }
    }

    pub fn load_reg_u(&mut self, rd: u32, size: u32) {
        self.load_u(rd, rd, 0, size);
    }

    pub fn load_reg(&mut self, rd: u32, size: u32) {
        // rd holds the address
        self.load(rd, rd, 0, size);
    }

    pub fn store_reg(&mut self, src: u32, addr: u32, size: u32) {
        // [addr] = src
        self.store(src, addr, 0, size);
    }

    // arithmetic

    fn alu_rr(&mut self, op: u8, dst: u32, src: u32) {
        self.b(op);
        self.rr(src, dst);
    }

    pub fn add_rr(&mut self, dst: u32, src: u32) {
        self.alu_rr(0x01, dst, src);
    }
    pub fn sub_rr(&mut self, dst: u32, src: u32) {
        self.alu_rr(0x29, dst, src);
    }
    pub fn and_rr(&mut self, dst: u32, src: u32) {
        self.alu_rr(0x21, dst, src);
    }
    pub fn or_rr(&mut self, dst: u32, src: u32) {
        self.alu_rr(0x09, dst, src);
    }

    /// and rd, imm32
    pub fn and_ri(&mut self, rd: u32, v: i32) {
        if rd == EAX {
            self.b(0x25);
            self.d(v as u32);
        } else {
            self.b(0x81);
            self.b(0xE0 | rd as u8);
            self.d(v as u32);
        }
    }

    /// or rd, imm32
    pub fn or_ri(&mut self, rd: u32, v: i32) {
        if rd == EAX {
            self.b(0x0D);
            self.d(v as u32);
        } else {
            self.b(0x81);
            self.b(0xC8 | rd as u8);
            self.d(v as u32);
        }
    }
    pub fn xor_rr(&mut self, dst: u32, src: u32) {
        self.alu_rr(0x31, dst, src);
    }
    pub fn cmp_rr(&mut self, dst: u32, src: u32) {
        self.alu_rr(0x39, dst, src);
    }

    fn alu_ri(&mut self, ext: u8, dst: u32, v: i32) {
        self.b(0x81);
        self.rr(ext as u32, dst);
        self.d(v as u32);
    }

    pub fn add_ri(&mut self, dst: u32, v: i32) {
        self.alu_ri(0, dst, v);
    }
    pub fn sub_ri(&mut self, dst: u32, v: i32) {
        self.alu_ri(5, dst, v);
    }
    pub fn cmp_ri(&mut self, dst: u32, v: i32) {
        self.alu_ri(7, dst, v);
    }

    pub fn imul_rr(&mut self, dst: u32, src: u32) {
        self.b(0x0F);
        self.b(0xAF);
        self.rr(dst, src);
    }

    pub fn cdq(&mut self) {
        self.b(0x99);
    }

    /// unsigned division: edx:eax / src
    pub fn div(&mut self, src: u32) {
        self.b(0xF7);
        self.rr(6, src);
    }

    pub fn idiv(&mut self, src: u32) {
        self.b(0xF7);
        self.rr(7, src);
    }

    pub fn neg(&mut self, rd: u32) {
        self.b(0xF7);
        self.rr(3, rd);
    }

    pub fn not(&mut self, rd: u32) {
        self.b(0xF7);
        self.rr(2, rd);
    }

    pub fn shl_cl(&mut self, rd: u32) {
        self.b(0xD3);
        self.rr(4, rd);
    }

    pub fn shr_cl(&mut self, rd: u32) {
        self.b(0xD3);
        self.rr(5, rd);
    }

    pub fn sar_cl(&mut self, rd: u32) {
        self.b(0xD3);
        self.rr(7, rd);
    }

    pub fn test_self(&mut self, rd: u32) {
        self.b(0x85);
        self.rr(rd, rd);
    }

    pub fn setcc(&mut self, cc: u8) {
        // sete/setne/... write to al, then zero-extend
        self.b(0x0F);
        self.b(0x90 | cc);
        self.rr(0, EAX);
        self.b(0x0F);
        self.b(0xB6);
        self.rr(EAX, EAX);
    }

    // jump / call

    pub fn jmp(&mut self, sym: &str) {
        self.b(0xE9);
        let at = self.text.len();
        self.d(0);
        self.patches.push(Patch::Jmp { at, sym: sym.to_string() });
    }

    pub fn jcc(&mut self, cc: u8, sym: &str) {
        self.b(0x0F);
        self.b(0x80 | cc);
        let at = self.text.len();
        self.d(0);
        self.patches.push(Patch::Jcc { at, sym: sym.to_string(), cc });
    }

    pub fn call(&mut self, sym: &str) {
        self.b(0xE8);
        let at = self.text.len();
        self.d(0);
        self.patches.push(Patch::Call { at, sym: sym.to_string() });
    }

    /// call dword [sym]: indirect call to an IAT slot (Abs32 relocation)
    pub fn call_ind(&mut self, sym: &str) {
        self.b(0xFF);
        self.b(0x15);
        let at = self.text.len();
        self.d(0);
        self.fixups.push(Fixup {
            sec: SEC_TEXT,
            off: at as u64,
            sym: sym.to_string(),
            kind: FixKind::Abs32,
            addend: 0,
        });
    }

    /// jmp dword [sym]: indirect jump to an IAT slot (Abs32 relocation)
    pub fn jmp_ind(&mut self, sym: &str) {
        self.b(0xFF);
        self.b(0x25);
        let at = self.text.len();
        self.d(0);
        self.fixups.push(Fixup {
            sec: SEC_TEXT,
            off: at as u64,
            sym: sym.to_string(),
            kind: FixKind::Abs32,
            addend: 0,
        });
    }

    /// lea rd, [ebp + off]
    pub fn lea_ebp(&mut self, rd: u32, off: i64) {
        self.b(0x8D);
        self.mem(rd, EBP, off);
    }

    /// call *rd (indirect call)
    pub fn call_reg(&mut self, rd: u32) {
        self.b(0xFF);
        self.b(0xD0 | ((rd as u8) & 7));
    }

    pub fn ret(&mut self) {
        self.b(0xC3);
    }

    /// ud2: raise an invalid-opcode trap (used by `__builtin_unreachable`).
    pub fn ud2(&mut self) {
        self.b(0x0F);
        self.b(0x0B);
    }

    pub fn push(&mut self, rd: u32) {
        self.b(0x50 + rd as u8);
    }

    /// push imm32
    pub fn push_ri(&mut self, v: i32) {
        self.b(0x68);
        self.d(v as u32);
    }

    pub fn pop(&mut self, rd: u32) {
        self.b(0x58 + rd as u8);
    }

    // ---- x87 floating point (i386 target) ----
    // Values are kept in memory; the x87 stack is used only for one operation
    // at a time, which keeps the code generator simple and predictable.

    /// fld qword [base+off]
    pub fn fld_m64(&mut self, base: u32, off: i64) {
        self.b(0xDD);
        self.mem(0, base, off);
    }
    /// fst qword [base+off] (keeps the value on the x87 stack)
    pub fn fst_m64(&mut self, base: u32, off: i64) {
        self.b(0xDD);
        self.mem(2, base, off);
    }
    /// fstp qword [base+off]
    pub fn fstp_m64(&mut self, base: u32, off: i64) {
        self.b(0xDD);
        self.mem(3, base, off);
    }
    /// fld qword [sym]
    pub fn fld_sym(&mut self, sym: &str) {
        self.b(0xDD);
        self.b(0x05);
        let at = self.text.len();
        self.d(0);
        self.patches.push(Patch::Addr { at, sym: sym.to_string() });
    }
    /// fstp st(0): drop the top of the x87 stack
    pub fn fstp_st0(&mut self) {
        self.b(0xDD);
        self.b(0xD8);
    }
    /// fild qword [base+off]
    pub fn fild_m64(&mut self, base: u32, off: i64) {
        self.b(0xDF);
        self.mem(5, base, off);
    }
    /// fcomp qword [base+off]
    pub fn fcomp_m64(&mut self, base: u32, off: i64) {
        self.b(0xDC);
        self.mem(3, base, off);
    }
    /// fadd qword [base+off]
    pub fn fadd_m64(&mut self, base: u32, off: i64) {
        self.b(0xDC);
        self.mem(0, base, off);
    }
    /// fmul qword [base+off]
    pub fn fmul_m64(&mut self, base: u32, off: i64) {
        self.b(0xDC);
        self.mem(1, base, off);
    }
    /// fsub qword [base+off]
    pub fn fsub_m64(&mut self, base: u32, off: i64) {
        self.b(0xDC);
        self.mem(4, base, off);
    }
    /// fdiv qword [base+off]
    pub fn fdiv_m64(&mut self, base: u32, off: i64) {
        self.b(0xDC);
        self.mem(6, base, off);
    }
    /// fild dword [base+off]
    pub fn fild_m32(&mut self, base: u32, off: i64) {
        self.b(0xDB);
        self.mem(0, base, off);
    }
    /// fistp dword [base+off]
    pub fn fistp_m32(&mut self, base: u32, off: i64) {
        self.b(0xDB);
        self.mem(3, base, off);
    }
    /// fnstcw word [base+off]
    pub fn fnstcw_m16(&mut self, base: u32, off: i64) {
        self.b(0xD9);
        self.mem(7, base, off);
    }
    /// fldcw word [base+off]
    pub fn fldcw_m16(&mut self, base: u32, off: i64) {
        self.b(0xD9);
        self.mem(5, base, off);
    }
    /// fnstsw ax
    pub fn fnstsw_ax(&mut self) {
        self.b(0xDF);
        self.b(0xE0);
    }
    /// sahf: copy the x87 condition codes into the integer flags
    pub fn sahf(&mut self) {
        self.b(0x9E);
    }
    /// fchs
    pub fn fchs(&mut self) {
        self.b(0xD9);
        self.b(0xE0);
    }
    /// fsqrt
    pub fn fsqrt(&mut self) {
        self.b(0xD9);
        self.b(0xFA);
    }
    /// fabs
    pub fn fabs(&mut self) {
        self.b(0xD9);
        self.b(0xE1);
    }
    /// fld1
    pub fn fld1(&mut self) {
        self.b(0xD9);
        self.b(0xE8);
    }
    /// faddp st(1), st
    pub fn faddp(&mut self) {
        self.b(0xDE);
        self.b(0xC1);
    }
    /// fsubp st(1), st
    pub fn fsubp(&mut self) {
        self.b(0xDE);
        self.b(0xE9);
    }

    pub fn int80(&mut self) {
        self.b(0xCD);
        self.b(0x80);
    }

    /// byte-by-byte copy: [eax] -> [ecx], n bytes total (used for aggregate assignment)
    pub fn mem_copy(&mut self, n: i32, id: usize) {
        let l = format!(".L.cpy.{}", id);
        let lend = format!(".L.cpyend.{}", id);
        self.mov_rr(ESI, EAX); // esi = source
        self.mov_ri(EDX, n);
        self.label(&l);
        self.test_self(EDX);
        self.jcc(EQ, &lend);
        self.b(0x8A); // mov al, [esi]
        self.b(0x06);
        self.b(0x88); // mov [ecx], al
        self.b(0x01);
        self.inc(ESI);
        self.inc(ECX);
        self.dec(EDX);
        self.jmp(&l);
        self.label(&lend);
    }

    /// xchg eax, rd
    pub fn xchg_eax(&mut self, rd: u32) {
        self.b(0x90 + rd as u8);
    }

    pub fn inc(&mut self, rd: u32) {
        self.b(0x40 + rd as u8);
    }

    pub fn dec(&mut self, rd: u32) {
        self.b(0x48 + rd as u8);
    }

    // ---------- data ----------

    pub fn rodata_label(&mut self, label: &str, bytes: &[u8]) {
        while self.rodata.len() % 8 != 0 {
            self.rodata.push(0);
        }
        let off = self.rodata.len() as u64;
        self.rodata.extend_from_slice(bytes);
        self.labels.insert(label.to_string(), off);
        self.sec_of.insert(label.to_string(), SEC_RODATA);
    }

    pub fn data_global(&mut self, name: &str, bytes: &[u8], align: usize) {
        let a = align.max(1);
        while self.data.len() % a != 0 {
            self.data.push(0);
        }
        let off = self.data.len() as u64;
        self.data.extend_from_slice(bytes);
        self.labels.insert(name.to_string(), off);
        self.sec_of.insert(name.to_string(), SEC_DATA);
        self.globals.insert(name.to_string());
    }

    pub fn data_abs32(&mut self, name: &str, off: usize, sym: &str) {
        let base = *self.labels.get(name).unwrap_or(&0);
        self.fixups.push(Fixup {
            sec: SEC_DATA,
            off: base + off as u64,
            sym: sym.to_string(),
            kind: FixKind::Abs32,
            addend: 0,
        });
    }

    pub fn bss_global(&mut self, name: &str, len: usize, align: usize) {
        let a = align.max(1);
        while self.bss.len() % a != 0 {
            self.bss.push(0);
        }
        let off = self.bss.len() as u64;
        self.bss.resize(self.bss.len() + len, 0);
        self.labels.insert(name.to_string(), off);
        self.sec_of.insert(name.to_string(), SEC_BSS);
        self.globals.insert(name.to_string());
    }

    // ---------- finishing ----------

    pub fn finish(mut self) -> Result<Object, String> {
        let mut fixups = std::mem::take(&mut self.fixups);
        for p in &self.patches {
            match p {
                Patch::Jmp { at, sym } | Patch::Jcc { at, sym, .. } | Patch::Call { at, sym } => {
                    let local = self.labels.get(sym).copied();
                    match local {
                        Some(t) => {
                            let delta = t as i64 - (*at as i64 + 4);
                            if delta < i32::MIN as i64 || delta > i32::MAX as i64 {
                                return Err(format!("jump out of range to '{}'", sym));
                            }
                            let bytes = (delta as i32).to_le_bytes();
                            self.text[*at..*at + 4].copy_from_slice(&bytes);
                        }
                        None => {
                            if matches!(p, Patch::Jmp { .. } | Patch::Jcc { .. }) {
                                return Err(format!("undefined local label '{}'", sym));
                            }
                            fixups.push(Fixup {
                                sec: SEC_TEXT,
                                off: *at as u64,
                                sym: sym.clone(),
                                kind: FixKind::Pc32,
                                addend: 0,
                            });
                        }
                    }
                }
                Patch::Addr { at, sym } => {
                    fixups.push(Fixup {
                        sec: SEC_TEXT,
                        off: *at as u64,
                        sym: sym.clone(),
                        kind: FixKind::Abs32,
                        addend: 0,
                    });
                }
            }
        }

        let mut labels = BTreeMap::new();
        for (name, off) in self.labels.iter() {
            if let Some(sec) = self.sec_of.get(name) {
                labels.insert(name.clone(), (*sec, *off));
            }
        }

        Ok(Object {
            text: self.text,
            rodata: self.rodata,
            data: self.data,
            bss: self.bss,
            tdata: Vec::new(),
            tbss: Vec::new(),
            tdata_align: 0,
            tbss_align: 0,
            labels,
            globals: self.globals,
            fixups,
            file_name: None,
            line_info: Vec::new(),
        })
    }
}

// ---------- crt0 + syscalls + printf wrappers (Linux i386, int 0x80) ----------

pub fn crt() -> Result<Object, String> {
    let mut e = X86::new();

    // _start: main(argc, argv)
    e.label("_start");
    e.global("_start");
    // stdin/stdout/stderr are plain file-scope pointers, and this backend does
    // not patch pointer initialisers, so the C startup has to install them.
    e.call("__rcc_stdio_setup");
    e.load(EAX, ESP, 0, 4); // argc
    e.lea_esp(ECX, 4); // argv
    e.push(ECX);
    e.push(EAX);
    e.call("main");
    e.push(EAX);
    e.call("exit");
    e.label(".L.hang");
    e.jmp(".L.hang");

    // _exit(code): does not return
    e.label("_exit");
    e.global("_exit");
    e.mov_ri(EAX, 1);
    e.load(EBX, ESP, 4, 4);
    e.int80();
    e.label(".L.exit_hang");
    e.jmp(".L.exit_hang");

    // setjmp(env): ebx, ebp, esi, edi, sp after the call, return address
    e.label("setjmp");
    e.global("setjmp");
    e.load(EAX, ESP, 4, 4);
    e.store(EBX, EAX, 0, 4);
    e.store(EBP, EAX, 4, 4);
    e.store(ESI, EAX, 8, 4);
    e.store(EDI, EAX, 12, 4);
    e.lea_esp(ECX, 4);
    e.store(ECX, EAX, 16, 4);
    e.load(ECX, ESP, 0, 4);
    e.store(ECX, EAX, 20, 4);
    e.mov_ri(EAX, 0);
    e.ret();

    // longjmp(env, val): restore the frame and return to the saved address
    e.label("longjmp");
    e.global("longjmp");
    e.load(EAX, ESP, 4, 4);
    e.load(EDX, ESP, 8, 4);
    e.load(EBX, EAX, 0, 4);
    e.load(EBP, EAX, 4, 4);
    e.load(ESI, EAX, 8, 4);
    e.load(EDI, EAX, 12, 4);
    e.load(ECX, EAX, 16, 4);
    e.load(EAX, EAX, 20, 4);
    e.mov_rr(ESP, ECX);
    e.push(EAX);
    e.mov_rr(EAX, EDX);
    e.test_self(EAX);
    e.jcc(NE, ".L.lj_nonzero");
    e.mov_ri(EAX, 1);
    e.label(".L.lj_nonzero");
    e.ret();

    // __sys_write(fd, buf, n)
    e.label("__sys_write");
    e.global("__sys_write");
    e.push(EBP);
    e.mov_rr(EBP, ESP);
    e.push(EBX);
    e.mov_ri(EAX, 4);
    e.load(EBX, EBP, 8, 4);
    e.load(ECX, EBP, 12, 4);
    e.load(EDX, EBP, 16, 4);
    e.int80();
    e.pop(EBX);
    e.pop(EBP);
    e.ret();

    // __sys_read(fd, buf, n)
    e.label("__sys_read");
    e.global("__sys_read");
    e.push(EBP);
    e.mov_rr(EBP, ESP);
    e.push(EBX);
    e.mov_ri(EAX, 3);
    e.load(EBX, EBP, 8, 4);
    e.load(ECX, EBP, 12, 4);
    e.load(EDX, EBP, 16, 4);
    e.int80();
    e.pop(EBX);
    e.pop(EBP);
    e.ret();

    // __sys_lseek(fd, off, whence): the C library needs it for fseek/ftell
    e.label("__sys_lseek");
    e.global("__sys_lseek");
    e.push(EBP);
    e.mov_rr(EBP, ESP);
    e.push(EBX);
    e.mov_ri(EAX, 19);
    e.load(EBX, EBP, 8, 4);
    e.load(ECX, EBP, 12, 4);
    e.load(EDX, EBP, 16, 4);
    e.int80();
    e.pop(EBX);
    e.pop(EBP);
    e.ret();

    // __sys_open(path, flags): open(path, flags, 0666)
    e.label("__sys_open");
    e.global("__sys_open");
    e.push(EBP);
    e.mov_rr(EBP, ESP);
    e.push(EBX);
    e.mov_ri(EAX, 5);
    e.load(EBX, EBP, 8, 4);
    e.load(ECX, EBP, 12, 4);
    e.mov_ri(EDX, 438);
    e.int80();
    e.pop(EBX);
    e.pop(EBP);
    e.ret();

    // __sys_close(fd)
    e.label("__sys_close");
    e.global("__sys_close");
    e.push(EBP);
    e.mov_rr(EBP, ESP);
    e.push(EBX);
    e.mov_ri(EAX, 6);
    e.load(EBX, EBP, 8, 4);
    e.int80();
    e.pop(EBX);
    e.pop(EBP);
    e.ret();

    // __sys_unlink(path): unlinkat(AT_FDCWD, path, 0), i386 syscall 301
    e.label("__sys_unlink");
    e.global("__sys_unlink");
    e.push(EBP);
    e.mov_rr(EBP, ESP);
    e.push(EBX);
    e.mov_ri(EAX, 301);
    e.load(ECX, EBP, 8, 4);
    e.mov_ri(EBX, -100);
    e.mov_ri(EDX, 0);
    e.int80();
    e.pop(EBX);
    e.pop(EBP);
    e.ret();

    // __sys_rename(old, new): renameat(AT_FDCWD, old, AT_FDCWD, new), i386 syscall 302
    e.label("__sys_rename");
    e.global("__sys_rename");
    e.push(EBP);
    e.mov_rr(EBP, ESP);
    e.push(EBX);
    e.mov_ri(EAX, 302);
    e.load(ECX, EBP, 8, 4);
    e.load(ESI, EBP, 12, 4);
    e.mov_ri(EBX, -100);
    e.mov_ri(EDX, -100);
    e.int80();
    e.pop(EBX);
    e.pop(EBP);
    e.ret();

    // __sys_write_fd(fd, buf, n): forwards to __sys_write
    e.label("__sys_write_fd");
    e.global("__sys_write_fd");
    e.jmp("__sys_write");

    // __sys_brk: the built-in malloc uses a static heap, so return 0 here
    e.label("__sys_brk");
    e.global("__sys_brk");
    e.mov_ri(EAX, 0);
    e.ret();

    // __rcc_vla(n): reserve n bytes of stack, return the new stack pointer
    e.label("__rcc_vla");
    e.global("__rcc_vla");
    e.push(EBP);
    e.mov_rr(EBP, ESP);
    e.load(EAX, EBP, 8, 4);
    e.add_ri(EAX, 15);
    e.and_ri(EAX, -16);
    e.sub_rr(ESP, EAX);
    e.mov_rr(EAX, ESP);
    e.pop(EBP);
    e.ret();

    // printf(fmt, ...): under cdecl all variadic arguments are on the stack
    e.label("printf");
    e.global("printf");
    e.push(EBP);
    e.mov_rr(EBP, ESP);
    e.addr_of(EAX, "__rcc_regs");
    e.mov_ri(ECX, 0);
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_nreg");
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_stk");
    e.lea_esp(ECX, 12); // first variadic argument
    e.store(ECX, EAX, 0, 4);
    e.load(EAX, EBP, 8, 4);
    e.push(EAX);
    e.call("__rcc_vprintf2");
    e.add_ri(ESP, 4);
    e.pop(EBP);
    e.ret();

    // fprintf(f, fmt, ...): cdecl, the stream picks the fd, the rest is printf
    e.label("fprintf");
    e.global("fprintf");
    e.push(EBP);
    e.mov_rr(EBP, ESP);
    e.addr_of(EAX, "__rcc_regs");
    e.mov_ri(ECX, 0);
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_nreg");
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_stk");
    e.lea_esp(ECX, 16); // first variadic argument
    e.store(ECX, EAX, 0, 4);
    e.load(EAX, EBP, 12, 4);
    e.push(EAX); // fmt
    e.load(EAX, EBP, 8, 4);
    e.load(EAX, EAX, 0, 4); // the stream's fd is the first member of _RCC_FILE
    e.push(EAX); // fd
    e.call("__rcc_vfprintf2");
    e.add_ri(ESP, 8);
    e.pop(EBP);
    e.ret();

    // sprintf(buf, fmt, ...)
    e.label("sprintf");
    e.global("sprintf");
    e.push(EBP);
    e.mov_rr(EBP, ESP);
    e.addr_of(EAX, "__rcc_regs");
    e.mov_ri(ECX, 0);
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_nreg");
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_stk");
    e.lea_esp(ECX, 16);
    e.store(ECX, EAX, 0, 4);
    e.load(EAX, EBP, 12, 4);
    e.push(EAX); // fmt
    e.mov_ri(EAX, 2000000000);
    e.push(EAX); // cap
    e.load(EAX, EBP, 8, 4);
    e.push(EAX); // buf
    e.call("__rcc_format2");
    e.add_ri(ESP, 12);
    e.pop(EBP);
    e.ret();

    // snprintf(buf, n, fmt, ...)
    e.label("snprintf");
    e.global("snprintf");
    e.push(EBP);
    e.mov_rr(EBP, ESP);
    e.addr_of(EAX, "__rcc_regs");
    e.mov_ri(ECX, 0);
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_nreg");
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_stk");
    e.lea_esp(ECX, 20);
    e.store(ECX, EAX, 0, 4);
    e.load(EAX, EBP, 16, 4);
    e.push(EAX); // fmt
    e.load(EAX, EBP, 12, 4);
    e.push(EAX); // n
    e.load(EAX, EBP, 8, 4);
    e.push(EAX); // buf
    e.call("__rcc_format2");
    e.add_ri(ESP, 12);
    e.pop(EBP);
    e.ret();

    // scanf(fmt, ...): cdecl, all varargs on the stack
    e.label("scanf");
    e.global("scanf");
    e.push(EBP);
    e.mov_rr(EBP, ESP);
    e.addr_of(EAX, "__rcc_regs");
    e.mov_ri(ECX, 0);
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_nreg");
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_stk");
    e.lea_esp(ECX, 12);
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_scan_mode");
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_scan_src");
    e.store(ECX, EAX, 0, 4);
    e.load(EAX, EBP, 8, 4);
    e.push(EAX);
    e.call("__rcc_vscan");
    e.add_ri(ESP, 4);
    e.pop(EBP);
    e.ret();

    // sscanf(s, fmt, ...)
    e.label("sscanf");
    e.global("sscanf");
    e.push(EBP);
    e.mov_rr(EBP, ESP);
    e.addr_of(EAX, "__rcc_regs");
    e.mov_ri(ECX, 0);
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_nreg");
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_stk");
    e.lea_esp(ECX, 16);
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_scan_mode");
    e.mov_ri(ECX, 1);
    e.store(ECX, EAX, 0, 4);
    e.load(ECX, EBP, 8, 4);
    e.addr_of(EAX, "__rcc_scan_src");
    e.store(ECX, EAX, 0, 4);
    e.load(EAX, EBP, 12, 4);
    e.push(EAX);
    e.call("__rcc_vscan");
    e.add_ri(ESP, 4);
    e.pop(EBP);
    e.ret();

    // fscanf(f, fmt, ...)
    e.label("fscanf");
    e.global("fscanf");
    e.push(EBP);
    e.mov_rr(EBP, ESP);
    e.addr_of(EAX, "__rcc_regs");
    e.mov_ri(ECX, 0);
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_nreg");
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_stk");
    e.lea_esp(ECX, 16);
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_scan_mode");
    e.mov_ri(ECX, 2);
    e.store(ECX, EAX, 0, 4);
    e.load(ECX, EBP, 8, 4);
    e.addr_of(EAX, "__rcc_scan_src");
    e.store(ECX, EAX, 0, 4);
    e.load(EAX, EBP, 12, 4);
    e.push(EAX);
    e.call("__rcc_vscan");
    e.add_ri(ESP, 4);
    e.pop(EBP);
    e.ret();

    e.finish()
}

/// cdecl -> stdcall adapter: copy k stack arguments into the local frame,
/// switch stacks to call the imported function; the callee cleans up the copies
/// per stdcall, and we restore the cdecl frame on return. All kernel32 imports
/// on 32-bit Windows are stdcall, while our code generator emits cdecl calls.
fn win32_thunk(e: &mut X86, wrapper: &str, imp: &str, k: usize) {
    e.label(wrapper);
    e.global(wrapper);
    let local = (k as i64) * 4;
    e.push(EBP);
    e.mov_rr(EBP, ESP);
    if local > 0 {
        e.sub_ri(ESP, local as i32);
    }
    for i in 0..k {
        e.load(EAX, EBP, 8 + (i as i64) * 4, 4);
        e.store(EAX, EBP, -local + (i as i64) * 4, 4);
    }
    e.lea_ebp(EAX, -local);
    e.mov_rr(ESP, EAX);
    e.call_ind(imp);
    e.mov_rr(ESP, EBP);
    e.pop(EBP);
    e.ret();
}

/// Windows i386 (PE32) crt0: entry point mainCRTStartup, kernel32 forwarded
/// through the IAT; variadic argument reading is the same as i386 (cdecl stack passing).
pub fn crt_win32() -> Result<Object, String> {
    let mut e = X86::new();

    // mainCRTStartup: split the command line, call main(argc, argv), flush
    // stdout, ExitProcess(exit code)
    e.label("mainCRTStartup");
    e.global("mainCRTStartup");
    // this backend does not patch pointer initialisers, so stdin/stdout/stderr
    // have to be bound before main runs, exactly like the Linux i386 entry
    e.call("__rcc_stdio_setup");
    e.call_ind("__imp_GetCommandLineA");
    e.push(EAX);
    e.call("__rcc_build_args");
    e.add_ri(ESP, 4);
    e.addr_of(EAX, "__rcc_argv");
    e.load(EAX, EAX, 0, 4);
    e.push(EAX);
    e.addr_of(EAX, "__rcc_argc");
    e.load(EAX, EAX, 0, 4);
    e.push(EAX);
    e.call("main");
    e.add_ri(ESP, 8);
    e.push(EAX);
    e.call("__rcc_flush");
    e.pop(EAX);
    e.push(EAX);
    e.call_ind("__imp_ExitProcess");
    e.label(".L.win32_hang");
    e.jmp(".L.win32_hang");

    // _exit(code): flush then ExitProcess
    e.label("_exit");
    e.global("_exit");
    e.push(EBP);
    e.mov_rr(EBP, ESP);
    e.load(EAX, EBP, 8, 4);
    e.push(EAX);
    e.call("__rcc_flush");
    e.add_ri(ESP, 4);
    e.load(EAX, EBP, 8, 4);
    e.push(EAX);
    e.call_ind("__imp_ExitProcess");
    e.label(".L.win32_exit_hang");
    e.jmp(".L.win32_exit_hang");

    // __rcc_flush: flush the stdout handle, then sleep 1 ms
    e.label("__rcc_flush");
    e.global("__rcc_flush");
    e.push(EBP);
    e.mov_rr(EBP, ESP);
    e.push_ri(-11);
    e.call("__rcc_GetStdHandle");
    e.add_ri(ESP, 4);
    e.push(EAX);
    e.call("__rcc_FlushFileBuffers");
    e.add_ri(ESP, 4);
    e.push_ri(1);
    e.call("__rcc_Sleep");
    e.add_ri(ESP, 4);
    e.pop(EBP);
    e.ret();

    // setjmp(env): ebx, ebp, esi, edi, sp after the call, return address
    e.label("setjmp");
    e.global("setjmp");
    e.load(EAX, ESP, 4, 4);
    e.store(EBX, EAX, 0, 4);
    e.store(EBP, EAX, 4, 4);
    e.store(ESI, EAX, 8, 4);
    e.store(EDI, EAX, 12, 4);
    e.lea_esp(ECX, 4);
    e.store(ECX, EAX, 16, 4);
    e.load(ECX, ESP, 0, 4);
    e.store(ECX, EAX, 20, 4);
    e.mov_ri(EAX, 0);
    e.ret();

    // longjmp(env, val): restore the frame and return to the saved address
    e.label("longjmp");
    e.global("longjmp");
    e.load(EAX, ESP, 4, 4);
    e.load(EDX, ESP, 8, 4);
    e.load(EBX, EAX, 0, 4);
    e.load(EBP, EAX, 4, 4);
    e.load(ESI, EAX, 8, 4);
    e.load(EDI, EAX, 12, 4);
    e.load(ECX, EAX, 16, 4);
    e.load(EAX, EAX, 20, 4);
    e.mov_rr(ESP, ECX);
    e.push(EAX);
    e.mov_rr(EAX, EDX);
    e.test_self(EAX);
    e.jcc(NE, ".L.lj_nonzero_w32");
    e.mov_ri(EAX, 1);
    e.label(".L.lj_nonzero_w32");
    e.ret();

    // __sys_write(fd, buf, n): go through the stdout handle + WriteFile (LIBC's
    // putchar/puts and vprintf2 all pass through here)
    e.label("__sys_write");
    e.global("__sys_write");
    e.push(EBP);
    e.mov_rr(EBP, ESP);
    e.sub_ri(ESP, 8);
    e.push_ri(-11);
    e.call("__rcc_GetStdHandle");
    e.add_ri(ESP, 4);
    e.push_ri(0);
    e.lea_ebp(ECX, -4);
    e.push(ECX);
    e.load(ECX, EBP, 16, 4);
    e.push(ECX);
    e.load(ECX, EBP, 12, 4);
    e.push(ECX);
    e.push(EAX);
    e.call("__rcc_WriteFile");
    e.add_ri(ESP, 20);
    e.load(EAX, EBP, -4, 4);
    e.mov_rr(ESP, EBP);
    e.pop(EBP);
    e.ret();

    // stdcall adapter: the LIBC side calls by cdecl, and the imported functions clean up by stdcall
    win32_thunk(&mut e, "__rcc_GetStdHandle", "__imp_GetStdHandle", 1);
    win32_thunk(&mut e, "__rcc_WriteFile", "__imp_WriteFile", 5);
    win32_thunk(&mut e, "__rcc_ReadFile", "__imp_ReadFile", 5);
    win32_thunk(&mut e, "__rcc_CreateFileA", "__imp_CreateFileA", 7);
    win32_thunk(&mut e, "__rcc_CloseHandle", "__imp_CloseHandle", 1);
    win32_thunk(&mut e, "__rcc_FlushFileBuffers", "__imp_FlushFileBuffers", 1);
    win32_thunk(&mut e, "__rcc_Sleep", "__imp_Sleep", 1);
    win32_thunk(&mut e, "__rcc_DeleteFileA", "__imp_DeleteFileA", 1);
    win32_thunk(&mut e, "__rcc_MoveFileA", "__imp_MoveFileA", 2);
    win32_thunk(&mut e, "__rcc_SetFilePointer", "__imp_SetFilePointer", 4);
    win32_thunk(&mut e, "__rcc_GetLastError", "__imp_GetLastError", 0);
    win32_thunk(&mut e, "__rcc_GetTickCount64", "__imp_GetTickCount64", 0);
    win32_thunk(&mut e, "__rcc_GetEnvironmentStringsA", "__imp_GetEnvironmentStringsA", 0);

    // __rcc_vla(n): reserve n bytes of stack, return the new stack pointer
    e.label("__rcc_vla");
    e.global("__rcc_vla");
    e.push(EBP);
    e.mov_rr(EBP, ESP);
    e.load(EAX, EBP, 8, 4);
    e.add_ri(EAX, 15);
    e.and_ri(EAX, -16);
    e.sub_rr(ESP, EAX);
    e.mov_rr(EAX, ESP);
    e.pop(EBP);
    e.ret();

    // printf(fmt, ...): under cdecl all variadic arguments are on the stack
    e.label("printf");
    e.global("printf");
    e.push(EBP);
    e.mov_rr(EBP, ESP);
    e.addr_of(EAX, "__rcc_regs");
    e.mov_ri(ECX, 0);
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_nreg");
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_stk");
    e.lea_esp(ECX, 12); // first variadic argument
    e.store(ECX, EAX, 0, 4);
    e.load(EAX, EBP, 8, 4);
    e.push(EAX);
    e.call("__rcc_vprintf2");
    e.add_ri(ESP, 4);
    e.pop(EBP);
    e.ret();

    // fprintf(f, fmt, ...): cdecl, the stream picks the fd, the rest is printf
    e.label("fprintf");
    e.global("fprintf");
    e.push(EBP);
    e.mov_rr(EBP, ESP);
    e.addr_of(EAX, "__rcc_regs");
    e.mov_ri(ECX, 0);
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_nreg");
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_stk");
    e.lea_esp(ECX, 16); // first variadic argument
    e.store(ECX, EAX, 0, 4);
    e.load(EAX, EBP, 12, 4);
    e.push(EAX); // fmt
    e.load(EAX, EBP, 8, 4);
    e.load(EAX, EAX, 0, 4); // the stream's fd is the first member of _RCC_FILE
    e.push(EAX); // fd
    e.call("__rcc_vfprintf2");
    e.add_ri(ESP, 8);
    e.pop(EBP);
    e.ret();

    // sprintf(buf, fmt, ...)
    e.label("sprintf");
    e.global("sprintf");
    e.push(EBP);
    e.mov_rr(EBP, ESP);
    e.addr_of(EAX, "__rcc_regs");
    e.mov_ri(ECX, 0);
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_nreg");
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_stk");
    e.lea_esp(ECX, 16);
    e.store(ECX, EAX, 0, 4);
    e.load(EAX, EBP, 12, 4);
    e.push(EAX); // fmt
    e.mov_ri(EAX, 2000000000);
    e.push(EAX); // cap
    e.load(EAX, EBP, 8, 4);
    e.push(EAX); // buf
    e.call("__rcc_format2");
    e.add_ri(ESP, 12);
    e.pop(EBP);
    e.ret();

    // snprintf(buf, n, fmt, ...)
    e.label("snprintf");
    e.global("snprintf");
    e.push(EBP);
    e.mov_rr(EBP, ESP);
    e.addr_of(EAX, "__rcc_regs");
    e.mov_ri(ECX, 0);
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_nreg");
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_stk");
    e.lea_esp(ECX, 20);
    e.store(ECX, EAX, 0, 4);
    e.load(EAX, EBP, 16, 4);
    e.push(EAX); // fmt
    e.load(EAX, EBP, 12, 4);
    e.push(EAX); // n
    e.load(EAX, EBP, 8, 4);
    e.push(EAX); // buf
    e.call("__rcc_format2");
    e.add_ri(ESP, 12);
    e.pop(EBP);
    e.ret();

    // scanf(fmt, ...): cdecl, all varargs on the stack
    e.label("scanf");
    e.global("scanf");
    e.push(EBP);
    e.mov_rr(EBP, ESP);
    e.addr_of(EAX, "__rcc_regs");
    e.mov_ri(ECX, 0);
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_nreg");
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_stk");
    e.lea_esp(ECX, 12);
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_scan_mode");
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_scan_src");
    e.store(ECX, EAX, 0, 4);
    e.load(EAX, EBP, 8, 4);
    e.push(EAX);
    e.call("__rcc_vscan");
    e.add_ri(ESP, 4);
    e.pop(EBP);
    e.ret();

    // sscanf(s, fmt, ...)
    e.label("sscanf");
    e.global("sscanf");
    e.push(EBP);
    e.mov_rr(EBP, ESP);
    e.addr_of(EAX, "__rcc_regs");
    e.mov_ri(ECX, 0);
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_nreg");
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_stk");
    e.lea_esp(ECX, 16);
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_scan_mode");
    e.mov_ri(ECX, 1);
    e.store(ECX, EAX, 0, 4);
    e.load(ECX, EBP, 8, 4);
    e.addr_of(EAX, "__rcc_scan_src");
    e.store(ECX, EAX, 0, 4);
    e.load(EAX, EBP, 12, 4);
    e.push(EAX);
    e.call("__rcc_vscan");
    e.add_ri(ESP, 4);
    e.pop(EBP);
    e.ret();

    // fscanf(f, fmt, ...)
    e.label("fscanf");
    e.global("fscanf");
    e.push(EBP);
    e.mov_rr(EBP, ESP);
    e.addr_of(EAX, "__rcc_regs");
    e.mov_ri(ECX, 0);
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_nreg");
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_stk");
    e.lea_esp(ECX, 16);
    e.store(ECX, EAX, 0, 4);
    e.addr_of(EAX, "__rcc_scan_mode");
    e.mov_ri(ECX, 2);
    e.store(ECX, EAX, 0, 4);
    e.load(ECX, EBP, 8, 4);
    e.addr_of(EAX, "__rcc_scan_src");
    e.store(ECX, EAX, 0, 4);
    e.load(EAX, EBP, 12, 4);
    e.push(EAX);
    e.call("__rcc_vscan");
    e.add_ri(ESP, 4);
    e.pop(EBP);
    e.ret();

    e.finish()
}
