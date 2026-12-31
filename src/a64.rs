// AArch64 (ARM64) machine-code encoder + object file construction.
// Unlike the x86-64 side: here we don't emit assembly text and re-parse it, but emit instruction words directly,
// and branches/address loads leave patches that are resolved together at finish time. This removes one text round-trip.

use crate::assembler::{FixKind, Fixup, Object, SEC_BSS, SEC_DATA, SEC_RODATA, SEC_TEXT};
use std::collections::{BTreeMap, BTreeSet};

pub const X0: u32 = 0;
pub const X1: u32 = 1;
pub const X2: u32 = 2;
pub const X3: u32 = 3;
pub const X4: u32 = 4;
pub const X5: u32 = 5;
pub const X6: u32 = 6;
pub const X7: u32 = 7;
pub const X8: u32 = 8;
pub const X9: u32 = 9;
pub const X10: u32 = 10;
pub const X11: u32 = 11;
pub const X12: u32 = 12;
pub const X13: u32 = 13;
pub const D0: u32 = 0;
pub const D1: u32 = 1;
pub const D2: u32 = 2;
pub const X29: u32 = 29;
pub const X30: u32 = 30;
pub const SP: u32 = 31;
pub const XZR: u32 = 31;

pub const EQ: u8 = 0;
pub const NE: u8 = 1;
pub const LT: u8 = 11;
pub const LE: u8 = 13;
/// Unsigned comparison
pub const LO: u8 = 3;
pub const LS: u8 = 9;
pub const GT: u8 = 12;
pub const GE: u8 = 10;

enum Patch {
    B { at: usize, sym: String },
    BC { at: usize, sym: String, cond: u8 },
    BL { at: usize, sym: String },
    Addr { at: usize, sym: String },
}

