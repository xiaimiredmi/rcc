// ARMv7 (A32) machine-code encoder + ELF object file construction.
// Structure aligned with a64.rs: emit instruction words directly, leave patches for branches/address loads, resolve them together at finish time.
// AAPCS hard float (VFPv3), Linux EABI system calls: r7 holds the syscall number, svc 0.

use crate::assembler::{FixKind, Fixup, Object, SEC_BSS, SEC_DATA, SEC_RODATA, SEC_TEXT};
use std::collections::{BTreeMap, BTreeSet};

pub const R0: u32 = 0;
pub const R1: u32 = 1;
pub const R2: u32 = 2;
pub const R3: u32 = 3;
pub const R4: u32 = 4;
pub const R5: u32 = 5;
pub const R6: u32 = 6;
pub const R7: u32 = 7;
pub const R8: u32 = 8;
pub const R9: u32 = 9;
pub const R10: u32 = 10;
pub const R11: u32 = 11;
pub const R12: u32 = 12;
pub const SP: u32 = 13;
pub const LR: u32 = 14;
pub const PC: u32 = 15;

pub const D0: u32 = 0;
pub const D1: u32 = 1;
pub const D2: u32 = 2;
pub const D3: u32 = 3;
pub const D4: u32 = 4;
pub const D5: u32 = 5;
pub const D6: u32 = 6;
pub const D7: u32 = 7;

// Condition codes
pub const EQ: u8 = 0;
pub const NE: u8 = 1;
pub const CS: u8 = 2;
pub const CC: u8 = 3;
pub const MI: u8 = 4;
pub const PL: u8 = 5;
pub const VS: u8 = 6;
pub const VC: u8 = 7;
pub const HI: u8 = 8;
pub const LS: u8 = 9;
pub const GE: u8 = 10;
pub const LT: u8 = 11;
pub const GT: u8 = 12;
pub const LE: u8 = 13;
pub const AL: u8 = 14;

// DP opcodes
const OP_AND: u32 = 0;
const OP_EOR: u32 = 1;
const OP_SUB: u32 = 2;
const OP_RSB: u32 = 3;
const OP_ADD: u32 = 4;
const OP_ORR: u32 = 12;
const OP_MOV: u32 = 13;
const OP_MVN: u32 = 15;
const OP_CMP: u32 = 11;

enum Patch {
    B { at: usize, sym: String, cond: u8 },
    BL { at: usize, sym: String },
    Addr { at: usize, sym: String },
}

