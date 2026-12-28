// Code generation: AST -> 32-bit x86 (i386) machine code, cdecl calling convention.
// Semantics mirror codegen_a64.rs: results go in eax, binary operations use the stack + ecx,
// all locals live on the stack, stack slots are 4 bytes, and all arguments are pushed onto the stack by the caller.

use crate::ast::*;
use crate::types::*;
use crate::x86::*;

pub struct Codegen386 {
    e: X86,
    depth: i32,
    label: usize,
    brk: Vec<String>,
    cont: Vec<String>,
    ret_label: String,
    /// double constants: label + raw little-endian bytes
    fconsts: Vec<(String, [u8; 8])>,
    cur_ret: Ty,
    cur_ret_slot: i64,
    sret_slots: Vec<i64>,
    sret_next: usize,
}

impl Codegen386 {
    pub fn new() -> Self {
        Codegen386 {
            e: X86::new(),
            depth: 0,
            label: 0,
            brk: Vec::new(),
            cont: Vec::new(),
            ret_label: String::new(),
            fconsts: Vec::new(),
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

    // ---------- x87 helpers ----------
    // A double lives in st(0); every other type lives in eax.
    // Spilling st(0) costs two 4-byte depth slots.

    fn dbl_spill(&mut self) {
        self.e.sub_ri(ESP, 8);
        self.e.fstp_m64(ESP, 0);
        self.depth += 2;
    }

    /// Bring the value of an expression of type `ty` into st(0).
    fn to_st0(&mut self, ty: &Ty) {
        if ty.is_float() {
            return;
        }
        if ty.is_unsigned() && size_of(ty) == 4 {
            // Values above 2^31 need a zero-extended 64-bit load, fild m32
            // would interpret them as negative
            self.e.sub_ri(ESP, 8);
            self.e.store(EAX, ESP, 0, 4);
            self.e.mov_ri(EAX, 0);
            self.e.store(EAX, ESP, 4, 4);
            self.e.fild_m64(ESP, 0);
            self.e.add_ri(ESP, 8);
            return;
        }
        // eax -> st(0) through a temporary stack slot
        self.e.push(EAX);
        self.e.fild_m32(ESP, 0);
        self.e.add_ri(ESP, 4);
    }

    /// st(0) -> eax with truncation toward zero, per C conversion rules
    fn dbl_to_int(&mut self, ty: &Ty) {
        self.e.sub_ri(ESP, 8);
        self.e.fnstcw_m16(ESP, 0);
        self.e.load(EAX, ESP, 0, 2);
        self.e.or_ri(EAX, 0x0C00); // RC = 11 (round toward zero)
        self.e.store(EAX, ESP, 2, 2);
        self.e.fldcw_m16(ESP, 2);
        self.e.fistp_m32(ESP, 4);
        self.e.fldcw_m16(ESP, 0);
        self.e.load(EAX, ESP, 4, 4);
        self.e.add_ri(ESP, 8);
        self.truncate_to(ty);
    }

    fn dbl_discard(&mut self) {
        self.e.fstp_st0();
    }

    fn dbl_const(&mut self, v: f64) -> String {
        let id = self.new_label();
        let name = format!(".L.fc.{}", id);
        self.fconsts.push((name.clone(), v.to_bits().to_le_bytes()));
        name
    }

    /// Compare st(0) with the double at [esp]: sets flags via sahf.
    fn dbl_compare(&mut self, off: i32) {
        self.e.fcomp_m64(ESP, off as i64);
        self.e.fnstsw_ax();
        self.e.sahf();
    }

    /// Set al from the comparison flags, treating unordered (PF=1) as false.
    fn setcc_ordered(&mut self, cc: u8) {
        // setcc al ; setnp cl ; and al, cl
        self.e.setcc(cc);
        self.e.b(0x0F);
        self.e.b(0x9B);
        self.e.b(0xC1); // setnp cl
        self.e.b(0x20);
        self.e.b(0xC8); // and al, cl
        self.e.b(0x0F);
        self.e.b(0xB6);
        self.e.b(0xC0); // movzbl eax, al
    }

    fn new_label(&mut self) -> usize {
        self.label += 1;
        self.label
    }

    fn push(&mut self) {
        self.e.push(EAX);
        self.depth += 1;
    }

    fn pop(&mut self, reg: u32) {
        self.e.pop(reg);
        self.depth -= 1;
    }

    /// Return a per-type slot width (on i386 long/ptr are 4 bytes; char/short also go in 4-byte slots).
    fn slot(ty: &Ty) -> u32 {
        let s = size_of(ty);
        if s >= 4 {
            4
        } else {
            s as u32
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
        let consts = self.fconsts.clone();
        for (label, bytes) in &consts {
            self.e.rodata_label(label, bytes);
        }

        let globals = prog.globals.clone();
        for g in &globals {
            self.gen_global(g)?;
        }

        let obj = self.e.finish()?;
        // <stdatomic.h> read-modify-write operations call runtime helpers that
        // only the x86-64 targets ship; naming the symbol is clearer than a
        // link error about a missing name.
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
                    self.e.data_abs32(&g.name, off, &s);
                }
            }
        }
        Ok(())
    }

