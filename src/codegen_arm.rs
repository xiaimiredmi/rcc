// Code generation: AST -> ARMv7 (A32) machine code, AAPCS hard-float, Linux EABI.
// Expression results go in r0 (integer/pointer) or d0 (double); all locals live on the stack, no register allocation.
// The strategy matches the a64 backend: correctness first, speed later.

use crate::a32::*;
use crate::ast::*;
use crate::types::*;

pub struct CodegenArm {
    e: A32,
    depth: i32,
    label: usize,
    brk: Vec<String>,
    cont: Vec<String>,
    ret_label: String,
    cur_ret: Ty,
    cur_ret_slot: i64,
    sret_slots: Vec<i64>,
    sret_next: usize,
}

impl CodegenArm {
    pub fn new() -> Self {
        CodegenArm {
            e: A32::new(),
            depth: 0,
            label: 0,
            brk: Vec::new(),
            cont: Vec::new(),
            ret_label: String::new(),
            cur_ret: Ty::Int,
            cur_ret_slot: 0,
            sret_slots: Vec::new(),
            sret_next: 0,
        }
    }

    fn next_sret_slot(&mut self) -> i64 {
        let off = self.sret_slots.get(self.sret_next).copied().unwrap_or(-64);
        self.sret_next += 1;
        off
    }

    fn new_label(&mut self) -> usize {
        self.label += 1;
        self.label
    }

    /// Byte copy: r9=source, r10=destination, r11 is taken by the frame pointer, the length goes in r12.
    fn copy_bytes_hi(&mut self) {
        let id = self.new_label();
        let l = format!(".L.cph.{}", id);
        let lend = format!(".L.cphe.{}", id);
        self.e.label(&l);
        self.e.cmp_zero(R12);
        self.e.b(EQ, &lend);
        self.e.ldrb_ri(R3, R9, 0);
        self.e.strb_ri(R3, R10, 0);
        self.e.add_imm(R9, R9, 1);
        self.e.add_imm(R10, R10, 1);
        self.e.sub_imm(R12, R12, 1);
        self.e.b(AL, &l);
        self.e.label(&lend);
    }

    /// Byte copy: r0=source, r1=destination, r2=length, r3 temporary.
    fn copy_bytes(&mut self) {
        let id = self.new_label();
        let l = format!(".L.cpy.{}", id);
        let lend = format!(".L.cpyend.{}", id);
        self.e.label(&l);
        self.e.cmp_zero(R2);
        self.e.b(EQ, &lend);
        self.e.ldrb_ri(R3, R0, 0);
        self.e.strb_ri(R3, R1, 0);
        self.e.add_imm(R0, R0, 1);
        self.e.add_imm(R1, R1, 1);
        self.e.sub_imm(R2, R2, 1);
        self.e.b(AL, &l);
        self.e.label(&lend);
    }

    /// Move arguments pushed on the internal stack into r0..r3 / d0..d7, spilling the overflow into the outgoing stack area.
    /// Push order: arg0 is pushed first (high address), argn is on top; GP slots are 4 bytes, FP slots 8 bytes.
    fn place_arm_args(
        &mut self,
        args: &[Node],
        has_sret: bool,
        n_all: usize,
        total: usize,
    ) -> Result<(), String> {
        let mut fi = 0u32;
        let mut ii = 0u32;
        let mut sstack = 0u32;
        let mut slots = vec![0usize; n_all];
        let mut off = total;
        for j in (0..n_all).rev() {
            let is_sret = has_sret && j == 0;
            let f = !is_sret && args[j - has_sret as usize].ty.is_float();
            let size = if f { 8 } else { 4 };
            off += size;
            slots[j] = off - size;
        }
        for j in 0..n_all {
            let is_sret = has_sret && j == 0;
            let f = !is_sret && args[j - has_sret as usize].ty.is_float();
            let slot = slots[j] as u32;
            if f {
                if fi < 8 {
                    self.e.vldr_f64(fi, SP, slot);
                    fi += 1;
                } else {
                    self.e.ldr_ri(R12, SP, slot);
                    self.e.str_ri(R12, SP, sstack * 8);
                    sstack += 1;
                }
            } else if ii < 4 {
                self.e.ldr_ri(ii, SP, slot);
                ii += 1;
            } else {
                self.e.ldr_ri(R12, SP, slot);
                self.e.str_ri(R12, SP, sstack * 4);
                sstack += 1;
            }
        }
        Ok(())
    }

    fn push(&mut self) {
        self.e.sub_imm(SP, SP, 4);
        self.e.str_ri(R0, SP, 0);
        self.depth += 1;
    }

    fn pop(&mut self, reg: u32) {
        self.e.ldr_ri(reg, SP, 0);
        self.e.add_imm(SP, SP, 4);
        self.depth -= 1;
    }

    fn push_d(&mut self) {
        self.e.push_d0();
        self.depth += 1;
    }

    fn pop_d(&mut self, d: u32) {
        self.e.pop_d0();
        let _ = d;
    }

    fn drop_d(&mut self) {
        self.e.add_imm(SP, SP, 8);
        self.depth -= 1;
    }

    /// Float literal: place it in rodata and vldr it in.
    fn const_d(&mut self, v: f64) {
        let id = self.new_label();
        let label = format!(".L.f.{}", id);
        let bits = v.to_bits().to_le_bytes().to_vec();
        self.e.rodata_label(&label, &bits);
        self.e.addr_of(R0, &label);
        self.e.vldr_f64(D0, R0, 0);
    }