pub struct A32 {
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

impl A32 {
    pub fn new() -> Self {
        A32 {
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

    pub fn w(&mut self, word: u32) {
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

    // ---------- Immediates and arithmetic (register form) ----------

    fn dp_reg(&mut self, op: u32, rd: u32, rn: u32, rm: u32) {
        self.w(0xE0000000 | (op << 21) | (rn << 16) | (rd << 12) | rm);
    }

    fn dp_imm(&mut self, op: u32, rd: u32, rn: u32, imm: u32) {
        self.w(0xE2000000 | (op << 21) | (rn << 16) | (rd << 12) | (imm & 0xFF));
    }

    /// A32 shifted-immediate operand: returns the 12-bit shifter (rot<<8 | imm8), or None if not encodable.
    /// The hardware restores the immediate as imm8 ROR(2*rot), so imm8 = imm ROL(2*rot).
    fn enc_shifter(imm: u32) -> Option<u32> {
        for rot in 0..16 {
            let m = imm.rotate_left(2 * rot);
            if m <= 0xFF {
                return Some((rot << 8) | m);
            }
        }
        None
    }

    pub fn movw(&mut self, rd: u32, imm: u32) {
        self.w(0xE3000000 | ((imm >> 12) << 16) | (rd << 12) | (imm & 0xFFF));
    }

    pub fn movt(&mut self, rd: u32, imm: u32) {
        self.w(0xE3400000 | ((imm >> 12) << 16) | (rd << 12) | (imm & 0xFFF));
    }

    /// Load an arbitrary 32-bit constant into a register (movw + movt)
    pub fn mov_imm(&mut self, rd: u32, v: i64) {
        let u = v as u32;
        self.movw(rd, u & 0xFFFF);
        self.movt(rd, (u >> 16) & 0xFFFF);
    }

    pub fn mov_reg(&mut self, rd: u32, rm: u32) {
        self.w(0xE1A00000 | (rd << 12) | rm);
    }

    pub fn add_imm(&mut self, rd: u32, rn: u32, imm: u32) {
        match Self::enc_shifter(imm) {
            Some(s) => self.w(0xE2800000 | (rn << 16) | (rd << 12) | s),
            None => {
                self.mov_imm(R12, imm as i64);
                self.add_reg(rd, rn, R12);
            }
        }
    }

    pub fn sub_imm(&mut self, rd: u32, rn: u32, imm: u32) {
        match Self::enc_shifter(imm) {
            Some(s) => self.w(0xE2400000 | (rn << 16) | (rd << 12) | s),
            None => {
                self.mov_imm(R12, imm as i64);
                self.sub_reg(rd, rn, R12);
            }
        }
    }

    pub fn add_reg(&mut self, rd: u32, rn: u32, rm: u32) {
        self.dp_reg(OP_ADD, rd, rn, rm);
    }

    pub fn sub_reg(&mut self, rd: u32, rn: u32, rm: u32) {
        self.dp_reg(OP_SUB, rd, rn, rm);
    }

    pub fn and_reg(&mut self, rd: u32, rn: u32, rm: u32) {
        self.dp_reg(OP_AND, rd, rn, rm);
    }

    pub fn orr_reg(&mut self, rd: u32, rn: u32, rm: u32) {
        self.dp_reg(OP_ORR, rd, rn, rm);
    }

    pub fn eor_reg(&mut self, rd: u32, rn: u32, rm: u32) {
        self.dp_reg(OP_EOR, rd, rn, rm);
    }

    pub fn mul(&mut self, rd: u32, rn: u32, rm: u32) {
        // MUL Rd, Rn, Rm: Rd in 19-16, Rm in 11-8, Rn in 3-0, fixed 1001 in 7-4.
        self.w(0xE0000090 | (rd << 16) | (rm << 8) | rn);
    }

    pub fn udiv(&mut self, rd: u32, rn: u32, rm: u32) {
        // Rd in 19-16, Ra=15 in 15-12, Rm in 11-8, Rn in 3-0.
        self.w(0xE730F010 | (rd << 16) | (rm << 8) | rn);
    }

    pub fn sdiv(&mut self, rd: u32, rn: u32, rm: u32) {
        self.w(0xE710F010 | (rd << 16) | (rm << 8) | rn);
    }

    pub fn neg(&mut self, rd: u32, rm: u32) {
        // RSB rd, rm, #0
        self.w(0xE2600000 | (rm << 16) | (rd << 12));
    }

    pub fn mvn(&mut self, rd: u32, rm: u32) {
        self.dp_reg(OP_MVN, rd, 0, rm);
    }

    pub fn cmp_reg(&mut self, rn: u32, rm: u32) {
        self.w(0xE1500000 | (rn << 16) | rm);
    }

    pub fn cmp_imm(&mut self, rn: u32, imm: u32) {
        self.w(0xE3500000 | (rn << 16) | (imm & 0xFFF));
    }

    pub fn cmp_zero(&mut self, rn: u32) {
        self.cmp_imm(rn, 0);
    }

    /// Conditional move immediate: mov<cond> rd, #imm
    pub fn movc(&mut self, cond: u8, rd: u32, imm: u32) {
        self.w((0x03000000 | (cond as u32) << 28) | (rd << 12) | (imm & 0xFF));
    }

    /// Register shift: ty 0=LSL 1=LSR 2=ASR
    fn shift_reg(&mut self, ty: u32, rd: u32, rn: u32, rm: u32) {
        self.w(0xE1A00010 | (rd << 12) | (rm << 8) | (ty << 5) | rn);
    }

    pub fn lsl_reg(&mut self, rd: u32, rn: u32, rm: u32) {
        self.shift_reg(0, rd, rn, rm);
    }

    pub fn lsr_reg(&mut self, rd: u32, rn: u32, rm: u32) {
        self.shift_reg(1, rd, rn, rm);
    }

    pub fn asr_reg(&mut self, rd: u32, rn: u32, rm: u32) {
        self.shift_reg(2, rd, rn, rm);
    }

    /// Logical shift right immediate: LSR rd, rn, #amt
    pub fn lsr_imm(&mut self, rd: u32, rn: u32, amt: u32) {
        self.w(0xE1A00000 | (rd << 12) | ((amt & 31) << 7) | (1 << 5) | rn);
    }

    /// TST Rn, Rm
    pub fn tst_reg(&mut self, rn: u32, rm: u32) {
        self.w(0xE1100000 | (rn << 16) | rm);
    }

    // ---------- Loads and stores ----------

    pub fn ldr_ri(&mut self, rt: u32, rn: u32, off: u32) {
        self.w(0xE5900000 | (rn << 16) | (rt << 12) | (off & 0xFFF));
    }

    pub fn str_ri(&mut self, rt: u32, rn: u32, off: u32) {
        self.w(0xE5800000 | (rn << 16) | (rt << 12) | (off & 0xFFF));
    }

    pub fn ldrb_ri(&mut self, rt: u32, rn: u32, off: u32) {
        self.w(0xE5D00000 | (rn << 16) | (rt << 12) | (off & 0xFFF));
    }

    pub fn strb_ri(&mut self, rt: u32, rn: u32, off: u32) {
        self.w(0xE5C00000 | (rn << 16) | (rt << 12) | (off & 0xFFF));
    }

    pub fn ldrh_ri(&mut self, rt: u32, rn: u32, off: u32) {
        self.w(0xE1D000B0 | (rn << 16) | (rt << 12) | ((off & 0xF0) << 4) | (off & 0xF));
    }

    pub fn strh_ri(&mut self, rt: u32, rn: u32, off: u32) {
        self.w(0xE1C000B0 | (rn << 16) | (rt << 12) | ((off & 0xF0) << 4) | (off & 0xF));
    }

    pub fn ldr_reg(&mut self, rt: u32, rn: u32, rm: u32) {
        self.w(0xE7900000 | (rn << 16) | (rt << 12) | rm);
    }

    pub fn str_reg(&mut self, rt: u32, rn: u32, rm: u32) {
        self.w(0xE7800000 | (rn << 16) | (rt << 12) | rm);
    }

    pub fn ldrb_reg(&mut self, rt: u32, rn: u32, rm: u32) {
        self.w(0xE7D00000 | (rn << 16) | (rt << 12) | rm);
    }

    pub fn strb_reg(&mut self, rt: u32, rn: u32, rm: u32) {
        self.w(0xE7C00000 | (rn << 16) | (rt << 12) | rm);
    }

    pub fn ldrh_reg(&mut self, rt: u32, rn: u32, rm: u32) {
        self.w(0xE1B000B0 | (rn << 16) | (rt << 12) | rm);
    }

    pub fn strh_reg(&mut self, rt: u32, rn: u32, rm: u32) {
        self.w(0xE1A000B0 | (rn << 16) | (rt << 12) | rm);
    }

    pub fn ldrsb_reg(&mut self, rt: u32, rn: u32, rm: u32) {
        self.w(0xE1B000D0 | (rn << 16) | (rt << 12) | rm);
    }

    pub fn ldrsh_reg(&mut self, rt: u32, rn: u32, rm: u32) {
        self.w(0xE1B000F0 | (rn << 16) | (rt << 12) | rm);
    }

    pub fn ldrsb_ri(&mut self, rt: u32, rn: u32, off: u32) {
        self.w(0xE1D000D0 | (rn << 16) | (rt << 12) | ((off & 0xF0) << 4) | (off & 0xF));
    }

    pub fn ldrsh_ri(&mut self, rt: u32, rn: u32, off: u32) {
        self.w(0xE1D000F0 | (rn << 16) | (rt << 12) | ((off & 0xF0) << 4) | (off & 0xF));
    }

    // ---------- Floating point (double, VFP) ----------

    pub fn vldr_f64(&mut self, dd: u32, rn: u32, off: u32) {
        let imm8 = off / 4;
        self.w(0xED900B00 | (rn << 16) | (dd << 12) | (imm8 & 0xF0) | (imm8 & 0xF));
    }

    pub fn vstr_f64(&mut self, dd: u32, rn: u32, off: u32) {
        let imm8 = off / 4;
        self.w(0xED800B00 | (rn << 16) | (dd << 12) | (imm8 & 0xF0) | (imm8 & 0xF));
    }

    pub fn vadd_f64(&mut self, dd: u32, dn: u32, dm: u32) {
        self.w(0xEE300B00 | (dn << 16) | (dd << 12) | dm);
    }

    pub fn vsub_f64(&mut self, dd: u32, dn: u32, dm: u32) {
        self.w(0xEE300B40 | (dn << 16) | (dd << 12) | dm);
    }

    pub fn vmul_f64(&mut self, dd: u32, dn: u32, dm: u32) {
        self.w(0xEE200B00 | (dn << 16) | (dd << 12) | dm);
    }

    pub fn vdiv_f64(&mut self, dd: u32, dn: u32, dm: u32) {
        self.w(0xEE800B00 | (dn << 16) | (dd << 12) | dm);
    }

    pub fn vneg_f64(&mut self, dd: u32, dm: u32) {
        self.w(0xEEB10B40 | (dm << 12) | dd);
    }

    pub fn vabs_f64(&mut self, dd: u32, dm: u32) {
        self.w(0xEEB00BC0 | (dm << 12) | dd);
    }

    pub fn vsqrt_f64(&mut self, dd: u32, dm: u32) {
        self.w(0xEEB10BC0 | (dm << 12) | dd);
    }

    pub fn vcmp_f64(&mut self, dn: u32, dm: u32) {
        self.w(0xEEB40B40 | (dn << 16) | dm);
    }

    /// VMRS Rd, FPSCR: read the floating-point flags into a general-purpose register
    pub fn vmrs(&mut self, rd: u32) {
        self.w(0xEEF10A10 | (rd << 12));
    }

    /// VMOV Sd, Rm (integer into a single-precision register, for use by VCVT)
    pub fn vmov_s_r(&mut self, sd: u32, rm: u32) {
        self.w(0xEE000A10 | (sd << 12) | rm);
    }

    /// VMOV Rd, Sm (single-precision register into an integer)
    pub fn vmov_r_s(&mut self, rd: u32, sm: u32) {
        self.w(0xEE100A10 | (sm << 12) | rd);
    }

    /// VCVT.F64.S32 Dd, Sm
    pub fn vcvt_f64_s32(&mut self, dd: u32, sm: u32) {
        self.w(0xEEB80BC0 | (dd << 12) | sm);
    }

    /// VCVT.S32.F64 Sd, Dn
    pub fn vcvt_s32_f64(&mut self, sd: u32, dn: u32) {
        self.w(0xEEBD0BC0 | (sd << 12) | dn);
    }

    // ---------- Stack and branches ----------

    pub fn push_mask(&mut self, mask: u32) {
        self.w(0xE92D0000 | mask);
    }

    pub fn pop_mask(&mut self, mask: u32) {
        self.w(0xE8BD0000 | mask);
    }

    pub fn push_r0(&mut self) {
        self.w(0xE52D0004 | R0);
    }

    pub fn pop_r0(&mut self) {
        self.w(0xE49D0004 | R0);
    }

    pub fn push_d0(&mut self) {
        self.sub_imm(SP, SP, 8);
        self.vstr_f64(D0, SP, 0);
    }

    pub fn pop_d0(&mut self) {
        self.vldr_f64(D0, SP, 0);
        self.add_imm(SP, SP, 8);
    }

    pub fn b(&mut self, cond: u8, sym: &str) {
        let at = self.text.len();
        self.w(0x0A000000 | ((cond as u32) << 28));
        self.patches.push(Patch::B {
            at,
            sym: sym.to_string(),
            cond,
        });
    }

    pub fn bl(&mut self, sym: &str) {
        let at = self.text.len();
        self.w(0xEB000000);
        self.patches.push(Patch::BL {
            at,
            sym: sym.to_string(),
        });
    }

    pub fn bl_reg(&mut self, rm: u32) {
        self.w(0xE12FFF30 | rm);
    }

    pub fn bx(&mut self, rm: u32) {
        self.w(0xE12FFF10 | rm);
    }

    pub fn ret(&mut self) {
        self.bx(LR);
    }

    pub fn svc(&mut self, imm: u32) {
        self.w(0xEF000000 | (imm & 0xFFFF));
    }

    /// udf #0: trap (used by `__builtin_unreachable`).
    pub fn udf0(&mut self) {
        self.w(0xE7F000F0);
    }

    /// rd = symbol address (movw + movt), resolved by the linker
    pub fn addr_of(&mut self, rd: u32, sym: &str) {
        let at = self.text.len();
        self.movw(rd, 0);
        self.movt(rd, 0);
        self.patches.push(Patch::Addr {
            at,
            sym: sym.to_string(),
        });
    }

    /// Local-variable/argument address: rd = r11 + off (negative off is a stack slot)
    pub fn local_addr(&mut self, rd: u32, off: i64) {
        if off <= 0 && -off <= 4095 {
            self.sub_imm(rd, R11, (-off) as u32);
        } else if off > 0 && off <= 4095 {
            self.add_imm(rd, R11, off as u32);
        } else {
            self.mov_imm(R12, off);
            self.add_reg(rd, R11, R12);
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

    // ---------- Finalization ----------

    pub fn finish(mut self) -> Result<Object, String> {
        let mut fixups = std::mem::take(&mut self.fixups);
        for p in &self.patches {
            match p {
                Patch::B { at, sym, cond } => {
                    let target = match self.labels.get(sym) {
                        Some(t) => *t as i64,
                        None => return Err(format!("undefined local label '{}'", sym)),
                    };
                    let delta = target - *at as i64 - 8;
                    if delta % 4 != 0 || delta.abs() > (1 << 25) {
                        return Err(format!("branch out of range to '{}'", sym));
                    }
                    let imm = ((delta >> 2) as u32) & 0x00FFFFFF;
                    let word = u32::from_le_bytes(self.text[*at..*at + 4].try_into().unwrap());
                    let nw = (word & 0xFF000000) | imm;
                    self.text[*at..*at + 4].copy_from_slice(&nw.to_le_bytes());
                    let _ = cond;
                }
                Patch::BL { at, sym } => {
                    if let Some(t) = self.labels.get(sym) {
                        let delta = *t as i64 - *at as i64 - 8;
                        if delta % 4 != 0 || delta.abs() > (1 << 25) {
                            return Err(format!("call out of range to '{}'", sym));
                        }
                        let word = u32::from_le_bytes(self.text[*at..*at + 4].try_into().unwrap());
                        let imm = ((delta >> 2) as u32) & 0x00FFFFFF;
                        let nw = (word & 0xFF000000) | imm;
                        self.text[*at..*at + 4].copy_from_slice(&nw.to_le_bytes());
                    } else {
                        fixups.push(Fixup {
                            sec: SEC_TEXT,
                            off: *at as u64,
                            sym: sym.clone(),
                            kind: FixKind::ArmCall24,
                            addend: 0,
                        });
                    }
                }
                Patch::Addr { at, sym } => {
                    fixups.push(Fixup {
                        sec: SEC_TEXT,
                        off: *at as u64,
                        sym: sym.clone(),
                        kind: FixKind::ArmAddr16,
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

/// Linux EABI system call numbers (r7 holds the number, svc 0)
pub struct SysNums {
    pub write: u32,
    pub read: u32,
    pub exit: u32,
    pub open: u32,
    pub close: u32,
    pub brk: u32,
    /// lseek was in the original syscall table on every Linux architecture
    pub lseek: u32,
}

pub const SYS_ARM_LINUX: SysNums = SysNums {
    write: 4,
    read: 3,
    exit: 1,
    open: 5,
    close: 6,
    brk: 45,
    lseek: 19,
};

pub fn crt() -> Result<Object, String> {
    crt_sys(&SYS_ARM_LINUX)
}

pub fn crt_sys(sys: &SysNums) -> Result<Object, String> {
    let mut e = A32::new();

    // ---- Entry: the kernel puts argc at [sp] and argv at sp+4 ----
    e.label("_start");
    e.global("_start");
    e.bss_global("__rcc_stack", 1 << 20, 16);
    e.ldr_ri(R0, SP, 0); // argc
    e.add_imm(R1, SP, 4); // argv
    e.addr_of(R12, "__rcc_stack");
    e.mov_imm(R10, 1 << 20);
    e.add_reg(R12, R12, R10);
    e.mov_reg(SP, R12); // sp = __rcc_stack + 1MiB
    // stdin/stdout/stderr are plain file-scope pointers, and this backend does
    // not patch pointer initialisers, so the C startup has to install them.
    e.bl("__rcc_stdio_setup");
    e.bl("main");
    e.bl("exit");
    e.label(".L.a32_hang");
    e.b(14, ".L.a32_hang");

    e.label("_exit");
    e.global("_exit");
    e.mov_imm(R7, sys.exit as i64);
    e.svc(0);

    // setjmp(r0 = env): r4..r11, sp, lr
    e.label("setjmp");
    e.global("setjmp");
    for i in 0..8u32 {
        e.str_ri(R4 + i, R0, 4 * i);
    }
    e.add_imm(R2, SP, 0);
    e.str_ri(R2, R0, 32);
    e.str_ri(LR, R0, 36);
    e.mov_imm(R0, 0);
    e.ret();

    // longjmp(r0 = env, r1 = value)
    e.label("longjmp");
    e.global("longjmp");
    for i in 0..8u32 {
        e.ldr_ri(R4 + i, R0, 4 * i);
    }
    e.ldr_ri(R2, R0, 32);
    e.ldr_ri(R3, R0, 36);
    e.mov_reg(R0, R1);
    e.cmp_zero(R0);
    e.b(NE, ".L.a32_lj_nonzero");
    e.mov_imm(R0, 1);
    e.label(".L.a32_lj_nonzero");
    e.mov_reg(SP, R2);
    e.bx(R3);

    e.label("__sys_write");
    e.global("__sys_write");
    e.mov_imm(R7, sys.write as i64);
    e.svc(0);
    e.ret();

    e.label("__sys_read");
    e.global("__sys_read");
    e.mov_imm(R7, sys.read as i64);
    e.svc(0);
    e.ret();

    // __sys_lseek(fd, off, whence): the C library needs it for fseek/ftell
    e.label("__sys_lseek");
    e.global("__sys_lseek");
    e.mov_imm(R7, sys.lseek as i64);
    e.svc(0);
    e.ret();

    e.label("__sys_open");
    e.global("__sys_open");
    e.mov_imm(R2, 438); // mode 0666 (on-disk permissions when O_CREAT)
    e.mov_imm(R7, sys.open as i64);
    e.svc(0);
    e.ret();

    e.label("__sys_close");
    e.global("__sys_close");
    e.mov_imm(R7, sys.close as i64);
    e.svc(0);
    e.ret();

    // __sys_unlink(path): unlinkat(AT_FDCWD, path, 0), EABI syscall 328
    e.label("__sys_unlink");
    e.global("__sys_unlink");
    e.mov_reg(R1, R0);
    e.mov_imm(R0, -100);
    e.mov_imm(R2, 0);
    e.mov_imm(R7, 328);
    e.svc(0);
    e.ret();

    // __sys_rename(old, new): renameat(AT_FDCWD, old, AT_FDCWD, new), EABI syscall 329
    e.label("__sys_rename");
    e.global("__sys_rename");
    e.mov_reg(R3, R1);
    e.mov_reg(R1, R0);
    e.mov_imm(R2, -100);
    e.mov_imm(R0, -100);
    e.mov_imm(R7, 329);
    e.svc(0);
    e.ret();

    e.label("__sys_write_fd");
    e.global("__sys_write_fd");
    e.mov_imm(R7, sys.write as i64);
    e.svc(0);
    e.ret();

    e.label("__sys_brk");
    e.global("__sys_brk");
    e.mov_imm(R7, sys.brk as i64);
    e.svc(0);
    e.ret();

    // ---- printf(fmt, ...): r0=fmt, r1..r3 integers, d0..d7 floats ----
    e.label("printf");
    e.global("printf");
    e.push_mask((1 << R11) | (1 << LR));
    e.mov_reg(R11, SP);
    e.sub_imm(SP, SP, 64);
    e.str_ri(R1, SP, 0);
    e.str_ri(R2, SP, 4);
    e.str_ri(R3, SP, 8);
    e.addr_of(R12, "__rcc_fregs");
    e.vstr_f64(D0, R12, 0);
    e.vstr_f64(D1, R12, 8);
    e.vstr_f64(D2, R12, 16);
    e.vstr_f64(D3, R12, 24);
    e.vstr_f64(D4, R12, 32);
    e.vstr_f64(D5, R12, 40);
    e.vstr_f64(D6, R12, 48);
    e.vstr_f64(D7, R12, 56);
    e.addr_of(R12, "__rcc_nfreg");
    e.mov_imm(R10, 8);
    e.str_ri(R10, R12, 0);
    e.addr_of(R12, "__rcc_regs");
    e.mov_reg(R10, SP);
    e.str_ri(R10, R12, 0);
    e.addr_of(R12, "__rcc_nreg");
    e.mov_imm(R10, 3);
    e.str_ri(R10, R12, 0);
    e.addr_of(R12, "__rcc_stk");
    e.add_imm(R10, R11, 8);
    e.str_ri(R10, R12, 0);
    e.bl("__rcc_vprintf2");
    e.mov_reg(SP, R11);
    e.pop_mask((1 << R11) | (1 << PC));

    // ---- fprintf(f, fmt, ...): same walk as printf, but the stream picks fd ----
    e.label("fprintf");
    e.global("fprintf");
    e.push_mask((1 << R11) | (1 << LR));
    e.mov_reg(R11, SP);
    e.sub_imm(SP, SP, 64);
    e.str_ri(R0, SP, 0); // FILE *
    e.str_ri(R1, SP, 4); // fmt
    e.str_ri(R2, SP, 8); // regs[0]
    e.str_ri(R3, SP, 12); // regs[1]
    e.addr_of(R12, "__rcc_fregs");
    e.vstr_f64(D0, R12, 0);
    e.vstr_f64(D1, R12, 8);
    e.vstr_f64(D2, R12, 16);
    e.vstr_f64(D3, R12, 24);
    e.vstr_f64(D4, R12, 32);
    e.vstr_f64(D5, R12, 40);
    e.vstr_f64(D6, R12, 48);
    e.vstr_f64(D7, R12, 56);
    e.addr_of(R12, "__rcc_nfreg");
    e.mov_imm(R10, 8);
    e.str_ri(R10, R12, 0);
    e.addr_of(R12, "__rcc_regs");
    e.mov_reg(R10, SP);
    e.add_imm(R10, R10, 8); // regs[0] = R2 (FILE* and fmt occupy SP+0/4)
    e.str_ri(R10, R12, 0);
    e.addr_of(R12, "__rcc_nreg");
    e.mov_imm(R10, 2);
    e.str_ri(R10, R12, 0);
    e.addr_of(R12, "__rcc_stk");
    e.add_imm(R10, R11, 8);
    e.str_ri(R10, R12, 0);
    e.ldr_ri(R0, SP, 0);
    e.ldr_ri(R0, R0, 0); // the stream's fd is the first member of _RCC_FILE
    e.ldr_ri(R1, SP, 4);
    e.bl("__rcc_vfprintf2");
    e.mov_reg(SP, R11);
    e.pop_mask((1 << R11) | (1 << PC));

    // ---- sprintf(buf, fmt, ...) ----
    e.label("sprintf");
    e.global("sprintf");
    e.push_mask((1 << R11) | (1 << LR));
    e.mov_reg(R11, SP);
    e.sub_imm(SP, SP, 64);
    e.str_ri(R0, SP, 0); // buf
    e.str_ri(R1, SP, 4); // fmt
    e.str_ri(R2, SP, 8); // regs[0]
    e.str_ri(R3, SP, 12); // regs[1]
    e.addr_of(R12, "__rcc_fregs");
    e.vstr_f64(D0, R12, 0);
    e.vstr_f64(D1, R12, 8);
    e.vstr_f64(D2, R12, 16);
    e.vstr_f64(D3, R12, 24);
    e.vstr_f64(D4, R12, 32);
    e.vstr_f64(D5, R12, 40);
    e.vstr_f64(D6, R12, 48);
    e.vstr_f64(D7, R12, 56);
    e.addr_of(R12, "__rcc_nfreg");
    e.mov_imm(R10, 8);
    e.str_ri(R10, R12, 0);
    e.addr_of(R12, "__rcc_regs");
    e.mov_reg(R10, SP);
    e.add_imm(R10, R10, 8); // regs[0] = R2 (buf/fmt occupy SP+0/4)
    e.str_ri(R10, R12, 0);
    e.addr_of(R12, "__rcc_nreg");
    e.mov_imm(R10, 2);
    e.str_ri(R10, R12, 0);
    e.addr_of(R12, "__rcc_stk");
    e.add_imm(R10, R11, 8);
    e.str_ri(R10, R12, 0);
    e.ldr_ri(R0, SP, 0);
    e.mov_imm(R1, 2000000000);
    e.ldr_ri(R2, SP, 4);
    e.bl("__rcc_format2");
    e.mov_reg(SP, R11);
    e.pop_mask((1 << R11) | (1 << PC));

    // ---- snprintf(buf, cap, fmt, ...) ----
    e.label("snprintf");
    e.global("snprintf");
    e.push_mask((1 << R11) | (1 << LR));
    e.mov_reg(R11, SP);
    e.sub_imm(SP, SP, 64);
    e.str_ri(R0, SP, 0); // buf
    e.str_ri(R1, SP, 4); // cap
    e.str_ri(R2, SP, 8); // fmt
    e.str_ri(R3, SP, 12); // regs[0]
    e.addr_of(R12, "__rcc_fregs");
    e.vstr_f64(D0, R12, 0);
    e.vstr_f64(D1, R12, 8);
    e.vstr_f64(D2, R12, 16);
    e.vstr_f64(D3, R12, 24);
    e.vstr_f64(D4, R12, 32);
    e.vstr_f64(D5, R12, 40);
    e.vstr_f64(D6, R12, 48);
    e.vstr_f64(D7, R12, 56);
    e.addr_of(R12, "__rcc_nfreg");
    e.mov_imm(R10, 8);
    e.str_ri(R10, R12, 0);
    e.addr_of(R12, "__rcc_regs");
    e.mov_reg(R10, SP);
    e.add_imm(R10, R10, 12); // regs[0] = R3 (buf/cap/fmt occupy SP+0/4/8)
    e.str_ri(R10, R12, 0);
    e.addr_of(R12, "__rcc_nreg");
    e.mov_imm(R10, 1);
    e.str_ri(R10, R12, 0);
    e.addr_of(R12, "__rcc_stk");
    e.add_imm(R10, R11, 8);
    e.str_ri(R10, R12, 0);
    e.ldr_ri(R0, SP, 0);
    e.ldr_ri(R1, SP, 4);
    e.ldr_ri(R2, SP, 8);
    e.bl("__rcc_format2");
    e.mov_reg(SP, R11);
    e.pop_mask((1 << R11) | (1 << PC));

    // ---- scanf(fmt, ...) ----
    e.label("scanf");
    e.global("scanf");
    e.push_mask((1 << R11) | (1 << LR));
    e.mov_reg(R11, SP);
    e.sub_imm(SP, SP, 64);
    e.str_ri(R1, SP, 0);
    e.str_ri(R2, SP, 4);
    e.str_ri(R3, SP, 8);
    e.addr_of(R12, "__rcc_regs");
    e.mov_reg(R10, SP);
    e.str_ri(R10, R12, 0);
    e.addr_of(R12, "__rcc_nreg");
    e.mov_imm(R10, 3);
    e.str_ri(R10, R12, 0);
    e.addr_of(R12, "__rcc_stk");
    e.add_imm(R10, R11, 8);
    e.str_ri(R10, R12, 0);
    e.addr_of(R12, "__rcc_scan_mode");
    e.mov_imm(R10, 0);
    e.str_ri(R10, R12, 0);
    e.addr_of(R12, "__rcc_scan_src");
    e.mov_imm(R10, 0);
    e.str_ri(R10, R12, 0);
    e.bl("__rcc_vscan");
    e.mov_reg(SP, R11);
    e.pop_mask((1 << R11) | (1 << PC));

    // ---- sscanf(s, fmt, ...) ----
    e.label("sscanf");
    e.global("sscanf");
    e.push_mask((1 << R11) | (1 << LR));
    e.mov_reg(R11, SP);
    e.sub_imm(SP, SP, 64);
    e.str_ri(R2, SP, 0);
    e.str_ri(R3, SP, 4);
    e.addr_of(R12, "__rcc_regs");
    e.mov_reg(R10, SP);
    e.str_ri(R10, R12, 0);
    e.addr_of(R12, "__rcc_nreg");
    e.mov_imm(R10, 2);
    e.str_ri(R10, R12, 0);
    e.addr_of(R12, "__rcc_stk");
    e.add_imm(R10, R11, 8);
    e.str_ri(R10, R12, 0);
    e.addr_of(R12, "__rcc_scan_mode");
    e.mov_imm(R10, 1);
    e.str_ri(R10, R12, 0);
    e.addr_of(R12, "__rcc_scan_src");
    e.str_ri(R0, R12, 0);
    e.mov_reg(R0, R1);
    e.bl("__rcc_vscan");
    e.mov_reg(SP, R11);
    e.pop_mask((1 << R11) | (1 << PC));

    // ---- fscanf(f, fmt, ...) ----
    e.label("fscanf");
    e.global("fscanf");
    e.push_mask((1 << R11) | (1 << LR));
    e.mov_reg(R11, SP);
    e.sub_imm(SP, SP, 64);
    e.str_ri(R2, SP, 0);
    e.str_ri(R3, SP, 4);
    e.addr_of(R12, "__rcc_regs");
    e.mov_reg(R10, SP);
    e.str_ri(R10, R12, 0);
    e.addr_of(R12, "__rcc_nreg");
    e.mov_imm(R10, 2);
    e.str_ri(R10, R12, 0);
    e.addr_of(R12, "__rcc_stk");
    e.add_imm(R10, R11, 8);
    e.str_ri(R10, R12, 0);
    e.addr_of(R12, "__rcc_scan_mode");
    e.mov_imm(R10, 2);
    e.str_ri(R10, R12, 0);
    e.addr_of(R12, "__rcc_scan_src");
    e.str_ri(R0, R12, 0);
    e.mov_reg(R0, R1);
    e.bl("__rcc_vscan");
    e.mov_reg(SP, R11);
    e.pop_mask((1 << R11) | (1 << PC));

    e.finish()
}