    fn gen_func(&mut self, f: &Function) -> Result<(), String> {
        self.cur_ret = f.ret.clone();
        self.cur_ret_slot = f.ret_slot;
        self.sret_slots = sret_frame_slots(&f.body, f.stack_size);
        self.sret_next = 0;
        self.depth = 0;
        self.e.label(&f.name);
        if !f.is_static {
            self.e.global(&f.name);
        }

        // Prologue: push ebp; mov ebp, esp; sub esp, frame
        self.e.push(EBP);
        self.e.mov_rr(EBP, ESP);
        let mut frame_need = f.stack_size.max(0) as usize;
        for off in &self.sret_slots {
            let end = (-*off) as usize;
            if end > frame_need {
                frame_need = end;
            }
        }
        let frame = align_to(frame_need, 16);
        if frame > 0 {
            self.e.sub_ri(ESP, frame as i32);
        }

        // Under cdecl all arguments are at [ebp+8+i*4]; the parser has already computed the offsets, so no copy is needed.
        let sret = f.ret.is_aggregate() as usize;
        if sret == 1 && f.ret_slot != 0 {
            self.e.load(EAX, EBP, 8, 4);
            self.e.store(EAX, EBP, f.ret_slot, 4);
        }
        // Structures arrive as a pointer to a caller owned copy; keep a local
        // copy so that a write to the parameter cannot escape
        for (i, (off, ty)) in f.params.iter().enumerate() {
            if !ty.is_aggregate() {
                continue;
            }
            let src_off = 8 + ((i + sret) as i64) * 4;
            let size = size_of(ty) as i32;
            let id = self.new_label();
            self.e.load(EAX, EBP, src_off, 4);
            self.e.local_addr(ECX, *off);
            self.e.mem_copy(size, id);
        }

        self.ret_label = format!(".L.return.{}", f.name);
        self.gen_stmt(&f.body)?;

        let rl = self.ret_label.clone();
        self.e.label(&rl);
        self.e.mov_rr(ESP, EBP);
        self.e.pop(EBP);
        self.e.ret();
        Ok(())
    }

    // ---------- Addresses & loads/stores ----------

    fn gen_addr(&mut self, n: &Node) -> Result<(), String> {
        match &n.kind {
            NodeKind::Local(off) => {
                self.e.local_addr(EAX, *off);
                Ok(())
            }
            NodeKind::Global(name) => {
                self.e.addr_of(EAX, name);
                Ok(())
            }
            NodeKind::Str(label) => {
                self.e.addr_of(EAX, label);
                Ok(())
            }
            NodeKind::Deref(e) => self.gen_expr(e),
            NodeKind::Member { base, offset } => {
                if base.ty.is_aggregate() && !is_lvalue_node(base) {
                    self.gen_expr(base)?;
                } else {
                    self.gen_addr(base)?;
                }
                if *offset != 0 {
                    self.e.add_ri(EAX, *offset as i32);
                }
                Ok(())
            }
            _ => Err("internal: expression is not addressable".to_string()),
        }
    }