    /// Condition reduction: floats first become 0/1 placed in r0.
    fn gen_cond(&mut self, n: &Node) -> Result<(), String> {
        self.gen_expr(n)?;
        if n.ty.is_float() {
            self.const_d(0.0);
            self.e.vcmp_f64(D0, D1);
            self.e.vmrs(R2);
            self.set_flags_from_fpscr(NE);
        }
        Ok(())
    }

    /// After vcmp, decode the FPSCR flags into 0/1 in r0.
    fn set_flags_from_fpscr(&mut self, cond: u8) {
        // R2 = FPSCR; N=bit31, Z=bit30, V=bit28
        self.e.mov_imm(R12, (1u32 << 31) as i64);
        self.e.and_reg(R3, R2, R12);
        self.e.lsr_imm(R3, R3, 31); // N
        self.e.mov_imm(R12, (1u32 << 28) as i64);
        self.e.and_reg(R4, R2, R12);
        self.e.lsr_imm(R4, R4, 28); // V
        self.e.mov_imm(R12, (1u32 << 30) as i64);
        self.e.and_reg(R5, R2, R12);
        self.e.lsr_imm(R5, R5, 30); // Z
        self.e.eor_reg(R6, R3, R4); // N xor V
        match cond {
            EQ => self.e.mov_reg(R0, R5),
            NE => {
                self.e.mov_imm(R0, 1);
                self.e.sub_reg(R0, R0, R5);
            }
            LT => self.e.mov_reg(R0, R6),
            GE => {
                self.e.mov_imm(R0, 1);
                self.e.sub_reg(R0, R0, R6);
            }
            GT => {
                self.e.mov_imm(R0, 1);
                self.e.sub_reg(R0, R0, R5); // 1 - Z
                self.e.mov_imm(R12, 1);
                self.e.sub_reg(R12, R12, R6); // 1 - NV
                self.e.and_reg(R0, R0, R12);
            }
            LE => self.e.orr_reg(R0, R5, R6),
            _ => self.e.mov_reg(R0, R6),
        }
    }

    pub fn gen_program(mut self, prog: &Program) -> Result<crate::assembler::Object, String> {
        for g in prog.globals.iter() {
            if g.is_tls {
                return Err(format!(
                    "thread-local storage is not implemented for this target ('{}')",
                    g.name
                ));
            }
        }        for f in &prog.funcs {
            self.gen_func(f)?;
        }
        let strings = prog.strings.clone();
        for (label, data) in &strings {
            self.e.rodata_label(label, data);
        }
        let globals = prog.globals.clone();
        for g in &globals {
            self.gen_global(g)?;
        }

        let obj = self.e.finish()?;
        if let Some(f) = obj
            .fixups
            .iter()
            .find(|f| f.sym.starts_with("__rcc_atomic_"))
        {
            return Err(format!(
                "atomic operations are not implemented for this target ('{}')",
                f.sym
            ));
        }
        Ok(obj)
    }

    fn gen_global(&mut self, g: &GlobalVar) -> Result<(), String> {
        if g.is_extern {
            return Ok(());
        }
        let size = size_of(&g.ty).max(1);
        let align = align_of(&g.ty).max(1);
        match &g.init {
            None => {
                self.e.bss_global(&g.name, size, align);
                if g.is_static {
                    self.e.unglobal(&g.name);
                }
            }
            Some(init) => {
                let mut img = vec![0u8; size];
                let mut items = init.items.clone();
                items.sort_by_key(|(off, _)| *off);
                let mut syms: Vec<(usize, String)> = Vec::new();
                for (off, item) in items {
                    match item {
                        InitItem::Bytes(b) => {
                            let end = (off + b.len()).min(size);
                            img[off..end].copy_from_slice(&b[..end - off]);
                        }
                        InitItem::Sym(s) => syms.push((off, s)),
                    }
                }
                self.e.data_global(&g.name, &img, align);
                if g.is_static {
                    self.e.unglobal(&g.name);
                }
                for (off, s) in syms {
                    self.e.data_abs32(&g.name, off, &s);
                }
            }
        }
        Ok(())
    }

