// Code generation: AST -> AArch64 machine code (AAPCS64, common to Linux / Android).
// The strategy matches the x86-64 backend: expression results go in x0, binary operations use the stack + x1,
// and all locals live on the stack (no register allocation). Correctness first, speed later.

use crate::a64::*;
use crate::ast::*;
use crate::types::*;

pub struct CodegenA64 {
    e: A64,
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

impl CodegenA64 {
    pub fn new() -> Self {
        CodegenA64 {
            e: A64::new(),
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

    /// Byte copy from x9 to x10 that keeps x0..x7 (argument registers) intact
    fn copy_bytes_hi(&mut self) {
        let id = self.new_label();
        let l = format!(".L.cph.{}", id);
        let lend = format!(".L.cphend.{}", id);
        self.e.label(&l);
        self.e.cmp_zero(X11);
        self.e.b_cond(EQ, &lend);
        self.e.ldrb(X12, X9, 0);
        self.e.strb(X12, X10, 0);
        self.e.add_imm(X9, X9, 1);
        self.e.add_imm(X10, X10, 1);
        self.e.sub_imm(X11, X11, 1);
        self.e.b(&l);
        self.e.label(&lend);
    }

    /// Byte copy used when a structure is stored or a parameter is copied
    fn copy_bytes(&mut self) {
        let id = self.new_label();
        let l = format!(".L.cpy.{}", id);
        let lend = format!(".L.cpyend.{}", id);
        self.e.label(&l);
        self.e.cmp_zero(X2);
        self.e.b_cond(EQ, &lend);
        self.e.ldrb(X3, X0, 0);
        self.e.strb(X3, X1, 0);
        self.e.add_imm(X0, X0, 1);
        self.e.add_imm(X1, X1, 1);
        self.e.sub_imm(X2, X2, 1);
        self.e.b(&l);
        self.e.label(&lend);
    }

    fn new_label(&mut self) -> usize {
        self.label += 1;
        self.label
    }

    /// Move the pushed argument slots into registers or into the outgoing
    /// stack area. Slot 0 is the hidden structure return pointer when the
    /// callee returns an aggregate, the remaining slots are the arguments.
    fn place_a64_args(
        &mut self,
        args: &[Node],
        has_sret: bool,
        n_all: usize,
        total: usize,
    ) -> Result<(), String> {
        let mut fi = 0u32;
        let mut ii = 0u32;
        let mut sstack = 0u32;
        for j in 0..n_all {
            let off = (total + (n_all - 1 - j) * 16) as u32;
            let f = if has_sret && j == 0 {
                false
            } else {
                args[j - has_sret as usize].ty.is_float()
            };
            if f {
                if fi < 8 {
                    self.e.ldr_d(fi, SP, off);
                    fi += 1;
                } else {
                    self.e.ldr_x(X10, SP, off);
                    self.e.str_x(X10, SP, sstack * 8);
                    sstack += 1;
                }
            } else if ii < 8 {
                self.e.ldr_x(ii, SP, off);
                ii += 1;
            } else {
                self.e.ldr_x(X10, SP, off);
                self.e.str_x(X10, SP, sstack * 8);
                sstack += 1;
            }
        }
        let _ = has_sret;
        Ok(())
    }

    fn push_d(&mut self) {
        self.e.fmov_x_d(X0, D0);
        self.push();
    }

    fn pop_d(&mut self, d: u32) {
        self.pop(X0);
        self.e.fmov_d_x(d, X0);
    }

    fn const_d(&mut self, d: u32, v: f64) {
        self.e.mov_imm(X9, v.to_bits() as i64);
        self.e.fmov_d_x(d, X9);
    }

    /// Condition reduction: floats first become 0/1 placed in X0.
    fn gen_cond(&mut self, n: &Node) -> Result<(), String> {
        self.gen_expr(n)?;
        if n.ty.is_float() {
            self.e.mov_imm(X9, 0);
            self.e.fmov_d_x(D1, X9);
            self.e.fcmp_d(D0, D1);
            self.e.cset(X0, NE);
        }
        Ok(())
    }

    fn push(&mut self) {
        self.e.sub_imm(SP, SP, 16);
        self.e.str_x(X0, SP, 0);
        self.depth += 1;
    }

    fn pop(&mut self, reg: u32) {
        self.e.ldr_x(reg, SP, 0);
        self.e.add_imm(SP, SP, 16);
        self.depth -= 1;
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
                        InitItem::Sym(s) => {
                            syms.push((off, s));
                        }
                    }
                }
                self.e.data_global(&g.name, &img, align);
                if g.is_static {
                    self.e.unglobal(&g.name);
                }
                for (off, s) in syms {
                    self.e.data_abs64(&g.name, off, &s);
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

        // Prologue
        self.e.stp_pre(X29, X30, SP);
        self.e.mov_reg(X29, SP);
        let mut frame_need = f.stack_size.max(0) as usize;
        for off in &self.sret_slots {
            let end = (-*off) as usize;
            if end > frame_need {
                frame_need = end;
            }
        }
        let frame = align_to(frame_need, 16);
        if frame > 0 {
            self.e.sub_sp_imm(frame as u64);
        }

        // AAPCS64: a variadic function spills the eight integer and eight
        // floating argument registers into the frame and publishes the
        // descriptor that `va_start` copies out.
        if f.variadic {
            let sret0 = f.ret.is_aggregate() as usize;
            let mut ntypes: Vec<Ty> = Vec::new();
            if sret0 == 1 {
                ntypes.push(Ty::Ptr(Box::new(Ty::Void)));
            }
            ntypes.extend(f.params.iter().map(|p| p.1.clone()));
            let nlocs = plan_args(Abi::A64, &ntypes, false);
            let mut gp_named = 0i64;
            let mut fp_named = 0i64;
            for l in nlocs.iter() {
                match l {
                    ArgLoc::Gp(_) => gp_named += 1,
                    ArgLoc::Fp(_) => fp_named += 1,
                    ArgLoc::Stack(_) => {}
                }
            }
            self.e.local_addr(X9, f.va_slot);
            for k in 0..8u32 {
                self.e.str_x(k, X9, 32 + k * 8);
            }
            for k in 0..8u32 {
                self.e.str_d(k, X9, 96 + 16 * k);
            }
            self.e.add_imm(X10, X29, 16);
            self.e.str_x(X10, X9, 0);
            self.e.add_imm(X10, X9, 96);
            self.e.str_x(X10, X9, 8);
            self.e.add_imm(X10, X9, 224);
            self.e.str_x(X10, X9, 16);
            self.e.mov_imm(X10, 8 * gp_named - 64);
            self.e.str_w(X10, X9, 24);
            self.e.mov_imm(X10, 16 * fp_named - 128);
            self.e.str_w(X10, X9, 28);
        }

        // Register arguments land in stack slots: integers use x0..x7, floats use d0..d7, each with its own index sequence.
        let sret = f.ret.is_aggregate() as usize;
        let mut ptypes: Vec<Ty> = Vec::new();
        if sret == 1 {
            ptypes.push(Ty::Ptr(Box::new(Ty::Void)));
        }
        ptypes.extend(f.params.iter().map(|p| p.1.clone()));
        let plocs = plan_args(Abi::A64, &ptypes, false);
        if sret == 1 && f.ret_slot != 0 {
            self.e.local_addr(X9, f.ret_slot);
            match plocs[0] {
                ArgLoc::Gp(r) => self.e.str_x(r as u32, X9, 0),
                ArgLoc::Stack(k) => {
                    self.e.ldr_x(X10, X29, (16 + k * 8) as u32);
                    self.e.str_x(X10, X9, 0);
                }
                ArgLoc::Fp(_) => {}
            }
        }
        for (i, (off, ty)) in f.params.iter().enumerate() {
            if ty.is_aggregate() {
                let size = size_of(ty) as i64;
                match plocs[i + sret] {
                    ArgLoc::Gp(r) => self.e.mov_reg(X9, r as u32),
                    ArgLoc::Stack(k) => self.e.ldr_x(X9, X29, (16 + k * 8) as u32),
                    ArgLoc::Fp(_) => continue,
                }
                self.e.local_addr(X10, *off);
                self.e.mov_imm(X11, size);
                self.copy_bytes_hi();
                continue;
            }
            let slot = match plocs[i + sret] {
                // Stack arguments: the caller has already placed them above x29+16.
                ArgLoc::Stack(_) => continue,
                ArgLoc::Gp(r) => r as u32,
                ArgLoc::Fp(k) => {
                    self.e.local_addr(X9, *off);
                    self.e.str_d(k as u32, X9, 0);
                    continue;
                }
            };
            self.e.local_addr(X9, *off);
            match ty {
                Ty::Char => self.e.strb(slot, X9, 0),
                Ty::Short => self.e.strh(slot, X9, 0),
                Ty::Int => self.e.str_w(slot, X9, 0),
                Ty::Long | Ty::Ptr(_) => self.e.str_x(slot, X9, 0),
                Ty::Unsigned(t) => match &**t {
                    Ty::Char => self.e.strb(slot, X9, 0),
                    Ty::Short => self.e.strh(slot, X9, 0),
                    Ty::Int => self.e.str_w(slot, X9, 0),
                    _ => self.e.str_x(slot, X9, 0),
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
        self.e.mov_reg(SP, X29);
        self.e.ldp_post(X29, X30, SP);
        self.e.ret();
        Ok(())
    }

    // ---------- Addresses & loads/stores ----------

    fn gen_addr(&mut self, n: &Node) -> Result<(), String> {
        match &n.kind {
            NodeKind::Local(off) => {
                self.e.local_addr(X0, *off);
                Ok(())
            }
            NodeKind::Global(name) => {
                self.e.addr_of(X0, name);
                Ok(())
            }
            NodeKind::Str(label) => {
                self.e.addr_of(X0, label);
                Ok(())
            }
            NodeKind::Deref(e) => self.gen_expr(e),
            NodeKind::Member { base, offset } => {
                if base.ty.is_aggregate() && !is_lvalue_node(base) {
                    self.gen_expr(base)?;
                } else {
                    self.gen_addr(base)?;
                }
                self.add_const(X0, *offset);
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
            self.e.mov_imm(X9, v);
            self.e.add_reg(rd, rd, X9);
        }
    }

    fn load(&mut self, ty: &Ty) -> Result<(), String> {
        match ty {
            Ty::Char => self.e.ldrsb(X0, X0, 0),
            Ty::Short => self.e.ldrsh(X0, X0, 0),
            Ty::Int => self.e.ldrsw(X0, X0, 0),
            Ty::Long | Ty::Ptr(_) => self.e.ldr_x(X0, X0, 0),
            Ty::Double => {
                self.e.ldr_d(D0, X0, 0);
            }
            Ty::LongDouble => {
                return Err("long double is not implemented for this target".to_string())
            }
            Ty::Unsigned(t) => match &**t {
                Ty::Char => self.e.ldrb(X0, X0, 0),
                Ty::Short => self.e.ldrh(X0, X0, 0),
                Ty::Int => self.e.ldr_w(X0, X0, 0),
                _ => self.e.ldr_x(X0, X0, 0),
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
            Ty::Char => self.e.strb(X0, X1, 0),
            Ty::Short => self.e.strh(X0, X1, 0),
            Ty::Int => self.e.str_w(X0, X1, 0),
            Ty::Long | Ty::Ptr(_) => self.e.str_x(X0, X1, 0),
            Ty::Double => {
                self.e.fmov_x_d(X0, D0);
                self.e.str_x(X0, X1, 0);
            }
            Ty::LongDouble => {
                return Err("long double is not implemented for this target".to_string())
            }
            Ty::Unsigned(t) => match &**t {
                Ty::Char => self.e.strb(X0, X1, 0),
                Ty::Short => self.e.strh(X0, X1, 0),
                Ty::Int => self.e.str_w(X0, X1, 0),
                _ => self.e.str_x(X0, X1, 0),
            },
            Ty::Struct(_) | Ty::Union(_) => {
                let sz = size_of(ty) as i64;
                // x0 = source address, x1 = destination address, copy byte by byte.
                let id = self.new_label();
                let l = format!(".L.cpy.{}", id);
                let lend = format!(".L.cpyend.{}", id);
                self.e.mov_imm(X2, sz);
                self.e.label(&l);
                self.e.cmp_zero(X2);
                self.e.b_cond(EQ, &lend);
                self.e.ldrb(X3, X0, 0);
                self.e.strb(X3, X1, 0);
                self.e.add_imm(X0, X0, 1);
                self.e.add_imm(X1, X1, 1);
                self.e.sub_imm(X2, X2, 1);
                self.e.b(&l);
                self.e.label(&lend);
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
            self.e.scvtf_d_x(D0, X0);
            return Ok(());
        }
        if src.is_float() {
            self.e.fcvtzs_x_d(X0, D0);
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
            Ty::Char => self.e.sxtb(X0, X0),
            Ty::Short => self.e.sxth(X0, X0),
            Ty::Int => self.e.sxtw(X0, X0),
            Ty::Unsigned(t) => match &**t {
                Ty::Char => self.zext_bits(8),
                Ty::Short => self.zext_bits(16),
                Ty::Int => self.zext_bits(32),
                _ => {}
            },
            _ => {}
        }
    }

    /// X0 &= (1 << bits) - 1: clear the high bits using unsigned semantics.
    fn zext_bits(&mut self, bits: u32) {
        let mask: i64 = if bits >= 64 { -1 } else { (1i64 << bits) - 1 };
        self.e.mov_imm(X9, mask);
        self.e.and_reg(X0, X0, X9);
    }

    // ---------- Expressions ----------

    fn gen_expr(&mut self, n: &Node) -> Result<(), String> {
        match &n.kind {
            NodeKind::Float(v) => {
                self.e.mov_imm(X0, v.to_bits() as i64);
                self.e.fmov_d_x(D0, X0);
            }
            NodeKind::Num(v) => {
                self.e.mov_imm(X0, *v);
            }
            NodeKind::Str(label) => {
                self.e.addr_of(X0, label);
            }
            NodeKind::Local(off) => {
                self.e.local_addr(X0, *off);
                self.load(&n.ty)?;
            }
            NodeKind::Global(name) => {
                self.e.addr_of(X0, name);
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
                        // rsp moves during the allocation, so the destination
                        // address is computed afterwards
                        self.gen_expr(rhs)?;
                        self.push();
                        self.gen_addr(lhs)?;
                        self.e.mov_reg(X1, X0);
                        self.pop(X0);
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
                        self.e.mov_reg(X1, X0);
                    } else {
                        self.push();
                        self.gen_addr(lhs)?;
                        self.e.mov_reg(X1, X0);
                        self.pop(X0);
                    }
                    self.store(&lhs.ty)?;
                    if lhs.ty.is_aggregate() {
                        self.e.mov_reg(X0, X1);
                    }
                    return Ok(());
                }
                self.gen_addr(lhs)?;
                self.push();
                self.gen_expr(rhs)?;
                if lhs.ty.is_float() != rhs.ty.is_float() {
                    self.cast_to(&lhs.ty, &rhs.ty)?;
                }
                self.pop(X1);
                self.store(&lhs.ty)?;
                if lhs.ty.is_aggregate() {
                    self.e.mov_reg(X0, X1);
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
                self.e.cmp_zero(X0);
                self.e.b_cond(EQ, &format!(".L.else.{}", l_else));
                self.gen_expr(a)?;
                self.e.b(&format!(".L.end.{}", l_end));
                self.e.label(&format!(".L.else.{}", l_else));
                self.gen_expr(b)?;
                self.e.label(&format!(".L.end.{}", l_end));
            }
            NodeKind::LogAnd(a, b) => {
                let l_false = self.new_label();
                let l_end = self.new_label();
                self.gen_cond(a)?;
                self.e.cmp_zero(X0);
                self.e.b_cond(EQ, &format!(".L.false.{}", l_false));
                self.gen_cond(b)?;
                self.e.cmp_zero(X0);
                self.e.b_cond(EQ, &format!(".L.false.{}", l_false));
                self.e.mov_imm(X0, 1);
                self.e.b(&format!(".L.end.{}", l_end));
                self.e.label(&format!(".L.false.{}", l_false));
                self.e.mov_imm(X0, 0);
                self.e.label(&format!(".L.end.{}", l_end));
            }
            NodeKind::LogOr(a, b) => {
                let l_true = self.new_label();
                let l_end = self.new_label();
                self.gen_cond(a)?;
                self.e.cmp_zero(X0);
                self.e.b_cond(NE, &format!(".L.true.{}", l_true));
                self.gen_cond(b)?;
                self.e.cmp_zero(X0);
                self.e.b_cond(NE, &format!(".L.true.{}", l_true));
                self.e.mov_imm(X0, 0);
                self.e.b(&format!(".L.end.{}", l_end));
                self.e.label(&format!(".L.true.{}", l_true));
                self.e.mov_imm(X0, 1);
                self.e.label(&format!(".L.end.{}", l_end));
            }
            NodeKind::Unreachable => {
                self.e.brk0();
            }
            NodeKind::Un { op, e } => {
                self.gen_expr(e)?;
                if n.ty.is_float() || e.ty.is_float() {
                    match op {
                        UnOp::Neg => self.e.fneg_d(D0, D0),
                        UnOp::Not => {
                            self.e.mov_imm(X9, 0);
                            self.e.fmov_d_x(D1, X9);
                            self.e.fcmp_d(D0, D1);
                            self.e.cset(X0, EQ);
                        }
                        UnOp::BitNot => return Err("operator ~ is not defined for floating point".to_string()),
                    }
                    return Ok(());
                }
                match op {
                    UnOp::Neg => self.e.neg(X0, X0),
                    UnOp::BitNot => self.e.mvn(X0, X0),
                    UnOp::Not => {
                        self.e.cmp_zero(X0);
                        self.e.cset(X0, EQ);
                    }
                }
            }
            NodeKind::IncDec { e, inc, prefix } => {
                if e.ty.is_float() {
                    self.gen_addr(e)?;
                    self.push();
                    self.load(&e.ty)?;
                    self.e.fmov_d(D2, D0);
                    self.const_d(D1, 1.0);
                    if *inc {
                        self.e.fadd_d(D0, D0, D1);
                    } else {
                        self.e.fsub_d(D0, D0, D1);
                    }
                    self.pop(X1);
                    self.store(&e.ty)?;
                    if !*prefix {
                        self.e.fmov_d(D0, D2);
                    }
                    return Ok(());
                }
                self.gen_addr(e)?;
                self.push();
                self.load(&e.ty)?;
                self.e.mov_reg(X8, X0);
                let step = match &e.ty {
                    Ty::Ptr(_) | Ty::Array(..) => size_of(&e.ty.decay().pointee()).max(1) as i64,
                    _ => 1,
                };
                if *inc {
                    self.add_const(X0, step);
                } else {
                    self.add_const(X0, -step);
                }
                self.pop(X1);
                self.store(&e.ty)?;
                if !*prefix {
                    self.e.mov_reg(X0, X8);
                }
            }
            NodeKind::Bin { op, lhs, rhs } => {
                if lhs.ty.is_float() || rhs.ty.is_float() {
                    self.gen_expr(lhs)?;
                    self.push_d();
                    self.gen_expr(rhs)?;
                    self.e.fmov_d(D1, D0);
                    self.pop_d(D0);
                    match op {
                        BinOp::Add => self.e.fadd_d(D0, D0, D1),
                        BinOp::Sub => self.e.fsub_d(D0, D0, D1),
                        BinOp::Mul => self.e.fmul_d(D0, D0, D1),
                        BinOp::Div => self.e.fdiv_d(D0, D0, D1),
                        BinOp::Eq => {
                            self.e.fcmp_d(D0, D1);
                            self.e.cset(X0, EQ);
                        }
                        BinOp::Ne => {
                            self.e.fcmp_d(D0, D1);
                            self.e.cset(X0, NE);
                        }
                        BinOp::Lt => {
                            self.e.fcmp_d(D0, D1);
                            self.e.cset(X0, LT);
                        }
                        BinOp::Le => {
                            self.e.fcmp_d(D0, D1);
                            self.e.cset(X0, LE);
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
                self.pop(X1);
                let uns = lhs.ty.is_unsigned() || rhs.ty.is_unsigned() || n.ty.is_unsigned();
                let ushr = lhs.ty.is_unsigned();
                match op {
                    BinOp::Add => self.e.add_reg(X0, X1, X0),
                    BinOp::Sub => self.e.sub_reg(X0, X1, X0),
                    BinOp::Mul => self.e.mul(X0, X1, X0),
                    BinOp::Div => {
                        if uns {
                            self.e.udiv(X0, X1, X0)
                        } else {
                            self.e.sdiv(X0, X1, X0)
                        }
                    }
                    BinOp::Mod => {
                        if uns {
                            self.e.udiv(X2, X1, X0);
                        } else {
                            self.e.sdiv(X2, X1, X0);
                        }
                        self.e.msub(X0, X2, X0, X1);
                    }
                    BinOp::Eq => {
                        self.e.cmp_reg(X1, X0);
                        self.e.cset(X0, EQ);
                    }
                    BinOp::Ne => {
                        self.e.cmp_reg(X1, X0);
                        self.e.cset(X0, NE);
                    }
                    BinOp::Lt => {
                        self.e.cmp_reg(X1, X0);
                        self.e.cset(X0, if uns { LO } else { LT });
                    }
                    BinOp::Le => {
                        self.e.cmp_reg(X1, X0);
                        self.e.cset(X0, if uns { LS } else { LE });
                    }
                    BinOp::BitAnd => self.e.and_reg(X0, X1, X0),
                    BinOp::BitOr => self.e.orr_reg(X0, X1, X0),
                    BinOp::BitXor => self.e.eor_reg(X0, X1, X0),
                    BinOp::Shl => self.e.lslv(X0, X1, X0),
                    BinOp::Shr => {
                        if ushr {
                            self.e.lsrv(X0, X1, X0)
                        } else {
                            self.e.asrv(X0, X1, X0)
                        }
                    }
                }
            }
            NodeKind::FuncAddr(name) => {
                self.e.addr_of(X0, name);
            }
            NodeKind::CallInd {
                callee,
                args,
                ret,
                variadic: _,
            } => {
                let n = args.len();
                let k = 8usize;
                let has_sret = ret.is_aggregate();
                let n_all = n + has_sret as usize;
                let stack_args = if n_all > k { n_all - k } else { 0 };
                // If the callee type is Func (e.g. (*fp)): take the inner pointer value;
                // if it is Ptr(Func) (e.g. arr[i], fp): it is already a pointer value.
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
                    self.e.local_addr(X0, o);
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
                let mut total = stack_args * 8;
                if total % 16 != 0 {
                    total += 8;
                }
                if total > 0 {
                    self.e.sub_imm(SP, SP, total as u32);
                }
                self.place_a64_args(args, has_sret, n_all, total)?;
                let addr_off = (total + n_all * 16) as u32;
                self.e.ldr_x(X9, SP, addr_off);
                self.e.blr(X9);
                if total > 0 {
                    self.e.add_imm(SP, SP, total as u32);
                }
                self.e.add_imm(SP, SP, ((n_all + 1) * 16) as u32);
                self.depth -= (n_all + 1) as i32;
                if has_sret {
                    self.e.local_addr(X0, sret_off);
                } else {
                    self.truncate_to(ret);
                }
            }
            NodeKind::Call {
                name,
                args,
                ret,
                variadic: _,
            } => {
                if name == "__rcc_vla" && args.len() == 1 {
                    // reserve the rounded size on the stack, hand back sp
                    self.gen_expr(&args[0])?;
                    self.e.add_imm(X0, X0, 15);
                    self.e.mov_imm(X9, 4);
                    self.e.lsrv(X0, X0, X9);
                    self.e.lslv(X0, X0, X9);
                    self.e.sub_sp_reg(X0);
                    self.e.add_imm(X0, SP, 0);
                    return Ok(());
                }

                let n = args.len();
                let k = 8usize;
                let has_sret = ret.is_aggregate();
                let n_all = n + has_sret as usize;
                let stack_args = if n_all > k { n_all - k } else { 0 };

                if args.len() == 1 && args[0].ty.is_float() {
                    if name == "sqrt" {
                        self.gen_expr(&args[0])?;
                        self.e.fsqrt_d(D0, D0);
                        return Ok(());
                    }
                    if name == "fabs" {
                        self.gen_expr(&args[0])?;
                        self.e.fabs_d(D0, D0);
                        return Ok(());
                    }
                }
                let has_float = args.iter().any(|a| a.ty.is_float());
                if has_float {
                    let mut fcnt = 0usize;
                    for a in args {
                        if a.ty.is_float() {
                            fcnt += 1;
                        }
                    }
                    if fcnt > 8 || n_all > k {
                        return Err(format!(
                            "{}: floating point arguments must all go in registers (at most 8 doubles, {} parameters max)",
                            name, k
                        ));
                    }
                }
                let sret_off = if has_sret {
                    let o = self.next_sret_slot();
                    self.e.local_addr(X0, o);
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

                let mut total = stack_args * 8;
                if total % 16 != 0 {
                    total += 8;
                }
                if total > 0 {
                    self.e.sub_imm(SP, SP, total as u32);
                }

                self.place_a64_args(args, has_sret, n_all, total)?;

                self.e.bl(name);

                if total > 0 {
                    self.e.add_imm(SP, SP, total as u32);
                }
                if n_all > 0 {
                    self.e.add_imm(SP, SP, (n_all * 16) as u32);
                }
                self.depth -= n_all as i32;
                if has_sret {
                    self.e.local_addr(X0, sret_off);
                } else {
                    // AAPCS64 leaves the upper half of a narrow integer return
                    // value unspecified; sign extend before later 64-bit use.
                    self.truncate_to(ret);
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
                self.e.b(&l);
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
                        // x9 = source (the local value), x10 = destination
                        self.e.mov_reg(X9, X0);
                        self.e.local_addr(X10, slot);
                        self.e.ldr_x(X10, X10, 0);
                        self.e.mov_imm(X11, size);
                        self.copy_bytes_hi();
                        self.e.local_addr(X10, slot);
                        self.e.ldr_x(X0, X10, 0);
                    } else if rt.is_float() != e.ty.is_float() {
                        self.cast_to(&rt, &e.ty)?;
                    }
                }
                let l = self.ret_label.clone();
                self.e.b(&l);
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
                self.e.cmp_zero(X0);
                self.e.b_cond(EQ, &format!(".L.else.{}", l_else));
                self.gen_stmt(t)?;
                self.e.b(&format!(".L.end.{}", l_end));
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
                self.e.cmp_zero(X0);
                self.e.b_cond(EQ, &es);
                self.brk.push(es.clone());
                self.cont.push(bs.clone());
                self.gen_stmt(body)?;
                self.brk.pop();
                self.cont.pop();
                self.e.b(&bs);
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
                self.e.cmp_zero(X0);
                self.e.b_cond(NE, &bs);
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
                    self.e.cmp_zero(X0);
                    self.e.b_cond(EQ, &es);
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
                self.e.b(&bs);
                self.e.label(&es);
            }
            Stmt::Break => {
                let l = self
                    .brk
                    .last()
                    .cloned()
                    .ok_or_else(|| "'break' outside loop or switch".to_string())?;
                self.e.b(&l);
            }
            Stmt::Continue => {
                let l = self
                    .cont
                    .last()
                    .cloned()
                    .ok_or_else(|| "'continue' outside loop".to_string())?;
                self.e.b(&l);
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
                    self.e.mov_imm(X9, *val);
                    self.e.cmp_reg(X0, X9);
                    self.e.b_cond(EQ, &format!(".L.case.{}", id));
                }
                match default {
                    Some(id) => self.e.b(&format!(".L.case.{}", id)),
                    None => self.e.b(&es),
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