    fn load(&mut self, ty: &Ty) -> Result<(), String> {
        match ty {
            Ty::Char => self.e.load_reg(EAX, 1),
            Ty::Short => self.e.load_reg(EAX, 2),
            Ty::Int => self.e.load_reg(EAX, 4),
            Ty::Long | Ty::Ptr(_) => self.e.load_reg(EAX, 4),
            Ty::Double => self.e.fld_m64(EAX, 0),
            Ty::LongDouble => return Err("long double is not implemented for this target".to_string()),
            Ty::Unsigned(t) => match &**t {
                Ty::Char => self.e.load_reg_u(EAX, 1),
                Ty::Short => self.e.load_reg_u(EAX, 2),
                _ => self.e.load_reg(EAX, 4),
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
            Ty::Char => self.e.store_reg(EAX, ECX, 1),
            Ty::Short => self.e.store_reg(EAX, ECX, 2),
            Ty::Int | Ty::Long | Ty::Ptr(_) => self.e.store_reg(EAX, ECX, 4),
            // st(0) holds the value, ecx holds the address; keep the value so
            // an assignment can still be used as an expression
            Ty::Double => self.e.fst_m64(ECX, 0),
            Ty::Unsigned(t) => match &**t {
                Ty::Char => self.e.store_reg(EAX, ECX, 1),
                Ty::Short => self.e.store_reg(EAX, ECX, 2),
                _ => self.e.store_reg(EAX, ECX, 4),
            },
            Ty::Struct(_) | Ty::Union(_) => {
                let id = self.new_label();
                let sz = size_of(ty) as i32;
                self.e.mem_copy(sz, id);
            }
            _ => return Err("cannot store to this type".to_string()),
        }
        Ok(())
    }

    fn truncate_to(&mut self, ty: &Ty) {
        match ty {
            Ty::Char => {
                // movsx eax, al
                self.e.b(0x0F);
                self.e.b(0xBE);
                self.e.b(0xC0);
            }
            Ty::Short => {
                // movsx eax, ax
                self.e.b(0x0F);
                self.e.b(0xBF);
                self.e.b(0xC0);
            }
            Ty::Unsigned(t) => match &**t {
                Ty::Char => {
                    // movzx eax, al
                    self.e.b(0x0F);
                    self.e.b(0xB6);
                    self.e.b(0xC0);
                }
                Ty::Short => {
                    // movzx eax, ax
                    self.e.b(0x0F);
                    self.e.b(0xB7);
                    self.e.b(0xC0);
                }
                _ => {}
            },
            _ => {}
        }
    }

    // ---------- Expressions ----------

    fn gen_expr(&mut self, n: &Node) -> Result<(), String> {
        match &n.kind {
            NodeKind::Float(v) => {
                let label = self.dbl_const(*v);
                self.e.fld_sym(&label);
            }
            NodeKind::Num(v) => {
                self.e.mov_ri(EAX, *v as i32);
            }
            NodeKind::Str(label) => {
                self.e.addr_of(EAX, label);
            }
            NodeKind::Local(off) => {
                self.e.local_addr(EAX, *off);
                self.load(&n.ty)?;
            }
            NodeKind::Global(name) => {
                self.e.addr_of(EAX, name);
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
                        self.e.mov_rr(ECX, EAX);
                        self.pop(EAX);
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
                        if lhs.ty.is_float() {
                            self.to_st0(&rhs.ty);
                        } else {
                            self.dbl_to_int(&lhs.ty);
                        }
                    }
                    if lhs.ty.is_float() {
                        self.gen_addr(lhs)?;
                        self.e.mov_rr(ECX, EAX);
                    } else {
                        self.push();
                        self.gen_addr(lhs)?;
                        self.e.mov_rr(ECX, EAX);
                        self.pop(EAX);
                    }
                    self.store(&lhs.ty)?;
                    if lhs.ty.is_aggregate() {
                        self.e.mov_rr(EAX, ECX);
                    }
                    return Ok(());
                }
                self.gen_addr(lhs)?;
                self.push();
                self.gen_expr(rhs)?;
                if lhs.ty.is_float() != rhs.ty.is_float() {
                    if lhs.ty.is_float() {
                        self.to_st0(&rhs.ty);
                    } else {
                        self.dbl_to_int(&lhs.ty);
                    }
                }
                self.pop(ECX);
                self.store(&lhs.ty)?;
                if lhs.ty.is_aggregate() {
                    self.e.mov_rr(EAX, ECX);
                }
            }
            NodeKind::Cast(e) => {
                self.gen_expr(e)?;
                if n.ty.is_float() {
                    // int -> double
                    self.to_st0(&e.ty);
                } else if e.ty.is_float() {
                    self.dbl_to_int(&n.ty);
                } else {
                    self.truncate_to(&n.ty);
                }
            }
            NodeKind::Comma(a, b) => {
                self.gen_expr(a)?;
                if a.ty.is_float() {
                    self.dbl_discard();
                }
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
                self.gen_expr(c)?;
                self.e.test_self(EAX);
                self.e.jcc(EQ, &format!(".L.else.{}", l_else));
                self.gen_expr(a)?;
                self.e.jmp(&format!(".L.end.{}", l_end));
                self.e.label(&format!(".L.else.{}", l_else));
                self.gen_expr(b)?;
                self.e.label(&format!(".L.end.{}", l_end));
            }
            NodeKind::LogAnd(a, b) => {
                let l_false = self.new_label();
                let l_end = self.new_label();
                self.gen_expr(a)?;
                self.e.test_self(EAX);
                self.e.jcc(EQ, &format!(".L.false.{}", l_false));
                self.gen_expr(b)?;
                self.e.test_self(EAX);
                self.e.jcc(EQ, &format!(".L.false.{}", l_false));
                self.e.mov_ri(EAX, 1);
                self.e.jmp(&format!(".L.end.{}", l_end));
                self.e.label(&format!(".L.false.{}", l_false));
                self.e.mov_ri(EAX, 0);
                self.e.label(&format!(".L.end.{}", l_end));
            }
            NodeKind::LogOr(a, b) => {
                let l_true = self.new_label();
                let l_end = self.new_label();
                self.gen_expr(a)?;
                self.e.test_self(EAX);
                self.e.jcc(NE, &format!(".L.true.{}", l_true));
                self.gen_expr(b)?;
                self.e.test_self(EAX);
                self.e.jcc(NE, &format!(".L.true.{}", l_true));
                self.e.mov_ri(EAX, 0);
                self.e.jmp(&format!(".L.end.{}", l_end));
                self.e.label(&format!(".L.true.{}", l_true));
                self.e.mov_ri(EAX, 1);
                self.e.label(&format!(".L.end.{}", l_end));
            }
            NodeKind::Unreachable => {
                self.e.ud2();
            }
            NodeKind::Un { op, e } => {
                self.gen_expr(e)?;
                if e.ty.is_float() {
                    match op {
                        UnOp::Neg => self.e.fchs(),
                        UnOp::Not => {
                            // !d  ==  d == 0.0
                            self.dbl_spill();
                            let z = self.dbl_const(0.0);
                            self.e.fld_sym(&z);
                            self.dbl_compare(0);
                            self.setcc_ordered(EQ);
                            self.e.add_ri(ESP, 8);
                            self.depth -= 2;
                        }
                        _ => {}
                    }
                    return Ok(());
                }
                match op {
                    UnOp::Neg => self.e.neg(EAX),
                    UnOp::BitNot => self.e.not(EAX),
                    UnOp::Not => {
                        self.e.test_self(EAX);
                        self.e.setcc(EQ);
                    }
                }
            }
            NodeKind::IncDec { e, inc, prefix } => {
                if e.ty.is_float() {
                    // old value is kept in a spill slot so postfix ++/-- can
                    // still yield it
                    self.gen_addr(e)?;
                    self.push();
                    self.e.fld_m64(EAX, 0);
                    self.dbl_spill(); // [esp] = old
                    self.e.fld_m64(ESP, 0);
                    self.e.fld1();
                    if *inc {
                        self.e.faddp();
                    } else {
                        self.e.fsubp();
                    }
                    self.e.load(ECX, ESP, 8, 4); // address
                    self.e.fst_m64(ECX, 0);
                    if !*prefix {
                        self.e.fstp_st0();
                        self.e.fld_m64(ESP, 0);
                    }
                    self.e.add_ri(ESP, 12);
                    self.depth -= 3;
                    return Ok(());
                }
                self.gen_addr(e)?;
                self.push();
                self.load(&e.ty)?;
                self.e.mov_rr(EDX, EAX);
                let step = match &e.ty {
                    Ty::Ptr(_) | Ty::Array(..) => size_of(&e.ty.decay().pointee()).max(1) as i32,
                    _ => 1,
                };
                if *inc {
                    self.e.add_ri(EAX, step);
                } else {
                    self.e.sub_ri(EAX, step);
                }
                self.pop(ECX);
                self.store(&e.ty)?;
                if !*prefix {
                    self.e.mov_rr(EAX, EDX);
                }
            }
            NodeKind::Bin { op, lhs, rhs } => {
                if lhs.ty.is_float() || rhs.ty.is_float() {
                    // x87: both operands are doubles. lhs goes to a spill slot
                    // first, then rhs is spilled below it, and the operation is
                    // computed as lhs <op> rhs from memory.
                    self.gen_expr(lhs)?;
                    self.to_st0(&lhs.ty);
                    self.dbl_spill();
                    self.gen_expr(rhs)?;
                    self.to_st0(&rhs.ty);
                    self.dbl_spill();
                    // [esp] = rhs, [esp+8] = lhs
                    match op {
                        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div => {
                            self.e.fld_m64(ESP, 8);
                            match op {
                                BinOp::Add => self.e.fadd_m64(ESP, 0),
                                BinOp::Sub => self.e.fsub_m64(ESP, 0),
                                BinOp::Mul => self.e.fmul_m64(ESP, 0),
                                _ => self.e.fdiv_m64(ESP, 0),
                            }
                            self.e.add_ri(ESP, 16);
                            self.depth -= 4;
                        }
                        BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le => {
                            self.e.fld_m64(ESP, 8);
                            self.dbl_compare(0);
                            match op {
                                BinOp::Eq => self.setcc_ordered(EQ),
                                BinOp::Ne => {
                                    self.e.setcc(NE);
                                    self.e.b(0x0F);
                                    self.e.b(0x9A);
                                    self.e.b(0xC1); // setp cl
                                    self.e.b(0x08);
                                    self.e.b(0xC8); // or al, cl
                                    self.e.b(0x0F);
                                    self.e.b(0xB6);
                                    self.e.b(0xC0);
                                }
                                BinOp::Lt => self.setcc_ordered(B),
                                _ => self.setcc_ordered(BE),
                            }
                            self.e.add_ri(ESP, 16);
                            self.depth -= 4;
                        }
                        _ => {
                            return Err(format!(
                                "operator not supported on double in the i386 backend: {:?}",
                                op
                            ))
                        }
                    }
                    return Ok(());
                }
                self.gen_expr(lhs)?;
                self.push();
                self.gen_expr(rhs)?;
                self.pop(ECX); // ecx = lhs, eax = rhs
                let uns = lhs.ty.is_unsigned() || rhs.ty.is_unsigned() || n.ty.is_unsigned();
                let ushr = lhs.ty.is_unsigned();
                match op {
                    BinOp::Add => self.e.add_rr(EAX, ECX),
                    BinOp::Sub => {
                        self.e.sub_rr(ECX, EAX);
                        self.e.mov_rr(EAX, ECX);
                    }
                    BinOp::Mul => self.e.imul_rr(EAX, ECX),
                    BinOp::Div => {
                        // eax=rhs, ecx=lhs; swap to eax=lhs, ecx=rhs before dividing.
                        self.e.xchg_eax(ECX);
                        if uns {
                            self.e.xor_rr(EDX, EDX);
                            self.e.div(ECX);
                        } else {
                            self.e.cdq();
                            self.e.idiv(ECX);
                        }
                    }
                    BinOp::Mod => {
                        self.e.xchg_eax(ECX);
                        if uns {
                            self.e.xor_rr(EDX, EDX);
                            self.e.div(ECX);
                        } else {
                            self.e.cdq();
                            self.e.idiv(ECX);
                        }
                        self.e.mov_rr(EAX, EDX);
                    }
                    BinOp::Eq => {
                        self.e.cmp_rr(ECX, EAX);
                        self.e.setcc(EQ);
                    }
                    BinOp::Ne => {
                        self.e.cmp_rr(ECX, EAX);
                        self.e.setcc(NE);
                    }
                    BinOp::Lt => {
                        self.e.cmp_rr(ECX, EAX);
                        self.e.setcc(if uns { B } else { LT });
                    }
                    BinOp::Le => {
                        self.e.cmp_rr(ECX, EAX);
                        self.e.setcc(if uns { BE } else { LE });
                    }
                    BinOp::BitAnd => self.e.and_rr(EAX, ECX),
                    BinOp::BitOr => self.e.or_rr(EAX, ECX),
                    BinOp::BitXor => self.e.xor_rr(EAX, ECX),
                    BinOp::Shl => {
                        self.e.mov_rr(EDX, ECX);
                        self.e.mov_rr(ECX, EAX);
                        self.e.mov_rr(EAX, EDX);
                        self.e.shl_cl(EAX);
                    }
                    BinOp::Shr => {
                        self.e.mov_rr(EDX, ECX);
                        self.e.mov_rr(ECX, EAX);
                        self.e.mov_rr(EAX, EDX);
                        if ushr {
                            self.e.shr_cl(EAX);
                        } else {
                            self.e.sar_cl(EAX);
                        }
                    }
                }
            }
            NodeKind::FuncAddr(name) => {
                self.e.addr_of(EAX, name);
            }
            NodeKind::CallInd {
                callee,
                args,
                ret,
                variadic: _,
            } => {
                let n = args.len();
                let has_sret = ret.is_aggregate();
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
                self.gen_expr(&addr)?;
                self.push();
                // cdecl: push the arguments right to left so that the first
                // argument ends up at the lowest address
                let mut total = 0i32;
                for a in args.iter().rev() {
                    if a.ty.is_float() {
                        self.gen_expr(a)?;
                        self.to_st0(&a.ty);
                        self.e.sub_ri(ESP, 8);
                        self.e.fstp_m64(ESP, 0);
                        self.depth += 2;
                        total += 8;
                    } else {
                        self.gen_expr(a)?;
                        self.push();
                        total += 4;
                    }
                }
                // the hidden return pointer goes in last so that it sits just
                // above the return address
                let mut sret_off = 0i64;
                if has_sret {
                    sret_off = self.next_sret_slot();
                    self.e.local_addr(EAX, sret_off);
                    self.push();
                    total += 4;
                }
                self.e.load(EAX, ESP, total as i64, 4);
                self.e.call_reg(EAX);
                if total + 4 > 0 {
                    self.e.add_ri(ESP, total + 4);
                }
                if has_sret {
                    self.e.local_addr(EAX, sret_off);
                }
                self.depth -= (args.len() + 1) as i32;
            }
            NodeKind::Call {
                name,
                args,
                ret,
                variadic: _,
            } => {
                if name == "__rcc_vla" && args.len() == 1 {
                    self.gen_expr(&args[0])?;
                    self.e.add_ri(EAX, 15);
                    self.e.and_ri(EAX, -16);
                    self.e.sub_rr(ESP, EAX);
                    self.e.mov_rr(EAX, ESP);
                    return Ok(());
                }
                // built-in math: sqrt / fabs go straight to x87, no libm
                if args.len() == 1 && args[0].ty.is_float() {
                    if name == "sqrt" {
                        self.gen_expr(&args[0])?;
                        self.e.fsqrt();
                        return Ok(());
                    }
                    if name == "fabs" {
                        self.gen_expr(&args[0])?;
                        self.e.fabs();
                        return Ok(());
                    }
                }
                let n = args.len();
                let _ = n;
                let has_sret = ret.is_aggregate();
                let mut total = 0i32;
                for a in args.iter().rev() {
                    if a.ty.is_float() {
                        self.gen_expr(a)?;
                        self.to_st0(&a.ty);
                        self.e.sub_ri(ESP, 8);
                        self.e.fstp_m64(ESP, 0);
                        self.depth += 2;
                        total += 8;
                    } else {
                        self.gen_expr(a)?;
                        self.push();
                        total += 4;
                    }
                }

                let mut sret_off = 0i64;
                if has_sret {
                    sret_off = self.next_sret_slot();
                    self.e.local_addr(EAX, sret_off);
                    self.push();
                    total += 4;
                }
                self.e.call(name);

                if total > 0 {
                    self.e.add_ri(ESP, total);
                }
                self.depth -= args.len() as i32;
                if has_sret {
                    self.e.local_addr(EAX, sret_off);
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
                self.e.jmp(&l);
            }
            Stmt::Null => {}
            Stmt::Asm(..) => {}
            Stmt::Expr(e) => {
                self.gen_expr(e)?;
                if e.ty.is_float() {
                    self.dbl_discard();
                }
            }
            Stmt::Return(v) => {
                if let Some(e) = v {
                    self.gen_expr(e)?;
                    let rt = self.cur_ret.clone();
                    if rt.is_aggregate() {
                        let size = size_of(&rt) as i32;
                        let id = self.new_label();
                        let slot = self.cur_ret_slot;
                        self.e.load(ECX, EBP, slot, 4);
                        self.e.mem_copy(size, id);
                        self.e.load(EAX, EBP, slot, 4);
                    } else if rt.is_float() != e.ty.is_float() {
                        if rt.is_float() {
                            self.to_st0(&e.ty);
                        } else {
                            self.dbl_to_int(&rt);
                        }
                    }
                }
                let l = self.ret_label.clone();
                self.e.jmp(&l);
            }
            Stmt::Block(list) => {
                for st in list {
                    self.gen_stmt(st)?;
                }
            }
            Stmt::If { c, t, e } => {
                let l_else = self.new_label();
                let l_end = self.new_label();
                self.gen_expr(c)?;
                self.e.test_self(EAX);
                self.e.jcc(EQ, &format!(".L.else.{}", l_else));
                self.gen_stmt(t)?;
                self.e.jmp(&format!(".L.end.{}", l_end));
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
                self.gen_expr(c)?;
                self.e.test_self(EAX);
                self.e.jcc(EQ, &es);
                self.brk.push(es.clone());
                self.cont.push(bs.clone());
                self.gen_stmt(body)?;
                self.brk.pop();
                self.cont.pop();
                self.e.jmp(&bs);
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
                self.gen_expr(c)?;
                self.e.test_self(EAX);
                self.e.jcc(NE, &bs);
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
                    self.gen_expr(c)?;
                    self.e.test_self(EAX);
                    self.e.jcc(EQ, &es);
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
                self.e.jmp(&bs);
                self.e.label(&es);
            }
            Stmt::Break => {
                let l = self
                    .brk
                    .last()
                    .cloned()
                    .ok_or_else(|| "'break' outside loop or switch".to_string())?;
                self.e.jmp(&l);
            }
            Stmt::Continue => {
                let l = self
                    .cont
                    .last()
                    .cloned()
                    .ok_or_else(|| "'continue' outside loop".to_string())?;
                self.e.jmp(&l);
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
                    self.e.mov_ri(EDX, *val as i32);
                    self.e.cmp_rr(EAX, EDX);
                    self.e.jcc(EQ, &format!(".L.case.{}", id));
                }
                match default {
                    Some(id) => self.e.jmp(&format!(".L.case.{}", id)),
                    None => self.e.jmp(&es),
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