    fn gen_func(&mut self, f: &Function) -> Result<(), String> {
        self.depth = 0;
        self.cur_ret = f.ret.clone();
        self.cur_ret_slot = f.ret_slot;
        self.sret_slots = sret_frame_slots(&f.body, f.stack_size);
        self.sret_next = 0;
        self.e.label(&f.name);
        if !f.is_static {
            self.e.global(&f.name);
        }

        // Prologue: push {r11, lr}; mov r11, sp; sub sp, frame
        self.e.push_mask((1 << R11) | (1 << LR));
        self.e.mov_reg(R11, SP);
        let mut frame_need = f.stack_size.max(0) as usize;
        for off in &self.sret_slots {
            let end = (-*off) as usize;
            if end > frame_need {
                frame_need = end;
            }
        }
        let frame = align_to(frame_need, 8);
        if frame > 0 {
            self.e.sub_imm(SP, SP, frame as u32);
        }

        // AAPCS32: a variadic function keeps r0..r3 and d0..d7 in its frame and
        // records where the unnamed arguments continue.
        if f.variadic {
            let sret0 = f.ret.is_aggregate() as usize;
            let mut ntypes: Vec<Ty> = Vec::new();
            if sret0 == 1 {
                ntypes.push(Ty::Ptr(Box::new(Ty::Void)));
            }
            ntypes.extend(f.params.iter().map(|p| p.1.clone()));
            let nlocs = plan_args(Abi::Arm7, &ntypes, false);
            let mut gp_named = 0u32;
            let mut fp_named = 0u32;
            for l in nlocs.iter() {
                match l {
                    ArgLoc::Gp(_) => gp_named += 1,
                    ArgLoc::Fp(_) => fp_named += 1,
                    ArgLoc::Stack(_) => {}
                }
            }
            self.e.local_addr(R9, f.va_slot);
            for k in 0..4u32 {
                self.e.str_ri(k, R9, 24 + 4 * k);
            }
            for k in 0..8u32 {
                self.e.vstr_f64(k, R9, 40 + 8 * k);
            }
            self.e.add_imm(R12, R9, 24 + 4 * gp_named);
            self.e.str_ri(R12, R9, 0);
            self.e.add_imm(R12, R9, 40);
            self.e.str_ri(R12, R9, 4);
            self.e.add_imm(R12, R9, 40 + 8 * fp_named);
            self.e.str_ri(R12, R9, 8);
            self.e.add_imm(R12, R9, 104);
            self.e.str_ri(R12, R9, 12);
            self.e.add_imm(R12, R11, 8);
            self.e.str_ri(R12, R9, 16);
        }

        let sret = f.ret.is_aggregate() as usize;
        let mut ptypes: Vec<Ty> = Vec::new();
        if sret == 1 {
            ptypes.push(Ty::Ptr(Box::new(Ty::Void)));
        }
        ptypes.extend(f.params.iter().map(|p| p.1.clone()));
        let plocs = plan_args(Abi::Arm7, &ptypes, false);
        if sret == 1 && f.ret_slot != 0 {
            self.e.local_addr(R12, f.ret_slot);
            match plocs[0] {
                ArgLoc::Gp(r) => self.e.str_ri(r as u32, R12, 0),
                ArgLoc::Stack(k) => {
                    self.e.ldr_ri(R3, R11, (8 + k * 4) as u32);
                    self.e.str_ri(R3, R12, 0);
                }
                ArgLoc::Fp(_) => {}
            }
        }
        for (i, (off, ty)) in f.params.iter().enumerate() {
            if ty.is_aggregate() {
                let size = size_of(ty) as i64;
                match plocs[i + sret] {
                    ArgLoc::Gp(r) => self.e.mov_reg(R9, r as u32),
                    ArgLoc::Stack(k) => self.e.ldr_ri(R9, R11, (8 + k * 4) as u32),
                    ArgLoc::Fp(_) => continue,
                }
                self.e.local_addr(R10, *off);
                self.e.mov_imm(R12, size);
                self.copy_bytes_hi();
                continue;
            }
            let slot = match plocs[i + sret] {
                ArgLoc::Stack(_) => continue,
                ArgLoc::Gp(r) => r as u32,
                ArgLoc::Fp(k) => {
                    self.e.local_addr(R9, *off);
                    self.e.vstr_f64(k as u32, R9, 0);
                    continue;
                }
            };
            self.e.local_addr(R9, *off);
            match ty {
                Ty::Char => self.e.strb_ri(slot, R9, 0),
                Ty::Short => self.e.strh_ri(slot, R9, 0),
                Ty::Int => self.e.str_ri(slot, R9, 0),
                Ty::Long | Ty::Ptr(_) => self.e.str_ri(slot, R9, 0),
                Ty::Unsigned(t) => match &**t {
                    Ty::Char => self.e.strb_ri(slot, R9, 0),
                    Ty::Short => self.e.strh_ri(slot, R9, 0),
                    Ty::Int => self.e.str_ri(slot, R9, 0),
                    _ => self.e.str_ri(slot, R9, 0),
                },
                _ => {
                    return Err(format!(
                        "'{}' has an aggregate parameter (pass-by-value unsupported)",
                        f.name
                    ))
                }
            }
        }

        self.ret_label = format!(".L.return.{}", f.name);
        self.gen_stmt(&f.body)?;

        let rl = self.ret_label.clone();
        self.e.label(&rl);
        self.e.mov_reg(SP, R11);
        self.e.pop_mask((1 << R11) | (1 << PC));
        Ok(())
    }

    // ---------- Addresses & loads/stores ----------

    fn gen_addr(&mut self, n: &Node) -> Result<(), String> {
        match &n.kind {
            NodeKind::Local(off) => {
                self.e.local_addr(R0, *off);
                Ok(())
            }
            NodeKind::Global(name) => {
                self.e.addr_of(R0, name);
                Ok(())
            }
            NodeKind::Str(label) => {
                self.e.addr_of(R0, label);
                Ok(())
            }
            NodeKind::Deref(e) => self.gen_expr(e),
            NodeKind::Member { base, offset } => {
                if base.ty.is_aggregate() && !is_lvalue_node(base) {
                    self.gen_expr(base)?;
                } else {
                    self.gen_addr(base)?;
                }
                self.add_const(R0, *offset);
                Ok(())
            }
            _ => Err("internal: expression is not addressable".to_string()),
        }
    }