pub struct A64 {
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

impl A64 {
    pub fn new() -> Self {
        A64 {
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

    /// sub sp, sp, x<rm> (SUB extended register, UXTX)
    pub fn sub_sp_reg(&mut self, rm: u32) {
        self.w(0xCB200000 | (rm << 16) | (0b011 << 13) | (31 << 5) | 31);
    }

    fn w(&mut self, word: u32) {
        self.text.extend_from_slice(&word.to_le_bytes());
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

    // ---------- Immediates and arithmetic ----------

    pub fn movz(&mut self, rd: u32, imm: u32, hw: u32) {
        self.w(0xD2800000 | ((hw & 3) << 21) | ((imm & 0xFFFF) << 5) | rd);
    }

    pub fn movk(&mut self, rd: u32, imm: u32, hw: u32) {
        self.w(0xF2800000 | ((hw & 3) << 21) | ((imm & 0xFFFF) << 5) | rd);
    }

    /// Load an arbitrary 64-bit constant into a register (movz + movk, at most four instructions)
    pub fn mov_imm(&mut self, rd: u32, v: i64) {
        let u = v as u64;
        let mut first = true;
        for i in 0..4u32 {
            let hw = ((u >> (16 * i)) & 0xFFFF) as u32;
            if hw != 0 || (i == 3 && first) {
                if first {
                    self.movz(rd, hw, i);
                    first = false;
                } else {
                    self.movk(rd, hw, i);
                }
            }
        }
        if first {
            self.movz(rd, 0, 0);
        }
    }

    pub fn mov_reg(&mut self, rd: u32, rm: u32) {
        // Register 31 is XZR in ORR but SP in ADD(imm); the different roles require separate encodings
        if rd == 31 || rm == 31 {
            self.w(0x91000000 | (rm << 5) | rd);
            return;
        }
        self.w(0xAA0003E0 | (rm << 16) | rd);
    }

    pub fn add_imm(&mut self, rd: u32, rn: u32, imm: u32) {
        self.w(0x91000000 | ((imm & 0xFFF) << 10) | (rn << 5) | rd);
    }

    pub fn sub_imm(&mut self, rd: u32, rn: u32, imm: u32) {
        self.w(0xD1000000 | ((imm & 0xFFF) << 10) | (rn << 5) | rd);
    }

    pub fn add_reg(&mut self, rd: u32, rn: u32, rm: u32) {
        self.w(0x8B000000 | (rm << 16) | (rn << 5) | rd);
    }

    /// sp -= v (v may exceed the 12-bit immediate; in the SUB register form Rd=31 is XZR, so it can't be used to change SP)
    pub fn sub_sp_imm(&mut self, v: u64) {
        let mut left = v;
        while left > 0 {
            let step = if left > 4095 { 4095 } else { left };
            self.sub_imm(SP, SP, step as u32);
            left -= step;
        }
    }

    pub fn sub_reg(&mut self, rd: u32, rn: u32, rm: u32) {
        self.w(0xCB000000 | (rm << 16) | (rn << 5) | rd);
    }

    pub fn mul(&mut self, rd: u32, rn: u32, rm: u32) {
        self.w(0x9B007C00 | (rm << 16) | (rn << 5) | rd);
    }

    pub fn udiv(&mut self, rd: u32, rn: u32, rm: u32) {
        self.w(0x9AC00800 | (rm << 16) | (rn << 5) | rd);
    }

    pub fn sdiv(&mut self, rd: u32, rn: u32, rm: u32) {
        self.w(0x9AC00C00 | (rm << 16) | (rn << 5) | rd);
    }

    /// rd = ra - rn * rm
    pub fn msub(&mut self, rd: u32, rn: u32, rm: u32, ra: u32) {
        self.w(0x9B008000 | (rm << 16) | (ra << 10) | (rn << 5) | rd);
    }

    pub fn and_reg(&mut self, rd: u32, rn: u32, rm: u32) {
        self.w(0x8A000000 | (rm << 16) | (rn << 5) | rd);
    }

    pub fn orr_reg(&mut self, rd: u32, rn: u32, rm: u32) {
        self.w(0xAA000000 | (rm << 16) | (rn << 5) | rd);
    }

    pub fn eor_reg(&mut self, rd: u32, rn: u32, rm: u32) {
        self.w(0xCA000000 | (rm << 16) | (rn << 5) | rd);
    }

    pub fn lslv(&mut self, rd: u32, rn: u32, rm: u32) {
        self.w(0x9AC02000 | (rm << 16) | (rn << 5) | rd);
    }

    pub fn lsrv(&mut self, rd: u32, rn: u32, rm: u32) {
        self.w(0x9AC02400 | (rm << 16) | (rn << 5) | rd);
    }

    pub fn asrv(&mut self, rd: u32, rn: u32, rm: u32) {
        self.w(0x9AC02800 | (rm << 16) | (rn << 5) | rd);
    }

    pub fn neg(&mut self, rd: u32, rm: u32) {
        self.w(0xCB0003E0 | (rm << 16) | rd);
    }

    pub fn mvn(&mut self, rd: u32, rm: u32) {
        self.w(0xAA2003E0 | (rm << 16) | rd);
    }

    pub fn cmp_reg(&mut self, rn: u32, rm: u32) {
        self.w(0xEB00001F | (rm << 16) | (rn << 5));
    }

    pub fn cmp_zero(&mut self, rn: u32) {
        self.w(0xF100001F | (rn << 5));
    }

    /// cset rd, cond
    pub fn cset(&mut self, rd: u32, cond: u8) {
        // CSINC condition inversion only needs to flip the lowest bit (AArch64 condition codes are paired bitwise)
        let inv = cond ^ 1;
        self.w(0x9A9F07E0 | ((inv as u32) << 12) | rd);
    }

    pub fn sxtb(&mut self, rd: u32, rn: u32) {
        self.w(0x93401C00 | (rn << 5) | rd);
    }

    pub fn sxth(&mut self, rd: u32, rn: u32) {
        self.w(0x93403C00 | (rn << 5) | rd);
    }

    pub fn sxtw(&mut self, rd: u32, rn: u32) {
        self.w(0x93407C00 | (rn << 5) | rd);
    }

    // ---------- Floating point (double) ----------

    /// fmov d, d (direct move between registers)
    pub fn fmov_d(&mut self, dd: u32, dn: u32) {
        self.w(0x1E604000 | (dn << 5) | dd);
    }

    /// fmov d, x — put a general-purpose register's bit pattern into a floating-point register
    pub fn fmov_d_x(&mut self, dd: u32, xn: u32) {
        self.w(0x9E670000 | (xn << 5) | dd);
    }

    /// fmov x, d — take the floating-point register's bit pattern
    pub fn fmov_x_d(&mut self, xd: u32, dn: u32) {
        self.w(0x9E660000 | (dn << 5) | xd);
    }

    pub fn fadd_d(&mut self, rd: u32, rn: u32, rm: u32) {
        self.w(0x1E602800 | (rm << 16) | (rn << 5) | rd);
    }

    pub fn fsub_d(&mut self, rd: u32, rn: u32, rm: u32) {
        self.w(0x1E603800 | (rm << 16) | (rn << 5) | rd);
    }

    pub fn fmul_d(&mut self, rd: u32, rn: u32, rm: u32) {
        self.w(0x1E600800 | (rm << 16) | (rn << 5) | rd);
    }

    pub fn fdiv_d(&mut self, rd: u32, rn: u32, rm: u32) {
        self.w(0x1E601800 | (rm << 16) | (rn << 5) | rd);
    }

    pub fn fcmp_d(&mut self, rn: u32, rm: u32) {
        self.w(0x1E602000 | (rm << 16) | (rn << 5) | 0);
    }

    pub fn fneg_d(&mut self, rd: u32, rn: u32) {
        self.w(0x1E614000 | (rn << 5) | rd);
    }

    pub fn fabs_d(&mut self, rd: u32, rn: u32) {
        self.w(0x1E60C000 | (rn << 5) | rd);
    }

    pub fn fsqrt_d(&mut self, rd: u32, rn: u32) {
        self.w(0x1E61C000 | (rn << 5) | rd);
    }

    /// scvtf d, x (signed integer to double)
    pub fn scvtf_d_x(&mut self, dd: u32, xn: u32) {
        self.w(0x9E620000 | (xn << 5) | dd);
    }

    /// fcvtzs x, d (double truncated to a signed integer)
    pub fn fcvtzs_x_d(&mut self, xd: u32, dn: u32) {
        self.w(0x9E780000 | (dn << 5) | xd);
    }

    pub fn ldr_d(&mut self, rt: u32, rn: u32, off: u32) {
        self.w(0xFD400000 | (((off / 8) & 0xFFF) << 10) | (rn << 5) | rt);
    }

    pub fn str_d(&mut self, rt: u32, rn: u32, off: u32) {
        self.w(0xFD000000 | (((off / 8) & 0xFFF) << 10) | (rn << 5) | rt);
    }

    // ---------- Loads and stores ----------

    pub fn ldr_x(&mut self, rt: u32, rn: u32, off: u32) {
        self.w(0xF9400000 | (((off / 8) & 0xFFF) << 10) | (rn << 5) | rt);
    }

    pub fn str_x(&mut self, rt: u32, rn: u32, off: u32) {
        self.w(0xF9000000 | (((off / 8) & 0xFFF) << 10) | (rn << 5) | rt);
    }

    pub fn ldr_w(&mut self, rt: u32, rn: u32, off: u32) {
        self.w(0xB9400000 | (((off / 4) & 0xFFF) << 10) | (rn << 5) | rt);
    }

    pub fn str_w(&mut self, rt: u32, rn: u32, off: u32) {
        self.w(0xB9000000 | (((off / 4) & 0xFFF) << 10) | (rn << 5) | rt);
    }

    pub fn ldrb(&mut self, rt: u32, rn: u32, off: u32) {
        self.w(0x39400000 | ((off & 0xFFF) << 10) | (rn << 5) | rt);
    }

    pub fn strb(&mut self, rt: u32, rn: u32, off: u32) {
        self.w(0x39000000 | ((off & 0xFFF) << 10) | (rn << 5) | rt);
    }

    pub fn ldrh(&mut self, rt: u32, rn: u32, off: u32) {
        self.w(0x79400000 | (((off / 2) & 0xFFF) << 10) | (rn << 5) | rt);
    }

    pub fn strh(&mut self, rt: u32, rn: u32, off: u32) {
        self.w(0x79000000 | (((off / 2) & 0xFFF) << 10) | (rn << 5) | rt);
    }

    /// 32-bit load sign-extended to 64 bits
    pub fn ldrsw(&mut self, rt: u32, rn: u32, off: u32) {
        self.w(0xB9800000 | (((off / 4) & 0xFFF) << 10) | (rn << 5) | rt);
    }

    pub fn ldrsb(&mut self, rt: u32, rn: u32, off: u32) {
        self.w(0x39800000 | ((off & 0xFFF) << 10) | (rn << 5) | rt);
    }

    pub fn ldrsh(&mut self, rt: u32, rn: u32, off: u32) {
        self.w(0x79800000 | (((off / 2) & 0xFFF) << 10) | (rn << 5) | rt);
    }

    /// stp rt, rt2, [rn, #-16]!
    pub fn stp_pre(&mut self, rt: u32, rt2: u32, rn: u32) {
        self.w(0xA9800000 | (((-2i32) as u32 & 0x7F) << 15) | (rt2 << 10) | (rn << 5) | rt);
    }

    /// ldp rt, rt2, [rn], #16
    pub fn ldp_post(&mut self, rt: u32, rt2: u32, rn: u32) {
        self.w(0xA8C00000 | ((2u32 & 0x7F) << 15) | (rt2 << 10) | (rn << 5) | rt);
    }

    // ---------- Branches and addresses ----------

    pub fn b(&mut self, sym: &str) {
        let at = self.text.len();
        self.w(0x14000000);
        self.patches.push(Patch::B {
            at,
            sym: sym.to_string(),
        });
    }

    pub fn b_cond(&mut self, cond: u8, sym: &str) {
        let at = self.text.len();
        self.w(0x54000000 | cond as u32);
        self.patches.push(Patch::BC {
            at,
            sym: sym.to_string(),
            cond,
        });
    }

    /// blr rn: indirect call
    pub fn blr(&mut self, rn: u32) {
        self.w(0xD63F0000 | (rn << 5));
    }

    pub fn bl(&mut self, sym: &str) {
        let at = self.text.len();
        self.w(0x94000000);
        self.patches.push(Patch::BL {
            at,
            sym: sym.to_string(),
        });
    }

    pub fn ret(&mut self) {
        self.w(0xD65F03C0);
    }

    pub fn svc(&mut self) {
        self.w(0xD4000001);
    }

    /// brk #0: trap (used by `__builtin_unreachable`).
    pub fn brk0(&mut self) {
        self.w(0xD4200000);
    }

    /// stp rt, rt2, [rn, #off]
    pub fn stp_off(&mut self, rt: u32, rt2: u32, rn: u32, off: u32) {
        self.w(0xA9000000 | (((off / 8) & 0x7F) << 15) | (rt2 << 10) | (rn << 5) | rt);
    }

    /// ldp rt, rt2, [rn, #off]
    pub fn ldp_off(&mut self, rt: u32, rt2: u32, rn: u32, off: u32) {
        self.w(0xA9400000 | (((off / 8) & 0x7F) << 15) | (rt2 << 10) | (rn << 5) | rt);
    }

    /// rd = symbol address (adrp + add), resolved by the linker
    pub fn addr_of(&mut self, rd: u32, sym: &str) {
        let at = self.text.len();
        self.w(0x90000000 | rd); // adrp rd, sym
        self.w(0x91000000 | (rd << 5) | rd); // add rd, rd, :lo12:sym
        self.patches.push(Patch::Addr {
            at,
            sym: sym.to_string(),
        });
    }

    /// Compute the local-variable/argument address into rd: rd = x29 + off
    pub fn local_addr(&mut self, rd: u32, off: i64) {
        if off <= 0 && -off <= 4095 {
            self.sub_imm(rd, X29, (-off) as u32);
        } else if off > 0 && off <= 4095 {
            self.add_imm(rd, X29, off as u32);
        } else {
            self.mov_imm(X9, off);
            self.add_reg(rd, X29, X9);
        }
    }

    // ---------- Data ----------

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

    pub fn unglobal(&mut self, name: &str) {
        self.globals.remove(name);
    }

    /// Write an 8-byte address pointing to a symbol into a global variable's data area (.quad sym)
    pub fn data_abs64(&mut self, name: &str, off: usize, sym: &str) {
        let base = *self.labels.get(name).unwrap_or(&0);
        self.fixups.push(Fixup {
            sec: SEC_DATA,
            off: base + off as u64,
            sym: sym.to_string(),
            kind: FixKind::Abs64,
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

    // ---------- Finalization ----------

    pub fn finish(mut self) -> Result<Object, String> {
        let mut fixups = std::mem::take(&mut self.fixups);
        for p in &self.patches {
            match p {
                Patch::B { at, sym } | Patch::BC { at, sym, .. } => {
                    let target = match self.labels.get(sym) {
                        Some(t) => *t as i64,
                        None => {
                            return Err(format!("undefined local label '{}'", sym));
                        }
                    };
                    let delta = target - *at as i64;
                    let word = u32::from_le_bytes(self.text[*at..*at + 4].try_into().unwrap());
                    match p {
                        Patch::B { .. } => {
                            if delta % 4 != 0 || delta.abs() > (1 << 27) {
                                return Err(format!("branch out of range to '{}'", sym));
                            }
                            let imm = ((delta >> 2) as u32) & 0x03FF_FFFF;
                            let nw = (word & 0xFC00_0000) | imm;
                            self.text[*at..*at + 4].copy_from_slice(&nw.to_le_bytes());
                        }
                        Patch::BC { cond, .. } => {
                            if delta % 4 != 0 || delta.abs() > (1 << 20) {
                                return Err(format!("branch out of range to '{}'", sym));
                            }
                            let imm = (((delta >> 2) as u32) & 0x7FFFF) << 5;
                            let nw = (word & 0xFF00_001F) | imm | (*cond as u32);
                            self.text[*at..*at + 4].copy_from_slice(&nw.to_le_bytes());
                        }
                        _ => unreachable!(),
                    }
                }
                Patch::BL { at, sym } => {
                    if let Some(t) = self.labels.get(sym) {
                        let delta = *t as i64 - *at as i64;
                        if delta % 4 != 0 || delta.abs() > (1 << 27) {
                            return Err(format!("call out of range to '{}'", sym));
                        }
                        let word =
                            u32::from_le_bytes(self.text[*at..*at + 4].try_into().unwrap());
                        let imm = ((delta >> 2) as u32) & 0x03FF_FFFF;
                        let nw = (word & 0xFC00_0000) | imm;
                        self.text[*at..*at + 4].copy_from_slice(&nw.to_le_bytes());
                    } else {
                        fixups.push(Fixup {
                            sec: SEC_TEXT,
                            off: *at as u64,
                            sym: sym.clone(),
                            kind: FixKind::A64Call26,
                            addend: 0,
                        });
                    }
                }
                Patch::Addr { at, sym } => {
                    fixups.push(Fixup {
                        sec: SEC_TEXT,
                        off: *at as u64,
                        sym: sym.clone(),
                        kind: FixKind::A64AdrpHi21,
                        addend: 0,
                    });
                    fixups.push(Fixup {
                        sec: SEC_TEXT,
                        off: *at as u64 + 4,
                        sym: sym.clone(),
                        kind: FixKind::A64AddLo12,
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
/// Linux / Android common startup code + system calls + variadic wrappers.
/// All machine code is emitted directly by this file's encoder, without going through assembly text.
/// System call numbers: one set each for Linux/Android and Darwin
pub struct SysNums {
    pub write: u32,
    pub read: u32,
    pub exit: u32,
    pub brk: Option<u32>,
    /// The openat syscall number (aarch64 has no open, only openat)
    pub openat: u32,
    pub close: u32,
    /// lseek was in the original syscall table on every Linux architecture
    pub lseek: u32,
}

pub const SYS_LINUX: SysNums = SysNums {
    write: 64,
    read: 63,
    exit: 93,
    brk: Some(214),
    openat: 56,
    close: 57,
    lseek: 62,
};
pub const SYS_DARWIN: SysNums = SysNums {
    write: 0x2000004,
    read: 0x2000003,
    exit: 0x2000001,
    brk: None,
    openat: 0x2000038,
    close: 0x2000006,
    lseek: 0x20000C7,
};

pub fn crt() -> Result<Object, String> {
    crt_sys(&SYS_LINUX)
}

pub fn crt_sys(sys: &SysNums) -> Result<Object, String> {
    let mut e = A64::new();

    // ---- Entry ----
    e.label("_start");
    e.global("_start");
    // The initial SP provided by the kernel/qemu lands at the end of the image,
    // right on top of the global array at the end of bss; so we carve out our own 1 MiB stack here and switch to it.
    e.bss_global("__rcc_stack", 1 << 20, 16);
    e.ldr_x(X0, SP, 0); // argc
    e.add_imm(X1, SP, 8); // argv
    e.addr_of(X10, "__rcc_stack");
    e.mov_imm(X9, 1 << 20);
    e.add_reg(X10, X10, X9);
    e.add_imm(SP, X10, 0); // sp = __rcc_stack + 1MiB (in the ADD immediate form Rd=31 is SP)
    // stdin/stdout/stderr are plain file-scope pointers, and this backend does
    // not patch pointer initialisers, so the C startup has to install them.
    e.bl("__rcc_stdio_setup");
    e.bl("main");
    e.bl("exit");
    e.label(".L.a64_hang");
    e.b(".L.a64_hang");

    e.label("_exit");
    e.global("_exit");
    e.mov_imm(X8, sys.exit as i64);
    e.svc();

    // setjmp(x0 = env): x19..x28, x29, x30, sp
    e.label("setjmp");
    e.global("setjmp");
    for i in 0..10u32 {
        e.str_x(19 + i, X0, 8 * i);
    }
    e.str_x(X29, X0, 80);
    e.str_x(X30, X0, 88);
    e.add_imm(X1, SP, 0);
    e.str_x(X1, X0, 96);
    e.mov_imm(X0, 0);
    e.ret();

    // longjmp(x0 = env, x1 = value)
    e.label("longjmp");
    e.global("longjmp");
    for i in 0..10u32 {
        e.ldr_x(19 + i, X0, 8 * i);
    }
    e.ldr_x(X29, X0, 80);
    e.ldr_x(X30, X0, 88);
    e.ldr_x(X2, X0, 96);
    e.mov_reg(X0, X1);
    e.cmp_zero(X0);
    e.b_cond(NE, ".L.a64_lj_nonzero");
    e.mov_imm(X0, 1);
    e.label(".L.a64_lj_nonzero");
    e.add_imm(SP, X2, 0);
    e.ret();

    // __rcc_vla(x0 = bytes): reserve the rounded size on the stack and return
    // the new stack pointer
    e.label("__sys_write");
    e.global("__sys_write");
    e.mov_imm(X8, sys.write as i64);
    e.svc();
    e.ret();

    e.label("__sys_read");
    e.global("__sys_read");
    e.mov_imm(X8, sys.read as i64);
    e.svc();
    e.ret();

    // lseek(fd, off, whence): the C library needs it for fseek/ftell
    e.label("__sys_lseek");
    e.global("__sys_lseek");
    e.mov_imm(X8, sys.lseek as i64);
    e.svc();
    e.ret();

    // openat(AT_FDCWD, path, flags, 0666)
    e.label("__sys_open");
    e.global("__sys_open");
    e.mov_reg(X2, X1);
    e.mov_reg(X1, X0);
    e.mov_imm(X0, -100);
    e.mov_imm(X3, 438);
    e.mov_imm(X8, sys.openat as i64);
    e.svc();
    e.ret();

    e.label("__sys_close");
    e.global("__sys_close");
    e.mov_imm(X8, sys.close as i64);
    e.svc();
    e.ret();

    // unlinkat(AT_FDCWD, path, 0): x1=path, x0=-100, x2=0, x8=35
    e.label("__sys_unlink");
    e.global("__sys_unlink");
    e.mov_reg(X1, X0);
    e.mov_imm(X0, -100);
    e.mov_imm(X2, 0);
    e.mov_imm(X8, 35);
    e.svc();
    e.ret();

    // renameat(AT_FDCWD, old, AT_FDCWD, new): x0=-100, x1=old, x2=-100, x3=new, x8=38
    e.label("__sys_rename");
    e.global("__sys_rename");
    e.mov_reg(X3, X1);
    e.mov_reg(X1, X0);
    e.mov_imm(X2, -100);
    e.mov_imm(X0, -100);
    e.mov_imm(X8, 38);
    e.svc();
    e.ret();

    e.label("__sys_write_fd");
    e.global("__sys_write_fd");
    e.mov_imm(X8, sys.write as i64);
    e.svc();
    e.ret();

    e.label("__sys_brk");
    e.global("__sys_brk");
    match sys.brk {
        Some(n) => {
            e.mov_imm(X8, n as i64);
            e.svc();
        }
        // Darwin has no brk; the built-in malloc uses a static heap, so just return here
        None => {
            e.mov_imm(X0, 0);
        }
    }
    e.ret();

    // ---- printf(fmt, ...) ----
    e.label("printf");
    e.global("printf");
    e.stp_pre(X29, X30, SP);
    e.mov_reg(X29, SP);
    e.sub_imm(SP, SP, 80);
    e.stp_off(X1, X2, SP, 0);
    e.stp_off(X3, X4, SP, 16);
    e.stp_off(X5, X6, SP, 32);
    e.str_x(7, SP, 48);
    e.addr_of(X9, "__rcc_fregs");
    e.str_d(0, X9, 0);
    e.str_d(1, X9, 8);
    e.str_d(2, X9, 16);
    e.str_d(3, X9, 24);
    e.str_d(4, X9, 32);
    e.str_d(5, X9, 40);
    e.str_d(6, X9, 48);
    e.str_d(7, X9, 56);
    e.addr_of(X9, "__rcc_nfreg");
    e.mov_imm(X10, 8);
    e.str_w(X10, X9, 0);
    e.addr_of(X9, "__rcc_regs");
    e.mov_reg(X10, SP);
    e.str_x(X10, X9, 0);
    e.addr_of(X9, "__rcc_nreg");
    e.mov_imm(X10, 7);
    e.str_w(X10, X9, 0);
    e.addr_of(X9, "__rcc_stk");
    e.add_imm(X10, X29, 16);
    e.str_x(X10, X9, 0);
    e.bl("__rcc_vprintf2");
    e.mov_reg(SP, X29);
    e.ldp_post(X29, X30, SP);
    e.ret();

    // ---- fprintf(f, fmt, ...): same walk as printf, but the stream picks fd ----
    e.label("fprintf");
    e.global("fprintf");
    e.stp_pre(X29, X30, SP);
    e.mov_reg(X29, SP);
    e.sub_imm(SP, SP, 96);
    e.str_x(X0, SP, 64); // FILE *
    e.str_x(X1, SP, 72); // fmt
    e.stp_off(X2, X3, SP, 0);
    e.stp_off(X4, X5, SP, 16);
    e.str_x(6, SP, 32);
    e.str_x(7, SP, 40);
    e.addr_of(X9, "__rcc_fregs");
    e.str_d(0, X9, 0);
    e.str_d(1, X9, 8);
    e.str_d(2, X9, 16);
    e.str_d(3, X9, 24);
    e.str_d(4, X9, 32);
    e.str_d(5, X9, 40);
    e.str_d(6, X9, 48);
    e.str_d(7, X9, 56);
    e.addr_of(X9, "__rcc_nfreg");
    e.mov_imm(X10, 8);
    e.str_w(X10, X9, 0);
    e.addr_of(X9, "__rcc_regs");
    e.mov_reg(X10, SP);
    e.str_x(X10, X9, 0);
    e.addr_of(X9, "__rcc_nreg");
    e.mov_imm(X10, 6);
    e.str_w(X10, X9, 0);
    e.addr_of(X9, "__rcc_stk");
    e.add_imm(X10, X29, 16);
    e.str_x(X10, X9, 0);
    e.ldr_x(X0, SP, 64);
    e.ldr_w(X0, X0, 0); // the stream's fd is the first member of _RCC_FILE
    e.ldr_x(X1, SP, 72);
    e.bl("__rcc_vfprintf2");
    e.mov_reg(SP, X29);
    e.ldp_post(X29, X30, SP);
    e.ret();

    // ---- sprintf(buf, fmt, ...) ----
    e.label("sprintf");
    e.global("sprintf");
    e.stp_pre(X29, X30, SP);
    e.mov_reg(X29, SP);
    e.sub_imm(SP, SP, 96);
    e.str_x(X0, SP, 80);
    e.str_x(X1, SP, 88);
    e.stp_off(X2, X3, SP, 0);
    e.stp_off(X4, X5, SP, 16);
    e.stp_off(X6, 7, SP, 32);
    e.addr_of(X9, "__rcc_fregs");
    e.str_d(0, X9, 0);
    e.str_d(1, X9, 8);
    e.str_d(2, X9, 16);
    e.str_d(3, X9, 24);
    e.str_d(4, X9, 32);
    e.str_d(5, X9, 40);
    e.str_d(6, X9, 48);
    e.str_d(7, X9, 56);
    e.addr_of(X9, "__rcc_nfreg");
    e.mov_imm(X10, 8);
    e.str_w(X10, X9, 0);
    e.addr_of(X9, "__rcc_regs");
    e.mov_reg(X10, SP);
    e.str_x(X10, X9, 0);
    e.addr_of(X9, "__rcc_nreg");
    e.mov_imm(X10, 6);
    e.str_w(X10, X9, 0);
    e.addr_of(X9, "__rcc_stk");
    e.add_imm(X10, X29, 16);
    e.str_x(X10, X9, 0);
    e.ldr_x(X0, SP, 80);
    e.mov_imm(X1, 2000000000);
    e.ldr_x(X2, SP, 88);
    e.bl("__rcc_format2");
    e.mov_reg(SP, X29);
    e.ldp_post(X29, X30, SP);
    e.ret();

    // ---- snprintf(buf, cap, fmt, ...) ----
    e.label("snprintf");
    e.global("snprintf");
    e.stp_pre(X29, X30, SP);
    e.mov_reg(X29, SP);
    e.sub_imm(SP, SP, 96);
    e.str_x(X0, SP, 72);
    e.str_x(X1, SP, 80);
    e.str_x(X2, SP, 88);
    e.stp_off(X3, X4, SP, 0);
    e.stp_off(X5, X6, SP, 16);
    e.str_x(7, SP, 32);
    e.addr_of(X9, "__rcc_fregs");
    e.str_d(0, X9, 0);
    e.str_d(1, X9, 8);
    e.str_d(2, X9, 16);
    e.str_d(3, X9, 24);
    e.str_d(4, X9, 32);
    e.str_d(5, X9, 40);
    e.str_d(6, X9, 48);
    e.str_d(7, X9, 56);
    e.addr_of(X9, "__rcc_nfreg");
    e.mov_imm(X10, 8);
    e.str_w(X10, X9, 0);
    e.addr_of(X9, "__rcc_regs");
    e.mov_reg(X10, SP);
    e.str_x(X10, X9, 0);
    e.addr_of(X9, "__rcc_nreg");
    e.mov_imm(X10, 5);
    e.str_w(X10, X9, 0);
    e.addr_of(X9, "__rcc_stk");
    e.add_imm(X10, X29, 16);
    e.str_x(X10, X9, 0);
    e.ldr_x(X0, SP, 72);
    e.ldr_x(X1, SP, 80);
    e.ldr_x(X2, SP, 88);
    e.bl("__rcc_format2");
    e.mov_reg(SP, X29);
    e.ldp_post(X29, X30, SP);
    e.ret();

    // ---- scanf(fmt, ...) ----
    e.label("scanf");
    e.global("scanf");
    e.stp_pre(X29, X30, SP);
    e.mov_reg(X29, SP);
    e.sub_imm(SP, SP, 80);
    e.stp_off(X1, X2, SP, 0);
    e.stp_off(X3, X4, SP, 16);
    e.stp_off(X5, X6, SP, 32);
    e.str_x(7, SP, 48);
    e.addr_of(X9, "__rcc_regs");
    e.mov_reg(X10, SP);
    e.str_x(X10, X9, 0);
    e.addr_of(X9, "__rcc_nreg");
    e.mov_imm(X10, 7);
    e.str_w(X10, X9, 0);
    e.addr_of(X9, "__rcc_stk");
    e.add_imm(X10, X29, 16);
    e.str_x(X10, X9, 0);
    e.addr_of(X9, "__rcc_scan_mode");
    e.mov_imm(X10, 0);
    e.str_w(X10, X9, 0);
    e.addr_of(X9, "__rcc_scan_src");
    e.mov_imm(X10, 0);
    e.str_x(X10, X9, 0);
    e.bl("__rcc_vscan");
    e.mov_reg(SP, X29);
    e.ldp_post(X29, X30, SP);
    e.ret();

    // ---- sscanf(s, fmt, ...) ----
    e.label("sscanf");
    e.global("sscanf");
    e.stp_pre(X29, X30, SP);
    e.mov_reg(X29, SP);
    e.sub_imm(SP, SP, 80);
    e.stp_off(X2, X3, SP, 0);
    e.stp_off(X4, X5, SP, 16);
    e.stp_off(X6, X7, SP, 32);
    e.addr_of(X9, "__rcc_regs");
    e.mov_reg(X10, SP);
    e.str_x(X10, X9, 0);
    e.addr_of(X9, "__rcc_nreg");
    e.mov_imm(X10, 6);
    e.str_w(X10, X9, 0);
    e.addr_of(X9, "__rcc_stk");
    e.add_imm(X10, X29, 16);
    e.str_x(X10, X9, 0);
    e.addr_of(X9, "__rcc_scan_mode");
    e.mov_imm(X10, 1);
    e.str_w(X10, X9, 0);
    e.addr_of(X9, "__rcc_scan_src");
    e.str_x(X0, X9, 0);
    e.mov_reg(X0, X1);
    e.bl("__rcc_vscan");
    e.mov_reg(SP, X29);
    e.ldp_post(X29, X30, SP);
    e.ret();

    // ---- fscanf(f, fmt, ...) ----
    e.label("fscanf");
    e.global("fscanf");
    e.stp_pre(X29, X30, SP);
    e.mov_reg(X29, SP);
    e.sub_imm(SP, SP, 80);
    e.stp_off(X2, X3, SP, 0);
    e.stp_off(X4, X5, SP, 16);
    e.stp_off(X6, X7, SP, 32);
    e.addr_of(X9, "__rcc_regs");
    e.mov_reg(X10, SP);
    e.str_x(X10, X9, 0);
    e.addr_of(X9, "__rcc_nreg");
    e.mov_imm(X10, 6);
    e.str_w(X10, X9, 0);
    e.addr_of(X9, "__rcc_stk");
    e.add_imm(X10, X29, 16);
    e.str_x(X10, X9, 0);
    e.addr_of(X9, "__rcc_scan_mode");
    e.mov_imm(X10, 2);
    e.str_w(X10, X9, 0);
    e.addr_of(X9, "__rcc_scan_src");
    e.str_x(X0, X9, 0);
    e.mov_reg(X0, X1);
    e.bl("__rcc_vscan");
    e.mov_reg(SP, X29);
    e.ldp_post(X29, X30, SP);
    e.ret();

    e.finish()
}