    fn add_const(&mut self, rd: u32, v: i64) {
        if v == 0 {
            return;
        }
        if v > 0 && v <= 4095 {
            self.e.add_imm(rd, rd, v as u32);
        } else if v < 0 && -v <= 4095 {
            self.e.sub_imm(rd, rd, (-v) as u32);
        } else {
            self.e.mov_imm(R12, v);
            self.e.add_reg(rd, rd, R12);
        }
    }

    fn load(&mut self, ty: &Ty) -> Result<(), String> {
        match ty {
            Ty::Char => self.e.ldrsb_ri(R0, R0, 0),
            Ty::Short => self.e.ldrsh_ri(R0, R0, 0),
            Ty::Int => self.e.ldr_ri(R0, R0, 0),
            Ty::Long | Ty::Ptr(_) => self.e.ldr_ri(R0, R0, 0),
            Ty::Double => {
                self.e.vldr_f64(D0, R0, 0);
            }
            Ty::LongDouble => {
                return Err("long double is not implemented for this target".to_string())
            }
            Ty::Unsigned(t) => match &**t {
                Ty::Char => self.e.ldrb_ri(R0, R0, 0),
                Ty::Short => self.e.ldrh_ri(R0, R0, 0),
                Ty::Int => self.e.ldr_ri(R0, R0, 0),
                _ => self.e.ldr_ri(R0, R0, 0),
            },
            Ty::Array(..) | Ty::Struct(_) | Ty::Union(_) | Ty::Func(_) | Ty::Void => {}
            Ty::Int128 | Ty::Unsigned128 | Ty::BitInt(_) => {
                return Err("__int128 not supported on this target".to_string())
            }
        }
        Ok(())
    }

    fn store(&mut self, ty: &Ty) -> Result<(), String> {
        match ty {
            Ty::Char => self.e.strb_ri(R0, R1, 0),
            Ty::Short => self.e.strh_ri(R0, R1, 0),
            Ty::Int => self.e.str_ri(R0, R1, 0),
            Ty::Long | Ty::Ptr(_) => self.e.str_ri(R0, R1, 0),
            Ty::Double => {
                self.e.vstr_f64(D0, R1, 0);
            }
            Ty::LongDouble => {
                return Err("long double is not implemented for this target".to_string())
            }
            Ty::Unsigned(t) => match &**t {
                Ty::Char => self.e.strb_ri(R0, R1, 0),
                Ty::Short => self.e.strh_ri(R0, R1, 0),
                Ty::Int => self.e.str_ri(R0, R1, 0),
                _ => self.e.str_ri(R0, R1, 0),
            },
            Ty::Struct(_) | Ty::Union(_) => {
                let sz = size_of(ty) as i64;
                self.e.mov_imm(R2, sz);
                self.copy_bytes();
            }
            _ => return Err("cannot store to this type".to_string()),
        }
        Ok(())
    }

    fn cast_to(&mut self, dst: &Ty, src: &Ty) -> Result<(), String> {
        if dst.is_float() && src.is_float() {
            return Ok(());
        }
        if dst.is_float() {
            self.e.vmov_s_r(D0, R0);
            self.e.vcvt_f64_s32(D0, D0);
            return Ok(());
        }
        if src.is_float() {
            self.e.vcvt_s32_f64(D0, D0);
            self.e.vmov_r_s(R0, D0);
            self.truncate_to(dst);
            return Ok(());
        }
        if dst.is_ptr() || src.is_ptr() || dst.is_integer() {
            self.truncate_to(dst);
        }
        Ok(())
    }

    fn truncate_to(&mut self, ty: &Ty) {
        match ty {
            Ty::Char => {
                self.e.mov_imm(R12, 0xFF);
                self.e.and_reg(R0, R0, R12);
            }
            Ty::Short => {
                self.e.mov_imm(R12, 0xFFFF);
                self.e.and_reg(R0, R0, R12);
            }
            Ty::Int => {}
            Ty::Unsigned(t) => match &**t {
                Ty::Char => {
                    self.e.mov_imm(R12, 0xFF);
                    self.e.and_reg(R0, R0, R12);
                }
                Ty::Short => {
                    self.e.mov_imm(R12, 0xFFFF);
                    self.e.and_reg(R0, R0, R12);
                }
                Ty::Int => {}
                _ => {}
            },
            _ => {}
        }
    }

    // ---------- Expressions ----------

    fn gen_expr(&mut self, n: &Node) -> Result<(), String> {
        match &n.kind {
            NodeKind::Float(v) => self.const_d(*v),
            NodeKind::Num(v) => {
                self.e.mov_imm(R0, *v);
            }
            NodeKind::Str(label) => {
                self.e.addr_of(R0, label);
            }
            NodeKind::Local(off) => {
                self.e.local_addr(R0, *off);
                self.load(&n.ty)?;
            }
            NodeKind::Global(name) => {
                self.e.addr_of(R0, name);
                self.load(&n.ty)?;
            }
            NodeKind::Addr(e) => {
                self.gen_addr(e)?;
            }
            NodeKind::Deref(e) => {
                self.gen_expr(e)?;
                self.load(&n.ty)?;
            }
            NodeKind::Member { base, offset } => {
                self.gen_addr(&Node {
                    kind: NodeKind::Member {
                        base: base.clone(),
                        offset: *offset,
                    },
                    ty: n.ty.clone(),
                })?;
                self.load(&n.ty)?;
            }
            NodeKind::Assign { lhs, rhs } => {
                if let NodeKind::Call { name, .. } = &rhs.kind {
                    if name == "__rcc_vla" {
                        self.gen_expr(rhs)?;
                        self.push();
                        self.gen_addr(lhs)?;
                        self.e.mov_reg(R1, R0);
                        self.pop(R0);
                        self.store(&lhs.ty)?;
                        return Ok(());
                    }
                }
                // The destination slot must not be held on the stack across a
                // call: setjmp can return a second time through longjmp and
                // that slot is gone by then. A plain local or global address
                // has no side effects, so it is computed after the call.
                let stable_dest =
                    matches!(lhs.kind, NodeKind::Local(_) | NodeKind::Global(_));
                if stable_dest && matches!(rhs.kind, NodeKind::Call { .. }) {
                    self.gen_expr(rhs)?;
                    if lhs.ty.is_float() != rhs.ty.is_float() {
                        self.cast_to(&lhs.ty, &rhs.ty)?;
                    }
                    if lhs.ty.is_float() {
                        self.gen_addr(lhs)?;
                        self.e.mov_reg(R1, R0);
                    } else {
                        self.push();
                        self.gen_addr(lhs)?;
                        self.e.mov_reg(R1, R0);
                        self.pop(R0);
                    }
                    self.store(&lhs.ty)?;
                    if lhs.ty.is_aggregate() {
                        self.e.mov_reg(R0, R1);
                    }
                    return Ok(());
                }
                self.gen_addr(lhs)?;
                self.push();
                self.gen_expr(rhs)?;
                if lhs.ty.is_float() != rhs.ty.is_float() {
                    self.cast_to(&lhs.ty, &rhs.ty)?;
                }
                self.pop(R1);
                self.store(&lhs.ty)?;
                if lhs.ty.is_aggregate() {
                    self.e.mov_reg(R0, R1);
                }
            }
            NodeKind::Cast(e) => {
                self.gen_expr(e)?;
                self.cast_to(&n.ty, &e.ty)?;
            }
            NodeKind::Comma(a, b) => {
                self.gen_expr(a)?;
                self.gen_expr(b)?;
            }
            NodeKind::StmtExpr { body, result } => {
                for st in body {
                    self.gen_stmt(st)?;
                }
                if let Some(r) = result {
                    self.gen_expr(r)?;
                }
            }
            NodeKind::Cond { c, a, b } => {
                let l_else = self.new_label();
                let l_end = self.new_label();
                self.gen_cond(c)?;
                self.e.cmp_zero(R0);
                self.e.b(EQ, &format!(".L.else.{}", l_else));
                self.gen_expr(a)?;
                self.e.b(AL, &format!(".L.end.{}", l_end));
                self.e.label(&format!(".L.else.{}", l_else));
                self.gen_expr(b)?;
                self.e.label(&format!(".L.end.{}", l_end));
            }
            NodeKind::LogAnd(a, b) => {
                let l_false = self.new_label();
                let l_end = self.new_label();
                self.gen_cond(a)?;
                self.e.cmp_zero(R0);
                self.e.b(EQ, &format!(".L.false.{}", l_false));
                self.gen_cond(b)?;
                self.e.cmp_zero(R0);
                self.e.b(EQ, &format!(".L.false.{}", l_false));
                self.e.mov_imm(R0, 1);
                self.e.b(AL, &format!(".L.end.{}", l_end));
                self.e.label(&format!(".L.false.{}", l_false));
                self.e.mov_imm(R0, 0);
                self.e.label(&format!(".L.end.{}", l_end));
            }
            NodeKind::LogOr(a, b) => {
                let l_true = self.new_label();
                let l_end = self.new_label();
                self.gen_cond(a)?;
                self.e.cmp_zero(R0);
                self.e.b(NE, &format!(".L.true.{}", l_true));
                self.gen_cond(b)?;
                self.e.cmp_zero(R0);
                self.e.b(NE, &format!(".L.true.{}", l_true));
                self.e.mov_imm(R0, 0);
                self.e.b(AL, &format!(".L.end.{}", l_end));
                self.e.label(&format!(".L.true.{}", l_true));
                self.e.mov_imm(R0, 1);
                self.e.label(&format!(".L.end.{}", l_end));
            }
            NodeKind::Unreachable => {
                self.e.udf0();
            }
            NodeKind::Un { op, e } => {
                self.gen_expr(e)?;
                if n.ty.is_float() || e.ty.is_float() {
                    match op {
                        UnOp::Neg => self.e.vneg_f64(D0, D0),
                        UnOp::Not => {
                            self.const_d(0.0);
                            self.e.vcmp_f64(D0, D1);
                            self.e.vmrs(R2);
                            self.set_flags_from_fpscr(EQ);
                        }
                        UnOp::BitNot => {
                            return Err("operator ~ is not defined for floating point".to_string())
                        }
                    }
                    return Ok(());
                }
                match op {
                    UnOp::Neg => self.e.neg(R0, R0),
                    UnOp::BitNot => self.e.mvn(R0, R0),
                    UnOp::Not => {
                        self.e.cmp_zero(R0);
                        self.e.mov_imm(R0, 0);
                        self.e.movc(EQ, R0, 1);
                    }
                }
            }
            NodeKind::IncDec { e, inc, prefix } => {
                if e.ty.is_float() {
                    self.gen_addr(e)?;
                    self.push();
                    self.load(&e.ty)?;
                    self.e.vstr_f64(D2, SP, 0);
                    self.const_d(1.0);
                    if *inc {
                        self.e.vadd_f64(D0, D0, D1);
                    } else {
                        self.e.vsub_f64(D0, D0, D1);
                    }
                    self.pop(R1);
                    self.store(&e.ty)?;
                    if !*prefix {
                        self.e.vldr_f64(D0, SP, 0);
                    }
                    return Ok(());
                }
                self.gen_addr(e)?;
                self.push();
                self.load(&e.ty)?;
                self.e.mov_reg(R8, R0);
                let step = match &e.ty {
                    Ty::Ptr(_) | Ty::Array(..) => size_of(&e.ty.decay().pointee()).max(1) as i64,
                    _ => 1,
                };
                if *inc {
                    self.add_const(R0, step);
                } else {
                    self.add_const(R0, -step);
                }
                self.pop(R1);
                self.store(&e.ty)?;
                if !*prefix {
                    self.e.mov_reg(R0, R8);
                }
            }
            NodeKind::Bin { op, lhs, rhs } => {
                if lhs.ty.is_float() || rhs.ty.is_float() {
                    self.gen_expr(rhs)?;
                    self.push_d();
                    self.gen_expr(lhs)?;
                    self.e.vldr_f64(D1, SP, 0);
                    self.drop_d();
                    match op {
                        BinOp::Add => self.e.vadd_f64(D0, D0, D1),
                        BinOp::Sub => self.e.vsub_f64(D0, D0, D1),
                        BinOp::Mul => self.e.vmul_f64(D0, D0, D1),
                        BinOp::Div => self.e.vdiv_f64(D0, D0, D1),
                        BinOp::Eq => {
                            self.e.vcmp_f64(D0, D1);
                            self.e.vmrs(R2);
                            self.set_flags_from_fpscr(EQ);
                        }
                        BinOp::Ne => {
                            self.e.vcmp_f64(D0, D1);
                            self.e.vmrs(R2);
                            self.set_flags_from_fpscr(NE);
                        }
                        BinOp::Lt => {
                            self.e.vcmp_f64(D0, D1);
                            self.e.vmrs(R2);
                            self.set_flags_from_fpscr(LT);
                        }
                        BinOp::Le => {
                            self.e.vcmp_f64(D0, D1);
                            self.e.vmrs(R2);
                            self.set_flags_from_fpscr(LE);
                        }
                        _ => {
                            return Err(format!(
                                "operator not supported for floating point (only + - * / and comparisons): {:?}",
                                op
                            ))
                        }
                    }
                    return Ok(());
                }
                self.gen_expr(lhs)?;
                self.push();
                self.gen_expr(rhs)?;
                self.pop(R1);
                let uns = lhs.ty.is_unsigned() || rhs.ty.is_unsigned() || n.ty.is_unsigned();
                let ushr = lhs.ty.is_unsigned();
                match op {
                    BinOp::Add => self.e.add_reg(R0, R1, R0),
                    BinOp::Sub => self.e.sub_reg(R0, R1, R0),
                    BinOp::Mul => self.e.mul(R0, R1, R0),
                    BinOp::Div => {
                        if uns {
                            self.e.udiv(R0, R1, R0)
                        } else {
                            self.e.sdiv(R0, R1, R0)
                        }
                    }
                    BinOp::Mod => {
                        if uns {
                            self.e.udiv(R2, R1, R0);
                        } else {
                            self.e.sdiv(R2, R1, R0);
                        }
                        // R0 = R1 - R2*R0
                        self.e.mul(R12, R2, R0);
                        self.e.sub_reg(R0, R1, R12);
                    }
                    BinOp::Eq => {
                        self.e.cmp_reg(R1, R0);
                        self.e.mov_imm(R0, 0);
                        self.e.movc(EQ, R0, 1);
                    }
                    BinOp::Ne => {
                        self.e.cmp_reg(R1, R0);
                        self.e.mov_imm(R0, 0);
                        self.e.movc(NE, R0, 1);
                    }
                    BinOp::Lt => {
                        self.e.cmp_reg(R1, R0);
                        self.e.mov_imm(R0, 0);
                        self.e.movc(if uns { CC } else { LT }, R0, 1);
                    }
                    BinOp::Le => {
                        self.e.cmp_reg(R1, R0);
                        self.e.mov_imm(R0, 0);
                        self.e.movc(if uns { LS } else { LE }, R0, 1);
                    }
                    BinOp::BitAnd => self.e.and_reg(R0, R1, R0),
                    BinOp::BitOr => self.e.orr_reg(R0, R1, R0),
                    BinOp::BitXor => self.e.eor_reg(R0, R1, R0),
                    BinOp::Shl => self.e.lsl_reg(R0, R1, R0),
                    BinOp::Shr => {
                        if ushr {
                            self.e.lsr_reg(R0, R1, R0)
                        } else {
                            self.e.asr_reg(R0, R1, R0)
                        }
                    }
                }
            }
            NodeKind::FuncAddr(name) => {
                self.e.addr_of(R0, name);
            }
            NodeKind::CallInd {
                callee,
                args,
                ret,
                variadic: _,
            } => {
                let n = args.len();
                let k = 4usize;
                let has_sret = ret.is_aggregate();
                let n_all = n + has_sret as usize;
                let stack_args = if n_all > k { n_all - k } else { 0 };
                let addr = if matches!(callee.ty, Ty::Func(_)) {
                    match &callee.kind {
                        NodeKind::Deref(inner) => (**inner).clone(),
                        _ => (**callee).clone(),
                    }
                } else {
                    (**callee).clone()
                };
                let has_float = args.iter().any(|a| a.ty.is_float());
                if has_float {
                    let mut fcnt = 0usize;
                    for a in args {
                        if a.ty.is_float() {
                            fcnt += 1;
                        }
                    }
                    if fcnt > 8 || n_all > k {
                        return Err("indirect call: floating point arguments must all go in registers".to_string());
                    }
                }
                self.gen_expr(&addr)?;
                self.push();
                let sret_off = if has_sret {
                    let o = self.next_sret_slot();
                    self.e.local_addr(R0, o);
                    self.push();
                    o
                } else {
                    0
                };
                for a in args {
                    self.gen_expr(a)?;
                    if a.ty.is_float() {
                        self.push_d();
                    } else {
                        self.push();
                    }
                }
                let mut total = stack_args * 4;
                if total % 8 != 0 {
                    total += 8 - total % 8;
                }
                if total > 0 {
                    self.e.sub_imm(SP, SP, total as u32);
                }
                self.place_arm_args(args, has_sret, n_all, total)?;
                let mut arg_bytes = if has_sret { 4 } else { 0 };
                for a in args {
                    arg_bytes += if a.ty.is_float() { 8 } else { 4 };
                }
                let addr_off = (total + arg_bytes) as u32;
                self.e.ldr_ri(R12, SP, addr_off);
                self.e.bl_reg(R12);
                if total > 0 {
                    self.e.add_imm(SP, SP, total as u32);
                }
                self.e.add_imm(SP, SP, (arg_bytes + 4) as u32);
                self.depth -= (n_all + 1) as i32;
                if has_sret {
                    self.e.local_addr(R0, sret_off);
                }
            }
            NodeKind::Call {
                name,
                args,
                ret,
                variadic: _,
            } => {
                if name == "__rcc_vla" && args.len() == 1 {
                    self.gen_expr(&args[0])?;
                    self.e.add_imm(R0, R0, 7);
                    self.e.mov_imm(R12, 3);
                    self.e.lsr_reg(R0, R0, R12);
                    self.e.lsl_reg(R0, R0, R12);
                    self.e.sub_reg(SP, SP, R0);
                    self.e.mov_reg(R0, SP);
                    return Ok(());
                }

                let n = args.len();
                let k = 4usize;
                let has_sret = ret.is_aggregate();
                let n_all = n + has_sret as usize;
                let stack_args = if n_all > k { n_all - k } else { 0 };

                if args.len() == 1 && args[0].ty.is_float() {
                    if name == "sqrt" {
                        self.gen_expr(&args[0])?;
                        self.e.vsqrt_f64(D0, D0);
                        return Ok(());
                    }
                    if name == "fabs" {
                        self.gen_expr(&args[0])?;
                        self.e.vabs_f64(D0, D0);
                        return Ok(());
                    }
                }
                let has_float = args.iter().any(|a| a.ty.is_float());
                if has_float {
                    let mut fcnt = 0usize;
                    let mut gpc = 0usize;
                    for a in args {
                        if a.ty.is_float() {
                            fcnt += 1;
                        } else {
                            gpc += 1;
                        }
                    }
                    if fcnt > 8 || gpc > 4 {
                        return Err(format!(
                            "{}: floating point arguments must all go in registers (at most 8 doubles, {} parameters max)",
                            name, k
                        ));
                    }
                }
                let sret_off = if has_sret {
                    let o = self.next_sret_slot();
                    self.e.local_addr(R0, o);
                    self.push();
                    o
                } else {
                    0
                };
                for a in args {
                    self.gen_expr(a)?;
                    if a.ty.is_float() {
                        self.push_d();
                    } else {
                        self.push();
                    }
                }

                let mut total = stack_args * 4;
                if total % 8 != 0 {
                    total += 8 - total % 8;
                }
                if total > 0 {
                    self.e.sub_imm(SP, SP, total as u32);
                }

                self.place_arm_args(args, has_sret, n_all, total)?;
                self.e.bl(name);

                if total > 0 {
                    self.e.add_imm(SP, SP, total as u32);
                }
                let mut arg_bytes = 0usize;
                for a in args {
                    arg_bytes += if a.ty.is_float() { 8 } else { 4 };
                }
                if has_sret {
                    arg_bytes += 4;
                }
                if arg_bytes > 0 {
                    self.e.add_imm(SP, SP, arg_bytes as u32);
                }
                self.depth -= n_all as i32;
                if has_sret {
                    self.e.local_addr(R0, sret_off);
                }
            }
        }
        Ok(())
    }

    // ---------- Statements ----------

    fn gen_stmt(&mut self, s: &Stmt) -> Result<(), String> {
        match s {
            Stmt::Label(name) => {
                let l = format!(".L.u.{}.{}", self.ret_label, name);
                self.e.label(&l);
            }
            Stmt::Goto(name) => {
                let l = format!(".L.u.{}.{}", self.ret_label, name);
                self.e.b(AL, &l);
            }
            Stmt::Null => {}
            Stmt::Asm(..) => {}
            Stmt::Expr(e) => {
                self.gen_expr(e)?;
            }
            Stmt::Return(v) => {
                if let Some(e) = v {
                    self.gen_expr(e)?;
                    let rt = self.cur_ret.clone();
                    if rt.is_aggregate() {
                        let size = size_of(&rt) as i64;
                        let slot = self.cur_ret_slot;
                        self.e.mov_reg(R9, R0);
                        self.e.local_addr(R10, slot);
                        self.e.ldr_ri(R10, R10, 0);
                        self.e.mov_imm(R12, size);
                        self.copy_bytes_hi();
                        self.e.local_addr(R10, slot);
                        self.e.ldr_ri(R0, R10, 0);
                    } else if rt.is_float() != e.ty.is_float() {
                        self.cast_to(&rt, &e.ty)?;
                    }
                }
                let l = self.ret_label.clone();
                self.e.b(AL, &l);
            }
            Stmt::Block(list) => {
                for st in list {
                    self.gen_stmt(st)?;
                }
            }
            Stmt::If { c, t, e } => {
                let l_else = self.new_label();
                let l_end = self.new_label();
                self.gen_cond(c)?;
                self.e.cmp_zero(R0);
                self.e.b(EQ, &format!(".L.else.{}", l_else));
                self.gen_stmt(t)?;
                self.e.b(AL, &format!(".L.end.{}", l_end));
                self.e.label(&format!(".L.else.{}", l_else));
                if let Some(e2) = e {
                    self.gen_stmt(e2)?;
                }
                self.e.label(&format!(".L.end.{}", l_end));
            }
            Stmt::While { c, body } => {
                let l_begin = self.new_label();
                let l_end = self.new_label();
                let bs = format!(".L.begin.{}", l_begin);
                let es = format!(".L.end.{}", l_end);
                self.e.label(&bs);
                self.gen_cond(c)?;
                self.e.cmp_zero(R0);
                self.e.b(EQ, &es);
                self.brk.push(es.clone());
                self.cont.push(bs.clone());
                self.gen_stmt(body)?;
                self.brk.pop();
                self.cont.pop();
                self.e.b(AL, &bs);
                self.e.label(&es);
            }
            Stmt::DoWhile { body, c } => {
                let l_begin = self.new_label();
                let l_cont = self.new_label();
                let l_end = self.new_label();
                let bs = format!(".L.begin.{}", l_begin);
                let cs = format!(".L.cont.{}", l_cont);
                let es = format!(".L.end.{}", l_end);
                self.e.label(&bs);
                self.brk.push(es.clone());
                self.cont.push(cs.clone());
                self.gen_stmt(body)?;
                self.brk.pop();
                self.cont.pop();
                self.e.label(&cs);
                self.gen_cond(c)?;
                self.e.cmp_zero(R0);
                self.e.b(NE, &bs);
                self.e.label(&es);
            }
            Stmt::For {
                init,
                cond,
                inc,
                body,
            } => {
                let l_begin = self.new_label();
                let l_cont = self.new_label();
                let l_end = self.new_label();
                let bs = format!(".L.begin.{}", l_begin);
                let cs = format!(".L.cont.{}", l_cont);
                let es = format!(".L.end.{}", l_end);
                if let Some(i) = init {
                    self.gen_stmt(i)?;
                }
                self.e.label(&bs);
                if let Some(c) = cond {
                    self.gen_cond(c)?;
                    self.e.cmp_zero(R0);
                    self.e.b(EQ, &es);
                }
                self.brk.push(es.clone());
                self.cont.push(cs.clone());
                self.gen_stmt(body)?;
                self.brk.pop();
                self.cont.pop();
                self.e.label(&cs);
                if let Some(i) = inc {
                    self.gen_expr(i)?;
                }
                self.e.b(AL, &bs);
                self.e.label(&es);
            }
            Stmt::Break => {
                let l = self
                    .brk
                    .last()
                    .cloned()
                    .ok_or_else(|| "'break' outside loop or switch".to_string())?;
                self.e.b(AL, &l);
            }
            Stmt::Continue => {
                let l = self
                    .cont
                    .last()
                    .cloned()
                    .ok_or_else(|| "'continue' outside loop".to_string())?;
                self.e.b(AL, &l);
            }
            Stmt::Switch {
                c,
                cases,
                default,
                body,
            } => {
                let l_end = self.new_label();
                let es = format!(".L.end.{}", l_end);
                self.gen_expr(c)?;
                for (val, id) in cases {
                    self.e.mov_imm(R12, *val);
                    self.e.cmp_reg(R0, R12);
                    self.e.b(EQ, &format!(".L.case.{}", id));
                }
                match default {
                    Some(id) => self.e.b(AL, &format!(".L.case.{}", id)),
                    None => self.e.b(AL, &es),
                }
                self.brk.push(es.clone());
                self.gen_stmt(body)?;
                self.brk.pop();
                self.e.label(&es);
            }
            Stmt::Case(id) => {
                self.e.label(&format!(".L.case.{}", id));
            }
        }
        Ok(())
    }
}
